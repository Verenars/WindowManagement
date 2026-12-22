//! What the interface asks the application to do.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;

use dispatch2::DispatchQueue;
use objc2_foundation::NSLocale;
use window_core::{Action, Language, Region, Settings};

/// A request from the interface. The application answers by updating
/// [`Ui`](crate::Ui).
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Run an action on the window in front.
    Perform(Action),
    /// Use and save these settings.
    Change(Box<Settings>),
    /// Put the window the grid was opened for into a region of a display.
    Pick {
        /// The chosen cells.
        region: Region,
        /// The display, by position in the display order.
        display: usize,
    },
    /// Put one of the offered windows into the free space.
    Fill(usize),
    /// Apply a saved layout.
    ApplyLayout(usize),
    /// Save the open windows as a new layout, or over an existing one.
    CaptureLayout(Option<usize>),
    /// Release every shortcut while a new one is recorded.
    Recording(bool),
    /// Start the application at login, or stop doing so.
    OpenAtLogin(bool),
    /// Ask macOS for the Accessibility permission.
    RequestAccess,
    /// The permission or the tiling of macOS changed while the welcome window
    /// was open.
    AccessChanged,
    /// Turn the window tiling of macOS on or off.
    SystemTiling(bool),
    /// Show the settings window, on a page or on the one from last time.
    ShowSettings(Option<Page>),
    /// Show the settings file in Finder.
    RevealSettings,
    /// Show the file with problems from the background in Finder.
    RevealJournal,
    /// Write a copy of the settings to a file the user picks.
    ExportSettings,
    /// Read the settings from a file the user picks.
    ImportSettings,
    /// Return every setting to its default, after asking.
    ResetSettings,
    /// Quit.
    Quit,
}

/// A page of the settings window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    /// Language, startup, permissions.
    #[default]
    General,
    /// Keyboard shortcuts.
    Shortcuts,
    /// Snapping by dragging.
    Snapping,
    /// Gaps, sizes and repeated shortcuts.
    Placement,
    /// Zones drawn by the user.
    Zones,
    /// Saved layouts.
    Layouts,
    /// Ignored applications and rules.
    Apps,
    /// Version and licenses.
    About,
}

thread_local! {
    static SINK: Cell<Option<fn(Event)>> = const { Cell::new(None) };
    static CURRENT: RefCell<Rc<Settings>> = RefCell::default();
}

/// Deliver events to `sink` from now on.
pub(crate) fn connect(sink: fn(Event)) {
    SINK.set(Some(sink));
}

/// Hand an event to the application once AppKit has finished with the current
/// one, so the answer can safely change the views that sent it.
pub(crate) fn emit(event: Event) {
    if let Some(sink) = SINK.get() {
        DispatchQueue::main().exec_async(move || sink(event));
    }
}

/// The settings the interface shows.
pub(crate) fn settings() -> Rc<Settings> {
    CURRENT.with_borrow(Rc::clone)
}

/// Show other settings from now on.
pub(crate) fn set_settings(settings: Rc<Settings>) {
    CURRENT.set(settings);
}

/// Change the settings and tell the application.
pub(crate) fn change(edit: impl FnOnce(&mut Settings)) {
    let old = settings();
    let mut next = (*old).clone();
    edit(&mut next);
    if next != *old {
        set_settings(Rc::new(next.clone()));
        emit(Event::Change(Box::new(next)));
    }
}

/// The language of the interface.
pub fn language() -> Language {
    static SYSTEM: OnceLock<Language> = OnceLock::new();
    settings().language.unwrap_or_else(|| {
        *SYSTEM.get_or_init(|| {
            let locales: Vec<_> = NSLocale::preferredLanguages()
                .iter()
                .map(|locale| locale.to_string())
                .collect();
            Language::from_locales(locales.iter().map(String::as_str))
        })
    })
}

/// Pick the text for the current language.
pub fn t(turkish: &'static str, english: &'static str) -> &'static str {
    match language() {
        Language::Turkish => turkish,
        Language::English => english,
    }
}
