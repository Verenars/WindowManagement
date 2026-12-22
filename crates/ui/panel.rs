//! Panels that float above other applications without taking their focus.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAnimationContext, NSBackingStoreType, NSColor, NSEvent, NSEventModifierFlags,
    NSGlassEffectView, NSPanel, NSVisualEffectView, NSWindowAnimationBehavior,
    NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSRect, NSTimer};
use window_core::{Key, Modifiers, Rect};

use crate::kit::{Handler, Surface, rect};

/// What happened to a panel with the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelEvent {
    /// A key went down.
    Key(Key, Modifiers),
    /// Another window took the keyboard.
    Lost,
}

type Listener = Box<dyn Fn(PanelEvent)>;

define_class!(
    // SAFETY: NSPanel allows overriding these methods. The listener is only
    // reached on the main thread.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSKeyPanel"]
    #[ivars = RefCell<Option<Listener>>]
    pub(crate) struct KeyPanel;

    impl KeyPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_be_key(&self) -> bool {
            self.ivars().borrow().is_some()
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if let Some(key) = Key::from_code(event.keyCode()) {
                self.tell(PanelEvent::Key(key, modifiers(event)));
            }
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn key_equivalent(&self, event: &NSEvent) -> bool {
            // Command combinations belong to the panel while it is open.
            match Key::from_code(event.keyCode()) {
                Some(key) if modifiers(event).has(Modifiers::COMMAND) => {
                    self.tell(PanelEvent::Key(key, modifiers(event)));
                    true
                }
                _ => false,
            }
        }

        #[unsafe(method(resignKeyWindow))]
        fn resign(&self) {
            // SAFETY: Forwards to NSWindow's implementation unchanged.
            unsafe {
                let _: () = msg_send![super(self), resignKeyWindow];
            }
            self.tell(PanelEvent::Lost);
        }
    }
);

impl KeyPanel {
    fn tell(&self, event: PanelEvent) {
        if let Some(listener) = &*self.ivars().borrow() {
            listener(event);
        }
    }

    /// Create a hidden panel. Without a listener it never takes the keyboard.
    pub(crate) fn new(mtm: MainThreadMarker, listener: Option<Listener>) -> Retained<Self> {
        let passive = listener.is_none();
        let this = Self::alloc(mtm).set_ivars(RefCell::new(listener));
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        // SAFETY: The signature is that of the designated initializer. The
        // panel is owned by Rust and never released by closing it.
        let panel: Retained<Self> = unsafe {
            let panel: Retained<Self> = msg_send![super(this),
                initWithContentRect: rect(0.0, 0.0, 100.0, 100.0),
                styleMask: style,
                backing: NSBackingStoreType::Buffered,
                defer: true];
            panel.setReleasedWhenClosed(false);
            panel
        };
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        // Glass brings its own shadow, which follows the round corners.
        panel.setHasShadow(false);
        panel.setIgnoresMouseEvents(passive);
        panel.setHidesOnDeactivate(false);
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        panel
    }
}

/// The modifier keys of an event.
pub(crate) fn modifiers(event: &NSEvent) -> Modifiers {
    let flags = event.modifierFlags();
    [
        (NSEventModifierFlags::Control, Modifiers::CONTROL),
        (NSEventModifierFlags::Option, Modifiers::OPTION),
        (NSEventModifierFlags::Shift, Modifiers::SHIFT),
        (NSEventModifierFlags::Command, Modifiers::COMMAND),
    ]
    .into_iter()
    .filter(|(flag, _)| flags.contains(*flag))
    .fold(Modifiers::NONE, |all, (_, key)| all.with(key))
}

/// Transparent space around a floating panel, so its shadow is not cut off.
const SHADOW: f64 = 40.0;

/// Fill a panel with rounded glass around `content` and put that at `frame`,
/// in global coordinates.
pub(crate) fn float(panel: &KeyPanel, content: &Surface, radius: f64, frame: Rect) {
    let mtm = panel.mtm();
    let inside = rect(SHADOW, SHADOW, frame.w, frame.h);
    let root = Surface::new(
        mtm,
        rect(0.0, 0.0, frame.w + 2.0 * SHADOW, frame.h + 2.0 * SHADOW),
    );
    if less_transparency() {
        let back = crate::kit::plate(&root, inside, radius, &NSColor::windowBackgroundColor());
        back.setBorderWidth(1.0);
        back.setBorderColor(&NSColor::separatorColor());
        content.setFrame(inside);
        root.addSubview(content);
    } else {
        let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mtm), inside);
        glass.setCornerRadius(radius);
        // Plain glass is hard to read on a busy background.
        let whole = rect(0.0, 0.0, frame.w, frame.h);
        let holder = Surface::new(mtm, whole);
        let shade = NSColor::windowBackgroundColor().colorWithAlphaComponent(0.7);
        crate::kit::plate(&holder, whole, radius, &shade);
        holder.addSubview(content);
        glass.setContentView(Some(&holder));
        root.addSubview(&glass);
    }
    panel.setContentView(Some(&root));
    let outside = frame.inset(-SHADOW, -SHADOW, -SHADOW, -SHADOW);
    panel.setFrame_display(to_appkit(mtm, outside), true);
}

/// The blurred background of a sidebar.
pub(crate) fn blurred(mtm: MainThreadMarker, frame: NSRect) -> Retained<NSVisualEffectView> {
    let view = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
    view.setMaterial(objc2_app_kit::NSVisualEffectMaterial::Sidebar);
    view
}

pub(crate) fn less_transparency() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
}

/// Animate the changes made in `changes`, unless the user prefers less motion.
pub(crate) fn animate(seconds: f64, changes: impl FnOnce()) {
    let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
    NSAnimationContext::beginGrouping();
    let context = NSAnimationContext::currentContext();
    context.setDuration(if still { 0.0 } else { seconds });
    context.setAllowsImplicitAnimation(true);
    changes();
    NSAnimationContext::endGrouping();
}

/// Run `action` once after a while, also while a menu is open.
pub fn later(mtm: MainThreadMarker, seconds: f64, action: impl Fn() + 'static) {
    let handler = Handler::new(mtm, move |_| action());
    // SAFETY: `fire:` takes the timer as its only argument. The timer keeps
    // its target until it has fired.
    unsafe {
        let timer = NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
            seconds,
            &handler,
            sel!(fire:),
            None,
            false,
        );
        objc2_foundation::NSRunLoop::mainRunLoop()
            .addTimer_forMode(&timer, objc2_foundation::NSRunLoopCommonModes);
    }
}

/// Convert a frame from global coordinates to the ones AppKit uses.
pub(crate) fn to_appkit(mtm: MainThreadMarker, frame: Rect) -> NSRect {
    window_macos::flipped(
        rect(frame.x, frame.y, frame.w, frame.h),
        window_macos::primary_height(mtm),
    )
}
