//! Displays that are kept tiled automatically.

use std::collections::HashSet;

use window_core::{
    Arrangement, Display, Placed, Point, Rect, Room, Settings, TOLERANCE, Tiling, Turn, window_at,
};
use window_macos::{Element, Window};

use super::several::{Move, on_display, slot_order};
use super::{Later, SETTLED, SOON, Worker};
use crate::trouble::Trouble;

/// One display that is kept tiled.
pub(super) struct Tiles {
    pub(super) tiling: Tiling<Element>,
    /// The last command from before the display was tiled.
    pub(super) since: Turn,
    /// Where the windows belong right now.
    places: Vec<Tile>,
}

/// The place of one window.
struct Tile {
    window: Element,
    slot: Rect,
    refusal: Refusal,
}

/// Remembers whether a window insists on another size than its slot has.
/// Asking it again and again would only make it flicker.
#[derive(Clone, Copy, Default)]
struct Refusal {
    /// The frame it chose, and how often in a row.
    chosen: Option<(Rect, u8)>,
}

impl Refusal {
    /// New windows may miss the first request, so ask at least this often.
    const PATIENCE: u8 = 2;

    /// Whether the window should be moved to its slot.
    fn calls_for_move(self, slot: Rect, now: Rect) -> bool {
        let settled = self
            .chosen
            .is_some_and(|(frame, times)| times >= Self::PATIENCE && frame.near(now, TOLERANCE));
        !settled && !now.near(slot, TOLERANCE)
    }

    /// The window has this frame after it was asked to fill its slot.
    fn note(&mut self, slot: Rect, now: Rect) {
        self.chosen = match self.chosen {
            _ if now.near(slot, TOLERANCE) => None,
            Some((frame, times)) if frame.near(now, TOLERANCE) => {
                Some((frame, times.saturating_add(1)))
            }
            _ => Some((now, 1)),
        };
    }
}

impl Tiles {
    fn new(since: Turn) -> Self {
        Self {
            tiling: Tiling::default(),
            since,
            places: Vec::new(),
        }
    }

    /// Forget windows that were closed.
    pub(super) fn retain(&mut self, keep: impl Fn(&Element) -> bool) {
        self.places.retain(|tile| keep(&tile.window));
        self.tiling.retain(keep);
    }

    /// The user asked for something else, so every window gets another chance
    /// to take the size of its slot.
    pub(super) fn start_over(&mut self) {
        self.places.clear();
    }

    /// The windows that have a place right now.
    pub(super) fn windows(&self) -> impl Iterator<Item = &Element> {
        self.places.iter().map(|tile| &tile.window)
    }

    fn at(&self, point: Point) -> Option<&Element> {
        window_at(point, &self.frames())
            .and_then(|index| self.places.get(index))
            .map(|tile| &tile.window)
    }

    pub(super) fn holds(&self, window: &Element) -> bool {
        self.places.iter().any(|tile| tile.window == *window)
    }

    fn frames(&self) -> Vec<Rect> {
        self.places.iter().map(|tile| tile.slot).collect()
    }

    /// The windows with their places.
    pub(super) fn slots(&self) -> Vec<(Element, Rect)> {
        let slot = |tile: &Tile| (tile.window.clone(), tile.slot);
        self.places.iter().map(slot).collect()
    }

    /// Give the windows their slots.
    fn assign(&mut self, windows: Vec<Element>, slots: Vec<Rect>) {
        let before = std::mem::take(&mut self.places);
        self.places = windows
            .into_iter()
            .zip(slots)
            .map(|(window, slot)| {
                let known = before
                    .iter()
                    .find(|tile| tile.window == window && tile.slot.near(slot, 0.5));
                Tile {
                    window,
                    slot,
                    refusal: known.map(|tile| tile.refusal).unwrap_or_default(),
                }
            })
            .collect();
    }
}

impl Worker {
    /// The identifier of a display, if it is kept tiled.
    pub(super) fn tiled(&self, display: Option<usize>) -> Option<u32> {
        let snapshot = self.shared.get();
        let id = snapshot.displays.get(display?)?.id;
        snapshot.settings.auto_tile.contains(&id).then_some(id)
    }

    /// Tile every display that asks for it, now and once more after new
    /// windows have settled.
    pub(super) fn retile_all_soon(&mut self) {
        let snapshot = self.shared.get();
        for display in &snapshot.settings.auto_tile {
            self.retile_soon(*display);
        }
    }

    fn retile_soon(&mut self, id: u32) {
        // A burst of changes needs one answer.
        self.timers
            .retain(|(_, later)| !matches!(later, Later::Retile(other) if *other == id));
        self.later(SOON, Later::Retile(id));
        self.later(SETTLED, Later::Retile(id));
    }

    pub(super) fn retile_display(&mut self, display: Option<usize>) {
        if let Some(id) = self.tiled(display) {
            self.retile(id);
        }
    }

    /// The settings changed: start or stop tiling displays.
    pub(super) fn refresh_tiles(&mut self) {
        let snapshot = self.shared.get();
        let mut displays: HashSet<u32> = self.tiles.keys().copied().collect();
        displays.extend(&snapshot.settings.auto_tile);
        for id in displays {
            self.retile(id);
        }
    }

    /// Give every window on a tiled display its place.
    pub(super) fn retile(&mut self, id: u32) {
        let snapshot = self.shared.get();
        let settings = &snapshot.settings;
        let display = snapshot
            .displays
            .position(id)
            .filter(|_| settings.auto_tile.contains(&id));
        let Some((index, target)) =
            display.and_then(|index| Some((index, *snapshot.displays.get(index)?)))
        else {
            for tile in self.tiles.remove(&id).into_iter().flat_map(|it| it.places) {
                if let Some(history) = self.histories.get_mut(&tile.window) {
                    history.untile();
                }
            }
            self.link.set_tiles(id, None);
            return;
        };
        if self.held.is_some() {
            // Never pull windows away under the pointer.
            self.later(SETTLED, Later::Retile(id));
            return;
        }
        let mut windows = on_display(self.arrangeable(&snapshot), &snapshot.displays, index);
        let first_time = !self.tiles.contains_key(&id);
        let since = self.turn;
        let tiles = self.tiles.entry(id).or_insert_with(|| Tiles::new(since));
        windows.retain(|window| {
            if self.floating.contains(&window.element) {
                return false;
            }
            if tiles.tiling.contains(&window.element) || window.element.can_set("AXSize") {
                return true;
            }
            // Windows of a fixed size stay in front of the others.
            self.floating.insert(window.element.clone());
            false
        });
        let room = room(&target, settings);
        let slots = tiles.tiling.slots(windows.len(), &room);
        if first_time {
            // Start from where the windows are.
            let frames: Vec<Rect> = windows.iter().map(|window| window.state.frame).collect();
            let order = slot_order(tiles.tiling.layout(&room), &frames, &slots);
            let mut placed: Vec<(usize, Window)> = order.into_iter().zip(windows).collect();
            placed.sort_by_key(|(slot, _)| *slot);
            windows = placed.into_iter().map(|(_, window)| window).collect();
        }
        let visible: Vec<Element> = windows
            .iter()
            .map(|window| window.element.clone())
            .collect();
        let order = tiles.tiling.arrange(&visible);
        tiles.assign(order, slots);
        self.link.set_tiles(id, Some(tiles.frames()));
        let moves: Vec<Move> = tiles
            .places
            .iter()
            .filter_map(|tile| {
                let window = windows
                    .iter()
                    .find(|window| window.element == tile.window)?;
                tile.refusal
                    .calls_for_move(tile.slot, window.state.frame)
                    .then(|| (window.clone(), tile.slot))
            })
            .collect();
        let frames = if moves.is_empty() {
            Vec::new()
        } else {
            self.move_all(&moves, &snapshot)
        };
        let Some(tiles) = self.tiles.get_mut(&id) else {
            return;
        };
        for ((window, _), frame) in moves.iter().zip(&frames) {
            let tile = tiles
                .places
                .iter_mut()
                .find(|tile| tile.window == window.element);
            if let (Some(tile), Ok(frame)) = (tile, frame) {
                tile.refusal.note(tile.slot, *frame);
            }
        }
        for window in &windows {
            let moved = moves
                .iter()
                .zip(&frames)
                .find(|((other, _), _)| other.element == window.element);
            let before = window.state.frame;
            let now = match moved {
                Some((_, Ok(frame))) => *frame,
                Some((_, Err(_))) => continue,
                None => before,
            };
            let history = self.histories.entry(window.element.clone()).or_default();
            history.tile(before, now, index);
        }
        if !moves.is_empty() {
            self.note_soon();
        }
    }

    /// The tiles of a display, if it is kept tiled.
    fn tiles_on(&mut self, display: usize) -> Option<u32> {
        let id = self.tiled(Some(display))?;
        if !self.tiles.contains_key(&id) {
            // This was decided only a moment ago.
            self.retile(id);
        }
        Some(id)
    }

    /// Use another arrangement on a tiled display. Returns whether the display
    /// is tiled at all.
    pub(super) fn change_tiling(&mut self, display: usize, layout: Arrangement, pid: i32) -> bool {
        let Some(id) = self.tiles_on(display) else {
            return false;
        };
        let turn = self.take_turn_for_all(pid, [Some(display)]);
        // Asking for an arrangement means all windows of the display.
        let snapshot = self.shared.get();
        for window in on_display(self.arrangeable(&snapshot), &snapshot.displays, display) {
            if self.floating.contains(&window.element) && window.element.can_set("AXSize") {
                self.rejoin(&window, turn);
            }
        }
        if let Some(tiles) = self.tiles.get_mut(&id) {
            tiles.tiling.choose(layout, turn);
            tiles.start_over();
        }
        self.retile(id);
        true
    }

    /// Exchange left and right on a tiled display. Returns whether the display
    /// is tiled at all.
    pub(super) fn mirror_tiling(&mut self, display: usize, pid: i32) -> bool {
        let Some(id) = self.tiles_on(display) else {
            return false;
        };
        let turn = self.take_turn_for_all(pid, [Some(display)]);
        if let Some(tiles) = self.tiles.get_mut(&id) {
            tiles.tiling.mirror(turn);
        }
        self.retile(id);
        true
    }

    /// Exchange two windows of the same tiled display.
    pub(super) fn swap_tiles(&mut self, a: &Element, b: &Element, pid: i32) -> bool {
        let found = self
            .tiles
            .iter()
            .find(|(_, tiles)| tiles.holds(a) && tiles.holds(b));
        let Some(id) = found.map(|(id, _)| *id) else {
            return false;
        };
        let display = self.shared.get().displays.position(id);
        let turn = self.take_turn_for_all(pid, [display]);
        if let Some(tiles) = self.tiles.get_mut(&id) {
            tiles.tiling.swap(a, b, turn);
        }
        self.retile(id);
        true
    }

    /// After two windows have exchanged their frames, each of them is a tile if
    /// the other one was.
    pub(super) fn swap_roles(&mut self, a: (&Element, Role), b: (&Element, Role), turn: Turn) {
        for ((window, _), (other, role)) in [(a, b), (b, a)] {
            match role {
                Role::Tile => {
                    self.floating.remove(window);
                    for tiles in self.tiles.values_mut().filter(|tiles| tiles.holds(other)) {
                        tiles.tiling.admit(window, other, turn);
                    }
                }
                Role::Floating => {
                    self.floating.insert(window.clone());
                }
                Role::Free => {
                    self.floating.remove(window);
                }
            }
        }
        self.retile_now();
    }

    /// What the tiling makes of a window.
    pub(super) fn role(&self, window: &Window) -> Role {
        let home = self.shared.get().displays.of_window(window.state.frame);
        match self.tiled(home) {
            Some(id) if self.is_held(id, &window.element) => Role::Tile,
            Some(_) => Role::Floating,
            None => Role::Free,
        }
    }

    /// Put a window back into the tiling it has left. Returns whether it had
    /// left one.
    pub(super) fn call_back(&mut self, window: &Window) -> bool {
        let home = self.shared.get().displays.of_window(window.state.frame);
        let left = self.tiled(home).is_some()
            && self.floating.contains(&window.element)
            // Windows of a fixed size have no place in it.
            && window.element.can_set("AXSize");
        if left {
            let turn = self.take_turn([home]);
            self.rejoin(window, turn);
            self.retile_display(home);
        }
        left
    }

    fn rejoin(&mut self, window: &Window, turn: Turn) {
        self.floating.remove(&window.element);
        self.histories
            .entry(window.element.clone())
            .or_default()
            .rejoin(window.state.frame, turn);
    }

    /// Tile all displays again that are kept tiled.
    pub(super) fn retile_now(&mut self) {
        let displays: Vec<u32> = self.tiles.keys().copied().collect();
        for id in displays {
            self.retile(id);
        }
    }

    /// A command has moved a window from its display to another one, or to
    /// another place on the same. Decide whether it is a tile from now on.
    pub(super) fn sort_tile(
        &mut self,
        window: &Element,
        home: Option<usize>,
        target: usize,
        aim: Aim,
    ) {
        let target = Some(target);
        if self.tiled(target).is_none() {
            self.floating.remove(window);
        } else if aim == Aim::Place {
            self.floating.insert(window.clone());
        } else if home != target {
            self.floating.remove(window);
        }
        self.retile_display(home);
        if home != target {
            self.retile_display(target);
        }
    }

    /// The same for several windows at once.
    pub(super) fn sort_tiles(&mut self, moves: &[Move], aim: Aim) {
        let snapshot = self.shared.get();
        for (window, to) in moves {
            let target = snapshot.displays.of_window(*to);
            if aim == Aim::Place && self.tiled(target).is_some() {
                self.floating.insert(window.element.clone());
            } else {
                self.floating.remove(&window.element);
            }
        }
        self.retile_now();
    }

    /// The user dropped a window somewhere without snapping it.
    pub(super) fn dropped(&mut self, window: &Element, start: Rect, at: Point) {
        if self.floating.contains(window) {
            return;
        }
        let snapshot = self.shared.get();
        let from = snapshot.displays.of_window(start);
        let to = snapshot.displays.nearest(at);
        if let (Some(display), Some(id)) = (to, self.tiled(to)) {
            let place = self.tiles.get(&id).and_then(|tiles| tiles.at(at)).cloned();
            let other = place.filter(|other| other != window);
            let arrives = from != to || !self.is_held(id, window);
            if arrives || other.is_some() {
                let turn = self.take_turn([from, to]);
                if arrives && let Ok(now) = window.frame() {
                    // It becomes a tile here and has to know the way back.
                    let history = self.histories.entry(window.clone()).or_default();
                    history.record(start, Placed::at(now, display), turn);
                }
                if let (Some(tiles), Some(other)) = (self.tiles.get_mut(&id), other) {
                    if arrives {
                        tiles.tiling.admit(window, &other, turn);
                    } else {
                        tiles.tiling.swap(window, &other, turn);
                    }
                }
            }
        }
        self.retile_display(from);
        if from != to {
            self.retile_display(to);
        }
    }

    /// The user resized a window. In arrangements with a main window, its
    /// share follows. Returns whether the window is a tile.
    pub(super) fn resized(&mut self, window: &Element, start: Rect, now: Rect) -> bool {
        let home = self.shared.get().displays.of_window(start);
        let Some(id) = self.tiled(home).filter(|id| self.is_held(*id, window)) else {
            return false;
        };
        self.share(id, window, start, now);
        self.retile(id);
        true
    }

    fn is_held(&self, id: u32, window: &Element) -> bool {
        self.tiles.get(&id).is_some_and(|tiles| tiles.holds(window))
    }

    /// Whether the window has a place in the tiling of its display.
    pub(super) fn is_tile(&self, window: &Window) -> bool {
        let home = self.shared.get().displays.of_window(window.state.frame);
        self.tiled(home)
            .is_some_and(|id| self.is_held(id, &window.element))
    }

    /// A command for resizing moves the border between the tiles.
    pub(super) fn resize_tile(&mut self, window: &Window, now: Rect) -> Result<(), Trouble> {
        let start = window.state.frame;
        let home = self.shared.get().displays.of_window(start);
        let id = self.tiled(home).ok_or(Trouble::MissingDisplay)?;
        if !self.share(id, &window.element, start, now) {
            return Err(Trouble::Unchanged);
        }
        self.retile(id);
        Ok(())
    }

    /// Adjust the share of the main window after one window has changed its
    /// size. Returns whether it is different now.
    fn share(&mut self, id: u32, window: &Element, start: Rect, now: Rect) -> bool {
        let snapshot = self.shared.get();
        let position = snapshot.displays.position(id);
        let display = position.and_then(|index| snapshot.displays.get(index));
        let (Some(display), Some(tiles)) = (display, self.tiles.get(&id)) else {
            return false;
        };
        let count = tiles.places.len();
        let Some(index) = tiles.windows().position(|other| other == window) else {
            return false;
        };
        let room = room(display, &snapshot.settings);
        let resized = tiles.tiling.resized(index, count, (start, now), &room);
        let Some(share) = resized else { return false };
        let turn = self.take_turn([position]);
        if let Some(tiles) = self.tiles.get_mut(&id) {
            tiles.tiling.set_share(share, turn);
        }
        true
    }
}

/// What a command for a window has chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Aim {
    /// A certain place. On a tiled display the window leaves the tiling.
    Place,
    /// Only the display. If it is tiled, the window finds a place there.
    Display,
}

/// What the tiling makes of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    /// It has a place in it.
    Tile,
    /// It has left it.
    Floating,
    /// Its display is not tiled.
    Free,
}

/// The space for windows on a display.
fn room(display: &Display, settings: &Settings) -> Room {
    let gaps = settings.rules.gaps;
    Room {
        area: gaps.area(display.visible),
        gap: f64::from(gaps.inner),
        layout: settings.auto_layout,
        share: f64::from(settings.main_share) / 100.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_insists_on_its_size_is_left_alone() {
        let slot = Rect::new(500.0, 0.0, 500.0, 800.0);
        let wide = Rect::new(300.0, 0.0, 700.0, 800.0);
        let mut refusal = Refusal::default();
        assert!(refusal.calls_for_move(slot, wide));
        // The first answer may come from a window that is still opening.
        refusal.note(slot, wide);
        assert!(refusal.calls_for_move(slot, wide));
        refusal.note(slot, wide);
        assert!(!refusal.calls_for_move(slot, wide));
        // It still has to stay where it was put.
        let elsewhere = Rect::new(100.0, 0.0, 700.0, 800.0);
        assert!(refusal.calls_for_move(slot, elsewhere));
        refusal.note(slot, slot);
        assert!(!refusal.calls_for_move(slot, slot));
        assert!(refusal.calls_for_move(slot, wide));
    }
}
