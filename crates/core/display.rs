//! Connected displays, their order and moving a frame between them.

use crate::geometry::{Direction, Edges, Point, Rect};
use crate::region::Region;
use std::ops::Range;

/// A connected display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    /// Identifier assigned by the system.
    pub id: u32,
    /// The whole display.
    pub frame: Rect,
    /// The part not covered by the menu bar and the Dock.
    pub visible: Rect,
}

impl Display {
    /// Wider than tall.
    pub fn is_landscape(&self) -> bool {
        self.frame.is_landscape()
    }

    /// A region meant for a landscape display, turned if this one is portrait.
    pub fn orient(&self, region: Region) -> Region {
        if self.is_landscape() {
            region
        } else {
            region.transposed()
        }
    }
}

/// Every connected display in reading order: rows from top to bottom, and left
/// to right inside a row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Displays(Vec<Display>);

impl Displays {
    /// Sort displays into reading order. Displays that overlap vertically by
    /// about half count as one row, since real desks are never aligned exactly.
    pub fn new(mut list: Vec<Display>) -> Self {
        list.retain(|display| display.frame.is_valid() && display.visible.is_valid());
        list.sort_by(|a, b| a.frame.y.total_cmp(&b.frame.y));
        let mut start = 0;
        while let Some(first) = list.get(start) {
            let bottom = first.frame.bottom();
            let length = list
                .iter()
                .skip(start)
                .take_while(|display| display.frame.center().y < bottom)
                .count()
                .max(1);
            if let Some(row) = list.get_mut(start..start + length) {
                row.sort_by(|a, b| a.frame.x.total_cmp(&b.frame.x));
            }
            start += length;
        }
        Self(list)
    }

    /// The displays in order.
    pub fn as_slice(&self) -> &[Display] {
        &self.0
    }

    /// Number of displays.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether no display is connected.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The display at a position in the order.
    pub fn get(&self, index: usize) -> Option<&Display> {
        self.0.get(index)
    }

    /// The position of the display with this system identifier.
    pub fn position(&self, id: u32) -> Option<usize> {
        self.0.iter().position(|display| display.id == id)
    }

    /// The display a window belongs to: the one it covers most, or the nearest
    /// one if it is completely off screen.
    pub fn of_window(&self, window: Rect) -> Option<usize> {
        let covered = self
            .0
            .iter()
            .enumerate()
            .map(|(index, display)| (index, display.frame.overlap(window)))
            .filter(|(_, area)| *area > 0.0)
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        covered
            .map(|(index, _)| index)
            .or_else(|| self.nearest(window.center()))
    }

    /// The display under a point.
    pub fn at(&self, point: Point) -> Option<usize> {
        // The far edges are exclusive first, so a point on the border between
        // two displays belongs to the one that starts there.
        let inside = |display: &Display| {
            let frame = display.frame;
            point.x >= frame.x
                && point.x < frame.right()
                && point.y >= frame.y
                && point.y < frame.bottom()
        };
        self.0
            .iter()
            .position(inside)
            .or_else(|| self.0.iter().position(|d| d.frame.contains(point)))
    }

    /// The display closest to a point.
    pub fn nearest(&self, point: Point) -> Option<usize> {
        let distance = |frame: Rect| {
            let x = point.x.clamp(frame.x, frame.right());
            let y = point.y.clamp(frame.y, frame.bottom());
            point.distance(Point::new(x, y))
        };
        self.0
            .iter()
            .enumerate()
            .min_by(|a, b| distance(a.1.frame).total_cmp(&distance(b.1.frame)))
            .map(|(index, _)| index)
    }

    /// The next or previous display, wrapping around. `None` with one display.
    pub fn step(&self, index: usize, forward: bool) -> Option<usize> {
        let count = self.0.len();
        if count < 2 || index >= count {
            return None;
        }
        Some((index + if forward { 1 } else { count - 1 }) % count)
    }

    /// The display that lies in a direction, without wrapping around.
    pub fn neighbour(&self, index: usize, direction: Direction) -> Option<usize> {
        let from = self.0.get(index)?.frame;
        let candidate = |(other, display): (usize, &Display)| {
            let to = display.frame;
            let (ahead, overlap) = match direction {
                Direction::Left => (from.x - to.x, span_overlap(rows(from), rows(to))),
                Direction::Right => (
                    to.right() - from.right(),
                    span_overlap(rows(from), rows(to)),
                ),
                Direction::Up => (from.y - to.y, span_overlap(columns(from), columns(to))),
                Direction::Down => (
                    to.bottom() - from.bottom(),
                    span_overlap(columns(from), columns(to)),
                ),
            };
            (other != index && ahead > 0.0 && overlap > 0.0).then_some((other, ahead, overlap))
        };
        self.0
            .iter()
            .enumerate()
            .filter_map(candidate)
            .min_by(|a, b| a.1.total_cmp(&b.1).then(b.2.total_cmp(&a.2)))
            .map(|(other, ..)| other)
    }

    /// The edge under a point continues on another display, so the pointer can
    /// pass through it instead of stopping there.
    pub fn is_shared_edge(&self, index: usize, edge: Direction, at: Point) -> bool {
        let Some(display) = self.0.get(index) else {
            return false;
        };
        let frame = display.frame;
        let probe = match edge {
            Direction::Left => Point::new(frame.x - 2.0, at.y),
            Direction::Right => Point::new(frame.right() + 2.0, at.y),
            Direction::Up => Point::new(at.x, frame.y - 2.0),
            Direction::Down => Point::new(at.x, frame.bottom() + 2.0),
        };
        self.0
            .iter()
            .enumerate()
            .any(|(other, display)| other != index && display.frame.contains(probe))
    }

    /// Text that identifies this arrangement of displays, whatever identifiers
    /// the system assigned this time.
    pub fn fingerprint(&self) -> String {
        self.0
            .iter()
            .map(|display| {
                let Rect { x, y, w, h } = display.frame;
                format!("{w:.0}x{h:.0}@{x:.0},{y:.0}")
            })
            .collect::<Vec<_>>()
            .join(";")
    }
}

fn rows(rect: Rect) -> Range<f64> {
    rect.y..rect.bottom()
}

fn columns(rect: Rect) -> Range<f64> {
    rect.x..rect.right()
}

/// Length shared by two ranges, negative if they are apart.
pub(crate) fn span_overlap(a: Range<f64>, b: Range<f64>) -> f64 {
    a.end.min(b.end) - a.start.max(b.start)
}

/// Which ends of a display a window touches on one axis.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Contact {
    Neither,
    Start,
    End,
    Both,
}

/// Move a frame from one area to another so that it keeps its place.
///
/// Each axis is handled on its own. A window that touches both ends keeps
/// spanning the area, one that touches a single end stays there with its size,
/// and any other window keeps its size and the relative position of its center.
/// A half that moves between landscape and portrait keeps its size and is
/// centered along its long side instead of becoming a sliver.
///
/// Ported from Rectangle's `DisplayTransfer` (MIT, © Ryan Hanson).
pub fn transfer(window: Rect, from: Rect, to: Rect, tolerance: f64) -> Rect {
    if !from.is_valid() || !to.is_valid() {
        return window;
    }
    let (mut horizontal, across) = transfer_axis(
        (window.x, window.w),
        (from.x, from.w),
        (to.x, to.w),
        tolerance,
    );
    let (mut vertical, down) = transfer_axis(
        (window.y, window.h),
        (from.y, from.h),
        (to.y, to.h),
        tolerance,
    );
    let turns = (from.w > from.h && to.h > to.w) || (from.h > from.w && to.w > to.h);
    let single = |contact| matches!(contact, Contact::Start | Contact::End);
    let centered = |length: f64, spanned: (f64, f64), area: (f64, f64)| {
        if length < spanned.1 {
            (area.0 + (area.1 - length) / 2.0, length)
        } else {
            spanned
        }
    };
    if turns && across == Contact::Both && single(down) {
        horizontal = centered(window.w, horizontal, (to.x, to.w));
    } else if turns && down == Contact::Both && single(across) {
        vertical = centered(window.h, vertical, (to.y, to.h));
    }
    Rect::new(horizontal.0, vertical.0, horizontal.1, vertical.1).rounded()
}

/// One axis of [`transfer`], as start and length pairs.
fn transfer_axis(
    window: (f64, f64),
    from: (f64, f64),
    to: (f64, f64),
    tolerance: f64,
) -> ((f64, f64), Contact) {
    // Negative insets hang off the display and count as touching that end.
    let before = window.0 - from.0;
    let after = (from.0 + from.1) - (window.0 + window.1);
    match (before <= tolerance, after <= tolerance) {
        (true, true) => {
            let start = before.clamp(0.0, to.1 / 2.0);
            let end = after.clamp(0.0, to.1 / 2.0);
            ((to.0 + start, to.1 - start - end), Contact::Both)
        }
        (touches_start, touches_end) => {
            let length = window.1.min(to.1);
            let slack = to.1 - length;
            if touches_start {
                ((to.0 + before.clamp(0.0, slack), length), Contact::Start)
            } else if touches_end {
                (
                    (to.0 + slack - after.clamp(0.0, slack), length),
                    Contact::End,
                )
            } else {
                let share = (window.0 + window.1 / 2.0 - from.0) / from.1;
                let start = (share * to.1 - length / 2.0).clamp(0.0, slack);
                ((to.0 + start, length), Contact::Neither)
            }
        }
    }
}

/// The edges of `window` that touch `area`, allowing for a gap.
pub(crate) fn contact(window: Rect, area: Rect, tolerance: f64) -> Edges {
    let mut edges = Edges::NONE;
    if window.x - area.x <= tolerance {
        edges = edges.with(Edges::LEFT);
    }
    if area.right() - window.right() <= tolerance {
        edges = edges.with(Edges::RIGHT);
    }
    if window.y - area.y <= tolerance {
        edges = edges.with(Edges::TOP);
    }
    if area.bottom() - window.bottom() <= tolerance {
        edges = edges.with(Edges::BOTTOM);
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(id: u32, x: f64, y: f64, w: f64, h: f64) -> Display {
        let frame = Rect::new(x, y, w, h);
        Display {
            id,
            frame,
            visible: frame,
        }
    }

    fn ids(displays: &Displays) -> Vec<u32> {
        displays.as_slice().iter().map(|d| d.id).collect()
    }

    #[test]
    fn order_reads_rows_then_columns() {
        let displays = Displays::new(vec![
            display(1, 2560.0, 120.0, 1440.0, 900.0),
            display(2, 0.0, 0.0, 2560.0, 1440.0),
            display(3, 400.0, 1440.0, 1512.0, 982.0),
            display(4, -1080.0, -200.0, 1080.0, 1920.0),
        ]);
        assert_eq!(ids(&displays), [4, 2, 1, 3]);
        assert_eq!(displays.step(3, true), Some(0));
        assert_eq!(displays.step(0, false), Some(3));
        assert_eq!(Displays::default().step(0, true), None);
    }

    #[test]
    fn neighbours_do_not_wrap() {
        let displays = Displays::new(vec![
            display(1, 0.0, 0.0, 2560.0, 1440.0),
            display(2, 2560.0, 0.0, 2560.0, 1440.0),
            display(3, 0.0, 1440.0, 2560.0, 1440.0),
        ]);
        assert_eq!(displays.neighbour(0, Direction::Right), Some(1));
        assert_eq!(displays.neighbour(0, Direction::Down), Some(2));
        assert_eq!(displays.neighbour(0, Direction::Left), None);
        assert_eq!(displays.neighbour(1, Direction::Down), None);
        assert_eq!(displays.neighbour(2, Direction::Up), Some(0));
    }

    #[test]
    fn windows_belong_to_the_display_they_cover_most() {
        let displays = Displays::new(vec![
            display(1, 0.0, 0.0, 1000.0, 800.0),
            display(2, 1000.0, 0.0, 1000.0, 800.0),
        ]);
        assert_eq!(
            displays.of_window(Rect::new(700.0, 0.0, 400.0, 400.0)),
            Some(0)
        );
        assert_eq!(
            displays.of_window(Rect::new(900.0, 0.0, 400.0, 400.0)),
            Some(1)
        );
        assert_eq!(
            displays.of_window(Rect::new(5000.0, 0.0, 400.0, 400.0)),
            Some(1)
        );
        assert_eq!(displays.at(Point::new(1000.0, 10.0)), Some(1));
        assert_eq!(displays.at(Point::new(2000.0, 10.0)), Some(1));
        assert_eq!(displays.at(Point::new(2100.0, 10.0)), None);
    }

    #[test]
    fn shared_edges_are_found_where_displays_meet() {
        let displays = Displays::new(vec![
            display(1, 0.0, 0.0, 1000.0, 800.0),
            display(2, 1000.0, 300.0, 1000.0, 800.0),
        ]);
        let at = |y| Point::new(999.0, y);
        assert!(displays.is_shared_edge(0, Direction::Right, at(500.0)));
        assert!(!displays.is_shared_edge(0, Direction::Right, at(100.0)));
        assert!(!displays.is_shared_edge(0, Direction::Left, at(500.0)));
    }

    const LANDSCAPE: Rect = Rect::new(0.0, 30.0, 2560.0, 1366.0);
    const PORTRAIT: Rect = Rect::new(2560.0, 0.0, 1440.0, 2560.0);
    const SMALL: Rect = Rect::new(-1512.0, 40.0, 1512.0, 900.0);

    #[test]
    fn transfer_keeps_the_place_of_a_window() {
        assert_eq!(transfer(LANDSCAPE, LANDSCAPE, SMALL, 4.0), SMALL);
        // A corner window stays in its corner at the same size.
        let corner = Rect::new(2060.0, 996.0, 500.0, 400.0);
        let moved = transfer(corner, LANDSCAPE, SMALL, 4.0);
        assert_eq!(
            (moved.right(), moved.bottom()),
            (SMALL.right(), SMALL.bottom())
        );
        assert_eq!((moved.w, moved.h), (500.0, 400.0));
        // A free window keeps the relative position of its center.
        let middle = Rect::new(1080.0, 513.0, 400.0, 400.0);
        let moved = transfer(middle, LANDSCAPE, SMALL, 4.0);
        assert_eq!(moved.center(), SMALL.center());
    }

    #[test]
    fn transfer_fits_large_windows_and_handles_rotation() {
        let wide = Rect::new(100.0, 200.0, 2300.0, 1000.0);
        let moved = transfer(wide, LANDSCAPE, SMALL, 4.0);
        assert!(moved.w <= SMALL.w && moved.h <= SMALL.h);
        assert_eq!(moved.intersection(SMALL), Some(moved));
        let half = Rect::new(0.0, 30.0, 1280.0, 1366.0);
        let turned = transfer(half, LANDSCAPE, PORTRAIT, 4.0);
        assert_eq!((turned.w, turned.h), (1280.0, 1366.0));
        assert_eq!(turned.x, PORTRAIT.x);
        assert_eq!(turned.center().y, PORTRAIT.center().y);
    }

    #[test]
    fn windows_hanging_off_the_display_come_back() {
        let lost = Rect::new(-300.0, -200.0, 800.0, 600.0);
        let moved = transfer(lost, LANDSCAPE, SMALL, 4.0);
        assert_eq!(moved.origin(), SMALL.origin());
    }

    #[test]
    fn contact_counts_overhanging_edges() {
        let edges = contact(Rect::new(-20.0, 200.0, 500.0, 300.0), LANDSCAPE, 4.0);
        assert_eq!(edges, Edges::LEFT);
    }
}
