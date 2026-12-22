//! A display that is kept tiled: the order of its windows, their
//! arrangement, and the way back.

use std::ops::RangeInclusive;

use crate::action::Arrangement;
use crate::geometry::Rect;
use crate::history::{Steps, TOLERANCE, Turn, Way};
use crate::tiling::{arrange, mirrored};

/// The share of the main window stays within these limits.
const SHARE: RangeInclusive<f64> = 0.15..=0.85;
/// Borders that moved less than this were not pulled on purpose.
const PULLED: f64 = 2.0;

/// The space for the windows, and what applies unless the user has chosen
/// something else for this display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// The area to fill.
    pub area: Rect,
    /// The gap between windows.
    pub gap: f64,
    /// How to arrange the windows.
    pub layout: Arrangement,
    /// The share of the main window, from 0 to 1.
    pub share: f64,
}

/// Everything the user decides about a tiled display.
#[derive(Clone, Debug, PartialEq)]
struct Shape<W> {
    order: Vec<W>,
    layout: Option<Arrangement>,
    share: Option<f64>,
    mirrored: bool,
}

/// The tiling of one display.
///
/// Windows that are out of sight, such as those on another Space or in the
/// Dock, keep their place for when they return.
#[derive(Clone, Debug)]
pub struct Tiling<W> {
    shape: Shape<W>,
    steps: Steps<Shape<W>>,
}

impl<W> Default for Tiling<W> {
    fn default() -> Self {
        Self {
            shape: Shape {
                order: Vec::new(),
                layout: None,
                share: None,
                mirrored: false,
            },
            steps: Steps::default(),
        }
    }
}

impl<W: Clone + PartialEq> Tiling<W> {
    /// Add windows that are new, and return the visible ones in order.
    pub fn arrange(&mut self, visible: &[W]) -> Vec<W> {
        let order = &mut self.shape.order;
        for window in visible {
            if !order.contains(window) {
                order.push(window.clone());
            }
        }
        order
            .iter()
            .filter(|window| visible.contains(window))
            .cloned()
            .collect()
    }

    /// Whether the window has a place in the order.
    pub fn contains(&self, window: &W) -> bool {
        self.shape.order.contains(window)
    }

    /// Forget windows that were closed.
    pub fn retain(&mut self, keep: impl Fn(&W) -> bool) {
        let clear = |shape: &mut Shape<W>| shape.order.retain(&keep);
        clear(&mut self.shape);
        self.steps.each(clear);
    }

    /// The arrangement in use.
    pub fn layout(&self, room: &Room) -> Arrangement {
        self.shape.layout.unwrap_or(room.layout)
    }

    fn share(&self, room: &Room) -> f64 {
        self.shape.share.unwrap_or(room.share)
    }

    /// The places for a number of windows. The main window comes first.
    pub fn slots(&self, count: usize, room: &Room) -> Vec<Rect> {
        let (layout, share) = (self.layout(room), self.share(room));
        let mut slots = arrange(layout, count, room.area, room.gap, share);
        if self.shape.mirrored {
            for slot in &mut slots {
                *slot = mirrored(*slot, room.area);
            }
        }
        slots
    }

    /// Exchange two windows.
    pub fn swap(&mut self, a: &W, b: &W, turn: Turn) {
        self.change(turn, |shape| {
            let position = |window: &W| shape.order.iter().position(|other| other == window);
            if let (Some(a), Some(b)) = (position(a), position(b)) {
                shape.order.swap(a, b);
            }
        });
    }

    /// Put a window that comes from elsewhere in front of another one.
    pub fn admit(&mut self, window: &W, before: &W, turn: Turn) {
        self.change(turn, |shape| {
            let order = &mut shape.order;
            order.retain(|other| other != window);
            let at = order.iter().position(|other| other == before);
            order.insert(at.unwrap_or(order.len()), window.clone());
        });
    }

    /// Use another arrangement.
    pub fn choose(&mut self, layout: Arrangement, turn: Turn) {
        self.change(turn, |shape| shape.layout = Some(layout));
    }

    /// Exchange left and right.
    pub fn mirror(&mut self, turn: Turn) {
        self.change(turn, |shape| shape.mirrored = !shape.mirrored);
    }

    /// The share of the main window after one of `count` windows was resized,
    /// if that moves the border between them.
    pub fn resized(
        &self,
        index: usize,
        count: usize,
        (start, now): (Rect, Rect),
        room: &Room,
    ) -> Option<f64> {
        if !matches!(self.layout(room), Arrangement::Main | Arrangement::Spiral) {
            return None;
        }
        let main = *self.slots(count, room).first()?;
        let share = resized_share(room, main, index == 0, start, now)?;
        (share != self.share(room)).then_some(share)
    }

    /// Give the main window another share.
    pub fn set_share(&mut self, share: f64, turn: Turn) {
        self.change(turn, |shape| shape.share = Some(share));
    }

    /// The command that would be undone or done again next.
    pub fn next(&self, way: Way) -> Option<Turn> {
        self.steps.next(way)
    }

    /// What was undone cannot be done again any more, because something else
    /// was done since.
    pub fn forget_undone(&mut self) {
        self.steps.forget_undone();
    }

    /// Undo a command or do it again, if it is next. Returns whether it was.
    pub fn step(&mut self, way: Way, turn: Turn) -> bool {
        let Some(shape) = self.steps.take(way, turn, self.shape.clone()) else {
            return false;
        };
        self.shape = shape;
        true
    }

    fn change(&mut self, turn: Turn, change: impl FnOnce(&mut Shape<W>)) {
        let before = self.shape.clone();
        change(&mut self.shape);
        if self.shape != before {
            self.steps.push(turn, before);
        }
    }
}

/// The share of the main window after it or another window was resized.
fn resized_share(room: &Room, main: Rect, is_main: bool, start: Rect, now: Rect) -> Option<f64> {
    let across = room.area.is_landscape();
    let span = |rect: Rect| {
        if across {
            (rect.x, rect.right())
        } else {
            (rect.y, rect.bottom())
        }
    };
    let length = |rect: Rect| span(rect).1 - span(rect).0;
    let whole = length(room.area) - room.gap;
    let near = |a: f64, b: f64| (a - b).abs() <= TOLERANCE;
    let grown = if is_main {
        length(now) - length(start)
    } else if near(length(start) + length(main), whole) {
        // It takes all the space beside the main window.
        length(start) - length(now)
    } else {
        // Its other borders have nothing to do with the main window.
        let ((main_from, main_to), (from, to)) = (span(main), span(start));
        if near(main_to + room.gap, from) {
            span(now).0 - from
        } else if near(to + room.gap, main_from) {
            to - span(now).1
        } else {
            0.0
        }
    };
    (grown.abs() >= PULLED)
        .then(|| ((length(main) + grown) / whole).clamp(*SHARE.start(), *SHARE.end()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Room = Room {
        area: Rect::new(0.0, 0.0, 1000.0, 800.0),
        gap: 0.0,
        layout: Arrangement::Main,
        share: 0.6,
    };

    fn turns() -> impl FnMut() -> Turn {
        let mut turn = Turn::default();
        move || {
            turn = turn.next();
            turn
        }
    }

    #[test]
    fn hidden_windows_keep_their_place_in_the_order() {
        let (mut tiling, mut turn) = (Tiling::default(), turns());
        assert_eq!(tiling.arrange(&["a", "b", "c"]), ["a", "b", "c"]);
        // The window server lists windows front to back, which must not matter.
        assert_eq!(tiling.arrange(&["c", "a"]), ["a", "c"]);
        let all = ["d", "c", "b", "a"];
        assert_eq!(tiling.arrange(&all), ["a", "b", "c", "d"]);
        tiling.swap(&"a", &"d", turn());
        assert_eq!(tiling.arrange(&all), ["d", "b", "c", "a"]);
        tiling.admit(&"e", &"b", turn());
        tiling.admit(&"a", &"d", turn());
        let all = ["a", "b", "c", "d", "e"];
        assert_eq!(tiling.arrange(&all), ["a", "d", "e", "b", "c"]);
        tiling.retain(|window| *window != "e");
        assert!(!tiling.contains(&"e"));
        // Unknown windows change nothing.
        let before = tiling.next(Way::Back);
        tiling.swap(&"x", &"a", turn());
        assert_eq!(tiling.arrange(&["a", "d"]), ["a", "d"]);
        assert_eq!(tiling.next(Way::Back), before);
    }

    #[test]
    fn every_decision_can_be_undone() {
        type Change = fn(&mut Tiling<&'static str>, Turn);
        let changes: [Change; 5] = [
            |tiling, turn| tiling.admit(&"c", &"a", turn),
            |tiling, turn| tiling.swap(&"a", &"b", turn),
            |tiling, turn| tiling.choose(Arrangement::Rows, turn),
            |tiling, turn| tiling.choose(Arrangement::Main, turn),
            |tiling, turn| tiling.mirror(turn),
        ];
        let (mut tiling, mut turn) = (Tiling::default(), turns());
        tiling.arrange(&["a", "b"]);
        let mut looks = vec![tiling.shape.clone()];
        for change in changes {
            change(&mut tiling, turn());
            looks.push(tiling.shape.clone());
        }
        for way in [Way::Back, Way::Forth] {
            looks.reverse();
            for look in &looks[1..] {
                let next = tiling.next(way).unwrap();
                // Another command has to wait for its turn.
                assert!(!tiling.step(way, next.next()));
                assert!(tiling.step(way, next));
                assert_eq!(tiling.shape, *look);
            }
            assert_eq!(tiling.next(way), None);
        }
        // The same choice again is no step.
        let before = tiling.next(Way::Back);
        tiling.choose(Arrangement::Main, turn());
        assert_eq!(tiling.next(Way::Back), before);
    }

    #[test]
    fn closed_windows_do_not_return_with_an_older_order() {
        let (mut tiling, mut turn) = (Tiling::default(), turns());
        tiling.arrange(&["a", "b", "c"]);
        tiling.swap(&"a", &"c", turn());
        tiling.retain(|window| *window != "a");
        // A window that opened later comes last.
        tiling.arrange(&["b", "c", "d"]);
        let last = tiling.next(Way::Back).unwrap();
        assert!(tiling.step(Way::Back, last));
        assert!(!tiling.contains(&"a"));
        assert_eq!(tiling.arrange(&["d", "c", "b"]), ["b", "c", "d"]);
    }

    #[test]
    fn a_mirrored_display_has_its_main_window_on_the_right() {
        let mut tiling = Tiling::<&str>::default();
        tiling.mirror(Turn::default());
        assert_eq!(
            tiling.slots(2, &ROOM),
            [
                Rect::new(400.0, 0.0, 600.0, 800.0),
                Rect::new(0.0, 0.0, 400.0, 800.0)
            ]
        );
    }

    /// The share after one of some windows was resized.
    fn share(room: Room, mirrored: bool, index: usize, count: usize, now: Rect) -> Option<f64> {
        let mut tiling = Tiling::<&str>::default();
        if mirrored {
            tiling.mirror(Turn::default());
        }
        let start = tiling.slots(count, &room)[index];
        tiling.resized(index, count, (start, now), &room)
    }

    #[test]
    fn resizing_changes_the_share_of_the_main_window() {
        let wider = Rect::new(0.0, 0.0, 700.0, 800.0);
        assert_eq!(share(ROOM, false, 0, 3, wider), Some(0.7));
        // The stack beside it grows to the left.
        let grown = Rect::new(500.0, 0.0, 500.0, 400.0);
        assert_eq!(share(ROOM, false, 1, 3, grown), Some(0.5));
        // Changing the height changes no share, and columns have none.
        let lower = Rect::new(0.0, 0.0, 600.0, 500.0);
        assert_eq!(share(ROOM, false, 0, 3, lower), None);
        let columns = Room {
            layout: Arrangement::Columns,
            ..ROOM
        };
        assert_eq!(share(columns, false, 0, 3, wider), None);
        // Something always remains for the others.
        assert_eq!(share(ROOM, false, 0, 3, ROOM.area), Some(0.85));
        // On the other side everything is the other way round.
        let stack = Rect::new(0.0, 0.0, 500.0, 400.0);
        assert_eq!(share(ROOM, true, 1, 3, stack), Some(0.5));
    }

    #[test]
    fn the_border_ends_up_where_it_was_dropped() {
        let room = Room { gap: 20.0, ..ROOM };
        let dropped = Rect::new(0.0, 0.0, 700.0, 800.0);
        let share = share(room, false, 0, 2, dropped).unwrap();
        let mut tiling = Tiling::<&str>::default();
        tiling.set_share(share, Turn::default());
        assert_eq!(tiling.slots(2, &room)[0], dropped);
        // It is there already.
        assert_eq!(tiling.resized(0, 2, (dropped, dropped), &room), None);
    }

    #[test]
    fn only_the_border_of_the_main_window_counts_in_a_spiral() {
        let room = Room {
            layout: Arrangement::Spiral,
            share: 0.5,
            ..ROOM
        };
        // The third window lies at the right end, the fourth beside the main one.
        let slots = Tiling::<&str>::default().slots(4, &room);
        let quarter = |x| Rect::new(x, 400.0, 250.0, 400.0);
        assert_eq!(slots[2..], [quarter(750.0), quarter(500.0)]);
        let third = Rect::new(700.0, 400.0, 300.0, 400.0);
        assert_eq!(share(room, false, 2, 4, third), None);
        let fourth = Rect::new(450.0, 400.0, 300.0, 400.0);
        assert_eq!(share(room, false, 3, 4, fourth), Some(0.45));
    }

    #[test]
    fn portrait_displays_share_their_height() {
        let room = Room {
            area: Rect::new(0.0, 0.0, 800.0, 1000.0),
            ..ROOM
        };
        let lower = Rect::new(0.0, 0.0, 800.0, 400.0);
        assert_eq!(share(room, false, 0, 2, lower), Some(0.4));
    }
}
