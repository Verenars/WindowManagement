//! The interface of Window Studio, built with AppKit.
//!
//! It shows what the application tells it and answers with [`Event`]s. It
//! never moves a window of another application itself.
#![warn(missing_docs)]

mod chooser;
mod dialogs;
mod event;
mod form;
mod glyph;
mod grid;
mod kit;
mod mainmenu;
mod menu;
mod overlay;
mod pages;
mod panel;
mod preferences;
mod recorder;
mod sidebar;
mod toast;
mod welcome;

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBeep, NSHapticFeedbackManager,
    NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime, NSHapticFeedbackPerformer,
};
use window_core::{Action, Displays, Language, Rect, Settings};

pub use chooser::Candidate;
pub use dialogs::{choose_export, choose_import, confirm_reset, problem};
pub use event::{Event, Page, language, t};
pub use grid::Subject;
pub use overlay::Layer;
pub use panel::later;

thread_local! {
    static UI: OnceCell<Ui> = const { OnceCell::new() };
}

/// Every view of the application. Lives on the main thread.
pub struct Ui {
    mtm: MainThreadMarker,
    menu: RefCell<menu::StatusMenu>,
    overlay: overlay::Overlay,
    toast: toast::Toast,
    picker: grid::Picker,
    chooser: chooser::Chooser,
    preferences: preferences::Preferences,
    welcome: welcome::Welcome,
    displays: RefCell<Displays>,
    /// The language of the open windows.
    language: Cell<Option<Language>>,
    /// The language of the main menu, once a window has needed it.
    main_menu: Cell<Option<Language>>,
    /// Actions whose shortcut belongs to another application.
    taken: RefCell<Vec<Action>>,
}

/// Create the interface. Events go to `sink`, on the main thread.
pub fn start(mtm: MainThreadMarker, sink: fn(Event)) {
    event::connect(sink);
    UI.with(|ui| {
        ui.get_or_init(|| Ui {
            mtm,
            menu: RefCell::new(menu::StatusMenu::new(mtm)),
            overlay: overlay::Overlay::new(mtm),
            toast: toast::Toast::new(mtm),
            picker: grid::Picker::default(),
            chooser: chooser::Chooser::default(),
            preferences: preferences::Preferences::new(mtm),
            welcome: welcome::Welcome::new(mtm),
            displays: RefCell::default(),
            language: Cell::default(),
            main_menu: Cell::default(),
            taken: RefCell::default(),
        });
    });
}

/// Use the interface. Does nothing before [`start`] or on other threads.
pub fn with(action: impl FnOnce(&Ui)) {
    UI.with(|ui| {
        if let Some(ui) = ui.get() {
            action(ui);
        }
    });
}

/// Whether the display with the active window is tiled automatically.
fn is_display_tiled() -> bool {
    let mut tiled = false;
    with(|ui| {
        let displays = ui.displays.borrow();
        tiled = active_display(&displays)
            .and_then(|index| displays.get(index))
            .is_some_and(|display| event::settings().auto_tile.contains(&display.id));
    });
    tiled
}

/// The display with the active window, or the one with the pointer.
pub fn active_display(displays: &Displays) -> Option<usize> {
    window_macos::active_frame()
        .and_then(|frame| displays.of_window(frame))
        .or_else(|| displays.nearest(window_macos::pointer_location()))
}

/// Whether another application uses the shortcut of an action.
fn is_taken(action: Action) -> bool {
    let mut taken = false;
    with(|ui| taken = ui.taken.borrow().contains(&action));
    taken
}

impl Ui {
    /// Show these settings and displays from now on.
    pub fn update(&self, settings: Rc<Settings>, displays: &Displays) {
        event::set_settings(settings);
        *self.displays.borrow_mut() = displays.clone();
        self.menu.borrow_mut().update(self.mtm, displays.len());
        let language = language();
        if self.language.replace(Some(language)) != Some(language) {
            if self.main_menu.get().is_some() {
                self.need_main_menu();
            }
            self.refresh_windows();
        }
    }

    /// Set up the menu bar for our windows, in the current language. AppKit
    /// loads whole frameworks for the additions it makes there, so this has to
    /// wait until the first window opens.
    fn need_main_menu(&self) {
        let language = language();
        if self.main_menu.replace(Some(language)) != Some(language) {
            mainmenu::install(self.mtm);
        }
    }

    /// Preview where a dragged window will land. `zones` are drawn behind it.
    pub fn show_target(&self, target: Option<Rect>, zones: &[Rect], display: Rect, layer: Layer) {
        self.overlay.show(target, zones, display, layer);
    }

    /// Remove the preview.
    pub fn hide_target(&self) {
        self.overlay.hide();
    }

    /// Open the grid for a window.
    pub fn show_grid(&self, subject: Subject) {
        self.chooser.close();
        if self.picker.is_open() {
            // The shortcut closes the grid again.
            self.picker.close();
            return;
        }
        let displays = self.displays.borrow().clone();
        self.picker.show(self.mtm, subject, displays);
    }

    /// Offer windows for the free part of a display.
    pub fn offer(&self, area: Rect, candidates: &[Candidate]) {
        self.chooser.show(self.mtm, area, candidates);
    }

    /// Close the grid and the window chooser.
    pub fn close_pickers(&self) {
        self.picker.close();
        self.chooser.close();
    }

    /// Whether the grid or the window chooser is open.
    pub fn is_picking(&self) -> bool {
        self.picker.is_open() || self.chooser.is_open()
    }

    /// Show a short message on the display with this usable area.
    pub fn say(&self, message: &str, symbol: &str, display: Rect) {
        self.toast.show(message, symbol, display);
    }

    /// Show a short message next to the settings window.
    fn say_here(&self, message: &str, symbol: &str) {
        let displays = self.displays.borrow();
        let at = self.preferences.window().map(|window| {
            let frame =
                window_macos::flipped(window.frame(), window_macos::primary_height(self.mtm));
            Rect::new(
                frame.origin.x,
                frame.origin.y,
                frame.size.width,
                frame.size.height,
            )
        });
        let display = at
            .and_then(|window| displays.of_window(window))
            .or(Some(0))
            .and_then(|index| displays.get(index));
        if let Some(display) = display {
            self.toast.show(message, symbol, display.visible);
        }
    }

    /// Open the settings window, on a page or on the one from last time.
    pub fn show_settings(&self, page: Option<Page>) {
        self.need_main_menu();
        self.preferences.show(self.mtm, page);
    }

    /// Open the welcome window.
    pub fn show_welcome(&self) {
        self.need_main_menu();
        self.welcome.show(self.mtm);
    }

    /// Show the current settings and system state in the open windows.
    pub fn refresh_windows(&self) {
        self.preferences.refresh();
        self.welcome.refresh();
    }

    /// Mark the actions whose shortcut belongs to another application.
    pub fn set_taken(&self, actions: Vec<Action>) {
        if self.taken.replace(actions.clone()) != actions {
            pages::shortcuts_changed();
        }
    }

    /// Leave the Dock once no window is open.
    fn settle_dock(&self) {
        if self.preferences.window().is_none() && !self.welcome.is_open() {
            NSApplication::sharedApplication(self.mtm)
                .setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        }
    }

    /// Rebuild what depends on the appearance settings of macOS.
    pub fn refresh_appearance(&self) {
        self.overlay.refresh();
    }

    /// Open the menu as if its icon had been clicked.
    pub fn open_menu(&self) {
        // The menu runs its own event loop. Started from a timer, it does not
        // hold up the main queue.
        let mtm = self.mtm;
        panel::later(mtm, 0.0, move || {
            // Nothing may stay borrowed while the menu is open.
            let mut button = None;
            with(|ui| button = ui.menu.borrow().button(mtm));
            if let Some(button) = button {
                // SAFETY: A click without a sender is allowed.
                unsafe { button.performClick(None) };
            }
        });
    }

    /// Close the menu if it is open.
    pub fn close_menu(&self) {
        self.menu.borrow().close();
    }
}

/// Play the alert sound.
pub fn beep() {
    NSBeep();
}

/// Tap the trackpad, as macOS does when objects align.
pub fn tap() {
    NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(
        NSHapticFeedbackPattern::Alignment,
        NSHapticFeedbackPerformanceTime::Now,
    );
}
