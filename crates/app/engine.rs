//! Everything that moves windows happens here, on one thread and in order.
//!
//! The other threads only send [`Job`]s, so a slow application never holds up
//! the interface or the mouse. Without work the thread sleeps.

mod memory;
mod mouse;
mod several;
mod single;
mod tiles;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use objc2::rc::autoreleasepool;
use window_core::{Action, History, Layout, Rect, Region, Turn};
use window_macos::{Element, Window, WindowChange, app_id, limit_waiting};
use window_ui::{Candidate, Subject};

use crate::drag::Link;
use crate::journal;
use crate::shared::{Shared, Snapshot};
use crate::trouble::{Reply, Trouble};
use memory::Memory;
use mouse::Held;
pub(crate) use mouse::{Grab, Hold, Mouse};
use single::{Offer, Verify};
use tiles::Tiles;

/// A request to the engine.
pub(crate) enum Job {
    /// Run an action on the front window of an application.
    Perform {
        action: Action,
        pid: i32,
        reply: Option<Reply>,
    },
    /// Put the front window of an application into a part of its display.
    Region {
        region: Region,
        pid: i32,
        reply: Option<Reply>,
    },
    /// Apply a saved layout.
    Layout {
        index: usize,
        /// The application in front.
        pid: i32,
        reply: Option<Reply>,
    },
    /// Remember the open windows as a layout, new or in place of another one.
    Capture {
        name: String,
        over: Option<usize>,
        reply: Option<Reply>,
    },
    /// Describe the displays and the front window of an application.
    Status { pid: i32, reply: Reply },
    /// Put the window the grid was opened for into a region.
    Pick { region: Region, display: usize },
    /// Put one of the offered windows into the free space.
    Take(usize),
    /// The mouse did something with a window.
    Mouse(Mouse),
    /// A window opened or closed.
    Window {
        pid: i32,
        change: WindowChange,
        element: Element,
    },
    /// Settings that concern tiling may have changed.
    Refresh,
    /// The displays changed and have come to rest.
    Displays,
    /// Another Space is shown.
    Space,
    /// Windows may have moved without us, for example because another
    /// application came to the front.
    Activity,
    /// An application was started.
    Launched(i32),
    /// An application is gone.
    Quit(i32),
}

/// Work that waits for a moment.
enum Later {
    /// Check that a window still is where it was dropped.
    Verify(Box<Verify>),
    /// Apply the rule of an application to a new window.
    Settle {
        pid: i32,
        element: Element,
        tries: u8,
    },
    /// Tile a display again.
    Retile(u32),
    /// Remember where the windows are.
    Note,
}

/// News for the main thread.
pub(crate) enum Report {
    /// A command without anyone waiting for an answer did nothing.
    Trouble(Trouble),
    /// Open the grid for a window.
    Grid(Subject),
    /// Offer windows for the free part of a display.
    Offer {
        area: Rect,
        candidates: Vec<Candidate>,
    },
    /// Save this layout, new or in place of another one.
    Captured {
        layout: Layout,
        over: Option<usize>,
        reply: Option<Reply>,
    },
}

/// Sends jobs to the engine thread.
#[derive(Clone)]
pub(crate) struct Engine(Sender<Job>);

impl Engine {
    /// Start the thread. It ends when the last handle is dropped.
    pub(crate) fn start(shared: Shared, link: Arc<Link>, report: fn(Report)) -> io::Result<Self> {
        let (sender, jobs) = channel();
        std::thread::Builder::new()
            .name("engine".into())
            .spawn(move || {
                limit_waiting();
                Worker::new(shared, link, report).run(&jobs);
            })?;
        Ok(Self(sender))
    }

    /// Queue a job.
    pub(crate) fn send(&self, job: Job) {
        // The thread should only end together with the application.
        if self.0.send(job).is_err() {
            journal::note("the engine has stopped");
        }
    }
}

/// How many windows may have a history before closed ones are looked for.
const MANY_WINDOWS: usize = 128;
/// Applications report changes in bursts, for example while they start.
const SOON: Duration = Duration::from_millis(60);
/// New windows often take their final place a moment after they appear.
const SETTLED: Duration = Duration::from_millis(450);
/// Remember window positions once things have been quiet for a moment.
const QUIET: Duration = Duration::from_millis(1500);

/// A command that changed several windows, maybe without the front one.
struct Asked {
    turn: Turn,
    /// The application that was in front.
    pid: i32,
    undone: bool,
}

struct Worker {
    shared: Shared,
    link: Arc<Link>,
    report: fn(Report),
    /// Bundle identifiers of running applications.
    ids: RefCell<HashMap<i32, Arc<str>>>,
    histories: HashMap<Element, History>,
    /// Look for closed windows once there are more histories than this.
    crowded: usize,
    timers: Vec<(Instant, Later)>,
    /// The number of the last command that changed something.
    turn: Turn,
    /// The latest commands for several windows. The last one is the newest.
    asked: Vec<Asked>,
    /// The window the grid is open for.
    grid: Option<Window>,
    offer: Option<Offer>,
    held: Option<Held>,
    tiles: HashMap<u32, Tiles>,
    /// Windows that automatic tiling leaves alone.
    floating: HashSet<Element>,
    /// Applications that started while we were running.
    fresh: HashSet<i32>,
    memory: Memory,
}

impl Worker {
    fn new(shared: Shared, link: Arc<Link>, report: fn(Report)) -> Self {
        Self {
            shared,
            link,
            report,
            ids: RefCell::default(),
            histories: HashMap::new(),
            crowded: MANY_WINDOWS,
            timers: Vec::new(),
            turn: Turn::default(),
            asked: Vec::new(),
            grid: None,
            offer: None,
            held: None,
            tiles: HashMap::new(),
            floating: HashSet::new(),
            fresh: HashSet::new(),
            memory: Memory::default(),
        }
    }

    fn run(&mut self, jobs: &Receiver<Job>) {
        loop {
            let next = self.timers.iter().map(|(due, _)| *due).min();
            let job = match next {
                None => match jobs.recv() {
                    Ok(job) => Some(job),
                    Err(_) => return,
                },
                Some(due) => {
                    match jobs.recv_timeout(due.saturating_duration_since(Instant::now())) {
                        Ok(job) => Some(job),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            };
            let work = || {
                autoreleasepool(|_| match job {
                    Some(job) => self.handle(job),
                    None => self.catch_up(),
                });
            };
            // A mistake in one command must not end all others. The journal
            // knows about it, and whatever was going on is over.
            if catch_unwind(AssertUnwindSafe(work)).is_err() {
                self.held = None;
                self.offer = None;
                self.grid = None;
            }
        }
    }

    fn handle(&mut self, job: Job) {
        match job {
            Job::Perform { action, pid, reply } => {
                let result = self.perform(action, pid);
                self.answer(result, reply);
            }
            Job::Region { region, pid, reply } => {
                let result = self.fill_region(region, pid);
                self.answer(result, reply);
            }
            Job::Layout { index, pid, reply } => {
                let result = self.apply_layout(index, pid);
                self.answer(result, reply);
            }
            Job::Capture { name, over, reply } => self.capture(&name, over, reply),
            Job::Status { pid, reply } => reply.send(Ok(self.status(pid))),
            Job::Pick { region, display } => {
                let result = self.pick(region, display);
                self.answer(result, None);
            }
            Job::Take(index) => {
                let result = self.take(index);
                self.answer(result, None);
            }
            Job::Mouse(mouse) => self.mouse(mouse),
            Job::Window {
                pid,
                change,
                element,
            } => self.window_changed(pid, change, element),
            Job::Refresh => self.refresh_tiles(),
            Job::Displays => self.displays_changed(),
            Job::Space => self.space_changed(),
            Job::Activity => self.activity(),
            Job::Launched(pid) => {
                self.fresh.insert(pid);
            }
            Job::Quit(pid) => self.forget_app(pid),
        }
        if self.histories.len() > self.crowded {
            self.histories.retain(|element, _| element.exists());
            // With many open windows this must not happen after every job.
            self.crowded = MANY_WINDOWS.max(2 * self.histories.len());
        }
    }

    /// Answer whoever asked, or report the problem to the user.
    fn answer(&self, result: Result<(), Trouble>, reply: Option<Reply>) {
        match (reply, result) {
            (Some(reply), result) => reply.done(result),
            (None, Err(trouble)) => (self.report)(Report::Trouble(trouble)),
            (None, Ok(())) => {}
        }
    }

    /// Write down why something in the background did not work. A window that
    /// was closed in the meantime is no problem.
    fn missed(&self, what: &str, pid: i32, trouble: Trouble) {
        if trouble != Trouble::NoWindow {
            let app = self.app_id(pid);
            journal::note(format_args!("{what}, {app}: {}", trouble.text().en));
        }
    }

    /// Do what has become due.
    fn catch_up(&mut self) {
        let now = Instant::now();
        while let Some(index) = self.timers.iter().position(|(due, _)| *due <= now) {
            match self.timers.swap_remove(index).1 {
                Later::Verify(check) => self.verify(&check),
                Later::Settle {
                    pid,
                    element,
                    tries,
                } => self.settle(pid, element, tries),
                Later::Retile(display) => self.retile(display),
                Later::Note => self.note(),
            }
        }
    }

    fn later(&mut self, wait: Duration, what: Later) {
        self.timers.push((Instant::now() + wait, what));
    }

    /// The bundle identifier of an application, or an empty string.
    fn app_id(&self, pid: i32) -> Arc<str> {
        if let Some(id) = self.ids.borrow().get(&pid) {
            return Arc::clone(id);
        }
        let id: Arc<str> = app_id(pid).into();
        // An application that is just starting has no identifier yet.
        if !id.is_empty() {
            self.ids.borrow_mut().insert(pid, Arc::clone(&id));
        }
        id
    }

    fn is_ignored(&self, snapshot: &Snapshot, pid: i32) -> bool {
        snapshot.settings.is_ignored(&self.app_id(pid))
    }

    fn forget_app(&mut self, pid: i32) {
        self.ids.borrow_mut().remove(&pid);
        self.fresh.remove(&pid);
        let stays = |element: &Element| element.pid() != Some(pid);
        self.histories.retain(|element, _| stays(element));
        self.floating.retain(stays);
        for tiles in self.tiles.values_mut() {
            tiles.retain(stays);
        }
        self.retile_all_soon();
    }

    fn window_changed(&mut self, pid: i32, change: WindowChange, element: Element) {
        match change {
            WindowChange::Watching => {
                // Windows that opened before we were able to watch.
                if self.fresh.remove(&pid) {
                    match element.elements("AXWindows") {
                        Ok(windows) => {
                            for window in windows {
                                self.window_opened(pid, window);
                            }
                        }
                        Err(reason) => self.missed("list the first windows", pid, reason.into()),
                    }
                }
            }
            WindowChange::Opened => self.window_opened(pid, element),
            WindowChange::Closed => {
                // A window in the Dock still exists and keeps its history.
                if !element.exists() {
                    self.histories.remove(&element);
                    self.floating.remove(&element);
                    for tiles in self.tiles.values_mut() {
                        tiles.retain(|window| *window != element);
                    }
                }
                self.retile_all_soon();
            }
        }
    }

    fn window_opened(&mut self, pid: i32, element: Element) {
        let snapshot = self.shared.get();
        let id = self.app_id(pid);
        if snapshot
            .settings
            .app_rules
            .iter()
            .any(|rule| rule.app.eq_ignore_ascii_case(&id))
        {
            self.later(
                SOON,
                Later::Settle {
                    pid,
                    element,
                    tries: 0,
                },
            );
        }
        self.retile_all_soon();
        self.note_soon();
    }
}
