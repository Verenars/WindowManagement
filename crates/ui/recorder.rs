//! A field that records the keyboard shortcut of an action.

use std::cell::{Cell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAccessibilityPostNotification,
    NSAccessibilityValueChangedNotification, NSBezierPath, NSColor, NSEvent, NSFont,
    NSFontAttributeName, NSForegroundColorAttributeName, NSResponder, NSStringDrawing, NSView,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSString};
use window_core::{Action, Key, Language, Shortcut};
use window_macos::shortcut_label;

use crate::event::{Event, change, emit, language, settings, t};
use crate::kit::{MEDIUM, REGULAR, rect, text};
use crate::panel::modifiers;

pub(crate) const SIZE: (f64, f64) = (132.0, 24.0);
/// Width of the part that clears the shortcut.
const CLEAR: f64 = 22.0;

pub(crate) struct State {
    action: Action,
    shortcut: Cell<Option<Shortcut>>,
    recording: Cell<bool>,
    /// The shortcut belongs to another application.
    taken: Cell<bool>,
}

thread_local! {
    /// The fields that exist. The pages own them.
    static FIELDS: RefCell<Vec<Weak<Recorder>>> = const { RefCell::new(Vec::new()) };
}

/// Show the current shortcuts in every field.
pub(crate) fn update_all() {
    let fields: Vec<_> = FIELDS.with_borrow_mut(|fields| {
        fields.retain(|field| field.load().is_some());
        fields.iter().filter_map(Weak::load).collect()
    });
    for field in fields {
        field.update();
    }
}

define_class!(
    // SAFETY: An NSView subclass that draws and reads events with the
    // documented signatures, confined to the main thread.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSRecorder"]
    #[ivars = State]
    pub(crate) struct Recorder;

    impl Recorder {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            let state = self.ivars();
            if state.shortcut.get().is_some() && !state.recording.get() && at.x > SIZE.0 - CLEAR {
                self.finish(Some(None));
                return;
            }
            self.start();
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if self.ivars().recording.get() {
                self.read(event);
            } else if matches!(Key::from_code(event.keyCode()), Some(Key::SPACE | Key::RETURN)) {
                self.start();
            } else {
                // SAFETY: Forwards the event to NSView's implementation.
                unsafe {
                    let _: () = msg_send![super(self), keyDown: event];
                }
            }
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn key_equivalent(&self, event: &NSEvent) -> bool {
            // Command combinations never arrive as plain key presses.
            let recording = self.ivars().recording.get();
            if recording {
                self.read(event);
            }
            recording
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign(&self) -> bool {
            self.finish(None);
            true
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            self.start();
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _dirty: NSRect) {
            self.paint();
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn focus_ring_bounds(&self) -> NSRect {
            self.bounds()
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_focus_ring(&self) {
            outline().fill();
        }
    }
);

/// The shape of the field.
fn outline() -> Retained<NSBezierPath> {
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        rect(0.75, 0.75, SIZE.0 - 1.5, SIZE.1 - 1.5),
        6.0,
        6.0,
    )
}

impl Recorder {
    pub(crate) fn new(mtm: MainThreadMarker, name: &str, action: Action) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State {
            action,
            shortcut: Cell::new(None),
            recording: Cell::new(false),
            taken: Cell::new(false),
        });
        // SAFETY: The signature is that of NSView's designated initializer.
        let this: Retained<Self> =
            unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, SIZE.0, SIZE.1)] };
        this.setAccessibilityElement(true);
        // SAFETY: The constant is exported on every supported system.
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
        this.setAccessibilityLabel(Some(&text(name)));
        this.update();
        FIELDS.with_borrow_mut(|fields| fields.push(Weak::from_retained(&this)));
        this
    }

    /// Show the current shortcut of the action.
    fn update(&self) {
        let state = self.ivars();
        state.shortcut.set(settings().shortcuts.get(state.action));
        state.taken.set(crate::is_taken(state.action));
        self.describe();
        self.setNeedsDisplay(true);
    }

    /// Stop recording and keep the shortcut.
    pub(crate) fn cancel(&self) {
        self.finish(None);
    }

    fn describe(&self) {
        let hint = self.ivars().taken.get().then(|| {
            text(t(
                "Bu kısayolu başka bir uygulama kullanıyor.",
                "Another application uses this shortcut.",
            ))
        });
        self.setToolTip(hint.as_deref());
        let value = match self.ivars().shortcut.get() {
            _ if self.ivars().recording.get() => t("Tuşlara basın…", "Press keys…").to_owned(),
            Some(shortcut) => shortcut_label(shortcut),
            None => t("Kısayol yok", "No shortcut").to_owned(),
        };
        let value = text(&value);
        let value: &AnyObject = &value;
        // SAFETY: Text is an accepted type for the value of an element, the
        // constant is exported on every supported system, and a view is an
        // accessibility element.
        unsafe {
            self.setAccessibilityValue(Some(value));
            NSAccessibilityPostNotification(self, NSAccessibilityValueChangedNotification);
        }
    }

    fn start(&self) {
        if self.ivars().recording.get() {
            return;
        }
        if let Some(window) = self.window() {
            let responder: &NSResponder = self;
            window.makeFirstResponder(Some(responder));
        }
        self.ivars().recording.set(true);
        self.describe();
        self.setNeedsDisplay(true);
        emit(Event::Recording(true));
    }

    /// Stop recording. `Some` replaces the shortcut.
    fn finish(&self, value: Option<Option<Shortcut>>) {
        let state = self.ivars();
        let recorded = state.recording.replace(false);
        self.describe();
        self.setNeedsDisplay(true);
        if let Some(shortcut) = value
            && state.shortcut.get() != shortcut
        {
            assign(state.action, shortcut);
        }
        if recorded {
            // After the change, so the old shortcut never comes back.
            emit(Event::Recording(false));
        }
    }

    fn read(&self, event: &NSEvent) {
        let Some(key) = Key::from_code(event.keyCode()) else {
            return;
        };
        let held = modifiers(event);
        match key {
            Key::ESCAPE if held.is_empty() => self.finish(None),
            Key::DELETE | Key::FORWARD_DELETE if held.is_empty() => self.finish(Some(None)),
            _ => {
                let shortcut = Shortcut::new(held, key);
                if shortcut.is_usable() {
                    self.finish(Some(Some(shortcut)));
                } else {
                    // A key on its own would make it impossible to type.
                    crate::beep();
                }
            }
        }
    }

    fn paint(&self) {
        let state = self.ivars();
        let recording = state.recording.get();
        let shortcut = state.shortcut.get();
        let shape = outline();
        NSColor::controlBackgroundColor().setFill();
        shape.fill();
        let edge = if recording {
            NSColor::controlAccentColor()
        } else if state.taken.get() {
            NSColor::systemOrangeColor()
        } else {
            NSColor::separatorColor()
        };
        edge.setStroke();
        shape.setLineWidth(if recording { 1.5 } else { 1.0 });
        shape.stroke();
        let (value, color, weight) = match (recording, shortcut) {
            (true, _) => (
                t("Tuşlara basın…", "Press keys…").to_owned(),
                NSColor::secondaryLabelColor(),
                REGULAR,
            ),
            (false, Some(shortcut)) => (shortcut_label(shortcut), NSColor::labelColor(), MEDIUM),
            (false, None) => ("—".to_owned(), NSColor::tertiaryLabelColor(), REGULAR),
        };
        let clears = !recording && shortcut.is_some();
        let right = if clears { SIZE.0 - CLEAR } else { SIZE.0 };
        centered(&value, 12.0, weight, &color, rect(0.0, 0.0, right, SIZE.1));
        if clears {
            let area = rect(right - 4.0, 0.0, CLEAR, SIZE.1);
            centered("✕", 9.0, REGULAR, &NSColor::tertiaryLabelColor(), area);
        }
    }
}

/// Give an action another shortcut. No two actions share one.
fn assign(action: Action, shortcut: Option<Shortcut>) {
    let mut lost = None;
    change(|settings| lost = settings.shortcuts.set(action, shortcut));
    crate::pages::shortcuts_changed();
    if let Some(lost) = lost {
        let name = lost.title(language());
        let message = match language() {
            Language::Turkish => format!("Kısayol “{name}” eyleminden alındı"),
            Language::English => format!("The shortcut was taken from “{name}”"),
        };
        crate::with(|ui| ui.say_here(&message, "keyboard"));
    }
}

/// Draw one line of text in the middle of an area.
pub(crate) fn centered(value: &str, size: f64, weight: f64, color: &NSColor, area: NSRect) {
    let font = NSFont::systemFontOfSize_weight(size, weight);
    let value = NSString::from_str(value);
    // SAFETY: Both constants are exported on every supported system, and the
    // values have the types AppKit documents for them.
    unsafe {
        let attributes = NSDictionary::<NSString, AnyObject>::from_slices(
            &[NSFontAttributeName, NSForegroundColorAttributeName],
            &[font.as_ref(), color.as_ref()],
        );
        let wanted = value.sizeWithAttributes(Some(&attributes));
        let origin = NSPoint::new(
            area.origin.x + (area.size.width - wanted.width) / 2.0,
            area.origin.y + (area.size.height - wanted.height) / 2.0,
        );
        value.drawAtPoint_withAttributes(origin, Some(&attributes));
    }
}
