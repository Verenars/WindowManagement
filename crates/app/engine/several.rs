//! Commands that involve several windows.

use window_core::{
    Action, AppWindow, Arrangement, Direction, Displays, Layout, Placed, Rect, Subject, Turn,
    arrange, assign, mirrored, neighbour, plan, transfer,
};
use window_macos::{
    AxFailure, Change, Window, focused_window, open_windows, place_all, pointer_location,
};

use super::single::{any_moved, change};
use super::tiles::Aim;
use super::{Asked, Report, Worker};
use crate::shared::Snapshot;
use crate::trouble::{Reply, Trouble};

/// Windows this close to each other are stacked.
const STACKED: f64 = 12.0;
/// Commands for several windows that are remembered.
const COMMANDS: usize = 32;

/// A window and the frame it should get.
pub(super) type Move = (Window, Rect);

impl Worker {
    /// The windows that can be arranged, front to back. Our own windows are
    /// left out, because the user is working with them.
    pub(super) fn arrangeable(&self, snapshot: &Snapshot) -> Vec<Window> {
        let own = i32::try_from(std::process::id()).unwrap_or(0);
        open_windows(|pid| pid == own || self.is_ignored(snapshot, pid))
    }

    /// The display a command for several windows applies to.
    fn active_display(&self, snapshot: &Snapshot, pid: i32) -> Result<usize, Trouble> {
        let displays = &snapshot.displays;
        match focused_window(pid) {
            Ok(window) => displays.of_window(window.state.frame),
            Err(_) => displays.nearest(pointer_location()),
        }
        .ok_or(Trouble::MissingDisplay)
    }

    /// The number for a command that has changed something on some displays.
    /// What was undone there before cannot be done again after that.
    pub(super) fn take_turn(&mut self, displays: impl IntoIterator<Item = Option<usize>>) -> Turn {
        self.asked.retain(|asked| !asked.undone);
        for display in displays {
            let Some(tiles) = self.tiled(display).and_then(|id| self.tiles.get_mut(&id)) else {
                // The histories of the windows see to it themselves.
                continue;
            };
            tiles.tiling.forget_undone();
            for window in tiles.windows() {
                if let Some(history) = self.histories.get_mut(window) {
                    history.forget_undone();
                }
            }
        }
        self.turn = self.turn.next();
        self.turn
    }

    /// The same for a command that concerns several windows. It can be undone
    /// while the same application is in front, even if the front window itself
    /// stayed as it was.
    pub(super) fn take_turn_for_all(
        &mut self,
        pid: i32,
        displays: impl IntoIterator<Item = Option<usize>>,
    ) -> Turn {
        let turn = self.take_turn(displays);
        if self.asked.len() == COMMANDS {
            self.asked.remove(0);
        }
        self.asked.push(Asked {
            turn,
            pid,
            undone: false,
        });
        turn
    }

    /// Move windows at the same time and remember it as one command. Fails if
    /// none of them moved.
    fn place_together(&mut self, moves: &[Move], pid: i32) -> Result<Turn, Trouble> {
        let snapshot = self.shared.get();
        let displays = &snapshot.displays;
        let frames = self.move_all(moves, &snapshot);
        any_moved(&frames)?;
        let touched = moves
            .iter()
            .flat_map(|(window, to)| [window.state.frame, *to])
            .map(|frame| displays.of_window(frame));
        let turn = self.take_turn_for_all(pid, touched);
        for ((window, _), frame) in moves.iter().zip(frames) {
            let Ok(frame) = frame else { continue };
            let display = displays.of_window(frame).unwrap_or(0);
            self.histories
                .entry(window.element.clone())
                .or_default()
                .record(window.state.frame, Placed::at(frame, display), turn);
        }
        self.note_soon();
        Ok(turn)
    }

    /// Move windows at the same time. Returns the frames they have then.
    pub(super) fn move_all(
        &self,
        moves: &[Move],
        snapshot: &Snapshot,
    ) -> Vec<Result<Rect, AxFailure>> {
        let frames = place_all(&changes(moves, snapshot));
        for ((window, _), frame) in moves.iter().zip(&frames) {
            if let Err(reason) = *frame {
                self.missed("move one of several windows", window.pid, reason.into());
            }
        }
        frames
    }

    /// Arrange the windows of the active display.
    pub(super) fn arrange(
        &mut self,
        layout: Arrangement,
        app_only: bool,
        pid: i32,
    ) -> Result<(), Trouble> {
        let snapshot = self.shared.get();
        let display = self.active_display(&snapshot, pid)?;
        if !app_only && self.change_tiling(display, layout, pid) {
            return Ok(());
        }
        let area = snapshot
            .displays
            .get(display)
            .ok_or(Trouble::MissingDisplay)?;
        let gaps = snapshot.settings.rules.gaps;
        let mut windows = self.arrangeable(&snapshot);
        windows.retain(|window| {
            snapshot.displays.of_window(window.state.frame) == Some(display)
                && (!app_only || window.pid == pid)
        });
        if windows.is_empty() {
            return Err(Trouble::NoWindow);
        }
        let slots = arrange(
            layout,
            windows.len(),
            gaps.area(area.visible),
            f64::from(gaps.inner),
            f64::from(snapshot.settings.main_share) / 100.0,
        );
        let frames: Vec<Rect> = windows.iter().map(|window| window.state.frame).collect();
        let order = slot_order(layout, &frames, &slots);
        let moves: Vec<Move> = windows
            .into_iter()
            .zip(order)
            .filter_map(|(window, slot)| Some((window, *slots.get(slot)?)))
            .collect();
        self.place_together(&moves, pid)?;
        self.sort_tiles(&moves, Aim::Place);
        Ok(())
    }

    /// Mirror the windows of the active display left to right.
    pub(super) fn mirror(&mut self, pid: i32) -> Result<(), Trouble> {
        let snapshot = self.shared.get();
        let display = self.active_display(&snapshot, pid)?;
        if self.mirror_tiling(display, pid) {
            return Ok(());
        }
        let target = snapshot
            .displays
            .get(display)
            .ok_or(Trouble::MissingDisplay)?;
        let area = snapshot.settings.rules.gaps.area(target.visible);
        let moves: Vec<Move> = self
            .arrangeable(&snapshot)
            .into_iter()
            .filter(|window| snapshot.displays.of_window(window.state.frame) == Some(display))
            .map(|window| {
                let frame = mirrored(window.state.frame, area);
                (window, frame)
            })
            .collect();
        if moves.is_empty() {
            return Err(Trouble::NoWindow);
        }
        self.place_together(&moves, pid)?;
        Ok(())
    }

    /// Bring the windows of the other displays to the active one.
    pub(super) fn gather(&mut self, pid: i32) -> Result<(), Trouble> {
        let snapshot = self.shared.get();
        let display = self.active_display(&snapshot, pid)?;
        let moves: Vec<Move> = self
            .arrangeable(&snapshot)
            .into_iter()
            .filter(|window| snapshot.displays.of_window(window.state.frame) != Some(display))
            .filter_map(|window| {
                let frame = self.carried_over(&window, display, &snapshot)?;
                Some((window, frame))
            })
            .collect();
        if moves.is_empty() {
            return Err(Trouble::NoWindow);
        }
        self.place_together(&moves, pid)?;
        self.sort_tiles(&moves, Aim::Display);
        Ok(())
    }

    /// The frame a window gets when it is sent to another display.
    fn carried_over(&self, window: &Window, display: usize, snapshot: &Snapshot) -> Option<Rect> {
        let frame = window.state.frame;
        let displays = &snapshot.displays;
        let history = self.histories.get(&window.element);
        let planned = Action::for_display(display).and_then(|action| {
            let subject = Subject {
                window: frame,
                placed: history.and_then(|history| history.placed(frame)),
                original: None,
                displays,
                zones: &snapshot.settings.zones,
            };
            plan(action, subject, &snapshot.settings.rules).ok()
        });
        planned.map(|plan| plan.frame).or_else(|| {
            let from = displays.get(displays.of_window(frame)?)?.visible;
            let to = displays.get(display)?.visible;
            Some(transfer(frame, from, to, 4.0).rounded())
        })
    }

    /// The front window and all others.
    fn with_others(&self, pid: i32) -> Result<(Window, Vec<Window>), Trouble> {
        let current = self.target(pid)?;
        let snapshot = self.shared.get();
        let mut others = self.arrangeable(&snapshot);
        others.retain(|window| window.element != current.element);
        Ok((current, others))
    }

    /// Focus the nearest window in a direction.
    pub(super) fn focus(&mut self, direction: Direction, pid: i32) -> Result<(), Trouble> {
        let (current, others) = self.with_others(pid)?;
        let found = beside(&current, &others, direction).ok_or(Trouble::NothingThere)?;
        Ok(found.focus()?)
    }

    /// Focus the next window that lies in the same place. The rearmost one
    /// comes forward, so repeating this visits all of them.
    pub(super) fn focus_stack(&mut self, pid: i32) -> Result<(), Trouble> {
        let (current, others) = self.with_others(pid)?;
        let next = others
            .iter()
            .rfind(|window| window.state.frame.near(current.state.frame, STACKED))
            .ok_or(Trouble::NothingThere)?;
        Ok(next.focus()?)
    }

    /// Exchange places with the nearest window in a direction.
    pub(super) fn swap(&mut self, direction: Direction, pid: i32) -> Result<(), Trouble> {
        let (current, others) = self.with_others(pid)?;
        let other = beside(&current, &others, direction)
            .ok_or(Trouble::NothingThere)?
            .clone();
        if self.swap_tiles(&current.element, &other.element, pid) {
            return Ok(());
        }
        let roles = (self.role(&current), self.role(&other));
        let (a, b) = (current.state.frame, other.state.frame);
        let (one, two) = (current.element.clone(), other.element.clone());
        let turn = self.place_together(&[(current, b), (other, a)], pid)?;
        self.swap_roles((&one, roles.0), (&two, roles.1), turn);
        Ok(())
    }

    /// Put the open windows where a saved layout wants them.
    pub(super) fn apply_layout(&mut self, index: usize, pid: i32) -> Result<(), Trouble> {
        let snapshot = self.shared.get();
        let layout = snapshot
            .settings
            .layouts
            .get(index)
            .ok_or(Trouble::MissingLayout)?;
        let windows = self.arrangeable(&snapshot);
        let moves: Vec<Move> = layout
            .frames(&self.described(&windows), &snapshot.displays)
            .into_iter()
            .filter_map(|(index, frame)| Some((windows.get(index)?.clone(), frame)))
            .collect();
        if moves.is_empty() {
            return Err(Trouble::NothingInLayout);
        }
        self.place_together(&moves, pid)?;
        self.sort_tiles(&moves, Aim::Place);
        Ok(())
    }

    /// Remember where the open windows are.
    pub(super) fn capture(&mut self, name: &str, over: Option<usize>, reply: Option<Reply>) {
        let snapshot = self.shared.get();
        let windows = self.arrangeable(&snapshot);
        let layout = Layout::capture(name, &self.described(&windows), &snapshot.displays);
        if layout.slots.is_empty() {
            self.answer(Err(Trouble::NoWindow), reply);
        } else {
            (self.report)(Report::Captured {
                layout,
                over,
                reply,
            });
        }
    }

    fn described(&self, windows: &[Window]) -> Vec<AppWindow> {
        windows
            .iter()
            .map(|window| AppWindow {
                app: self.app_id(window.pid).to_string(),
                frame: window.state.frame,
            })
            .collect()
    }
}

/// What has to happen for several windows to get their frames.
pub(super) fn changes(moves: &[Move], snapshot: &Snapshot) -> Vec<Change> {
    moves
        .iter()
        .map(|(window, to)| {
            let (app, element) = (window.app.clone(), window.element.clone());
            change(app, element, window.state.frame, *to, snapshot)
        })
        .collect()
}

fn beside<'a>(from: &Window, others: &'a [Window], direction: Direction) -> Option<&'a Window> {
    let frames: Vec<Rect> = others.iter().map(|window| window.state.frame).collect();
    others.get(neighbour(from.state.frame, &frames, direction)?)
}

/// Which slot each window gets. Windows are listed front to back.
pub(super) fn slot_order(layout: Arrangement, windows: &[Rect], slots: &[Rect]) -> Vec<usize> {
    match layout {
        // Later slots cover earlier ones, so the front window comes last.
        Arrangement::Cascade => (0..windows.len()).rev().collect(),
        // The front window becomes the main one.
        Arrangement::Main | Arrangement::Spiral => {
            let rest = assign(
                windows.get(1..).unwrap_or_default(),
                slots.get(1..).unwrap_or_default(),
            );
            std::iter::once(0)
                .chain(rest.into_iter().map(|slot| slot + 1))
                .take(windows.len())
                .collect()
        }
        _ => assign(windows, slots),
    }
}

/// The windows on one display.
pub(super) fn on_display(windows: Vec<Window>, displays: &Displays, index: usize) -> Vec<Window> {
    windows
        .into_iter()
        .filter(|window| displays.of_window(window.state.frame) == Some(index))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(0.0, 0.0, 1200.0, 900.0);

    #[test]
    fn the_front_window_becomes_the_main_one() {
        let slots = arrange(Arrangement::Main, 3, AREA, 0.0, 0.5);
        // The front window is at the bottom right, the others are above it.
        let windows = [
            Rect::new(800.0, 700.0, 300.0, 200.0),
            Rect::new(800.0, 500.0, 300.0, 200.0),
            Rect::new(800.0, 0.0, 300.0, 200.0),
        ];
        assert_eq!(slot_order(Arrangement::Main, &windows, &slots), [0, 2, 1]);
        assert_eq!(slot_order(Arrangement::Main, &windows[..1], &slots), [0]);
        assert_eq!(slot_order(Arrangement::Main, &[], &slots), [0usize; 0]);
    }

    #[test]
    fn a_cascade_ends_with_the_front_window() {
        let windows = [AREA; 3];
        let slots = arrange(Arrangement::Cascade, 3, AREA, 0.0, 0.5);
        assert_eq!(
            slot_order(Arrangement::Cascade, &windows, &slots),
            [2, 1, 0]
        );
    }

    #[test]
    fn a_grid_keeps_windows_near_their_place() {
        let slots = arrange(Arrangement::Columns, 2, AREA, 0.0, 0.5);
        let windows = [
            Rect::new(700.0, 100.0, 400.0, 400.0),
            Rect::new(100.0, 100.0, 400.0, 400.0),
        ];
        assert_eq!(slot_order(Arrangement::Columns, &windows, &slots), [1, 0]);
    }
}
