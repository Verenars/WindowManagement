//! The first window: what the application needs, and the shortcuts to start
//! with.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor, NSTextAlignment,
    NSWindow, NSWindowDelegate, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSNotification, NSObject, NSSize, ns_string};
use window_core::Action;
use window_macos::{
    Access, access, open_access_settings, opens_at_login, shortcut_label, system_tiling_enabled,
};

use crate::event::{Event, Page, emit, language, settings, t};
use crate::form::{Form, INNER, MARGIN, WIDTH};
use crate::glyph::action_image;
use crate::kit::{MEDIUM, REGULAR, SEMIBOLD, Surface, button, icon, label, plate, rect, text};
use crate::panel::later;

/// Actions worth knowing on the first day.
const FIRST: [Action; 6] = [
    Action::LeftHalf,
    Action::RightHalf,
    Action::Maximize,
    Action::Restore,
    Action::NextDisplay,
    Action::Grid,
];

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and there is no state.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSWelcomeDelegate"]
    #[ivars = ()]
    struct Delegate;

    // SAFETY: NSObject already implements the protocol.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: The signature matches the protocol, on the main thread.
    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, _notification: &NSNotification) {
            later(self.mtm(), 0.0, || crate::with(|ui| ui.welcome.closed()));
        }
    }
);

pub(crate) struct Welcome {
    window: RefCell<Option<Retained<NSWindow>>>,
    delegate: Retained<Delegate>,
    /// What the window shows, to notice changes made in System Settings.
    shown: Cell<Option<(Access, bool)>>,
}

impl Welcome {
    pub(crate) fn new(mtm: MainThreadMarker) -> Self {
        let this = Delegate::alloc(mtm).set_ivars(());
        Self {
            window: RefCell::default(),
            // SAFETY: NSObject's initializer takes no arguments.
            delegate: unsafe { msg_send![super(this), init] },
            shown: Cell::new(None),
        }
    }

    pub(crate) fn show(&self, mtm: MainThreadMarker) {
        let fresh = self.window.borrow().is_none();
        if fresh {
            let window = self.build(mtm);
            *self.window.borrow_mut() = Some(window);
            self.shown.set(None);
            self.refresh();
            watch(mtm);
        }
        let window = self.window.borrow().clone();
        if let Some(window) = window {
            if fresh {
                window.center();
            }
            let app = NSApplication::sharedApplication(mtm);
            app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
            window.makeKeyAndOrderFront(None);
            #[expect(
                deprecated,
                reason = "the replacement does not work for background applications"
            )]
            app.activateIgnoringOtherApps(true);
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.window.borrow().is_some()
    }

    fn close(&self) {
        let window = self.window.borrow().clone();
        if let Some(window) = window {
            window.close();
        }
    }

    fn closed(&self) {
        let window = self.window.take();
        if window.is_some() {
            crate::with(|ui| ui.settle_dock());
        }
    }

    fn build(&self, mtm: MainThreadMarker) -> Retained<NSWindow> {
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::FullSizeContentView;
        // SAFETY: The window is created on the main thread, owned by Rust and
        // never released by closing it.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(0.0, 0.0, WIDTH, 600.0),
                style,
                NSBackingStoreType::Buffered,
                true,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(ns_string!("Window Studio"));
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        window.setTitlebarAppearsTransparent(true);
        window.setMovableByWindowBackground(true);
        window.setDelegate(Some(ProtocolObject::from_ref(&*self.delegate)));
        window
    }

    /// Show the current state of the system.
    pub(crate) fn refresh(&self) {
        let Some(window) = self.window.borrow().clone() else {
            return;
        };
        let state = (access(), system_tiling_enabled());
        self.shown.set(Some(state));
        let content = page(window.mtm(), state);
        window.setContentSize(NSSize::new(WIDTH, content.frame().size.height));
        window.setContentView(Some(&content));
        // Otherwise the space bar would press the first button of the page.
        window.makeFirstResponder(None);
    }
}

/// macOS does not announce permission changes, so look once per second while
/// the window is open.
fn watch(mtm: MainThreadMarker) {
    later(mtm, 1.0, move || {
        crate::with(|ui| {
            if !ui.welcome.is_open() {
                return;
            }
            let state = (access(), system_tiling_enabled());
            if ui.welcome.shown.get() != Some(state) {
                ui.welcome.refresh();
                emit(Event::AccessChanged);
            }
            watch(ui.mtm);
        });
    });
}

fn page(mtm: MainThreadMarker, (access, tiling): (Access, bool)) -> Retained<Surface> {
    let mut form = Form::new(mtm);
    form.custom(158.0, |page, top| {
        let app = NSApplication::sharedApplication(mtm);
        let image = app.applicationIconImage();
        icon(
            page,
            rect((WIDTH - 88.0) / 2.0, top + 8.0, 88.0, 88.0),
            image.as_deref(),
            None,
        );
        let title = label(
            page,
            rect(MARGIN, top + 102.0, INNER, 28.0),
            t("Window Studio’ya hoş geldiniz", "Welcome to Window Studio"),
            22.0,
            SEMIBOLD,
        );
        title.setAlignment(NSTextAlignment::Center);
        let line = label(
            page,
            rect(MARGIN, top + 134.0, INNER, 18.0),
            t(
                "Pencereleri kısayolla, sürükleyerek ya da menüden yerleştirin.",
                "Place windows with shortcuts, by dragging or from the menu.",
            ),
            13.0,
            REGULAR,
        );
        line.setAlignment(NSTextAlignment::Center);
        line.setTextColor(Some(&NSColor::secondaryLabelColor()));
    });

    form.group(|group| {
        let title = t("Erişilebilirlik izni", "Accessibility access");
        if access == Access::All {
            group.value(title, "", t("✓ Verildi", "✓ Granted"), &NSColor::systemGreenColor());
        } else {
            group.buttons(
                title,
                if access == Access::Some {
                    t(
                        "İzin yalnızca bazı uygulamalar için verilmiş. Tüm pencereler için “Tüm Uygulamalar”ı seçin.",
                        "Access was granted for some applications only. Choose “All Applications” to reach every window.",
                    )
                } else {
                    t(
                        "Pencereleri taşımanın tek yolu bu. Açılan listede Window Studio’yu etkinleştirin.",
                        "This is the only way to move windows. Turn on Window Studio in the list that opens.",
                    )
                },
                vec![(
                    t("İzin ver…", "Allow…"),
                    Box::new(|| {
                        emit(Event::RequestAccess);
                        open_access_settings();
                    }),
                )],
            );
        }
        let title = t("macOS’in kenar döşemesi", "Edge tiling of macOS");
        if tiling {
            group.buttons(
                title,
                t(
                    "Açık kalırsa sürüklerken iki önizleme birden çıkar.",
                    "If it stays on, two previews appear while dragging.",
                ),
                vec![(t("Kapat", "Turn off"), Box::new(|| emit(Event::SystemTiling(false))))],
            );
        } else {
            group.value(title, "", t("✓ Kapalı", "✓ Off"), &NSColor::systemGreenColor());
        }
        group.toggle(
            t("Oturum açınca başlat", "Open at login"),
            "",
            opens_at_login(),
            |on| emit(Event::OpenAtLogin(on)),
        );
    });

    form.heading(t("İlk kısayollar", "First shortcuts"));
    const CARD: (f64, f64) = ((INNER - 24.0) / 3.0, 62.0);
    form.custom(2.0 * CARD.1 + 12.0, |page, top| {
        let settings = settings();
        for (index, action) in FIRST.into_iter().enumerate() {
            let x = MARGIN + (index % 3) as f64 * (CARD.0 + 12.0);
            let y = top + (index / 3) as f64 * (CARD.1 + 12.0);
            plate(
                page,
                rect(x, y, CARD.0, CARD.1),
                10.0,
                &NSColor::quaternarySystemFillColor(),
            );
            icon(
                page,
                rect(x + 14.0, y + 20.0, 24.0, 22.0),
                action_image(action).as_deref(),
                Some(&NSColor::controlAccentColor()),
            );
            let keys = settings
                .shortcuts
                .get(action)
                .map_or_else(|| "—".to_owned(), shortcut_label);
            label(
                page,
                rect(x + 50.0, y + 13.0, CARD.0 - 60.0, 18.0),
                &keys,
                14.0,
                MEDIUM,
            );
            let name = label(
                page,
                rect(x + 50.0, y + 33.0, CARD.0 - 58.0, 16.0),
                action.title(language()),
                11.0,
                REGULAR,
            );
            name.setTextColor(Some(&NSColor::secondaryLabelColor()));
        }
    });
    form.note(t(
        "Pencereyi ekranın kenarına ya da köşesine sürüklemek de olur.",
        "Dragging a window to an edge or corner of the display works, too.",
    ));

    form.custom(34.0, |page, top| {
        let settings = button(page, t("Ayarlar…", "Settings…"), || {
            crate::with(|ui| ui.welcome.close());
            emit(Event::ShowSettings(Some(Page::Shortcuts)));
        });
        let size = settings.frame().size;
        settings.setFrame(rect(MARGIN, top, size.width, size.height));
        let start = button(page, t("Başla", "Start"), || {
            crate::with(|ui| ui.welcome.close());
        });
        // The return key also makes it the default button.
        start.setKeyEquivalent(&text("\r"));
        let size = start.frame().size;
        let width = size.width.max(96.0);
        start.setFrame(rect(MARGIN + INNER - width, top, width, size.height));
    });
    form.finish()
}
