//! Points and rectangles in global display coordinates.
//!
//! Every frame in this crate uses points measured from the top left corner of
//! the primary display, with `y` growing downwards. Accessibility, the window
//! server and mouse events all share this space, so nothing here ever flips.

/// A location in global display coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    /// Distance from the left edge of the primary display.
    pub x: f64,
    /// Distance below the top edge of the primary display.
    pub y: f64,
}

impl Point {
    /// Build a point from its coordinates.
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Straight-line distance to another point.
    pub fn distance(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// A window or display frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width in points.
    pub w: f64,
    /// Height in points.
    pub h: f64,
}

impl Rect {
    /// Build a rectangle from its top left corner and size.
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    /// Build a rectangle from its four edges.
    pub fn from_edges(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self::new(left, top, right - left, bottom - top)
    }

    /// Right edge.
    pub fn right(self) -> f64 {
        self.x + self.w
    }

    /// Bottom edge.
    pub fn bottom(self) -> f64 {
        self.y + self.h
    }

    /// Middle of the rectangle.
    pub fn center(self) -> Point {
        Point::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// Top left corner.
    pub fn origin(self) -> Point {
        Point::new(self.x, self.y)
    }

    /// Area in square points.
    pub fn area(self) -> f64 {
        self.w * self.h
    }

    /// True for a finite frame with a positive size.
    pub fn is_valid(self) -> bool {
        [self.x, self.y, self.w, self.h]
            .iter()
            .all(|v| v.is_finite())
            && self.w > 0.0
            && self.h > 0.0
    }

    /// Wider than tall, or square.
    pub fn is_landscape(self) -> bool {
        self.w >= self.h
    }

    /// Whether the point lies inside. The far edges are included because the
    /// pointer can rest on the last pixel of a display.
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }

    /// The shared area of two rectangles, if there is any.
    pub fn intersection(self, other: Self) -> Option<Self> {
        let out = Self::from_edges(
            self.x.max(other.x),
            self.y.max(other.y),
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        (out.w > 0.0 && out.h > 0.0).then_some(out)
    }

    /// Area of the overlap with another rectangle.
    pub fn overlap(self, other: Self) -> f64 {
        self.intersection(other).map_or(0.0, Self::area)
    }

    /// Move each edge inwards by its own distance. Never yields a negative size.
    pub fn inset(self, left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self::new(
            self.x + left,
            self.y + top,
            (self.w - left - right).max(0.0),
            (self.h - top - bottom).max(0.0),
        )
    }

    /// The same size at another origin.
    pub fn at(self, origin: Point) -> Self {
        Self::new(origin.x, origin.y, self.w, self.h)
    }

    /// The same origin with another size.
    pub fn sized(self, w: f64, h: f64) -> Self {
        Self::new(self.x, self.y, w, h)
    }

    /// Equal within a tolerance on every edge.
    pub fn near(self, other: Self, tolerance: f64) -> bool {
        (self.x - other.x).abs() <= tolerance
            && (self.y - other.y).abs() <= tolerance
            && self.same_size(other, tolerance)
    }

    /// Equal width and height within a tolerance.
    pub fn same_size(self, other: Self, tolerance: f64) -> bool {
        (self.w - other.w).abs() <= tolerance && (self.h - other.h).abs() <= tolerance
    }

    /// Round every edge to a whole point, keeping shared edges shared.
    pub fn rounded(self) -> Self {
        Self::from_edges(
            self.x.round(),
            self.y.round(),
            self.right().round(),
            self.bottom().round(),
        )
    }

    /// Slide the rectangle into `area` without resizing it. A rectangle larger
    /// than the area is aligned to its top left corner, where the title bar is.
    pub fn slid_into(self, area: Self) -> Self {
        let x = self.x.min(area.right() - self.w).max(area.x);
        let y = self.y.min(area.bottom() - self.h).max(area.y);
        Self::new(x, y, self.w, self.h)
    }

    /// The edges that coincide with the edges of `area` within a tolerance.
    pub fn touching(self, area: Self, tolerance: f64) -> Edges {
        let near = |a: f64, b: f64| (a - b).abs() <= tolerance;
        let mut out = Edges::NONE;
        if near(self.x, area.x) {
            out = out.with(Edges::LEFT);
        }
        if near(self.right(), area.right()) {
            out = out.with(Edges::RIGHT);
        }
        if near(self.y, area.y) {
            out = out.with(Edges::TOP);
        }
        if near(self.bottom(), area.bottom()) {
            out = out.with(Edges::BOTTOM);
        }
        out
    }
}

/// A set of rectangle edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Edges(u8);

impl Edges {
    /// No edge.
    pub const NONE: Self = Self(0);
    /// The left edge.
    pub const LEFT: Self = Self(1);
    /// The right edge.
    pub const RIGHT: Self = Self(2);
    /// The top edge.
    pub const TOP: Self = Self(4);
    /// The bottom edge.
    pub const BOTTOM: Self = Self(8);
    /// Every edge.
    pub const ALL: Self = Self(15);

    /// Union with another set.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether every edge of `other` is present.
    pub const fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

/// One of the four screen directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Towards smaller `x`.
    Left,
    /// Towards larger `x`.
    Right,
    /// Towards smaller `y`.
    Up,
    /// Towards larger `y`.
    Down,
}

impl Direction {
    /// The direction pointing the other way.
    pub const fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_keeps_shared_edges_together() {
        let left = Rect::new(0.0, 0.0, 853.4, 700.0).rounded();
        let right = Rect::from_edges(853.4, 0.0, 1706.8, 700.0).rounded();
        assert_eq!(left.right(), right.x);
    }

    #[test]
    fn sliding_never_resizes_and_keeps_the_title_bar_reachable() {
        let area = Rect::new(0.0, 30.0, 1000.0, 700.0);
        let moved = Rect::new(900.0, 700.0, 300.0, 200.0).slid_into(area);
        assert_eq!(moved, Rect::new(700.0, 530.0, 300.0, 200.0));
        let oversized = Rect::new(-50.0, 0.0, 1400.0, 900.0).slid_into(area);
        assert_eq!(oversized.origin(), area.origin());
        assert_eq!((oversized.w, oversized.h), (1400.0, 900.0));
    }

    #[test]
    fn touching_reports_only_coincident_edges() {
        let area = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let half = Rect::new(0.0, 0.0, 500.0, 800.0);
        let edges = half.touching(area, 1.0);
        assert_eq!(edges, Edges::LEFT.with(Edges::TOP).with(Edges::BOTTOM));
        assert!(!edges.has(Edges::RIGHT));
        assert!(area.touching(area, 0.0).has(Edges::ALL));
    }

    #[test]
    fn invalid_frames_are_rejected() {
        assert!(!Rect::new(0.0, 0.0, 0.0, 10.0).is_valid());
        assert!(!Rect::new(f64::NAN, 0.0, 10.0, 10.0).is_valid());
        assert!(!Rect::new(0.0, 0.0, f64::INFINITY, 10.0).is_valid());
        assert!(Rect::new(-1500.0, 4.0, 10.0, 10.0).is_valid());
    }

    #[test]
    fn overlap_ignores_touching_edges() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(a.overlap(Rect::new(10.0, 0.0, 10.0, 10.0)), 0.0);
        assert_eq!(a.overlap(Rect::new(5.0, 5.0, 10.0, 10.0)), 25.0);
    }
}
