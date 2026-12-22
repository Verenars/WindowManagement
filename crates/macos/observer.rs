//! Notifications about windows that open and close.
//!
//! The observers live on a thread of their own, because attaching one asks the
//! application and may have to wait for it. They only exist while a feature
//! needs them.

use std::collections::HashMap;
use std::ffi::c_void;
use std::io;
use std::ptr::{NonNull, null_mut};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel, sync_channel};
use std::time::{Duration, Instant};

use crate::ax::{AxFailure, Element};
use crate::looper::{Waker, contained, wait};
use objc2_application_services::{AXError, AXObserver, AXUIElement};
use objc2_core_foundation::{CFRetained, CFRunLoop, CFString, kCFRunLoopDefaultMode};

/// What happened to a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowChange {
    /// The application is being watched from now on. The element is the
    /// application itself, whose windows may have opened earlier.
    Watching,
    /// A window opened or came back from the Dock.
    Opened,
    /// A window closed or went to the Dock.
    Closed,
}

type Handler = Box<dyn Fn(i32, WindowChange, Element)>;

/// Watches the windows of selected applications. Dropping it stops the thread.
pub struct WindowObserver {
    commands: Sender<Vec<i32>>,
    waker: Waker,
}

const CREATED: &str = "AXWindowCreated";
const DESTROYED: &str = "AXUIElementDestroyed";
const FROM_DOCK: &str = "AXWindowDeminiaturized";
const TO_DOCK: &str = "AXWindowMiniaturized";

/// An application that has just started does not answer yet, so attaching is
/// tried again for a while.
const RETRY: Duration = Duration::from_millis(250);
const TRIES: u32 = 24;

impl WindowObserver {
    /// Start a thread that reports to `handler`.
    ///
    /// # Errors
    ///
    /// Fails if the system does not start another thread.
    pub fn start(
        handler: impl Fn(i32, WindowChange, Element) + Send + 'static,
    ) -> io::Result<Self> {
        let (commands, receiver) = channel();
        let (ready, started) = sync_channel(1);
        std::thread::Builder::new()
            .name("observer".into())
            .spawn(move || {
                if let Some(waker) = Waker::new()
                    && ready.send(waker).is_ok()
                {
                    run(Box::new(handler), &receiver);
                }
            })?;
        let waker = started.recv().map_err(io::Error::other)?;
        Ok(Self { commands, waker })
    }

    /// Watch exactly these applications from now on.
    pub fn watch(&self, pids: Vec<i32>) {
        if self.commands.send(pids).is_ok() {
            self.waker.wake();
        }
    }
}

impl Drop for WindowObserver {
    fn drop(&mut self) {
        // The thread ends once it notices that the channel is closed.
        let (closed, _) = channel();
        self.commands = closed;
        self.waker.wake();
    }
}

struct Watcher {
    observers: HashMap<i32, CFRetained<AXObserver>>,
    /// Applications that did not answer yet, and how often they were asked.
    waiting: HashMap<i32, u32>,
    retry_at: Instant,
    /// Given to the C callback as its context.
    handler: *const Handler,
}

fn run(handler: Handler, commands: &Receiver<Vec<i32>>) {
    let handler = Box::into_raw(Box::new(handler));
    let mut watcher = Watcher {
        observers: HashMap::new(),
        waiting: HashMap::new(),
        retry_at: Instant::now(),
        handler,
    };
    loop {
        match commands.try_recv() {
            Ok(pids) => watcher.watch(&pids),
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {
                watcher.retry();
                let left = watcher.retry_at.saturating_duration_since(Instant::now());
                wait((!watcher.waiting.is_empty()).then_some(left.as_secs_f64()));
            }
        }
    }
    watcher.watch(&[]);
    // SAFETY: Every observer has been detached from this thread's run loop,
    // so the callback cannot run any more. The box came from `into_raw`.
    drop(unsafe { Box::from_raw(handler) });
}

impl Watcher {
    fn watch(&mut self, pids: &[i32]) {
        self.waiting.retain(|pid, _| pids.contains(pid));
        self.observers.retain(|pid, observer| {
            let keep = pids.contains(pid);
            if !keep {
                detach(observer);
            }
            keep
        });
        for pid in pids {
            if !self.observers.contains_key(pid) && !self.attach(*pid) {
                self.waiting.entry(*pid).or_insert(0);
                self.retry_at = Instant::now() + RETRY;
            }
        }
    }

    fn retry(&mut self) {
        if self.waiting.is_empty() || Instant::now() < self.retry_at {
            return;
        }
        self.retry_at = Instant::now() + RETRY;
        let pids: Vec<i32> = self.waiting.keys().copied().collect();
        for pid in pids {
            let tries = self.waiting.get(&pid).copied().unwrap_or(0) + 1;
            if self.attach(pid) || tries >= TRIES {
                self.waiting.remove(&pid);
            } else {
                self.waiting.insert(pid, tries);
            }
        }
    }

    fn attach(&mut self, pid: i32) -> bool {
        let Some(app) = Element::application(pid) else {
            return false;
        };
        let mut raw = null_mut();
        // SAFETY: The callback has the documented signature and the output is
        // writable. On success it holds one reference, wrapped exactly once.
        let observer = unsafe {
            let status = AXObserver::create(pid, Some(on_change), NonNull::from(&mut raw));
            match NonNull::new(raw) {
                Some(raw) if status == AXError::Success => CFRetained::from_raw(raw),
                _ => return false,
            }
        };
        let subscribed = [CREATED, FROM_DOCK, TO_DOCK]
            .into_iter()
            .filter(|name| subscribe(&observer, &app, name, self.handler))
            .count();
        if subscribed == 0 {
            return false;
        }
        let windows = match app.elements("AXWindows") {
            Ok(windows) => windows,
            // Still starting. The next try will find its windows.
            Err(AxFailure::Busy) => return false,
            // It has none so far.
            Err(_) => Vec::new(),
        };
        // Closing is only reported by the window itself.
        for window in windows {
            subscribe(&observer, &window, DESTROYED, self.handler);
        }
        if let Some(run_loop) = CFRunLoop::current() {
            // SAFETY: The observer is alive, and the constant is exported.
            unsafe {
                run_loop.add_source(Some(&observer.run_loop_source()), kCFRunLoopDefaultMode);
            }
        }
        self.observers.insert(pid, observer);
        // SAFETY: The handler lives until the end of `run`.
        report(unsafe { &*self.handler }, pid, WindowChange::Watching, app);
        true
    }
}

fn subscribe(
    observer: &AXObserver,
    element: &Element,
    name: &'static str,
    handler: *const Handler,
) -> bool {
    // SAFETY: The handler outlives the observer: `run` detaches every observer
    // before it frees the handler.
    let status = unsafe {
        observer.add_notification(
            element.raw(),
            &CFString::from_static_str(name),
            handler.cast_mut().cast(),
        )
    };
    matches!(
        status,
        AXError::Success | AXError::NotificationAlreadyRegistered
    )
}

fn detach(observer: &AXObserver) {
    if let Some(run_loop) = CFRunLoop::current() {
        // SAFETY: The observer is alive, and the constant is always exported.
        unsafe {
            run_loop.remove_source(Some(&observer.run_loop_source()), kCFRunLoopDefaultMode);
        }
    }
}

fn report(handler: &Handler, pid: i32, change: WindowChange, element: Element) {
    contained(|| handler(pid, change, element));
}

unsafe extern "C-unwind" fn on_change(
    observer: NonNull<AXObserver>,
    element: NonNull<AXUIElement>,
    name: NonNull<CFString>,
    context: *mut c_void,
) {
    // SAFETY: The system passes live objects. The context is the handler that
    // `run` keeps until every observer is detached.
    let (observer, element, name, handler) = unsafe {
        (
            observer.as_ref(),
            Element::from_raw(CFRetained::retain(element)),
            name.as_ref().to_string(),
            &*context.cast::<Handler>().cast_const(),
        )
    };
    let change = match name.as_str() {
        CREATED => {
            subscribe(observer, &element, DESTROYED, handler);
            WindowChange::Opened
        }
        FROM_DOCK => WindowChange::Opened,
        _ => WindowChange::Closed,
    };
    if let Some(pid) = element.pid() {
        report(handler, pid, change, element);
    }
}
