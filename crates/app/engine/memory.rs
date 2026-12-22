//! Remembers where windows were for each arrangement of displays, so that
//! they return when a display is connected again.
//!
//! Only window numbers, process numbers and frames are kept, and only in
//! memory. The numbers are meaningless after a restart anyway.

use std::collections::HashMap;

use window_core::{Display, Rect, TOLERANCE};
use window_macos::{Surface, display_bounds, open_surfaces, place_all, surfaces};

use super::several::{Move, changes};
use super::{Later, QUIET, SETTLED, Worker};

/// Arrangements of displays that are remembered.
const ARRANGEMENTS: usize = 8;
/// Windows remembered per arrangement before closed ones are dropped.
const WINDOWS: usize = 512;

/// Window numbers with their process and frame.
type Frames = HashMap<u32, (i32, Rect)>;

/// The memory for every arrangement of displays seen so far.
#[derive(Default)]
pub(super) struct Memory {
    /// The most recent arrangement comes last.
    known: Vec<(String, Frames)>,
    /// Windows that belong elsewhere but are on another Space right now.
    waiting: Frames,
}

impl Memory {
    /// Remember the visible windows. Others, for example on another Space,
    /// stay as they were.
    fn note(&mut self, displays: String, surfaces: &[Surface]) {
        let mut frames = match self.known.iter().position(|(key, _)| *key == displays) {
            Some(index) => self.known.remove(index).1,
            None => Frames::new(),
        };
        if frames.len() > WINDOWS {
            frames.clear();
        }
        frames.extend(
            surfaces
                .iter()
                .map(|surface| (surface.id, (surface.pid, surface.frame))),
        );
        if self.known.len() == ARRANGEMENTS {
            self.known.remove(0);
        }
        self.known.push((displays, frames));
    }

    /// The displays changed. Expect the windows where they were last time.
    fn recall(&mut self, displays: &str) {
        self.waiting = self
            .known
            .iter()
            .find(|(key, _)| key == displays)
            .map(|(_, frames)| frames.clone())
            .unwrap_or_default();
    }

    /// The visible windows that are not where they belong, with the frame they
    /// should get. They are not waited for any longer.
    fn misplaced(&mut self, surfaces: &[Surface]) -> Vec<(Surface, Rect)> {
        surfaces
            .iter()
            .filter_map(|surface| {
                let (pid, frame) = self.waiting.remove(&surface.id)?;
                let moved = pid == surface.pid && !frame.near(surface.frame, TOLERANCE);
                moved.then_some((*surface, frame))
            })
            .collect()
    }
}

/// The windows without those in full screen. They return to the frame they had
/// before, so that is the one to remember.
fn ordinary(mut surfaces: Vec<Surface>, displays: &[Display]) -> Vec<Surface> {
    let is_full = |frame: Rect| {
        displays
            .iter()
            .any(|display| display.frame.near(frame, 0.5))
    };
    surfaces.retain(|surface| !is_full(surface.frame));
    surfaces
}

impl Worker {
    /// Remember the window positions once things have been quiet for a moment.
    pub(super) fn note_soon(&mut self) {
        let pending = self
            .timers
            .iter()
            .any(|(_, later)| matches!(later, Later::Note));
        if !pending && self.shared.get().settings.remember_displays {
            // A window that has to return should not keep the user waiting.
            let is_quiet = self.memory.waiting.is_empty();
            self.later(if is_quiet { QUIET } else { SETTLED }, Later::Note);
        }
    }

    pub(super) fn note(&mut self) {
        let snapshot = self.shared.get();
        if !snapshot.settings.remember_displays {
            return;
        }
        if self.put_back() {
            // Look again when they have arrived.
            self.note_soon();
            return;
        }
        // While displays come and go, windows are not where the user put them.
        let connected = display_bounds();
        let settled = connected.len() == snapshot.displays.len()
            && snapshot
                .displays
                .as_slice()
                .iter()
                .all(|display| connected.contains(&(display.id, display.frame)));
        if settled {
            let displays = snapshot.displays.as_slice();
            let surfaces = ordinary(surfaces(), displays);
            self.memory.note(snapshot.displays.fingerprint(), &surfaces);
        }
    }

    /// Another application came to the front, maybe with windows that were
    /// hidden when the displays changed.
    pub(super) fn activity(&mut self) {
        self.put_back();
        self.note_soon();
    }

    /// The displays changed and have come to rest.
    pub(super) fn displays_changed(&mut self) {
        let snapshot = self.shared.get();
        if snapshot.settings.remember_displays {
            self.memory.recall(&snapshot.displays.fingerprint());
            self.put_back();
        }
        self.refresh_tiles();
        self.note_soon();
    }

    /// Another Space is shown. Its windows may still have to return.
    pub(super) fn space_changed(&mut self) {
        self.put_back();
        self.retile_all_soon();
        self.note_soon();
    }

    /// Return the visible windows that belong elsewhere. Returns whether there
    /// were any.
    fn put_back(&mut self) -> bool {
        if self.memory.waiting.is_empty() {
            return false;
        }
        let snapshot = self.shared.get();
        let misplaced = self.memory.misplaced(&surfaces());
        if misplaced.is_empty() {
            return false;
        }
        let windows = open_surfaces(|pid| {
            self.is_ignored(&snapshot, pid)
                || misplaced.iter().all(|(surface, _)| surface.pid != pid)
        });
        let moves: Vec<Move> = windows
            .into_iter()
            .filter_map(|(surface, window)| {
                let (_, frame) = misplaced.iter().find(|(other, _)| other.id == surface.id)?;
                Some((window, *frame))
            })
            .collect();
        // The history still knows these frames, so nothing has to be recorded.
        let results = place_all(&changes(&moves, &snapshot));
        for ((window, _), result) in moves.iter().zip(results) {
            if let Err(reason) = result {
                self.missed("return a window to its display", window.pid, reason.into());
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Rect = Rect::new(0.0, 0.0, 1280.0, 1400.0);
    const FAR: Rect = Rect::new(2560.0, 0.0, 1280.0, 1400.0);

    fn surface(id: u32, frame: Rect) -> Surface {
        Surface { id, pid: 7, frame }
    }

    #[test]
    fn windows_return_when_their_display_does() {
        let mut memory = Memory::default();
        memory.note("two".into(), &[surface(1, LEFT), surface(2, FAR)]);
        // The second display is gone, and macOS has moved its window.
        memory.recall("one");
        assert!(
            memory
                .misplaced(&[surface(1, LEFT), surface(2, LEFT)])
                .is_empty()
        );
        memory.note("one".into(), &[surface(1, LEFT), surface(2, LEFT)]);
        memory.recall("two");
        let back = memory.misplaced(&[surface(1, LEFT), surface(2, LEFT)]);
        assert_eq!(back, [(surface(2, LEFT), FAR)]);
        // Once is enough.
        assert!(memory.misplaced(&[surface(2, LEFT)]).is_empty());
    }

    #[test]
    fn windows_on_another_space_wait_for_it() {
        let mut memory = Memory::default();
        memory.note("two".into(), &[surface(1, FAR)]);
        // The first window is on another Space now and keeps its frame.
        memory.note("two".into(), &[surface(2, FAR)]);
        memory.recall("two");
        assert_eq!(
            memory.misplaced(&[surface(2, LEFT)]),
            [(surface(2, LEFT), FAR)]
        );
        assert_eq!(
            memory.misplaced(&[surface(1, LEFT)]),
            [(surface(1, LEFT), FAR)]
        );
    }

    #[test]
    fn full_screen_is_no_place_to_return_to() {
        let frame = Rect::new(2560.0, 0.0, 2560.0, 1440.0);
        let display = Display {
            id: 2,
            frame,
            visible: frame.inset(0.0, 30.0, 0.0, 0.0),
        };
        let mut memory = Memory::default();
        let maximized = surface(2, display.visible);
        for surfaces in [[surface(1, FAR), maximized], [surface(1, frame), maximized]] {
            memory.note("two".into(), &ordinary(surfaces.into(), &[display]));
        }
        memory.recall("two");
        let back = memory.misplaced(&[surface(1, LEFT), surface(2, LEFT)]);
        let expected = [(surface(1, LEFT), FAR), (surface(2, LEFT), display.visible)];
        assert_eq!(back, expected);
    }

    #[test]
    fn a_reused_window_number_is_not_trusted() {
        let mut memory = Memory::default();
        memory.note("two".into(), &[surface(1, FAR)]);
        memory.recall("two");
        let stranger = Surface {
            id: 1,
            pid: 8,
            frame: LEFT,
        };
        assert!(memory.misplaced(&[stranger]).is_empty());
    }

    #[test]
    fn only_the_latest_arrangements_are_kept() {
        let mut memory = Memory::default();
        for index in 0..20 {
            memory.note(index.to_string(), &[surface(1, LEFT)]);
        }
        assert_eq!(memory.known.len(), ARRANGEMENTS);
        memory.recall("0");
        assert!(memory.waiting.is_empty());
        memory.recall("19");
        assert_eq!(memory.waiting.len(), 1);
    }
}
