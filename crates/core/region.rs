//! Screen regions expressed as blocks of cells on a grid.
//!
//! Halves, thirds, ninths and user-drawn zones are all the same thing: a range
//! of columns and rows. Each grid line is rounded once, so two neighbouring
//! regions always meet on the same pixel, whatever the display size.

use crate::geometry::{Edges, Rect};
use crate::parse::InvalidText;
use std::fmt;
use std::str::FromStr;

/// The most columns or rows a grid may have.
pub const MAX_DIVISIONS: u8 = 48;

/// A rectangular block of cells on a `cols` × `rows` grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Region {
    cols: u8,
    rows: u8,
    x: u8,
    y: u8,
    w: u8,
    h: u8,
}

impl Region {
    /// The whole display.
    pub const FULL: Self = Self {
        cols: 1,
        rows: 1,
        x: 0,
        y: 0,
        w: 1,
        h: 1,
    };

    /// Build a region, or `None` if the block does not fit on the grid.
    pub const fn new(cols: u8, rows: u8, x: u8, y: u8, w: u8, h: u8) -> Option<Self> {
        let fits = cols > 0
            && rows > 0
            && cols <= MAX_DIVISIONS
            && rows <= MAX_DIVISIONS
            && w > 0
            && h > 0
            && x < cols
            && y < rows
            && w <= cols - x
            && h <= rows - y;
        if fits {
            Some(Self {
                cols,
                rows,
                x,
                y,
                w,
                h,
            })
        } else {
            None
        }
    }

    /// A region known at compile time. An invalid block falls back to the
    /// whole display, which the catalog tests rule out.
    pub(crate) const fn fixed(cols: u8, rows: u8, x: u8, y: u8, w: u8, h: u8) -> Self {
        match Self::new(cols, rows, x, y, w, h) {
            Some(region) => region,
            None => Self::FULL,
        }
    }

    /// The block between two cells of a grid, in any order.
    pub fn spanning(cols: u8, rows: u8, a: (u8, u8), b: (u8, u8)) -> Option<Self> {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        Self::new(cols, rows, x0, y0, x1 - x0 + 1, y1 - y0 + 1)
    }

    /// Grid size as columns and rows.
    pub const fn grid(self) -> (u8, u8) {
        (self.cols, self.rows)
    }

    /// First column, first row, column count and row count.
    pub const fn cells(self) -> (u8, u8, u8, u8) {
        (self.x, self.y, self.w, self.h)
    }

    /// Swap columns and rows, for portrait displays.
    #[must_use]
    pub const fn transposed(self) -> Self {
        Self {
            cols: self.rows,
            rows: self.cols,
            x: self.y,
            y: self.x,
            w: self.h,
            h: self.w,
        }
    }

    /// Reflect the region left to right.
    #[must_use]
    pub const fn mirrored(self) -> Self {
        Self {
            x: self.cols - self.x - self.w,
            ..self
        }
    }

    /// The edges of the region that lie on the edge of the display.
    pub fn outer_edges(self) -> Edges {
        let mut edges = Edges::NONE;
        if self.x == 0 {
            edges = edges.with(Edges::LEFT);
        }
        if self.y == 0 {
            edges = edges.with(Edges::TOP);
        }
        if self.x + self.w == self.cols {
            edges = edges.with(Edges::RIGHT);
        }
        if self.y + self.h == self.rows {
            edges = edges.with(Edges::BOTTOM);
        }
        edges
    }

    /// The frame of this region inside `area`, on whole points.
    ///
    /// `gap` is the space left between neighbouring regions. The grid pitch
    /// includes it, so equal shares stay equally wide and a half always lines
    /// up with the two quarters below it.
    pub fn frame(self, area: Rect, gap: f64) -> Rect {
        let gap = gap.max(0.0).round();
        let line = |start: f64, length: f64, index: u8, count: u8| {
            (start + (length + gap) * f64::from(index) / f64::from(count)).round()
        };
        let (left, top) = (
            line(area.x, area.w, self.x, self.cols),
            line(area.y, area.h, self.y, self.rows),
        );
        let right = line(area.x, area.w, self.x + self.w, self.cols) - gap;
        let bottom = line(area.y, area.h, self.y + self.h, self.rows) - gap;
        Rect::new(left, top, (right - left).max(1.0), (bottom - top).max(1.0))
    }

    /// The share of the display this region covers, from 0 to 1.
    pub fn coverage(self) -> f64 {
        f64::from(self.w) * f64::from(self.h) / (f64::from(self.cols) * f64::from(self.rows))
    }
}

impl fmt::Display for Region {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            cols,
            rows,
            x,
            y,
            w,
            h,
        } = self;
        write!(f, "{cols}x{rows}:{x},{y},{w},{h}")
    }
}

impl FromStr for Region {
    type Err = InvalidText;

    fn from_str(text: &str) -> Result<Self, InvalidText> {
        let number = |part: &str| part.trim().parse::<u8>().ok();
        let read = || {
            let (grid, cells) = text.split_once(':')?;
            let (cols, rows) = grid.split_once('x')?;
            let mut cells = cells.split(',').map(number);
            let mut next = || cells.next().flatten();
            let (x, y, w, h) = (next()?, next()?, next()?, next()?);
            if cells.next().is_some() {
                return None;
            }
            Self::new(number(cols)?, number(rows)?, x, y, w, h)
        };
        read().ok_or(InvalidText {
            expected: "COLSxROWS:X,Y,W,H",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_share_every_grid_line_on_awkward_sizes() {
        for width in [1365.0, 1707.0, 2559.0, 2560.0] {
            let area = Rect::new(13.0, 44.0, width, 1366.0);
            for cols in 2..=12 {
                let frames: Vec<_> = (0..cols)
                    .filter_map(|x| Region::new(cols, 1, x, 0, 1, 1))
                    .map(|r| r.frame(area, 0.0))
                    .collect();
                assert_eq!(frames.len(), usize::from(cols));
                assert_eq!(frames[0].x, area.x);
                assert_eq!(frames[frames.len() - 1].right(), area.right());
                for pair in frames.windows(2) {
                    assert_eq!(pair[0].right(), pair[1].x);
                }
            }
        }
    }

    #[test]
    fn gaps_are_exact_and_shares_stay_equal() {
        let area = Rect::new(10.0, 10.0, 2540.0, 1346.0);
        let column = |x| Region::fixed(3, 1, x, 0, 1, 1).frame(area, 10.0);
        let (a, b, c) = (column(0), column(1), column(2));
        assert_eq!((b.x - a.right(), c.x - b.right()), (10.0, 10.0));
        assert_eq!((a.x, c.right()), (area.x, area.right()));
        assert!((a.w - b.w).abs() <= 1.0 && (b.w - c.w).abs() <= 1.0);
        // A half ends exactly where the second of four columns ends.
        let half = Region::fixed(2, 1, 0, 0, 1, 1).frame(area, 10.0);
        let fourth = Region::fixed(4, 1, 1, 0, 1, 1).frame(area, 10.0);
        assert_eq!(half.right(), fourth.right());
        // Absurd gaps still produce a usable frame.
        assert!(
            Region::fixed(48, 48, 5, 5, 1, 1)
                .frame(area, 500.0)
                .is_valid()
        );
    }

    #[test]
    fn invalid_blocks_are_rejected() {
        assert!(Region::new(0, 1, 0, 0, 1, 1).is_none());
        assert!(Region::new(3, 1, 2, 0, 2, 1).is_none());
        assert!(Region::new(3, 1, 0, 0, 0, 1).is_none());
        assert!(Region::new(200, 1, 0, 0, 1, 1).is_none());
        assert!(Region::new(3, 2, 2, 1, 1, 1).is_some());
        // The sums must not wrap around either.
        assert!(Region::new(4, 4, 3, 0, 255, 1).is_none());
    }

    #[test]
    fn text_form_round_trips_and_rejects_noise() {
        for text in ["1x1:0,0,1,1", "3x2:2,1,1,1", "12x6:3,0,6,6"] {
            assert_eq!(
                text.parse::<Region>().map(|r| r.to_string()),
                Ok(text.into())
            );
        }
        for text in [
            "",
            "3x2",
            "3x2:0,0,1",
            "3x2:0,0,1,1,1",
            "3x2:3,0,1,1",
            "ax2:0,0,1,1",
        ] {
            assert!(text.parse::<Region>().is_err(), "{text}");
        }
    }

    #[test]
    fn transposing_and_mirroring_are_reversible() {
        let region = Region::fixed(3, 2, 0, 1, 2, 1);
        assert_eq!(region.transposed().transposed(), region);
        assert_eq!(region.mirrored().mirrored(), region);
        assert_eq!(region.mirrored(), Region::fixed(3, 2, 1, 1, 2, 1));
        assert_eq!(region.transposed(), Region::fixed(2, 3, 1, 0, 1, 2));
    }

    #[test]
    fn spanning_accepts_any_corner_order() {
        let expected = Region::new(6, 4, 1, 0, 3, 3);
        assert_eq!(Region::spanning(6, 4, (3, 2), (1, 0)), expected);
        assert_eq!(Region::spanning(6, 4, (1, 2), (3, 0)), expected);
        assert_eq!(Region::spanning(6, 4, (6, 0), (0, 0)), None);
    }

    #[test]
    fn outer_edges_follow_the_grid() {
        assert_eq!(Region::FULL.outer_edges(), Edges::ALL);
        let center = Region::fixed(3, 3, 1, 1, 1, 1);
        assert_eq!(center.outer_edges(), Edges::NONE);
        assert!((center.coverage() - 1.0 / 9.0).abs() < 1e-12);
    }
}
