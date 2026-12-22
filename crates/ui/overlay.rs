//! The preview of where a dragged window will land, and the user's zones.
//!
//! One transparent panel covers the display. Only the views inside it move,
//! so the window server never has to resize a surface while it is dragging
//! another window.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSBox, NSColor, NSFloatingWindowLevel, NSFont,
    NSGlassEffectView, NSNormalWindowLevel, NSTextAlignment, NSView, NSWindowOrderingMode,
};
use objc2_foundation::NSRect;
use window_core::Rect;

use crate::kit::{SEMIBOLD, Surface, label, plate, rect};
use crate::panel::{KeyPanel, animate, later, less_transparency, to_appkit};

const RADIUS: f64 = 16.0;
const FADE: f64 = 0.12;
const MORPH: f64 = 0.16;

/// How the overlay relates to the window being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Right behind the window with this number.
    Behind(u32),
    /// In front of everything.
    Front,
}

struct Highlight {
    glass: Option<Retained<NSGlassEffectView>>,
    edge: Retained<NSBox>,
}

pub(crate) struct Overlay {
    panel: Retained<KeyPanel>,
    root: Retained<Surface>,
    zones: Retained<Surface>,
    /// The numbers of the zones, in front of the highlight.
    numbers: Retained<Surface>,
    highlight: RefCell<Option<Highlight>>,
    /// The display the panel covers.
    display: Cell<Option<Rect>>,
    /// The frame of the highlight in global coordinates.
    target: Cell<Option<Rect>>,
    shown_zones: RefCell<Vec<Rect>>,
    /// Counts up whenever the overlay appears, so a late fade-out can tell
    /// that it is no longer wanted.
    turn: Rc<Cell<u32>>,
}

impl Overlay {
    pub(crate) fn new(mtm: MainThreadMarker) -> Self {
        let panel = KeyPanel::new(mtm, None);
        let root = Surface::new(mtm, rect(0.0, 0.0, 100.0, 100.0));
        let zones = Surface::new(mtm, rect(0.0, 0.0, 100.0, 100.0));
        let numbers = Surface::new(mtm, rect(0.0, 0.0, 100.0, 100.0));
        root.addSubview(&zones);
        root.addSubview(&numbers);
        panel.setContentView(Some(&root));
        panel.setAlphaValue(0.0);
        Self {
            panel,
            root,
            zones,
            numbers,
            highlight: RefCell::default(),
            display: Cell::new(None),
            target: Cell::new(None),
            shown_zones: RefCell::default(),
            turn: Rc::default(),
        }
    }

    /// Show `target`, and `zones` behind it, on the display with this frame.
    pub(crate) fn show(&self, target: Option<Rect>, zones: &[Rect], display: Rect, layer: Layer) {
        let mtm = self.panel.mtm();
        let fresh = self.display.replace(Some(display)) != Some(display);
        if fresh {
            self.panel.setFrame_display(to_appkit(mtm, display), false);
            for layer in [&self.zones, &self.numbers] {
                layer.setFrame(rect(0.0, 0.0, display.w, display.h));
            }
        }
        if fresh || *self.shown_zones.borrow() != zones {
            self.draw_zones(zones, display);
        }
        let previous = if fresh { None } else { self.target.get() };
        self.target.set(target);
        self.move_highlight(previous, target, display);

        self.turn.set(self.turn.get().wrapping_add(1));
        match layer {
            Layer::Behind(window) => {
                self.panel.setLevel(NSNormalWindowLevel);
                self.panel.orderWindow_relativeTo(
                    NSWindowOrderingMode::Below,
                    isize::try_from(window).unwrap_or(0),
                );
            }
            Layer::Front => {
                self.panel.setLevel(NSFloatingWindowLevel);
                self.panel.orderFrontRegardless();
            }
        }
        animate(FADE, || self.panel.animator().setAlphaValue(1.0));
    }

    /// Fade away.
    pub(crate) fn hide(&self) {
        if self.display.take().is_none() {
            return;
        }
        self.target.set(None);
        animate(FADE, || self.panel.animator().setAlphaValue(0.0));
        let (panel, turn) = (self.panel.clone(), Rc::clone(&self.turn));
        let expected = turn.get();
        later(self.panel.mtm(), FADE + 0.03, move || {
            if turn.get() == expected {
                panel.orderOut(None);
            }
        });
    }

    fn draw_zones(&self, zones: &[Rect], display: Rect) {
        self.zones.clear();
        self.numbers.clear();
        for (index, zone) in zones.iter().enumerate() {
            let frame = local(*zone, display);
            let fill = NSColor::windowBackgroundColor().colorWithAlphaComponent(0.45);
            let block = plate(&self.zones, frame, RADIUS, &fill);
            block.setBorderWidth(1.5);
            block.setBorderColor(&NSColor::controlAccentColor().colorWithAlphaComponent(0.55));
            let number = label(
                &self.numbers,
                rect(
                    frame.origin.x,
                    frame.origin.y + frame.size.height / 2.0 - 32.0,
                    frame.size.width,
                    64.0,
                ),
                &(index + 1).to_string(),
                48.0,
                SEMIBOLD,
            );
            number.setAlignment(NSTextAlignment::Center);
            number.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
                48.0, SEMIBOLD,
            )));
            number.setTextColor(Some(&NSColor::labelColor().colorWithAlphaComponent(0.7)));
        }
        *self.shown_zones.borrow_mut() = zones.to_vec();
    }

    fn move_highlight(&self, previous: Option<Rect>, target: Option<Rect>, display: Rect) {
        let mut slot = self.highlight.borrow_mut();
        let highlight = slot.get_or_insert_with(|| self.make_highlight());
        let Some(target) = target else {
            highlight.each(|view| view.setHidden(true));
            return;
        };
        let frame = local(target, display);
        highlight.each(|view| view.setHidden(false));
        if previous.is_none() {
            // Grow a little into place instead of flying in from elsewhere.
            let (dx, dy) = (target.w * 0.03, target.h * 0.03);
            let small = local(target.inset(dx, dy, dx, dy), display);
            highlight.each(|view| view.setFrame(small));
        }
        animate(MORPH, || {
            highlight.each(|view| view.animator().setFrame(frame));
        });
    }

    fn make_highlight(&self) -> Highlight {
        let mtm = self.panel.mtm();
        let accent = NSColor::controlAccentColor();
        let frame = rect(0.0, 0.0, 100.0, 100.0);
        let glass = (!less_transparency()).then(|| {
            let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mtm), frame);
            glass.setCornerRadius(RADIUS);
            glass.setTintColor(Some(&accent.colorWithAlphaComponent(0.16)));
            self.add_below_numbers(&glass);
            glass
        });
        let alpha = if glass.is_some() { 0.10 } else { 0.42 };
        let edge = plate(
            &self.root,
            frame,
            RADIUS,
            &accent.colorWithAlphaComponent(alpha),
        );
        self.add_below_numbers(&edge);
        edge.setBorderWidth(2.0);
        edge.setBorderColor(&accent.colorWithAlphaComponent(0.75));
        Highlight { glass, edge }
    }

    fn add_below_numbers(&self, view: &NSView) {
        self.root.addSubview_positioned_relativeTo(
            view,
            NSWindowOrderingMode::Below,
            Some(&self.numbers),
        );
    }

    /// Build the highlight again, because an appearance setting changed.
    pub(crate) fn refresh(&self) {
        if let Some(old) = self.highlight.take() {
            old.each(NSView::removeFromSuperview);
        }
    }
}

impl Highlight {
    fn each(&self, change: impl Fn(&NSView)) {
        if let Some(glass) = &self.glass {
            change(glass);
        }
        change(&self.edge);
    }
}

/// A global frame inside the panel that covers `display`.
fn local(frame: Rect, display: Rect) -> NSRect {
    rect(frame.x - display.x, frame.y - display.y, frame.w, frame.h)
}
