//! Picking any block of cells for a window, with the mouse or the arrow keys.

use std::cell::{Cell, RefCell};

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSBezierPath, NSColor, NSEvent, NSFont, NSPopUpMenuWindowLevel,
    NSRunningApplication, NSTextAlignment, NSTextField, NSTrackingArea, NSTrackingAreaOptions,
    NSView,
};
use objc2_foundation::NSRect;
use window_core::{Displays, Key, Modifiers, Rect, Region};

use crate::event::{Event, emit, settings, t};
use crate::kit::{MEDIUM, SEMIBOLD, Surface, icon, label, rect, text};
use crate::overlay::Layer;
use crate::panel::{KeyPanel, PanelEvent, float};

type Cells = ((u8, u8), (u8, u8));

/// The cells and what is selected.
struct Board {
    cols: u8,
    rows: u8,
    selected: Cell<Cells>,
    pressed: Cell<bool>,
    /// Called with `true` once the choice is final.
    changed: Box<dyn Fn(bool)>,
}

const GAP: f64 = 4.0;

define_class!(
    // SAFETY: An NSView subclass that draws and reads mouse events with the
    // documented signatures, confined to the main thread.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSGridBoard"]
    #[ivars = Board]
    struct Canvas;

    impl Canvas {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let cell = self.cell(event);
            self.ivars().pressed.set(true);
            self.select((cell, cell));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let (start, _) = self.ivars().selected.get();
            self.select((start, self.cell(event)));
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            let cell = self.cell(event);
            self.select((cell, cell));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            if self.ivars().pressed.replace(false) {
                (self.ivars().changed)(true);
            }
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _dirty: NSRect) {
            self.draw_cells();
        }
    }
);

impl Canvas {
    fn new(mtm: MainThreadMarker, frame: NSRect, board: Board) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(board);
        // SAFETY: The signature is that of NSView's designated initializer.
        // The tracking area is owned by the view it reports to.
        unsafe {
            let this: Retained<Self> = msg_send![super(this), initWithFrame: frame];
            let area = NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                NSTrackingAreaOptions::MouseMoved
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(&this),
                None,
            );
            this.addTrackingArea(&area);
            this
        }
    }

    fn cell(&self, event: &NSEvent) -> (u8, u8) {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        let size = self.bounds().size;
        let board = self.ivars();
        let find = |value: f64, length: f64, count: u8| {
            let cell = (value / length * f64::from(count)).floor();
            // The clamp keeps the value inside the range of u8.
            cell.clamp(0.0, f64::from(count.saturating_sub(1))) as u8
        };
        (
            find(at.x, size.width, board.cols),
            find(at.y, size.height, board.rows),
        )
    }

    fn select(&self, cells: Cells) {
        if self.ivars().selected.replace(cells) != cells {
            self.setNeedsDisplay(true);
            (self.ivars().changed)(false);
        }
    }

    fn region(&self) -> Option<Region> {
        let board = self.ivars();
        let (a, b) = board.selected.get();
        Region::spanning(board.cols, board.rows, a, b)
    }

    fn draw_cells(&self) {
        let board = self.ivars();
        let size = self.bounds().size;
        let (w, h) = (
            size.width / f64::from(board.cols),
            size.height / f64::from(board.rows),
        );
        let (a, b) = board.selected.get();
        let inside = |value: u8, a: u8, b: u8| (a.min(b)..=a.max(b)).contains(&value);
        let idle = NSColor::labelColor().colorWithAlphaComponent(0.10);
        let active = NSColor::controlAccentColor();
        for y in 0..board.rows {
            for x in 0..board.cols {
                if inside(x, a.0, b.0) && inside(y, a.1, b.1) {
                    active.setFill();
                } else {
                    idle.setFill();
                }
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                    rect(
                        f64::from(x) * w + GAP / 2.0,
                        f64::from(y) * h + GAP / 2.0,
                        w - GAP,
                        h - GAP,
                    ),
                    3.5,
                    3.5,
                )
                .fill();
            }
        }
    }
}

/// The window the grid is opened for.
#[derive(Clone, Debug, PartialEq)]
pub struct Subject {
    /// Process that owns the window.
    pub pid: i32,
    /// Name of its application.
    pub app: String,
    /// The current frame.
    pub window: Rect,
}

struct Open {
    panel: Retained<KeyPanel>,
    canvas: Retained<Canvas>,
    size: Retained<NSTextField>,
    display: usize,
}

#[derive(Default)]
pub(crate) struct Picker {
    open: RefCell<Option<Open>>,
    subject: RefCell<Option<(Subject, Displays)>>,
}

impl Picker {
    /// Show the grid on the display the window is on.
    pub(crate) fn show(&self, mtm: MainThreadMarker, subject: Subject, displays: Displays) {
        let display = displays.of_window(subject.window).unwrap_or(0);
        *self.subject.borrow_mut() = Some((subject, displays));
        self.build(mtm, display);
    }

    pub(crate) fn close(&self) {
        let open = self.open.take();
        self.subject.take();
        if let Some(open) = open {
            open.panel.orderOut(None);
            crate::with(|ui| ui.overlay.hide());
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open.borrow().is_some()
    }

    fn build(&self, mtm: MainThreadMarker, display: usize) {
        let Some((subject, displays)) = self.subject.borrow().clone() else {
            return;
        };
        let Some(screen) = displays.get(display).copied() else {
            return;
        };
        let settings = settings();
        let (cols, rows) = if screen.is_landscape() {
            (settings.grid_columns, settings.grid_rows)
        } else {
            (settings.grid_rows, settings.grid_columns)
        };
        let area = screen.visible;
        let scale = (460.0 / area.w).min(300.0 / area.h);
        let (w, h) = ((area.w * scale).round(), (area.h * scale).round());
        const PADDING: f64 = 20.0;
        const TOP: f64 = 58.0;
        const BOTTOM: f64 = 66.0;
        let width = w.max(380.0) + 2.0 * PADDING;
        let height = TOP + h + BOTTOM;
        let content = Surface::new(mtm, rect(0.0, 0.0, width, height));

        let image = NSRunningApplication::runningApplicationWithProcessIdentifier(subject.pid)
            .and_then(|app| app.icon());
        icon(
            &content,
            rect(PADDING, 15.0, 30.0, 30.0),
            image.as_deref(),
            None,
        );
        label(
            &content,
            rect(PADDING + 38.0, 21.0, width - 200.0, 19.0),
            &subject.app,
            14.0,
            SEMIBOLD,
        );
        let size = label(
            &content,
            rect(width - 170.0, 22.0, 170.0 - PADDING, 17.0),
            "",
            12.0,
            MEDIUM,
        );
        size.setAlignment(NSTextAlignment::Right);
        size.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
            12.0, MEDIUM,
        )));
        size.setTextColor(Some(&NSColor::secondaryLabelColor()));

        let start = covered(subject.window, area, cols, rows);
        let canvas = Canvas::new(
            mtm,
            rect(((width - w) / 2.0).round(), TOP, w, h),
            Board {
                cols,
                rows,
                selected: Cell::new(start),
                pressed: Cell::new(false),
                changed: Box::new(|done| {
                    crate::with(|ui| ui.picker.changed(done));
                }),
            },
        );
        canvas.setAccessibilityLabel(Some(&text(t("Hücre ızgarası", "Cell grid"))));
        content.addSubview(&canvas);
        let mut hint = t(
            "Sürükleyin ya da ok tuşlarını kullanın  ·  ⇧ genişletir  ·  ↩ uygular  ·  esc kapatır",
            "Drag, or use the arrow keys  ·  ⇧ extends  ·  ↩ applies  ·  esc closes",
        )
        .to_owned();
        if displays.len() > 1 {
            hint.push_str(t(
                "\n⇥ sonraki ekrana geçer",
                "\n⇥ moves to the next display",
            ));
        }
        let hint_height = crate::kit::note(
            &content,
            PADDING,
            TOP + h + 14.0,
            width - 2.0 * PADDING,
            &hint,
        );
        for view in content.subviews() {
            if view.frame().size.height == hint_height
                && let Some(field) = view.downcast_ref::<NSTextField>()
            {
                field.setAlignment(NSTextAlignment::Center);
            }
        }

        let old = self.open.take();
        let panel = KeyPanel::new(
            mtm,
            Some(Box::new(|event| {
                crate::with(|ui| ui.picker.handle(event));
            })),
        );
        panel.setLevel(NSPopUpMenuWindowLevel);
        panel.setAcceptsMouseMovedEvents(true);
        let center = area.center();
        let frame = Rect::new(
            (center.x - width / 2.0).round(),
            (center.y - height / 2.0).round(),
            width,
            height,
        );
        float(&panel, &content, 26.0, frame);
        *self.open.borrow_mut() = Some(Open {
            panel: panel.clone(),
            canvas,
            size,
            display,
        });
        panel.makeKeyAndOrderFront(None);
        if let Some(old) = old {
            old.panel.orderOut(None);
        }
        self.changed(false);
    }

    /// The selection moved, or was confirmed.
    fn changed(&self, done: bool) {
        let Some((region, display)) = self
            .open
            .borrow()
            .as_ref()
            .and_then(|open| Some((open.canvas.region()?, open.display)))
        else {
            return;
        };
        if done {
            self.close();
            emit(Event::Pick { region, display });
            return;
        }
        let screen = self
            .subject
            .borrow()
            .as_ref()
            .and_then(|(_, displays)| displays.get(display).copied());
        let Some(screen) = screen else {
            return;
        };
        let frame = settings().rules.region_frame(region, &screen);
        if let Some(open) = &*self.open.borrow() {
            let size = format!("{} × {}", frame.w, frame.h);
            open.size.setStringValue(&text(&size));
        }
        crate::with(|ui| {
            ui.overlay
                .show(Some(frame), &[], screen.frame, Layer::Front)
        });
    }

    fn handle(&self, event: PanelEvent) {
        let (key, held) = match event {
            PanelEvent::Lost => {
                // A new panel for another display takes over from the old one.
                if self
                    .open
                    .borrow()
                    .as_ref()
                    .is_some_and(|open| !open.panel.isKeyWindow())
                {
                    self.close();
                }
                return;
            }
            PanelEvent::Key(key, held) => (key, held),
        };
        match key {
            Key::ESCAPE => self.close(),
            Key::RETURN | Key::ENTER | Key::SPACE => self.changed(true),
            Key::TAB => {
                let next = self
                    .open
                    .borrow()
                    .as_ref()
                    .map(|open| open.display)
                    .and_then(|now| {
                        let subject = self.subject.borrow();
                        let (_, displays) = subject.as_ref()?;
                        displays.step(now, !held.has(Modifiers::SHIFT))
                    });
                if let Some(next) = next
                    && let Some(mtm) = MainThreadMarker::new()
                {
                    self.build(mtm, next);
                }
            }
            _ => {
                let canvas = self.open.borrow().as_ref().map(|open| open.canvas.clone());
                if let Some(canvas) = canvas {
                    canvas.step(key, held.has(Modifiers::SHIFT));
                }
            }
        }
    }
}

impl Canvas {
    /// Move the selection by one cell, or only its far corner.
    fn step(&self, key: Key, extend: bool) {
        let board = self.ivars();
        let (dx, dy) = match key {
            Key::LEFT => (-1, 0),
            Key::RIGHT => (1, 0),
            Key::UP => (0, -1),
            Key::DOWN => (0, 1),
            _ => return,
        };
        let cells = moved(
            board.selected.get(),
            (dx, dy),
            extend,
            (board.cols, board.rows),
        );
        self.select(cells);
    }
}

/// The selection after an arrow key. It keeps its size at the border.
fn moved(cells: Cells, by: (i16, i16), extend: bool, grid: (u8, u8)) -> Cells {
    let axis = |a: u8, b: u8, by: i16, count: u8| {
        let last = i16::from(count) - 1;
        let (a, b) = (i16::from(a), i16::from(b));
        let (low, high) = if extend { (b, b) } else { (a.min(b), a.max(b)) };
        let by = by.clamp(-low, last - high);
        let shifted = |value: i16| u8::try_from(value + by).unwrap_or(0);
        let start = if extend {
            u8::try_from(a).unwrap_or(0)
        } else {
            shifted(a)
        };
        (start, shifted(b))
    };
    let ((ax, ay), (bx, by_)) = cells;
    let (ax, bx) = axis(ax, bx, by.0, grid.0);
    let (ay, by_) = axis(ay, by_, by.1, grid.1);
    ((ax, ay), (bx, by_))
}

/// The cells a window covers right now.
fn covered(window: Rect, area: Rect, cols: u8, rows: u8) -> Cells {
    let axis = |from: f64, to: f64, start: f64, length: f64, count: u8| {
        let count = f64::from(count);
        let first = ((from - start) / length * count)
            .round()
            .clamp(0.0, count - 1.0);
        let last = ((to - start) / length * count).round() - 1.0;
        // Both values are inside the range of u8 after clamping.
        (first as u8, last.clamp(first, count - 1.0) as u8)
    };
    let (left, right) = axis(window.x, window.right(), area.x, area.w, cols);
    let (top, bottom) = axis(window.y, window.bottom(), area.y, area.h, rows);
    ((left, top), (right, bottom))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: (u8, u8) = (12, 8);

    #[test]
    fn the_selection_starts_where_the_window_is() {
        let area = Rect::new(0.0, 30.0, 2400.0, 1360.0);
        let half = Rect::new(1200.0, 30.0, 1200.0, 1360.0);
        assert_eq!(covered(half, area, 12, 8), ((6, 0), (11, 7)));
        let outside = Rect::new(-500.0, -500.0, 100.0, 100.0);
        assert_eq!(covered(outside, area, 12, 8), ((0, 0), (0, 0)));
    }

    #[test]
    fn arrows_move_and_extend_the_selection() {
        let cells = ((2, 2), (4, 3));
        assert_eq!(moved(cells, (1, 0), false, GRID), ((3, 2), (5, 3)));
        assert_eq!(moved(cells, (0, 1), true, GRID), ((2, 2), (4, 4)));
        assert_eq!(moved(cells, (-1, 0), true, GRID), ((2, 2), (3, 3)));
    }

    #[test]
    fn the_selection_keeps_its_size_at_the_border() {
        let cells = ((9, 0), (11, 3));
        assert_eq!(moved(cells, (1, 0), false, GRID), cells);
        assert_eq!(moved(cells, (0, -1), false, GRID), cells);
        assert_eq!(moved(cells, (1, 0), true, GRID), cells);
    }
}
