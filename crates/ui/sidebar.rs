//! The list of pages at the side of the settings window.
//!
//! It works like the sidebars of macOS: a click or the arrow keys choose a
//! page, and the highlight is strong while the list has the keyboard.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityFocusedUIElementChangedNotification,
    NSAccessibilityPostNotification, NSAccessibilityRadioButtonRole, NSAccessibilityRadioGroupRole,
    NSBox, NSButton, NSCellImagePosition, NSColor, NSEvent, NSEventMask, NSFont, NSTextAlignment,
    NSView,
};
use objc2_foundation::{NSNumber, NSRect};
use window_core::Key;

use crate::kit::{MEDIUM, REGULAR, Surface, boxed_symbol, button, plate, rect, text};

const ROW: f64 = 32.0;
const SPACE: f64 = 2.0;
/// Space left and right of the highlight.
const MARGIN: f64 = 10.0;

pub(crate) struct State {
    rows: Vec<Retained<NSButton>>,
    /// Lies behind the chosen row.
    marker: Retained<NSBox>,
    chosen: Cell<usize>,
    /// Keys go to the list while its window has the keyboard.
    focused: Cell<bool>,
    choose: fn(usize),
}

define_class!(
    // SAFETY: An NSView subclass that overrides documented methods with their
    // signatures. Its state is only reached on the main thread.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSSidebar"]
    #[ivars = State]
    pub(crate) struct Sidebar;

    impl Sidebar {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            true
        }

        /// The tab key leads here even if it otherwise stops at text only.
        #[unsafe(method(needsPanelToBecomeKey))]
        fn needs_keys(&self) -> bool {
            true
        }

        #[unsafe(method(becomeFirstResponder))]
        fn gain(&self) -> bool {
            self.ivars().focused.set(true);
            self.paint();
            true
        }

        #[unsafe(method(resignFirstResponder))]
        fn lose(&self) -> bool {
            self.ivars().focused.set(false);
            self.paint();
            true
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let chosen = self.ivars().chosen.get();
            let next = match Key::from_code(event.keyCode()) {
                Some(Key::UP) => chosen.checked_sub(1),
                Some(Key::DOWN) => Some(chosen + 1),
                _ => {
                    // SAFETY: Forwards the event to NSView's implementation.
                    unsafe {
                        let _: () = msg_send![super(self), keyDown: event];
                    }
                    return;
                }
            };
            if let Some(next) = next.filter(|next| *next < self.ivars().rows.len()) {
                (self.ivars().choose)(next);
            }
        }

        /// VoiceOver reads the chosen row, not the list.
        #[unsafe(method_id(accessibilityFocusedUIElement))]
        fn focused_element(&self) -> Option<Retained<AnyObject>> {
            self.row().map(|row| Retained::into_super(row.clone()).into())
        }
    }
);

impl Sidebar {
    /// Create the list with one row for each symbol, `top` below its upper
    /// edge. `choose` receives the position of the row the user wants.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        frame: NSRect,
        top: f64,
        symbols: impl Iterator<Item = &'static str>,
        choose: fn(usize),
    ) -> Retained<Self> {
        let content = Surface::new(mtm, rect(0.0, 0.0, frame.size.width, frame.size.height));
        let width = frame.size.width - 2.0 * MARGIN;
        let marker = plate(
            &content,
            rect(MARGIN, top, width, ROW),
            8.0,
            &NSColor::clearColor(),
        );
        let rows = symbols
            .enumerate()
            .map(|(index, symbol)| {
                let row = button(&content, "", move || choose(index));
                row.setBordered(false);
                // Boxes of one width line up the titles.
                row.setImage(boxed_symbol(symbol, 13.0, (30.0, 18.0)).as_deref());
                row.setImagePosition(NSCellImagePosition::ImageLeading);
                row.setImageHugsTitle(true);
                row.setAlignment(NSTextAlignment::Left);
                row.setFrame(rect(MARGIN, top + index as f64 * (ROW + SPACE), width, ROW));
                // Lists react when the mouse button goes down, and have the
                // keyboard as a whole.
                row.sendActionOn(NSEventMask::LeftMouseDown);
                row.setRefusesFirstResponder(true);
                // SAFETY: The constant is exported on every supported system.
                row.setAccessibilityRole(Some(unsafe { NSAccessibilityRadioButtonRole }));
                row
            })
            .collect();
        let this = Self::alloc(mtm).set_ivars(State {
            rows,
            marker,
            chosen: Cell::new(0),
            focused: Cell::new(false),
            choose,
        });
        // SAFETY: The signature is that of NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.addSubview(&content);
        this.setAccessibilityElement(true);
        // SAFETY: The constant is exported on every supported system.
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityRadioGroupRole }));
        this
    }

    /// Use these titles and highlight a row.
    pub(crate) fn show(&self, label: &str, titles: &[&str], chosen: usize) {
        let state = self.ivars();
        self.setAccessibilityLabel(Some(&text(label)));
        for (row, title) in state.rows.iter().zip(titles) {
            row.setTitle(&text(title));
        }
        let moved = state.chosen.replace(chosen) != chosen;
        self.paint();
        if moved
            && state.focused.get()
            && let Some(row) = self.row()
        {
            // SAFETY: The constant is exported on every supported system, and
            // a button is an accessibility element.
            unsafe {
                NSAccessibilityPostNotification(
                    row,
                    NSAccessibilityFocusedUIElementChangedNotification,
                );
            }
        }
    }

    /// The chosen row.
    fn row(&self) -> Option<&Retained<NSButton>> {
        self.ivars().rows.get(self.ivars().chosen.get())
    }

    /// Draw the highlight again after the keyboard went somewhere else.
    pub(crate) fn paint(&self) {
        let state = self.ivars();
        let strong =
            state.focused.get() && self.window().is_some_and(|window| window.isKeyWindow());
        let (back, front) = if strong {
            (
                NSColor::controlAccentColor(),
                NSColor::alternateSelectedControlTextColor(),
            )
        } else {
            (NSColor::systemFillColor(), NSColor::labelColor())
        };
        state.marker.setFillColor(&back);
        for (index, row) in state.rows.iter().enumerate() {
            let chosen = index == state.chosen.get();
            let (weight, color) = if chosen {
                state.marker.setFrame(row.frame());
                (MEDIUM, front.clone())
            } else {
                (REGULAR, NSColor::labelColor())
            };
            row.setFont(Some(&NSFont::systemFontOfSize_weight(13.0, weight)));
            row.setContentTintColor(Some(&color));
            let value = NSNumber::new_bool(chosen);
            // SAFETY: A number is the documented value of a radio button.
            unsafe { row.setAccessibilityValue(Some(&value)) };
        }
    }
}
