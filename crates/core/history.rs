//! What happened to one window: where it came from, how to undo, and which
//! action was applied last.

use crate::action::Action;
use crate::geometry::Rect;
use crate::region::Region;

/// Steps kept for going back.
const DEPTH: usize = 32;

/// Frames closer than this count as unmoved. Applications round to their own
/// grid, and the window server reports whole points.
pub const TOLERANCE: f64 = 3.0;

/// The number of a command, in the order they were given. Everything that one
/// command changes carries the same number and is undone together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Turn(u64);

impl Turn {
    /// The number of the next command.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

/// Which way to walk through what happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Undo.
    Back,
    /// Redo.
    Forth,
}

impl Way {
    /// The other way.
    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::Back => Self::Forth,
            Self::Forth => Self::Back,
        }
    }
}

/// States to go back to, and forward again.
#[derive(Clone, Debug)]
pub(crate) struct Steps<T> {
    past: Vec<(Turn, T)>,
    future: Vec<(Turn, T)>,
}

impl<T> Default for Steps<T> {
    fn default() -> Self {
        Self {
            past: Vec::new(),
            future: Vec::new(),
        }
    }
}

impl<T> Steps<T> {
    /// Remember the state from before a command.
    pub(crate) fn push(&mut self, turn: Turn, before: T) {
        if self.past.len() == DEPTH {
            self.past.remove(0);
        }
        self.past.push((turn, before));
        self.future.clear();
    }

    /// The command that would be undone or done again next.
    pub(crate) fn next(&self, way: Way) -> Option<Turn> {
        let ahead = match way {
            Way::Back => &self.past,
            Way::Forth => &self.future,
        };
        ahead.last().map(|(turn, _)| *turn)
    }

    /// What was undone cannot be done again any more.
    pub(crate) fn forget_undone(&mut self) {
        self.future.clear();
    }

    /// Leave the present state behind for the one before or after a command,
    /// if that command is next.
    pub(crate) fn take(&mut self, way: Way, turn: Turn, now: T) -> Option<T> {
        let (from, to) = match way {
            Way::Back => (&mut self.past, &mut self.future),
            Way::Forth => (&mut self.future, &mut self.past),
        };
        let (_, state) = from.pop_if(|(next, _)| *next == turn)?;
        to.push((turn, now));
        Some(state)
    }

    /// Apply a change to every state that is remembered.
    pub(crate) fn each(&mut self, change: impl FnMut(&mut T)) {
        let all = self.past.iter_mut().chain(&mut self.future);
        all.map(|(_, state)| state).for_each(change);
    }
}

/// The most recent placement of a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// The action whose place the window took.
    pub action: Option<Action>,
    /// The region it fills, if the action used one.
    pub region: Option<Region>,
    /// How many times the action was repeated.
    pub step: u16,
    /// Position of the display in the display order.
    pub display: usize,
    /// The frame the window really ended up with.
    pub frame: Rect,
    /// Whether this is its place on a display that is kept tiled.
    pub tiled: bool,
}

impl Placed {
    /// A place that no action stands for.
    pub const fn at(frame: Rect, display: usize) -> Self {
        Self {
            action: None,
            region: None,
            step: 0,
            display,
            frame,
            tiled: false,
        }
    }
}

/// Everything needed to go back to one point in time.
#[derive(Clone, Copy, Debug)]
struct State {
    frame: Rect,
    placed: Option<Placed>,
    original: Option<Rect>,
}

/// The history of one window.
#[derive(Clone, Debug, Default)]
pub struct History {
    original: Option<Rect>,
    placed: Option<Placed>,
    steps: Steps<State>,
}

impl History {
    /// The last placement, as long as the window still sits there.
    pub fn placed(&self, current: Rect) -> Option<Placed> {
        self.placed
            .filter(|placed| placed.frame.near(current, TOLERANCE))
    }

    /// The frame from before the first placement, if the window was not moved
    /// by hand since.
    pub fn original(&self, current: Rect) -> Option<Rect> {
        self.placed(current).and(self.original)
    }

    /// Record a placement that moved the window from `before`.
    pub fn record(&mut self, before: Rect, placed: Placed, turn: Turn) {
        let state = self.state(before);
        if state.placed.is_none() {
            // This is where it all begins, maybe again after the user has
            // moved the window by hand.
            self.original = Some(before);
        }
        // Leaving a tiling counts even if the window does not move.
        let was_tiled = state.placed.is_some_and(|placed| placed.tiled);
        if was_tiled != placed.tiled || !before.near(placed.frame, 0.5) {
            self.steps.push(turn, state);
        }
        self.placed = Some(placed);
    }

    /// The window has a place on a display that is kept tiled. This is nothing
    /// to undo, because the tiling moves its windows whenever it has to.
    pub fn tile(&mut self, before: Rect, frame: Rect, display: usize) {
        // A tile does not get far when it is moved by hand.
        let was_tiled = self.placed.is_some_and(|placed| placed.tiled);
        if !was_tiled && self.placed(before).is_none() {
            self.original = Some(before);
        }
        self.placed = Some(Placed {
            tiled: true,
            ..Placed::at(frame, display)
        });
    }

    /// The display of the window is not kept tiled any more. The window stays
    /// where it is.
    pub fn untile(&mut self) {
        if let Some(placed) = &mut self.placed {
            placed.tiled = false;
        }
    }

    /// A command puts the window back into the tiling. Remember where it was.
    pub fn rejoin(&mut self, current: Rect, turn: Turn) {
        let state = self.state(current);
        self.steps.push(turn, state);
    }

    /// Correct the last frame after an application settled on another size.
    pub fn settle(&mut self, frame: Rect) {
        if let Some(placed) = &mut self.placed {
            placed.frame = frame;
        }
    }

    /// The window was resized together with its neighbours. It stays in place,
    /// but no longer fills the region of an action.
    pub fn resize(&mut self, frame: Rect) {
        if let Some(placed) = &mut self.placed {
            *placed = Placed::at(frame, placed.display);
        }
    }

    /// Return to the original frame. This can be undone like any placement.
    pub fn restore(&mut self, current: Rect, turn: Turn) -> Option<Rect> {
        let original = self.original(current)?;
        self.steps.push(turn, self.state(current));
        self.placed = None;
        self.original = None;
        Some(original)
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

    /// Undo a command or do it again, if it is next. Returns the frame the
    /// window should get. If it does not take it, going the opposite way from
    /// that frame leaves everything as it was.
    pub fn step(&mut self, way: Way, turn: Turn, current: Rect) -> Option<Rect> {
        let state = self.steps.take(way, turn, self.state(current))?;
        self.placed = state.placed;
        self.original = state.original;
        Some(state.frame)
    }

    fn state(&self, current: Rect) -> State {
        State {
            frame: current,
            placed: self.placed(current),
            original: self.original(current),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: Rect = Rect::new(300.0, 200.0, 800.0, 600.0);
    const LEFT: Rect = Rect::new(0.0, 0.0, 1280.0, 1400.0);
    const RIGHT: Rect = Rect::new(1280.0, 0.0, 1280.0, 1400.0);

    fn placed(action: Action, frame: Rect) -> Placed {
        Placed {
            action: Some(action),
            ..Placed::at(frame, 0)
        }
    }

    /// A window with its history and the number of the last command.
    #[derive(Default)]
    struct Bench {
        history: History,
        turn: Turn,
    }

    impl Bench {
        fn turn(&mut self) -> Turn {
            self.turn = self.turn.next();
            self.turn
        }

        fn record(&mut self, before: Rect, placed: Placed) {
            let turn = self.turn();
            self.history.record(before, placed, turn);
        }

        fn restore(&mut self, current: Rect) -> Option<Rect> {
            let turn = self.turn();
            self.history.restore(current, turn)
        }

        fn walk(&mut self, way: Way, current: Rect) -> Option<Rect> {
            let turn = self.history.next(way)?;
            self.history.step(way, turn, current)
        }

        fn undo(&mut self, current: Rect) -> Option<Rect> {
            self.walk(Way::Back, current)
        }

        fn redo(&mut self, current: Rect) -> Option<Rect> {
            self.walk(Way::Forth, current)
        }
    }

    #[test]
    fn restore_returns_to_the_frame_before_the_first_action() {
        let mut bench = Bench::default();
        bench.record(FREE, placed(Action::LeftHalf, LEFT));
        bench.record(LEFT, placed(Action::RightHalf, RIGHT));
        assert_eq!(bench.restore(RIGHT), Some(FREE));
        assert_eq!(bench.restore(FREE), None);
        // Restoring is itself undoable.
        assert_eq!(bench.undo(FREE), Some(RIGHT));
    }

    #[test]
    fn moving_by_hand_starts_a_new_original() {
        let mut bench = Bench::default();
        bench.record(FREE, placed(Action::LeftHalf, LEFT));
        let dragged = Rect::new(500.0, 300.0, 900.0, 700.0);
        assert_eq!(bench.history.placed(dragged), None);
        assert_eq!(bench.history.original(dragged), None);
        bench.record(dragged, placed(Action::RightHalf, RIGHT));
        assert_eq!(bench.restore(RIGHT), Some(dragged));
    }

    #[test]
    fn undo_and_redo_walk_the_same_path() {
        let mut bench = Bench::default();
        bench.record(FREE, placed(Action::LeftHalf, LEFT));
        bench.record(LEFT, placed(Action::RightHalf, RIGHT));
        assert_eq!(bench.undo(RIGHT), Some(LEFT));
        assert_eq!(bench.undo(LEFT), Some(FREE));
        assert_eq!(bench.undo(FREE), None);
        assert_eq!(bench.redo(FREE), Some(LEFT));
        assert_eq!(bench.redo(LEFT), Some(RIGHT));
        assert_eq!(bench.redo(RIGHT), None);
        // A new placement drops the redo branch.
        assert_eq!(bench.undo(RIGHT), Some(LEFT));
        bench.record(LEFT, placed(Action::Maximize, FREE));
        assert_eq!(bench.redo(FREE), None);
    }

    #[test]
    fn undo_brings_back_what_was_known_at_that_time() {
        let mut bench = Bench::default();
        bench.record(FREE, placed(Action::LeftHalf, LEFT));
        bench.record(LEFT, placed(Action::RightHalf, RIGHT));
        assert_eq!(bench.undo(RIGHT), Some(LEFT));
        // The left half can still be left for the frame from before it.
        let action = bench.history.placed(LEFT).and_then(|placed| placed.action);
        assert_eq!(action, Some(Action::LeftHalf));
        assert_eq!(bench.history.original(LEFT), Some(FREE));
        assert_eq!(bench.redo(LEFT), Some(RIGHT));
        assert_eq!(bench.history.original(RIGHT), Some(FREE));
    }

    #[test]
    fn a_resized_window_stays_in_place_without_an_action() {
        let mut bench = Bench::default();
        bench.record(FREE, placed(Action::LeftHalf, LEFT));
        let wider = Rect::new(0.0, 0.0, 1500.0, 1400.0);
        bench.history.resize(wider);
        assert_eq!(bench.history.placed(LEFT), None);
        assert_eq!(
            bench.history.placed(wider).map(|placed| placed.action),
            Some(None)
        );
        assert_eq!(bench.history.original(wider), Some(FREE));
        // Without a placement there is nothing to keep.
        let mut untouched = History::default();
        untouched.resize(wider);
        assert_eq!(untouched.placed(wider), None);
    }

    #[test]
    fn small_rounding_differences_do_not_count_as_moves() {
        let mut bench = Bench::default();
        bench.record(FREE, placed(Action::LeftHalf, LEFT));
        let rounded = Rect::new(1.0, 0.0, 1278.0, 1398.0);
        assert!(bench.history.placed(rounded).is_some());
        assert_eq!(bench.history.original(rounded), Some(FREE));
    }

    #[test]
    fn places_in_a_tiling_are_no_steps() {
        let mut bench = Bench::default();
        bench.history.tile(FREE, LEFT, 0);
        bench.history.tile(LEFT, RIGHT, 0);
        assert_eq!(bench.undo(RIGHT), None);
        assert_eq!(bench.history.placed(RIGHT).map(|at| at.tiled), Some(true));
        assert_eq!(bench.history.original(RIGHT), Some(FREE));
        // Leaving the tiling is a step, even if the window does not move.
        bench.record(RIGHT, placed(Action::RightHalf, RIGHT));
        assert_eq!(bench.history.placed(RIGHT).map(|at| at.tiled), Some(false));
        assert_eq!(bench.undo(RIGHT), Some(RIGHT));
        assert_eq!(bench.history.placed(RIGHT).map(|at| at.tiled), Some(true));
        // The tiling may move the window before that is done again.
        bench.history.tile(RIGHT, LEFT, 0);
        assert_eq!(bench.redo(LEFT), Some(RIGHT));
        assert_eq!(
            bench.history.placed(RIGHT).and_then(|at| at.action),
            Some(Action::RightHalf)
        );
    }

    #[test]
    fn returning_to_a_tiling_can_be_undone() {
        let mut bench = Bench::default();
        bench.history.tile(FREE, LEFT, 0);
        bench.record(LEFT, placed(Action::RightHalf, RIGHT));
        let turn = bench.turn();
        bench.history.rejoin(RIGHT, turn);
        bench.history.tile(RIGHT, LEFT, 0);
        assert_eq!(bench.undo(LEFT), Some(RIGHT));
        assert_eq!(bench.history.placed(RIGHT).map(|at| at.tiled), Some(false));
        assert_eq!(bench.undo(RIGHT), Some(LEFT));
        assert_eq!(bench.history.placed(LEFT).map(|at| at.tiled), Some(true));
    }

    #[test]
    fn commands_are_undone_in_their_order() {
        let mut bench = Bench::default();
        bench.record(FREE, placed(Action::LeftHalf, LEFT));
        let first = bench.turn;
        bench.record(LEFT, placed(Action::RightHalf, RIGHT));
        let second = bench.turn;
        assert!(first < second);
        assert_eq!(bench.history.next(Way::Back), Some(second));
        assert_eq!(bench.history.step(Way::Back, first, RIGHT), None);
        assert_eq!(bench.history.step(Way::Back, second, RIGHT), Some(LEFT));
        assert_eq!(bench.history.next(Way::Back), Some(first));
        assert_eq!(bench.history.next(Way::Forth), Some(second));
    }

    #[test]
    fn a_step_can_be_taken_back() {
        let mut bench = Bench::default();
        bench.record(FREE, placed(Action::LeftHalf, LEFT));
        bench.record(LEFT, placed(Action::RightHalf, RIGHT));
        bench.record(RIGHT, placed(Action::Maximize, FREE));
        assert_eq!(bench.undo(FREE), Some(RIGHT));
        for way in [Way::Back, Way::Forth] {
            let before = format!("{:?}", bench.history);
            let turn = bench.history.next(way).unwrap();
            let frame = bench.history.step(way, turn, RIGHT).unwrap();
            assert_ne!(format!("{:?}", bench.history), before);
            // The window has not taken this frame.
            let back = bench.history.step(way.opposite(), turn, frame);
            assert_eq!(back, Some(RIGHT));
            assert_eq!(format!("{:?}", bench.history), before);
        }
    }

    #[test]
    fn a_new_command_ends_what_could_be_done_again() {
        let mut bench = Bench::default();
        bench.record(FREE, placed(Action::LeftHalf, LEFT));
        assert_eq!(bench.undo(LEFT), Some(FREE));
        // Another window on a tiled display has changed the tiling.
        bench.history.forget_undone();
        assert_eq!(bench.redo(FREE), None);
    }

    #[test]
    fn a_tile_remembers_where_it_was_before_the_tiling() {
        let mut history = History::default();
        history.tile(FREE, LEFT, 0);
        // It returns to its place after it was dragged or resized.
        let dragged = Rect::new(500.0, 300.0, 1280.0, 1400.0);
        history.tile(dragged, LEFT, 0);
        assert_eq!(history.original(LEFT), Some(FREE));
        // Once the display is not tiled any more, it can stay there.
        history.untile();
        assert_eq!(history.original(LEFT), Some(FREE));
        history.tile(dragged, LEFT, 0);
        assert_eq!(history.original(LEFT), Some(dragged));
    }

    #[test]
    fn the_undo_stack_is_bounded() {
        let mut bench = Bench::default();
        let mut current = FREE;
        for index in 0..100 {
            let next = Rect::new(f64::from(index) * 10.0, 0.0, 400.0, 400.0);
            bench.record(current, placed(Action::Center, next));
            current = next;
        }
        assert_eq!(bench.history.steps.past.len(), DEPTH);
    }
}
