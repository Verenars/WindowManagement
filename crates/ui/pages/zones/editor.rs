//! A picture of the display to draw zones on.
//!
//! Every zone has views of its own. A drag only changes their frames, so all
//! the drawing is left to the window server.

use std::cell::{Cell, RefCell};

use dispatch2::DispatchQueue;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityLayoutAreaRole, NSBezierPath, NSBox, NSColor, NSCursor,
    NSCursorFrameResizeDirections, NSCursorFrameResizePosition, NSEvent, NSEventModifierFlags,
    NSResponder, NSTextAlignment, NSTextField, NSTrackingArea, NSTrackingAreaOptions, NSView,
};
use objc2_foundation::{NSPoint, NSRect};
use window_core::{Key, MAX_ZONES, Modifiers, Region};

use super::{size, title};
use crate::event::{change, settings, t};
use crate::kit::{SEMIBOLD, about, announce, contains, label, plate, rect, text};
use crate::pages::refresh;
use crate::panel::modifiers;

const RADIUS: f64 = 10.0;

/// A block on the editing grid: column, row, width and height.
type Block = (u8, u8, u8, u8);

/// What a drag changes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    Nothing,
    /// Draw a zone from this cell.
    Draw((u8, u8)),
    /// Move the block, taken at this cell.
    Move(Block, (u8, u8)),
    /// Pull edges of the block: left, top, right, bottom.
    Pull(Block, [bool; 4]),
}

/// Where a drag leads.
fn dragged(grab: Grab, cell: (u8, u8), grid: (u8, u8)) -> Option<Block> {
    let low = |a: u8, b: u8| a.min(b);
    match grab {
        Grab::Nothing => None,
        Grab::Draw(start) => {
            let (x, y) = (low(start.0, cell.0), low(start.1, cell.1));
            Some((
                x,
                y,
                start.0.abs_diff(cell.0) + 1,
                start.1.abs_diff(cell.1) + 1,
            ))
        }
        Grab::Move((x, y, w, h), from) => {
            let shift = |at: u8, from: u8, to: u8, length: u8, count: u8| {
                let moved = i16::from(at) + i16::from(to) - i16::from(from);
                let last = i16::from(count.saturating_sub(length));
                u8::try_from(moved.clamp(0, last)).unwrap_or(0)
            };
            Some((
                shift(x, from.0, cell.0, w, grid.0),
                shift(y, from.1, cell.1, h, grid.1),
                w,
                h,
            ))
        }
        Grab::Pull((x, y, w, h), [left, top, right, bottom]) => {
            let pull = |at: u8, length: u8, low_edge: bool, high_edge: bool, to: u8| {
                let end = at + length - 1;
                if low_edge {
                    (to.min(end), end - to.min(end) + 1)
                } else if high_edge {
                    (at, to.max(at) - at + 1)
                } else {
                    (at, length)
                }
            };
            let (x, w) = pull(x, w, left, right, cell.0);
            let (y, h) = pull(y, h, top, bottom, cell.1);
            Some((x, y, w, h))
        }
    }
}

/// The closest block on the editing grid. Zones may use another grid.
fn block_of(zone: Region, grid: (u8, u8)) -> Block {
    let (cols, rows) = zone.grid();
    let (x, y, w, h) = zone.cells();
    let axis = |start: u8, length: u8, from: u8, to: u8| {
        let line = |value: u8| {
            let exact = f64::from(value) / f64::from(from) * f64::from(to);
            // Both ends are on the grid, so the value fits into u8.
            exact.round() as u8
        };
        let first = line(start).min(to.saturating_sub(1));
        (first, line(start + length).saturating_sub(first).max(1))
    };
    let (x, w) = axis(x, w, cols, grid.0);
    let (y, h) = axis(y, h, rows, grid.1);
    (x, y, w, h)
}

/// What is under the pointer. Edges are left, top, right and bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Under {
    Nothing,
    Inside(usize),
    Edges(usize, [bool; 4]),
}

/// Find the zone at a point. Where zones overlap, the selected one wins, and
/// then the one drawn last.
fn under(frames: &[NSRect], selected: Option<usize>, at: NSPoint) -> Under {
    const REACH: f64 = 9.0;
    let found = selected
        .into_iter()
        .chain((0..frames.len()).rev())
        .find_map(|index| {
            let frame = *frames.get(index)?;
            contains(frame, at).then_some((index, frame))
        });
    let Some((index, frame)) = found else {
        return Under::Nothing;
    };
    let near = |a: f64, b: f64| (a - b).abs() < REACH;
    let edges = [
        near(at.x, frame.origin.x),
        near(at.y, frame.origin.y),
        near(at.x, frame.origin.x + frame.size.width),
        near(at.y, frame.origin.y + frame.size.height),
    ];
    if edges.contains(&true) {
        Under::Edges(index, edges)
    } else {
        Under::Inside(index)
    }
}

/// The views of one zone.
struct Tile {
    plate: Retained<NSBox>,
    number: Retained<NSTextField>,
}

impl Tile {
    fn new(parent: &NSView, index: usize) -> Self {
        let plate = plate(parent, NSRect::ZERO, 7.0, &NSColor::clearColor());
        let number = label(
            parent,
            NSRect::ZERO,
            &(index + 1).to_string(),
            22.0,
            SEMIBOLD,
        );
        number.setAlignment(NSTextAlignment::Center);
        number.setAccessibilityElement(false);
        Self { plate, number }
    }

    fn put(&self, frame: NSRect, active: bool) {
        const SPACE: f64 = 3.0;
        const LINE: f64 = 27.0;
        let (x, y) = (frame.origin.x + SPACE, frame.origin.y + SPACE);
        let w = (frame.size.width - 2.0 * SPACE).max(1.0);
        let h = (frame.size.height - 2.0 * SPACE).max(1.0);
        self.plate.setFrame(rect(x, y, w, h));
        self.number.setFrame(rect(x, y + (h - LINE) / 2.0, w, LINE));
        let (fill, edge, width) = if active {
            (0.42, 1.0, 2.5)
        } else {
            (0.20, 0.55, 1.5)
        };
        let accent = NSColor::controlAccentColor();
        self.plate
            .setFillColor(&accent.colorWithAlphaComponent(fill));
        self.plate
            .setBorderColor(&accent.colorWithAlphaComponent(edge));
        self.plate.setBorderWidth(width);
    }

    /// Put the views in front of all others.
    fn raise(&self, parent: &NSView) {
        parent.addSubview(&self.plate);
        parent.addSubview(&self.number);
    }

    fn remove(&self) {
        self.plate.removeFromSuperview();
        self.number.removeFromSuperview();
    }
}

pub(crate) struct Board {
    /// Columns and rows as they are shown.
    grid: (u8, u8),
    /// The display is portrait. Zones are kept as for a landscape display.
    turned: bool,
    grab: Cell<Grab>,
    /// The block as it is being dragged.
    preview: Cell<Option<Block>>,
    pressed_at: Cell<NSPoint>,
    tiles: RefCell<Vec<Tile>>,
    /// The tile in front of the others.
    front: Cell<Option<usize>>,
}

thread_local! {
    /// The selected zone, kept while the page is rebuilt.
    static SELECTED: Cell<Option<usize>> = const { Cell::new(None) };
    /// The editor on the screen. The page owns it.
    static SHOWN: RefCell<Weak<Editor>> = RefCell::default();
}

/// Select a zone, or none.
pub(super) fn select(zone: Option<usize>) {
    SELECTED.set(zone);
}

define_class!(
    // SAFETY: An NSView subclass that reads events with the documented
    // signatures, confined to the main thread.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSZoneEditor"]
    #[ivars = Board]
    pub(crate) struct Editor;

    impl Editor {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            true
        }

        /// The views inside only show something.
        #[unsafe(method_id(hitTest:))]
        fn hit(&self, point: NSPoint) -> Option<Retained<NSView>> {
            contains(self.frame(), point).then(|| Retained::into_super(self.retain()))
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.press(event);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.drag(event);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.release();
            self.point(event);
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.point(event);
        }

        #[unsafe(method(cursorUpdate:))]
        fn cursor_update(&self, event: &NSEvent) {
            self.point(event);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            if self.ivars().grab.get() == Grab::Nothing {
                NSCursor::arrowCursor().set();
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if !self.key(event) {
                // SAFETY: Forwards the event to NSView's implementation.
                unsafe {
                    let _: () = msg_send![super(self), keyDown: event];
                }
            }
        }

        /// A selected zone shows on its own that the editor has the keyboard.
        #[unsafe(method(focusRingMaskBounds))]
        fn focus_ring_bounds(&self) -> NSRect {
            if SELECTED.get().is_none() {
                self.bounds()
            } else {
                NSRect::ZERO
            }
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_focus_ring(&self) {
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(self.bounds(), RADIUS, RADIUS)
                .fill();
        }
    }
);

impl Editor {
    pub(super) fn new(
        mtm: MainThreadMarker,
        frame: NSRect,
        grid: (u8, u8),
        turned: bool,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Board {
            grid,
            turned,
            grab: Cell::new(Grab::Nothing),
            preview: Cell::new(None),
            pressed_at: Cell::new(NSPoint::ZERO),
            tiles: RefCell::default(),
            front: Cell::new(None),
        });
        // SAFETY: The signature is that of NSView's designated initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        // SAFETY: The tracking area is owned by the view it reports to.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                NSTrackingAreaOptions::MouseMoved
                    | NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::CursorUpdate
                    | NSTrackingAreaOptions::ActiveInKeyWindow
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(&this),
                None,
            )
        };
        this.addTrackingArea(&area);
        this.setAccessibilityElement(true);
        // SAFETY: The constant is exported on every supported system.
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityLayoutAreaRole }));
        this.setAccessibilityLabel(Some(&text(t("Bölge düzenleyici", "Zone editor"))));
        this.setAccessibilityHelp(Some(&text(t(
            "1–9 bölge seçer, oklar taşır, ⇧ ile oklar boyutlandırır, ⌫ siler.",
            "1–9 select a zone, the arrows move it, ⇧ with the arrows resizes it, ⌫ deletes it.",
        ))));
        SELECTED.set(
            SELECTED
                .get()
                .filter(|index| *index < settings().zones.len()),
        );
        this.draw_grid();
        this.show();
        SHOWN.set(Weak::from_retained(&this));
        this
    }

    fn draw_grid(&self) {
        let size = self.bounds().size;
        let (cols, rows) = self.ivars().grid;
        let (w, h) = self.cell_size();
        let back = NSColor::textBackgroundColor().colorWithAlphaComponent(0.55);
        plate(self, rect(0.0, 0.0, size.width, size.height), RADIUS, &back);
        let line = |frame| {
            plate(self, frame, 0.0, &NSColor::separatorColor());
        };
        for x in 1..cols {
            line(rect((f64::from(x) * w).round(), 0.0, 1.0, size.height));
        }
        for y in 1..rows {
            line(rect(0.0, (f64::from(y) * h).round(), size.width, 1.0));
        }
    }

    /// Put a tile where every zone is, the active one in front.
    fn show(&self) {
        let board = self.ivars();
        let (cols, rows) = board.grid;
        let mut zones = self.zones();
        let mut active = SELECTED.get();
        let preview = board
            .preview
            .get()
            .and_then(|(x, y, w, h)| Region::new(cols, rows, x, y, w, h));
        if let Some(zone) = preview {
            if let Some(slot) = active.and_then(|index| zones.get_mut(index)) {
                *slot = zone;
            } else {
                active = Some(zones.len());
                zones.push(zone);
            }
        }
        let mut tiles = board.tiles.borrow_mut();
        while tiles.len() < zones.len() {
            let tile = Tile::new(self, tiles.len());
            tiles.push(tile);
            board.front.set(None);
        }
        for tile in tiles.drain(zones.len()..) {
            tile.remove();
        }
        for (index, (tile, zone)) in tiles.iter().zip(&zones).enumerate() {
            tile.put(self.frame_of(*zone), active == Some(index));
        }
        if board.front.replace(active) != active
            && let Some(tile) = active.and_then(|index| tiles.get(index))
        {
            tile.raise(self);
        }
    }

    /// Let VoiceOver say what is selected.
    fn describe(&self) {
        let selected = SELECTED.get();
        let zone = selected.and_then(|index| Some((index, *settings().zones.get(index)?)));
        let value = match zone {
            Some((index, zone)) => about(&title(index), &size(zone)),
            None => t("Seçili bölge yok", "No zone is selected").to_owned(),
        };
        announce(&value);
        let value = text(&value);
        let value: &AnyObject = &value;
        // SAFETY: Text is an accepted type for the value of an element.
        unsafe { self.setAccessibilityValue(Some(value)) };
    }

    /// The zones as they are shown.
    fn zones(&self) -> Vec<Region> {
        settings()
            .zones
            .iter()
            .map(|zone| self.turn(*zone))
            .collect()
    }

    /// Between the kept and the shown orientation, in both directions.
    fn turn(&self, zone: Region) -> Region {
        if self.ivars().turned {
            zone.transposed()
        } else {
            zone
        }
    }

    fn cell_size(&self) -> (f64, f64) {
        let size = self.bounds().size;
        let (cols, rows) = self.ivars().grid;
        (size.width / f64::from(cols), size.height / f64::from(rows))
    }

    fn cell(&self, at: NSPoint) -> (u8, u8) {
        let (w, h) = self.cell_size();
        let (cols, rows) = self.ivars().grid;
        // The clamp keeps the values inside the range of u8.
        let find = |value: f64, count: u8| {
            value.floor().clamp(0.0, f64::from(count.saturating_sub(1))) as u8
        };
        (find(at.x / w, cols), find(at.y / h, rows))
    }

    fn frame_of(&self, zone: Region) -> NSRect {
        let size = self.bounds().size;
        let (cols, rows) = zone.grid();
        let (x, y, w, h) = zone.cells();
        let (cw, ch) = (size.width / f64::from(cols), size.height / f64::from(rows));
        rect(
            f64::from(x) * cw,
            f64::from(y) * ch,
            f64::from(w) * cw,
            f64::from(h) * ch,
        )
    }

    fn select(&self, zone: Option<usize>) {
        SELECTED.set(zone);
        self.show();
        self.describe();
        self.noteFocusRingMaskChanged();
    }

    /// What an event with the mouse is about. With ⌥ everything counts as
    /// free space.
    fn aim(&self, event: &NSEvent) -> (NSPoint, Under) {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        if event.modifierFlags().contains(NSEventModifierFlags::Option) {
            return (at, Under::Nothing);
        }
        let zones = self.zones();
        let frames: Vec<_> = zones.iter().map(|zone| self.frame_of(*zone)).collect();
        (at, under(&frames, SELECTED.get(), at))
    }

    /// Let the pointer show what a press would do.
    fn point(&self, event: &NSEvent) {
        let (at, under) = self.aim(event);
        if !contains(self.bounds(), at) {
            return;
        }
        match under {
            Under::Nothing => NSCursor::crosshairCursor(),
            Under::Inside(_) => NSCursor::openHandCursor(),
            Under::Edges(_, edges) => resizing(edges),
        }
        .set();
    }

    fn press(&self, event: &NSEvent) {
        if let Some(window) = self.window() {
            let responder: &NSResponder = self;
            window.makeFirstResponder(Some(responder));
        }
        let (at, under) = self.aim(event);
        let board = self.ivars();
        board.pressed_at.set(at);
        let block = |index: usize| {
            let zone = self.zones().get(index).copied();
            zone.map(|zone| block_of(zone, board.grid))
        };
        let (selected, grab) = match under {
            Under::Nothing => (None, Some(Grab::Draw(self.cell(at)))),
            Under::Inside(index) => {
                NSCursor::closedHandCursor().set();
                let grab = block(index).map(|block| Grab::Move(block, self.cell(at)));
                (Some(index), grab)
            }
            Under::Edges(index, edges) => (
                Some(index),
                block(index).map(|block| Grab::Pull(block, edges)),
            ),
        };
        self.select(selected);
        board.grab.set(grab.unwrap_or(Grab::Nothing));
    }

    fn drag(&self, event: &NSEvent) {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        let board = self.ivars();
        let start = board.pressed_at.get();
        let far = (at.x - start.x).abs() > 3.0 || (at.y - start.y).abs() > 3.0;
        if board.preview.get().is_none() && !far {
            return;
        }
        let grab = board.grab.get();
        if matches!(grab, Grab::Draw(_)) && settings().zones.len() >= MAX_ZONES {
            crate::beep();
            board.grab.set(Grab::Nothing);
            return;
        }
        // An edge is pulled to the nearest grid line, not to the cell under
        // the pointer.
        let (w, h) = self.cell_size();
        let at = match grab {
            Grab::Pull(_, [left, top, right, bottom]) => {
                let half = |low: bool, high: bool, cell: f64| {
                    if low {
                        cell / 2.0
                    } else if high {
                        -cell / 2.0
                    } else {
                        0.0
                    }
                };
                NSPoint::new(at.x + half(left, right, w), at.y + half(top, bottom, h))
            }
            _ => at,
        };
        let next = dragged(grab, self.cell(at), board.grid);
        if board.preview.replace(next) != next {
            self.show();
        }
    }

    fn release(&self) {
        let board = self.ivars();
        let grab = board.grab.replace(Grab::Nothing);
        let Some(block) = board.preview.take() else {
            return;
        };
        if let Grab::Draw(_) = grab {
            SELECTED.set(Some(settings().zones.len()));
        }
        self.apply(block);
    }

    /// Give the selected zone a new block, or add it.
    fn apply(&self, (x, y, w, h): Block) {
        let (cols, rows) = self.ivars().grid;
        let Some(zone) = Region::new(cols, rows, x, y, w, h).map(|zone| self.turn(zone)) else {
            return;
        };
        change(|settings| {
            let index = SELECTED.get().unwrap_or(settings.zones.len());
            if let Some(slot) = settings.zones.get_mut(index) {
                *slot = zone;
            } else if settings.zones.len() < MAX_ZONES {
                settings.zones.push(zone);
            }
        });
        self.show();
        rebuild();
    }

    fn key(&self, event: &NSEvent) -> bool {
        let zones = self.zones();
        if let Some(index) = digit(event).filter(|index| *index < zones.len()) {
            self.select(Some(index));
            return true;
        }
        let key = Key::from_code(event.keyCode());
        let step: Option<(i16, i16)> = match key {
            Some(Key::LEFT) => Some((-1, 0)),
            Some(Key::RIGHT) => Some((1, 0)),
            Some(Key::UP) => Some((0, -1)),
            Some(Key::DOWN) => Some((0, 1)),
            _ => None,
        };
        let selected = SELECTED
            .get()
            .and_then(|index| Some((index, *zones.get(index)?)));
        let Some((index, zone)) = selected else {
            // The arrows start with the first zone.
            let found = step.is_some() && !zones.is_empty();
            if found {
                self.select(Some(0));
            }
            return found;
        };
        let Some((dx, dy)) = step else {
            match key {
                Some(Key::DELETE | Key::FORWARD_DELETE) => remove(index),
                Some(Key::ESCAPE) => self.select(None),
                _ => return false,
            }
            return true;
        };
        let grid = self.ivars().grid;
        let block = stepped(
            block_of(zone, grid),
            (dx, dy),
            modifiers(event).has(Modifiers::SHIFT),
            grid,
        );
        self.apply(block);
        true
    }
}

/// The zone a number key stands for.
fn digit(event: &NSEvent) -> Option<usize> {
    let typed = event.charactersIgnoringModifiers()?.to_string();
    let digit = typed.chars().next()?.to_digit(10)?;
    usize::try_from(digit).ok()?.checked_sub(1)
}

/// A block after an arrow key moved it, or its right and bottom edge.
fn stepped((x, y, w, h): Block, (dx, dy): (i16, i16), resize: bool, grid: (u8, u8)) -> Block {
    let add = |value: u8, by: i16, low: u8, high: u8| {
        let value = (i16::from(value) + by).clamp(i16::from(low), i16::from(high.max(low)));
        u8::try_from(value).unwrap_or(low)
    };
    let (cols, rows) = grid;
    if resize {
        (
            x,
            y,
            add(w, dx, 1, cols.saturating_sub(x)),
            add(h, dy, 1, rows.saturating_sub(y)),
        )
    } else {
        (
            add(x, dx, 0, cols.saturating_sub(w)),
            add(y, dy, 0, rows.saturating_sub(h)),
            w,
            h,
        )
    }
}

/// The pointer over these edges of a zone.
fn resizing([left, top, right, bottom]: [bool; 4]) -> Retained<NSCursor> {
    use NSCursorFrameResizePosition as At;
    let position = match (top, bottom, left, right) {
        (true, _, true, _) => At::TopLeft,
        (true, _, _, true) => At::TopRight,
        (true, ..) => At::Top,
        (_, true, true, _) => At::BottomLeft,
        (_, true, _, true) => At::BottomRight,
        (_, true, ..) => At::Bottom,
        (_, _, true, _) => At::Left,
        _ => At::Right,
    };
    NSCursor::frameResizeCursorFromPosition_inDirections(
        position,
        NSCursorFrameResizeDirections::All,
    )
}

/// Add a zone in the middle, ready to be moved with the arrow keys.
pub(super) fn add() {
    change(|settings| {
        let (cols, rows) = (settings.grid_columns, settings.grid_rows);
        let middle = |count: u8| (count / 3, count - 2 * (count / 3));
        let ((x, w), (y, h)) = (middle(cols), middle(rows));
        if settings.zones.len() < MAX_ZONES
            && let Some(zone) = Region::new(cols, rows, x, y, w, h)
        {
            SELECTED.set(Some(settings.zones.len()));
            settings.zones.push(zone);
        }
    });
    rebuild();
}

pub(super) fn remove(index: usize) {
    change(|settings| {
        if index < settings.zones.len() {
            settings.zones.remove(index);
        }
    });
    SELECTED.set(None);
    rebuild();
}

/// Build the page again and give its editor the keyboard. This waits for the
/// end of the current event, which may belong to a view of the old page.
fn rebuild() {
    DispatchQueue::main().exec_async(|| {
        refresh();
        if let Some(editor) = SHOWN.with_borrow(Weak::load)
            && let Some(window) = editor.window()
        {
            let responder: &NSResponder = &editor;
            window.makeFirstResponder(Some(responder));
            editor.describe();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: (u8, u8) = (12, 8);

    #[test]
    fn drawing_works_in_every_direction() {
        assert_eq!(
            dragged(Grab::Draw((5, 5)), (7, 6), GRID),
            Some((5, 5, 3, 2))
        );
        assert_eq!(
            dragged(Grab::Draw((5, 5)), (4, 0), GRID),
            Some((4, 0, 2, 6))
        );
        assert_eq!(dragged(Grab::Nothing, (4, 0), GRID), None);
    }

    #[test]
    fn moving_keeps_the_size_and_stays_inside() {
        let grab = Grab::Move((2, 2, 4, 3), (3, 3));
        assert_eq!(dragged(grab, (5, 4), GRID), Some((4, 3, 4, 3)));
        assert_eq!(dragged(grab, (0, 0), GRID), Some((0, 0, 4, 3)));
        assert_eq!(dragged(grab, (11, 7), GRID), Some((8, 5, 4, 3)));
    }

    #[test]
    fn edges_can_be_pulled_but_not_past_the_other_side() {
        let block = (2, 2, 4, 3);
        let left = Grab::Pull(block, [true, false, false, false]);
        assert_eq!(dragged(left, (0, 7), GRID), Some((0, 2, 6, 3)));
        assert_eq!(dragged(left, (11, 7), GRID), Some((5, 2, 1, 3)));
        let corner = Grab::Pull(block, [false, false, true, true]);
        assert_eq!(dragged(corner, (9, 7), GRID), Some((2, 2, 8, 6)));
        assert_eq!(dragged(corner, (0, 0), GRID), Some((2, 2, 1, 1)));
    }

    #[test]
    fn zones_of_other_grids_find_their_block() {
        let half = Region::new(2, 1, 1, 0, 1, 1);
        assert_eq!(half.map(|zone| block_of(zone, GRID)), Some((6, 0, 6, 8)));
        let fifth = Region::new(5, 1, 4, 0, 1, 1);
        assert_eq!(fifth.map(|zone| block_of(zone, GRID)), Some((10, 0, 2, 8)));
        for index in 0..super::super::PRESETS.len() {
            for zone in super::super::preset(index) {
                let (x, y, w, h) = block_of(zone, GRID);
                assert!(Region::new(GRID.0, GRID.1, x, y, w, h).is_some());
            }
        }
    }

    #[test]
    fn arrows_move_a_zone_and_resize_it() {
        assert_eq!(stepped((2, 2, 4, 3), (1, 0), false, GRID), (3, 2, 4, 3));
        assert_eq!(stepped((8, 2, 4, 3), (1, 0), false, GRID), (8, 2, 4, 3));
        assert_eq!(stepped((0, 0, 4, 3), (0, -1), false, GRID), (0, 0, 4, 3));
        assert_eq!(stepped((2, 2, 4, 3), (0, 1), true, GRID), (2, 2, 4, 4));
        assert_eq!(stepped((2, 2, 4, 1), (0, -1), true, GRID), (2, 2, 4, 1));
        assert_eq!(stepped((8, 2, 4, 3), (1, 0), true, GRID), (8, 2, 4, 3));
    }

    #[test]
    fn the_pointer_finds_edges_and_the_selected_zone() {
        let frames = [rect(0.0, 0.0, 100.0, 100.0), rect(50.0, 0.0, 100.0, 100.0)];
        let find = |selected, x, y| under(&frames, selected, NSPoint::new(x, y));
        assert_eq!(find(None, 25.0, 50.0), Under::Inside(0));
        assert_eq!(find(None, 75.0, 50.0), Under::Inside(1));
        assert_eq!(find(Some(0), 75.0, 50.0), Under::Inside(0));
        assert_eq!(
            find(None, 2.0, 98.0),
            Under::Edges(0, [true, false, false, true])
        );
        assert_eq!(
            find(None, 148.0, 50.0),
            Under::Edges(1, [false, false, true, false])
        );
        assert_eq!(find(None, 160.0, 50.0), Under::Nothing);
    }
}
