//! The main thread: shortcuts, the interface, the settings, and everything
//! that starts or stops with them.

use std::cell::{Cell, OnceCell, RefCell};
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use thiserror::Error;
use window_core::{
    Action, Command, Displays, Key, Kind, Language, Layout, MAX_LAYOUTS, Modifiers, Problem, Rect,
    Settings, Shortcut, Text,
};
use window_macos::{
    Access, HotKeyError, HotKeys, KeyChange, KeyRepeat, PointerTap, TapError, TapMode,
    WindowObserver, access, app, app_id, displays, find_app, frontmost, key_repeat, minus_on_equal,
    open_access_settings, open_tiling_settings, processes_of, request_access, reveal, running_apps,
    set_opens_at_login, set_system_tiling,
};
use window_ui::{Event, Ui, active_display, t};

use crate::drag::{Drag, Link, Screen, View};
use crate::engine::{Engine, Job, Report};
use crate::journal;
use crate::server::{SendError, Server, ServerError, send};
use crate::shared::{Shared, Snapshot};
use crate::store::{Store, StoreError};
use crate::trouble::{Reply, Trouble};

/// The number of the shortcut for Escape, which is only taken while there is
/// a drag to cancel.
const ESCAPE: u32 = u32::MAX;
/// Settings are written once they have stopped changing for this long.
const SAVE_AFTER: Duration = Duration::from_millis(400);
/// Displays report several changes until everything is in place.
const DISPLAYS_REST: Duration = Duration::from_millis(700);

thread_local! {
    static CONTROLLER: OnceCell<Controller> = const { OnceCell::new() };
}

/// Why the application could not start.
#[derive(Debug, Error)]
pub(crate) enum StartError {
    /// The home folder is unknown.
    #[error("the home folder was not found")]
    NoHome,
    /// The system reported a problem.
    #[error("{0}")]
    Io(#[from] io::Error),
    /// Another instance is running already. It has shown its settings.
    #[error("Window Studio is already running")]
    AlreadyRunning,
    /// Another instance is running but does not answer.
    #[error("Window Studio is already running but does not answer: {0}")]
    Unresponsive(SendError),
    /// Shortcuts do not work.
    #[error("{0}")]
    HotKeys(#[from] HotKeyError),
}

impl StartError {
    /// The explanation for the user.
    pub(crate) fn text(&self, language: Language) -> String {
        let known = match self {
            Self::NoHome => Text::new(
                "Kullanıcı klasörü bulunamadı.",
                "The home folder was not found.",
            ),
            Self::AlreadyRunning => Text::new(
                "Window Studio zaten çalışıyor.",
                "Window Studio is already running.",
            ),
            Self::Unresponsive(_) => Text::new(
                "Window Studio zaten çalışıyor ama yanıt vermiyor. Etkinlik Monitörü'nden kapatıp yeniden açın.",
                "Window Studio is already running but does not answer. Quit it in Activity Monitor and open it again.",
            ),
            Self::Io(_) | Self::HotKeys(_) => return self.to_string(),
        };
        known.get(language).to_owned()
    }
}

/// Everything that lives on the main thread.
pub(crate) struct Controller {
    mtm: MainThreadMarker,
    store: Store,
    shared: Shared,
    link: Arc<Link>,
    engine: Engine,
    hotkeys: HotKeys,
    /// The shortcuts that are registered right now.
    bound: RefCell<Vec<(u32, Shortcut)>>,
    settings: RefCell<Rc<Settings>>,
    displays: RefCell<Displays>,
    tap: RefCell<Option<(TapMode, PointerTap)>>,
    observer: RefCell<Option<WindowObserver>>,
    /// The applications whose windows it watches.
    watched: RefCell<Vec<i32>>,
    server: RefCell<Option<Server>>,
    /// A shortcut is being recorded, so none may be in the way.
    recording: Cell<bool>,
    /// The application in front is ignored and gets its shortcuts back.
    ignoring: Cell<bool>,
    /// Escape is ours, together with these keys, because a drag can be
    /// cancelled.
    escaping: Cell<Option<Modifiers>>,
    /// Where the preview is.
    aimed: Cell<Option<Rect>>,
    /// The shortcut whose keys are down, and the number of that press.
    held: Cell<Option<(u32, u32)>>,
    presses: Cell<u32>,
    /// Counts changes to the settings and the displays, to act on the last.
    edits: Cell<u32>,
    /// The change that is in the settings file.
    saved: Cell<u32>,
    rearranged: Cell<u32>,
}

/// Run something on the main thread soon.
fn on_main(work: impl FnOnce(&Controller) + Send + 'static) {
    DispatchQueue::main().exec_async(move || with(work));
}

/// Run something on the main thread later.
fn after(wait: Duration, work: impl FnOnce(&Controller) + Send + 'static) {
    let when = DispatchTime::try_from(wait).unwrap_or(DispatchTime::NOW);
    if let Err(error) = DispatchQueue::main().after(when, move || with(work)) {
        journal::note(format_args!("something planned was lost: {error:?}"));
    }
}

/// Use the controller. Does nothing on other threads or before [`start`].
pub(crate) fn with(work: impl FnOnce(&Controller)) {
    CONTROLLER.with(|controller| {
        if let Some(controller) = controller.get() {
            work(controller);
        }
    });
}

/// Start everything except the event loop.
pub(crate) fn start(mtm: MainThreadMarker) -> Result<(), StartError> {
    let store = Store::locate().ok_or(StartError::NoHome)?;
    store.prepare()?;
    journal::open(store.journal());
    let loaded = store.load();
    let first_launch = matches!(loaded, Ok(None));
    let (mut settings, problems, unreadable) = match loaded {
        Ok(Some(loaded)) => (loaded.settings, loaded.problems, None),
        Ok(None) => (Settings::default(), Vec::new(), None),
        Err(error) => (Settings::default(), Vec::new(), Some(error)),
    };
    settings.shortcuts.set_minus_on_equal(minus_on_equal());

    let displays = displays(mtm);
    window_ui::start(mtm, |event| with(|controller| controller.event(event)));
    let shared = Shared::new(Snapshot {
        settings: settings.clone(),
        displays: displays.clone(),
        language: window_ui::language(),
    });
    let server = match open_server(&store, &shared) {
        Ok(server) => Some(server),
        Err(ServerError::AlreadyRunning) => {
            // Opening the application twice shows its window.
            send(&store.socket(), "settings").map_err(StartError::Unresponsive)?;
            return Err(StartError::AlreadyRunning);
        }
        Err(ServerError::Io(error)) => {
            // Everything but the command line works without the socket.
            journal::note(format_args!("the control socket: {error}"));
            None
        }
    };
    let link = Arc::new(Link::default());
    let engine = Engine::start(shared.clone(), Arc::clone(&link), |report| {
        on_main(move |controller| controller.report(report));
    })?;
    let hotkeys = HotKeys::new(mtm, |id, change| {
        with(|controller| controller.key(id, change));
    })?;
    let controller = Controller {
        mtm,
        store,
        shared,
        link,
        engine,
        hotkeys,
        bound: RefCell::default(),
        settings: RefCell::new(Rc::new(settings)),
        displays: RefCell::new(displays),
        tap: RefCell::default(),
        observer: RefCell::default(),
        watched: RefCell::default(),
        server: RefCell::new(server),
        recording: Cell::new(false),
        ignoring: Cell::new(false),
        escaping: Cell::default(),
        aimed: Cell::default(),
        held: Cell::default(),
        presses: Cell::new(0),
        edits: Cell::new(0),
        saved: Cell::new(0),
        rearranged: Cell::new(0),
    };
    CONTROLLER.with(|slot| {
        slot.get_or_init(|| controller);
    });
    with(|controller| {
        controller.show_settings_everywhere();
        controller.activated(frontmost());
        controller.engine.send(Job::Refresh);
        if first_launch {
            controller.edits.set(1);
            controller.save();
        }
        if first_launch || access() != Access::All {
            window_ui::with(Ui::show_welcome);
        }
        if let Some(error) = unreadable {
            controller.tell(
                t("Ayarlar okunamadı", "The settings could not be read"),
                &error,
            );
        }
        controller.mention(&problems);
    });
    Ok(())
}

/// Take commands from outside.
fn open_server(store: &Store, shared: &Shared) -> Result<Server, ServerError> {
    let languages = shared.clone();
    Server::start(
        store.socket(),
        move || languages.get().language,
        |command, reply| on_main(move |controller| controller.command(command, reply)),
    )
}

impl Controller {
    fn settings(&self) -> Rc<Settings> {
        Rc::clone(&self.settings.borrow())
    }

    // Settings.

    /// Use other settings from now on. `elsewhere` means that the windows of
    /// the interface do not show them yet.
    fn apply(&self, settings: Settings, elsewhere: bool) {
        self.settings.replace(Rc::new(settings));
        self.show_settings_everywhere();
        if elsewhere {
            window_ui::with(Ui::refresh_windows);
        }
        self.engine.send(Job::Refresh);
        self.edits.set(self.edits.get().wrapping_add(1));
        let edit = self.edits.get();
        after(SAVE_AFTER, move |controller| {
            if controller.edits.get() == edit {
                controller.save();
            }
        });
    }

    /// Read the settings file again.
    fn reload(&self) -> Result<(), Trouble> {
        let loaded = match self.store.load() {
            Ok(loaded) => loaded.ok_or(Trouble::MissingSettings)?,
            Err(error) => {
                journal::note(format_args!("the settings file: {error}"));
                return Err(Trouble::UnreadableSettings);
            }
        };
        let mut settings = loaded.settings;
        settings.shortcuts.set_minus_on_equal(minus_on_equal());
        self.apply(settings, true);
        // The file is the origin of these settings. It keeps its comments
        // until something else changes.
        self.saved.set(self.edits.get());
        self.mention(&loaded.problems);
        Ok(())
    }

    /// Point out lines of the settings file that have no effect.
    fn mention(&self, problems: &[Problem]) {
        if problems.is_empty() {
            return;
        }
        let lines: Vec<_> = problems
            .iter()
            .take(6)
            .map(|problem| problem.line.to_string())
            .collect();
        self.say(
            &format!(
                "{} {}",
                t(
                    "Ayar dosyasında anlaşılmayan satırlar:",
                    "Unknown lines in the settings file:",
                ),
                lines.join(", ")
            ),
            "exclamationmark.triangle",
        );
    }

    fn change(&self, edit: impl FnOnce(&mut Settings)) {
        let mut settings = (*self.settings()).clone();
        edit(&mut settings);
        self.apply(settings, true);
    }

    /// Write the settings if they have changed. Returns whether the file is
    /// up to date.
    fn save(&self) -> bool {
        let edit = self.edits.get();
        if self.saved.get() == edit {
            return true;
        }
        let result = self.store.save(&self.settings());
        match result {
            Ok(()) => self.saved.set(edit),
            Err(error) => {
                self.tell(
                    t("Ayarlar kaydedilemedi", "The settings could not be saved"),
                    &error.into(),
                );
                return false;
            }
        }
        true
    }

    /// Bring everything in line with the current settings.
    fn show_settings_everywhere(&self) {
        window_ui::with(|ui| ui.update(self.settings(), &self.displays.borrow()));
        self.publish();
        self.check_front(frontmost());
        self.bind();
        self.watch_mouse();
        self.watch_windows();
    }

    /// Hand the current state to the other threads.
    fn publish(&self) {
        self.shared.set(Snapshot {
            settings: (*self.settings()).clone(),
            displays: self.displays.borrow().clone(),
            language: window_ui::language(),
        });
    }

    fn tell(&self, title: &str, error: &StoreError) {
        window_ui::problem(self.mtm, title, &error.text(window_ui::language()));
    }

    /// Everything that must be done before the application quits.
    pub(crate) fn finish(&self) {
        self.save();
        self.hotkeys.clear();
        // Joins the threads, so no event is swallowed halfway.
        drop(self.tap.take());
        drop(self.observer.take());
        drop(self.server.take());
    }

    // Shortcuts.

    /// Register the shortcuts that apply right now.
    fn bind(&self) {
        let settings = self.settings();
        let ignoring = self.ignoring.get();
        let wanted: Vec<(u32, Shortcut)> = if self.recording.get() {
            Vec::new()
        } else {
            settings
                .shortcuts
                .assigned()
                // The way back must stay open.
                .filter(|(action, _)| !ignoring || *action == Action::ToggleIgnore)
                .map(|(action, shortcut)| (action as u32, shortcut))
                .collect()
        };
        let mut bound = self.bound.borrow_mut();
        bound.retain(|entry| {
            let keep = wanted.contains(entry);
            if !keep {
                self.hotkeys.unregister(entry.0);
                // Nobody will tell when its keys go up.
                self.held.set(None);
            }
            keep
        });
        let mut taken = Vec::new();
        for (id, shortcut) in wanted {
            if bound.contains(&(id, shortcut)) {
                continue;
            }
            match self.hotkeys.register(id, shortcut) {
                Ok(()) => bound.push((id, shortcut)),
                Err(_) => taken.extend(action(id)),
            }
        }
        if !self.recording.get() && !ignoring {
            window_ui::with(|ui| ui.set_taken(taken));
        }
    }

    /// The keys of a shortcut went down or up.
    fn key(&self, id: u32, change: KeyChange) {
        if change == KeyChange::Released {
            if self.held.get().is_some_and(|(held, _)| held == id) {
                self.held.set(None);
            }
        } else if id == ESCAPE {
            self.link.cancel();
            self.preview(None);
        } else if let Some(action) = action(id) {
            self.perform(action, None, None);
            let press = self.presses.get().wrapping_add(1);
            self.presses.set(press);
            self.held.set(Some((id, press)));
            if action.repeats()
                && let Some(rhythm) = key_repeat()
            {
                after(rhythm.delay, move |controller| {
                    controller.repeat(action, press, rhythm);
                });
            }
        }
    }

    /// Do an action again and again until its keys go up.
    fn repeat(&self, action: Action, press: u32, rhythm: KeyRepeat) {
        if self.held.get() != Some((action as u32, press)) {
            return;
        }
        let began = Instant::now();
        // Each step waits for the one before, so they never pile up when the
        // application is slow. After a failure it goes no further.
        let next = Reply::new(move |outcome| {
            if outcome.is_ok() {
                let wait = rhythm.interval.saturating_sub(began.elapsed());
                after(wait, move |controller| {
                    controller.repeat(action, press, rhythm);
                });
            }
        });
        self.perform(action, None, Some(next));
    }

    // Commands.

    /// Run an action, whoever asked for it. It applies to the application in
    /// front unless another one is named.
    fn perform(&self, action: Action, on: Option<i32>, reply: Option<Reply>) {
        if action != Action::Grid {
            window_ui::with(Ui::close_pickers);
        }
        match action.kind() {
            Kind::ToggleSnapping => {
                self.change(|settings| settings.snap.enabled = !settings.snap.enabled);
                let on = self.settings().snap.enabled;
                self.say(
                    if on {
                        t("Sürükleyerek yakalama açık", "Drag to snap is on")
                    } else {
                        t("Sürükleyerek yakalama kapalı", "Drag to snap is off")
                    },
                    if on {
                        "cursorarrow.motionlines"
                    } else {
                        "cursorarrow.slash"
                    },
                );
                answer(reply, Ok(()));
            }
            Kind::ToggleAutoTile => answer_or_report(self, reply, self.toggle_tiling()),
            Kind::ToggleIgnore => answer_or_report(self, reply, self.toggle_ignoring()),
            Kind::SaveLayout => self.capture(None, reply),
            _ => {
                self.refresh_displays();
                self.engine.send(Job::Perform {
                    action,
                    pid: on.or_else(frontmost).unwrap_or(0),
                    reply,
                });
            }
        }
    }

    /// Keep the active display tiled, or stop doing so.
    fn toggle_tiling(&self) -> Result<(), Trouble> {
        let id = {
            let displays = self.displays.borrow();
            active_display(&displays)
                .and_then(|index| displays.get(index))
                .map(|display| display.id)
                .ok_or(Trouble::MissingDisplay)?
        };
        let on = !self.settings().auto_tile.contains(&id);
        self.change(|settings| {
            settings.auto_tile.retain(|display| *display != id);
            if on {
                settings.auto_tile.push(id);
            }
        });
        self.say(
            if on {
                t(
                    "Bu ekran otomatik döşeniyor",
                    "This display is tiled automatically",
                )
            } else {
                t("Otomatik döşeme kapalı", "Automatic tiling is off")
            },
            "rectangle.split.2x2",
        );
        Ok(())
    }

    /// Ignore the application in front, or manage it again.
    fn toggle_ignoring(&self) -> Result<(), Trouble> {
        let front = frontmost().and_then(app).ok_or(Trouble::NoWindow)?;
        if front.id.is_empty() {
            return Err(Trouble::Unsupported);
        }
        let ignore = !self.settings().is_ignored(&front.id);
        self.change(|settings| {
            if ignore {
                settings.ignored.push(front.id.clone());
            } else {
                // The entry may be a prefix of this identifier.
                let mut list = std::mem::take(&mut settings.ignored);
                list.retain(|entry| {
                    let only = Settings {
                        ignored: vec![entry.clone()],
                        ..Settings::default()
                    };
                    !only.is_ignored(&front.id)
                });
                settings.ignored = list;
            }
        });
        let text = if ignore {
            t("yok sayılıyor", "is ignored")
        } else {
            t("yeniden yönetiliyor", "is managed again")
        };
        self.say(
            &format!("{} {text}", front.name),
            if ignore { "eye.slash" } else { "eye" },
        );
        Ok(())
    }

    fn capture(&self, over: Option<usize>, reply: Option<Reply>) {
        let settings = self.settings();
        let name = match over.and_then(|index| settings.layouts.get(index)) {
            Some(layout) => layout.name.clone(),
            None if settings.layouts.len() >= MAX_LAYOUTS => {
                answer_or_report(self, reply, Err(Trouble::TooManyLayouts));
                return;
            }
            None => free_name(&settings.layouts, t("Düzen", "Layout")),
        };
        self.engine.send(Job::Capture { name, over, reply });
    }

    /// Apply a saved layout.
    fn lay_out(&self, index: usize, pid: i32, reply: Option<Reply>) {
        self.refresh_displays();
        self.engine.send(Job::Layout { index, pid, reply });
    }

    /// Run a command from the command line or from a link.
    pub(crate) fn command(&self, command: Command, reply: Option<Reply>) {
        self.command_on(command, None, reply);
    }

    fn command_on(&self, command: Command, on: Option<i32>, reply: Option<Reply>) {
        let pid = || on.or_else(frontmost).unwrap_or(0);
        match command {
            Command::Action(action) => self.perform(action, on, reply),
            Command::Region(region) => {
                self.refresh_displays();
                self.engine.send(Job::Region {
                    region,
                    pid: pid(),
                    reply,
                });
            }
            Command::Layout(name) => match self.settings().layout_named(&name) {
                Some(index) => self.lay_out(index, pid(), reply),
                None => answer_or_report(self, reply, Err(Trouble::MissingLayout)),
            },
            Command::Settings => {
                window_ui::with(|ui| ui.show_settings(None));
                answer(reply, Ok(()));
            }
            Command::Status => {
                if let Some(reply) = reply {
                    self.refresh_displays();
                    self.engine.send(Job::Status { pid: pid(), reply });
                }
            }
            Command::Reload => answer_or_report(self, reply, self.reload()),
            Command::Quit => match reply {
                // The server repeats the command when the answer is out.
                Some(reply) => reply.done(Ok(())),
                None => NSApplication::sharedApplication(self.mtm).terminate(None),
            },
            Command::On(name, command) => match find_app(&name) {
                Some(pid) => self.command_on(*command, Some(pid), reply),
                None => answer_or_report(self, reply, Err(Trouble::MissingApp)),
            },
        }
    }

    // The interface.

    /// Handle a request from the interface.
    fn event(&self, event: Event) {
        match event {
            Event::Perform(action) => self.perform(action, None, None),
            Event::Change(settings) => self.apply(*settings, false),
            Event::Pick { region, display } => self.engine.send(Job::Pick { region, display }),
            Event::Fill(index) => self.engine.send(Job::Take(index)),
            Event::ApplyLayout(index) => {
                self.lay_out(index, frontmost().unwrap_or(0), None);
            }
            Event::CaptureLayout(over) => self.capture(over, None),
            Event::Recording(on) => {
                self.recording.set(on);
                self.bind();
            }
            Event::OpenAtLogin(on) => {
                if let Err(error) = set_opens_at_login(on) {
                    window_ui::problem(
                        self.mtm,
                        t(
                            "Oturum açılışı ayarlanamadı",
                            "Opening at login could not be changed",
                        ),
                        &error.to_string(),
                    );
                }
                window_ui::with(Ui::refresh_windows);
            }
            Event::RequestAccess => {
                // The question of macOS only appears once.
                if access() == Access::None {
                    request_access();
                }
                open_access_settings();
            }
            Event::AccessChanged => self.access_changed(),
            Event::SystemTiling(on) => {
                if !set_system_tiling(on) {
                    // The user can still do it there.
                    open_tiling_settings();
                }
                window_ui::with(Ui::refresh_windows);
            }
            Event::ShowSettings(page) => window_ui::with(|ui| ui.show_settings(page)),
            Event::RevealSettings => {
                if self.save() {
                    reveal(&self.store.file());
                }
            }
            Event::RevealJournal => {
                let file = self.store.journal();
                if file.exists() {
                    reveal(&file);
                } else {
                    self.say(
                        t("Kayıtlı sorun yok", "There are no recorded problems"),
                        "checkmark.circle",
                    );
                }
            }
            Event::ExportSettings => {
                if let Some(path) = window_ui::choose_export(self.mtm)
                    && let Err(error) = Store::export(&path, &self.settings())
                {
                    self.tell(
                        t("Dosya yazılamadı", "The file could not be written"),
                        &error.into(),
                    );
                }
            }
            Event::ImportSettings => {
                if let Some(path) = window_ui::choose_import(self.mtm) {
                    match Store::import(&path) {
                        Ok(settings) => self.replace_all(settings),
                        Err(error) => {
                            self.tell(t("Dosya okunamadı", "The file could not be read"), &error)
                        }
                    }
                }
            }
            Event::ResetSettings => {
                if window_ui::confirm_reset(self.mtm) {
                    self.replace_all(Settings::default());
                }
            }
            Event::Quit => NSApplication::sharedApplication(self.mtm).terminate(None),
        }
    }

    /// Use completely different settings and keep a copy of the old ones.
    fn replace_all(&self, mut settings: Settings) {
        if !self.save() {
            return;
        }
        if let Err(error) = self.store.keep_copy() {
            self.tell(
                t(
                    "Eski ayarların kopyası alınamadı",
                    "The old settings could not be copied",
                ),
                &error.into(),
            );
            return;
        }
        settings.shortcuts.set_minus_on_equal(minus_on_equal());
        self.apply(settings, true);
    }

    /// Show a short message on the active display.
    fn say(&self, message: &str, symbol: &str) {
        let displays = self.displays.borrow();
        if let Some(display) = active_display(&displays).and_then(|index| displays.get(index)) {
            window_ui::with(|ui| ui.say(message, symbol, display.visible));
        }
    }

    /// Handle news from the engine.
    fn report(&self, report: Report) {
        match report {
            Report::Trouble(trouble) => self.trouble(trouble),
            Report::Grid(subject) => window_ui::with(|ui| ui.show_grid(subject)),
            Report::Offer { area, candidates } => {
                window_ui::with(|ui| ui.offer(area, &candidates));
            }
            Report::Captured {
                layout,
                over,
                reply,
            } => {
                let text = format!("“{}” {}", layout.name, t("kaydedildi", "was saved"));
                self.change(
                    |settings| match over.and_then(|i| settings.layouts.get_mut(i)) {
                        Some(slot) => *slot = layout,
                        None => settings.layouts.push(layout),
                    },
                );
                self.say(&text, "rectangle.3.group");
                answer(reply, Ok(()));
            }
        }
    }

    /// Tell the user why something did not happen.
    pub(crate) fn trouble(&self, trouble: Trouble) {
        if trouble == Trouble::NoAccess {
            window_ui::with(Ui::show_welcome);
            return;
        }
        if self.settings().beep {
            window_ui::beep();
        }
        if trouble.needs_words() {
            self.say(
                trouble.text().get(window_ui::language()),
                "exclamationmark.triangle",
            );
        }
    }

    // The mouse.

    /// Run the pointer thread exactly as long as something needs it.
    fn watch_mouse(&self) {
        let settings = self.settings();
        let takes_over = !settings.move_keys.is_empty() || !settings.resize_keys.is_empty();
        let looks_on = settings.snap.enabled
            || !settings.snap.zone_keys.is_empty()
            || settings.snap.release
            || settings.linked_resize
            || !settings.auto_tile.is_empty();
        let wanted = match (takes_over, looks_on) {
            (true, _) => Some(TapMode::Control),
            (false, true) => Some(TapMode::Watch),
            (false, false) => None,
        };
        let running = self.tap.borrow().as_ref().map(|(mode, _)| *mode);
        if wanted == running {
            return;
        }
        // End the old thread first, so two never follow the same drag.
        drop(self.tap.take());
        let tap = wanted.and_then(|mode| {
            let engine = self.engine.clone();
            let mut drag = Drag::new(
                Screen,
                self.shared.clone(),
                Arc::clone(&self.link),
                move |mouse| engine.send(Job::Mouse(mouse)),
                |view| on_main(move |controller| controller.preview(view)),
            );
            match PointerTap::start(mode, move |event| drag.handle(event)) {
                Ok(tap) => Some((mode, tap)),
                // It starts as soon as access is allowed.
                Err(TapError::Denied) if access() == Access::None => None,
                Err(error) => {
                    journal::note(format_args!("the mouse cannot be followed: {error}"));
                    None
                }
            }
        });
        self.tap.replace(tap);
    }

    /// Escape ends a drag without placing the window. The key only belongs to
    /// us while there is something to end, and only with the modifier keys
    /// that are down.
    fn take_escape(&self, keys: Option<Modifiers>) {
        let before = self.escaping.replace(keys);
        if before == keys {
            return;
        }
        if before.is_some() {
            self.hotkeys.unregister(ESCAPE);
        }
        if let Some(keys) = keys {
            let shortcut = Shortcut::new(keys, Key::ESCAPE);
            // The drag also works while another application keeps the key.
            if let Err(error @ HotKeyError::Failed(_)) = self.hotkeys.register(ESCAPE, shortcut) {
                journal::note(format_args!("Escape: {error}"));
            }
        }
    }

    /// Show or hide the preview of a drag.
    fn preview(&self, view: Option<View>) {
        self.take_escape(view.as_ref().map(|view| view.keys));
        let view = view.filter(|view| view.target.is_some() || !view.zones.is_empty());
        let target = view.as_ref().and_then(|view| view.target);
        let is_new = self.aimed.replace(target) != target;
        let Some(view) = view else {
            window_ui::with(Ui::hide_target);
            return;
        };
        window_ui::with(|ui| ui.show_target(target, &view.zones, view.display, view.layer));
        if is_new && target.is_some() && self.settings().snap.haptics {
            window_ui::tap();
        }
    }

    // The system.

    /// Watch windows open and close if a feature needs it.
    fn watch_windows(&self) {
        let settings = self.settings();
        let everything = !settings.auto_tile.is_empty();
        if !everything && settings.app_rules.is_empty() {
            drop(self.observer.take());
            self.watched.take();
            return;
        }
        let mut pids: Vec<i32> = settings
            .app_rules
            .iter()
            .flat_map(|rule| processes_of(&rule.app))
            .collect();
        if everything {
            pids.extend(running_apps().iter().map(|app| app.pid));
            // It may show its first window in a moment.
            pids.extend(frontmost());
        }
        pids.sort_unstable();
        pids.dedup();
        pids.retain(|pid| *pid != own_pid() && !settings.is_ignored(&app_id(*pid)));
        let mut observer = self.observer.borrow_mut();
        if observer.is_none() {
            let engine = self.engine.clone();
            let started = WindowObserver::start(move |pid, change, element| {
                engine.send(Job::Window {
                    pid,
                    change,
                    element,
                });
            });
            match started {
                Ok(started) => *observer = Some(started),
                Err(error) => {
                    journal::note(format_args!("windows cannot be watched: {error}"));
                }
            }
        }
        if let Some(observer) = observer.as_ref() {
            self.watched.replace(pids.clone());
            observer.watch(pids);
        }
    }

    /// macOS does not say when applications without a Dock icon start or
    /// quit, so look when another one comes to the front.
    fn notice_agents(&self, front: Option<i32>) {
        if self.observer.borrow().is_none() {
            return;
        }
        let watched = self.watched.borrow().clone();
        for pid in watched.iter().filter(|pid| app(**pid).is_none()) {
            self.terminated(*pid);
        }
        let Some(pid) = front.filter(|pid| *pid != own_pid() && !watched.contains(pid)) else {
            return;
        };
        let (settings, id) = (self.settings(), app_id(pid));
        let has_rule = settings
            .app_rules
            .iter()
            .any(|rule| rule.app.eq_ignore_ascii_case(&id));
        if !settings.is_ignored(&id) && (has_rule || !settings.auto_tile.is_empty()) {
            self.launched(pid);
        }
    }

    /// The Accessibility permission is about to change. The system waits for
    /// the answers of the mouse tap, so the tap must not outlive the
    /// permission.
    pub(crate) fn access_changing(&self) {
        drop(self.tap.take());
        self.preview(None);
    }

    /// The Accessibility permission may have changed.
    pub(crate) fn access_changed(&self) {
        // Without access both of them have failed to start.
        drop(self.tap.take());
        drop(self.observer.take());
        self.watch_mouse();
        self.watch_windows();
        window_ui::with(Ui::refresh_windows);
    }

    /// Read the displays again. The Dock can change them without notice.
    fn refresh_displays(&self) -> bool {
        let now = displays(self.mtm);
        let changed = *self.displays.borrow() != now;
        if changed {
            self.displays.replace(now);
            self.publish();
            window_ui::with(|ui| ui.update(self.settings(), &self.displays.borrow()));
        }
        changed
    }

    /// Displays were connected, removed or arranged differently.
    pub(crate) fn displays_changed(&self) {
        if !self.refresh_displays() {
            return;
        }
        self.preview(None);
        window_ui::with(|ui| {
            ui.close_pickers();
            ui.refresh_windows();
        });
        self.rearranged.set(self.rearranged.get().wrapping_add(1));
        let change = self.rearranged.get();
        after(DISPLAYS_REST, move |controller| {
            if controller.rearranged.get() == change {
                controller.refresh_displays();
                controller.engine.send(Job::Displays);
            }
        });
    }

    /// Give an ignored application its shortcuts back while it is in front.
    /// Returns whether that changed.
    fn check_front(&self, pid: Option<i32>) -> bool {
        let ignoring = pid.is_some_and(|pid| self.settings().is_ignored(&app_id(pid)));
        self.ignoring.replace(ignoring) != ignoring
    }

    /// Another application came to the front.
    pub(crate) fn activated(&self, pid: Option<i32>) {
        // This is also the moment when somebody leaves a text editor.
        if self.store.has_changed()
            && let Err(trouble) = self.reload()
        {
            self.trouble(trouble);
        }
        if self.check_front(pid) {
            self.bind();
        }
        self.refresh_displays();
        self.notice_agents(pid);
        self.engine.send(Job::Activity);
    }

    /// An application was started.
    pub(crate) fn launched(&self, pid: i32) {
        self.engine.send(Job::Launched(pid));
        self.watch_windows();
    }

    /// An application has quit.
    pub(crate) fn terminated(&self, pid: i32) {
        self.engine.send(Job::Quit(pid));
        self.watch_windows();
    }

    /// Another Space is shown.
    pub(crate) fn space_changed(&self) {
        self.engine.send(Job::Space);
    }

    /// Another keyboard layout is used, so other keys carry the signs.
    pub(crate) fn keyboard_changed(&self) {
        let mut settings = (*self.settings()).clone();
        settings.shortcuts.set_minus_on_equal(minus_on_equal());
        self.settings.replace(Rc::new(settings));
        self.show_settings_everywhere();
        window_ui::with(Ui::refresh_windows);
    }
}

fn own_pid() -> i32 {
    i32::try_from(std::process::id()).unwrap_or(0)
}

/// The action with this shortcut number.
fn action(id: u32) -> Option<Action> {
    Action::ALL.get(usize::try_from(id).ok()?).copied()
}

fn answer(reply: Option<Reply>, result: Result<(), Trouble>) {
    if let Some(reply) = reply {
        reply.done(result);
    }
}

/// Answer whoever asked, or tell the user about the problem.
fn answer_or_report(controller: &Controller, reply: Option<Reply>, result: Result<(), Trouble>) {
    match (reply, result) {
        (None, Err(trouble)) => controller.trouble(trouble),
        (reply, result) => answer(reply, result),
    }
}

/// The first unused name, such as “Layout 3”.
fn free_name(layouts: &[Layout], word: &str) -> String {
    (1..=layouts.len() + 1)
        .map(|number| format!("{word} {number}"))
        .find(|name| layouts.iter().all(|layout| layout.name != *name))
        .unwrap_or_else(|| word.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_numbers_lead_back_to_their_action() {
        for expected in Action::ALL {
            assert_eq!(action(*expected as u32), Some(*expected));
        }
        assert_eq!(action(ESCAPE), None);
    }

    #[test]
    fn new_layouts_get_the_first_free_name() {
        let named = |names: &[&str]| -> Vec<Layout> {
            names
                .iter()
                .map(|name| Layout {
                    name: (*name).to_owned(),
                    slots: Vec::new(),
                })
                .collect()
        };
        assert_eq!(free_name(&[], "Layout"), "Layout 1");
        assert_eq!(
            free_name(&named(&["Layout 1", "Desk"]), "Layout"),
            "Layout 2"
        );
        assert_eq!(free_name(&named(&["Layout 2"]), "Layout"), "Layout 1");
    }
}
