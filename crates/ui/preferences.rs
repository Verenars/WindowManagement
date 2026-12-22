//! The settings window: a sidebar with pages of grouped rows.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBorderType, NSScrollView,
    NSTextField, NSWindow, NSWindowDelegate, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSNotification, NSObject, NSPoint, NSSize, ns_string};

use crate::event::{Page, t};
use crate::form::WIDTH;
use crate::kit::{SEMIBOLD, Surface, label, rect, text};
use crate::pages;
use crate::panel::{blurred, later};
use crate::recorder::Recorder;
use crate::sidebar::Sidebar;

const SIDEBAR: f64 = 200.0;
const HEIGHT: f64 = 680.0;
const HEADER: f64 = 52.0;

/// Every page with its symbol, in the order of the sidebar.
const PAGES: [(Page, &str); 8] = [
    (Page::General, "gearshape"),
    (Page::Shortcuts, "keyboard"),
    (Page::Snapping, "cursorarrow.and.square.on.square.dashed"),
    (Page::Placement, "rectangle.lefthalf.filled"),
    (Page::Zones, "rectangle.split.3x1"),
    (Page::Layouts, "rectangle.3.group"),
    (Page::Apps, "app.badge.checkmark"),
    (Page::About, "info.circle"),
];

fn title(page: Page) -> &'static str {
    match page {
        Page::General => t("Genel", "General"),
        Page::Shortcuts => t("Kısayollar", "Shortcuts"),
        Page::Snapping => t("Yakalama", "Snapping"),
        Page::Placement => t("Yerleşim", "Placement"),
        Page::Zones => t("Bölgeler", "Zones"),
        Page::Layouts => t("Düzenler", "Layouts"),
        Page::Apps => t("Uygulamalar", "Apps"),
        Page::About => t("Hakkında", "About"),
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and there is no state.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSSettingsDelegate"]
    #[ivars = ()]
    struct Delegate;

    // SAFETY: NSObject already implements the protocol.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: The signature matches the protocol, on the main thread.
    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, _notification: &NSNotification) {
            // The views are only needed while the window is open.
            later(self.mtm(), 0.0, || {
                crate::with(|ui| ui.preferences.closed())
            });
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn became_key(&self, _notification: &NSNotification) {
            crate::with(|ui| ui.preferences.keyboard_moved());
        }

        #[unsafe(method(windowDidResignKey:))]
        fn resigned_key(&self, _notification: &NSNotification) {
            crate::with(|ui| ui.preferences.keyboard_moved());
        }
    }
);

struct Open {
    window: Retained<NSWindow>,
    list: Retained<Sidebar>,
    title: Retained<NSTextField>,
    scroll: Retained<NSScrollView>,
}

pub(crate) struct Preferences {
    open: RefCell<Option<Open>>,
    delegate: Retained<Delegate>,
    page: Cell<Page>,
}

impl Preferences {
    pub(crate) fn new(mtm: MainThreadMarker) -> Self {
        let this = Delegate::alloc(mtm).set_ivars(());
        Self {
            open: RefCell::default(),
            // SAFETY: NSObject's initializer takes no arguments.
            delegate: unsafe { msg_send![super(this), init] },
            page: Cell::default(),
        }
    }

    /// Open the window and bring it to the front. Without a page it shows
    /// the one from last time.
    pub(crate) fn show(&self, mtm: MainThreadMarker, page: Option<Page>) {
        let turned = page.is_some_and(|page| self.page.replace(page) != page);
        let opened = self.window().is_none();
        if opened {
            let open = self.build(mtm);
            self.open.replace(Some(open));
        }
        if opened || turned {
            self.fill(true);
        }
        let app = NSApplication::sharedApplication(mtm);
        // With a Dock icon the window can be found again behind others.
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        if let Some(window) = self.window() {
            window.makeKeyAndOrderFront(None);
            #[expect(
                deprecated,
                reason = "the replacement does not work for background applications"
            )]
            app.activateIgnoringOtherApps(true);
        }
    }

    /// Build the current page again after something changed elsewhere.
    pub(crate) fn refresh(&self) {
        self.fill(false);
    }

    fn closed(&self) {
        let open = self.open.take();
        if open.is_some() {
            crate::with(|ui| ui.settle_dock());
        }
    }

    /// The window has the keyboard now, or lost it.
    fn keyboard_moved(&self) {
        let Some((window, list)) = self
            .open
            .borrow()
            .as_ref()
            .map(|open| (open.window.clone(), open.list.clone()))
        else {
            return;
        };
        list.paint();
        // Keys go elsewhere now, and the shortcuts are needed there.
        if !window.isKeyWindow()
            && let Some(responder) = window.firstResponder()
            && let Some(recorder) = responder.downcast_ref::<Recorder>()
        {
            recorder.cancel();
        }
    }

    /// The window, while it is open.
    pub(crate) fn window(&self) -> Option<Retained<NSWindow>> {
        self.open.borrow().as_ref().map(|open| open.window.clone())
    }

    fn build(&self, mtm: MainThreadMarker) -> Open {
        let width = SIDEBAR + WIDTH;
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::FullSizeContentView;
        // SAFETY: The window is created on the main thread, owned by Rust and
        // never released by closing it.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(0.0, 0.0, width, HEIGHT),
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
        window.setContentMinSize(NSSize::new(width, 420.0));
        window.setContentMaxSize(NSSize::new(width, 2000.0));
        window.setDelegate(Some(ProtocolObject::from_ref(&*self.delegate)));

        use objc2_app_kit::NSAutoresizingMaskOptions as Resize;
        let root = Surface::new(mtm, rect(0.0, 0.0, width, HEIGHT));
        let back = blurred(mtm, rect(0.0, 0.0, SIDEBAR, HEIGHT));
        back.setAutoresizingMask(Resize::ViewHeightSizable);
        root.addSubview(&back);
        let symbols = PAGES.iter().map(|(_, symbol)| *symbol);
        let list = Sidebar::new(
            mtm,
            rect(0.0, 0.0, SIDEBAR, HEIGHT),
            HEADER + 4.0,
            symbols,
            |row| {
                if let Some((page, _)) = PAGES.get(row) {
                    crate::with(|ui| ui.preferences.select(*page));
                }
            },
        );
        root.addSubview(&list);
        let title = label(
            &root,
            rect(SIDEBAR + 32.0, 17.0, WIDTH - 60.0, 24.0),
            "",
            17.0,
            SEMIBOLD,
        );

        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            rect(SIDEBAR, HEADER, WIDTH, HEIGHT - HEADER),
        );
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setBorderType(NSBorderType::NoBorder);
        scroll.setDrawsBackground(false);
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setAutoresizingMask(Resize::ViewHeightSizable);
        root.addSubview(&scroll);
        window.setContentView(Some(&root));
        window.setInitialFirstResponder(Some(&list));
        // The tab key also reaches the controls of the other pages.
        window.setAutorecalculatesKeyViewLoop(true);
        window.center();
        window.setFrameAutosaveName(ns_string!("Settings"));
        Open {
            window,
            list,
            title,
            scroll,
        }
    }

    /// Show the current page. `top` starts at its beginning, as after
    /// choosing it.
    fn fill(&self, top: bool) {
        let slot = self.open.borrow();
        let Some(open) = &*slot else {
            return;
        };
        if top {
            pages::start_over();
        }
        let page = self.page.get();
        let chosen = PAGES.iter().position(|(other, _)| *other == page);
        open.list.show(
            t("Sayfalar", "Pages"),
            &PAGES.map(|(page, _)| title(page)),
            chosen.unwrap_or(0),
        );
        open.title.setStringValue(&text(title(page)));

        let view = pages::build(open.window.mtm(), page);
        let clip = open.scroll.contentView();
        let at = clip.bounds().origin;
        open.scroll.setDocumentView(Some(&view));
        let limit = (view.frame().size.height - clip.bounds().size.height).max(0.0);
        let y = if top { 0.0 } else { at.y.min(limit) };
        view.scrollPoint(NSPoint::new(0.0, y));
        open.scroll.reflectScrolledClipView(&clip);
        // The window takes the keyboard when the control that had it is gone.
        let responder = open.window.firstResponder();
        if responder.is_none_or(|responder| responder.downcast_ref::<NSWindow>().is_some()) {
            open.window.makeFirstResponder(Some(&open.list));
        }
    }

    fn select(&self, page: Page) {
        if self.page.replace(page) != page {
            self.fill(true);
        }
        let list = self.open.borrow().as_ref().map(|open| open.list.clone());
        if let Some(list) = list
            && let Some(window) = list.window()
        {
            window.makeFirstResponder(Some(&list));
        }
    }
}
