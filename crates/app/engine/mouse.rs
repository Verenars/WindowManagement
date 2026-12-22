//! Windows the user moves or resizes with the mouse.

use std::time::Duration;

use window_core::{
    Action, Assist, Follow, Linked, Plan, Point, Rect, Target, follow_resize, released,
};
use window_macos::{Surface, Window, nudge, open_windows, place, place_all, surface, window_of};

use super::several::on_display;
use super::single::{Verify, change, leaves_space, placement};
use super::tiles::Aim;
use super::{Later, Report, Worker};
use crate::shared::Snapshot;

/// How a window follows the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hold {
    /// The system moves it by its title bar.
    Moving,
    /// Its application resizes it at a border.
    Resizing,
    /// We move it, because the user holds the keys for that.
    Carrying,
    /// We resize it, because the user holds the keys for that.
    Stretching,
}

/// A window under the pointer when the mouse button went down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grab {
    /// Number of the drag.
    pub(crate) serial: u32,
    /// The window at that moment.
    pub(crate) surface: Surface,
    /// Where the button went down.
    pub(crate) at: Point,
    /// What happens to the window.
    pub(crate) hold: Hold,
}

impl Grab {
    /// Where the grabbed spot is once the window has come this far.
    fn spot(&self, now: Rect) -> Point {
        let start = self.surface.frame;
        Point::new(now.x + self.at.x - start.x, now.y + self.at.y - start.y)
    }
}

/// News from the pointer thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mouse {
    /// A window started to follow the pointer.
    Grab(Grab),
    /// The pointer moved. Its position waits in the [`Link`](crate::drag::Link).
    Follow,
    /// The button went up.
    Release {
        serial: u32,
        at: Point,
        target: Option<Target>,
    },
    /// The user pressed Escape.
    Cancel { serial: u32 },
}

/// The window the user is holding.
pub(super) struct Held {
    grab: Grab,
    window: Window,
    /// The frame when the button went down.
    start: Rect,
    /// The frame the pointer movement is added to, and where that began.
    base: Rect,
    origin: Point,
    /// The last frame we know of.
    now: Rect,
    neighbours: Vec<Neighbour>,
    /// Windows no further apart than this share a border.
    reach: f64,
    /// The user pressed Escape, so the window goes nowhere.
    cancelled: bool,
}

/// A window that may share a border with the one being resized.
struct Neighbour {
    window: Window,
    /// Its frame when the button went down, and the size it needs.
    linked: Linked,
    now: Rect,
}

impl Neighbour {
    fn new(window: Window) -> Self {
        let frame = window.state.frame;
        Self {
            window,
            linked: Linked {
                frame,
                smallest: SMALLEST,
            },
            now: frame,
        }
    }
}

impl Held {
    /// What becomes of all windows if this one gets a frame.
    fn led_to(&self, frame: Rect) -> Follow {
        let others: Vec<Linked> = self.neighbours.iter().map(|other| other.linked).collect();
        follow_resize(self.start, frame, &others, self.reach)
    }

    /// Let the neighbours follow while the button is down.
    fn lead(&mut self, follow: &Follow) {
        for (index, other) in self.neighbours.iter_mut().enumerate() {
            let to = follow.of(index).unwrap_or(other.linked.frame);
            if nudge(&other.window.element, other.now, to).is_ok() {
                other.now = to;
            }
        }
    }

    /// Put the neighbours exactly where they belong. Returns whether one of
    /// them turned out to need more room.
    fn settle(&mut self, follow: &Follow, snapshot: &Snapshot) -> bool {
        let (mut moved, mut changes) = (Vec::new(), Vec::new());
        for (index, other) in self.neighbours.iter_mut().enumerate() {
            let planned = follow.of(index);
            if planned.is_none() && other.now == other.linked.frame {
                continue;
            }
            let to = planned.unwrap_or(other.linked.frame);
            let window = &other.window;
            let from = window.element.frame().unwrap_or(other.now);
            let (app, element) = (window.app.clone(), window.element.clone());
            changes.push(change(app, element, from, to, snapshot));
            moved.push((other, to));
        }
        let mut tight = false;
        for ((other, to), frame) in moved.into_iter().zip(place_all(&changes)) {
            // A window that cannot be moved stays where it is.
            let Ok(frame) = frame else { continue };
            other.now = frame;
            if frame.w > to.w + 1.0 {
                other.linked.smallest.0 = frame.w;
                tight = true;
            }
            if frame.h > to.h + 1.0 {
                other.linked.smallest.1 = frame.h;
                tight = true;
            }
        }
        tight
    }
}

/// Windows never become smaller than this with our help.
const SMALLEST: (f64, f64) = (180.0, 120.0);
/// Applications finish their own handling of a drag within this time.
const AFTERMATH: Duration = Duration::from_millis(90);

impl Worker {
    pub(super) fn mouse(&mut self, mouse: Mouse) {
        match mouse {
            Mouse::Grab(grab) => self.grab(grab),
            Mouse::Follow => {
                if let Some(at) = self.link.take_pointer() {
                    self.follow(at);
                }
            }
            Mouse::Release { serial, at, target } => {
                self.release(serial, at, target);
                // Applications finish their own handling of the drag later.
                self.retile_all_soon();
                self.note_soon();
            }
            Mouse::Cancel { serial } => self.cancel(serial),
        }
    }

    fn grab(&mut self, grab: Grab) {
        self.held = None;
        let window = match window_of(grab.surface, grab.at) {
            Ok(window) if window.is_manageable() => window,
            _ => {
                // Nothing we can place, so it should not look as if we could.
                self.link.refuse(grab.serial);
                return;
            }
        };
        if !self.tiles.is_empty() && !window.element.can_set("AXSize") {
            // Windows of a fixed size stay in front of the others.
            self.floating.insert(window.element.clone());
        }
        let joins = !self.floating.contains(&window.element);
        self.link.sort(grab.serial, joins);
        let start = grab.surface.frame;
        let neighbours = match grab.hold {
            Hold::Resizing | Hold::Stretching => self.neighbours(&window, start),
            Hold::Moving | Hold::Carrying => Vec::new(),
        };
        let mut held = Held {
            grab,
            window,
            start,
            base: start,
            origin: grab.at,
            now: start,
            neighbours,
            reach: f64::from(self.shared.get().settings.rules.gaps.inner) + 6.0,
            cancelled: false,
        };
        if matches!(grab.hold, Hold::Moving | Hold::Carrying) {
            self.let_go(&mut held);
        }
        self.held = Some(held);
    }

    /// Give a snapped window its old size back when it is dragged away.
    fn let_go(&self, held: &mut Held) {
        if !self.shared.get().settings.snap.release || self.is_tile(&held.window) {
            return;
        }
        let original = self
            .histories
            .get(&held.window.element)
            .and_then(|history| history.original(held.start))
            .filter(|original| !original.same_size(held.start, 1.0));
        let Some(original) = original else { return };
        // The window has already moved a little, but it trails the pointer. So
        // what counts is the grabbed spot, not where the pointer is by now.
        let now = surface(held.grab.surface.id).map_or(held.start, |surface| surface.frame);
        let spot = held.grab.spot(now);
        let frame = released(now, original, spot);
        let window = &held.window.element;
        // It moves on meanwhile. Applications are quick to move a window but
        // busy for a while after a new size, so that comes second.
        if window.set_position(frame.x, frame.y).is_err() {
            return;
        }
        let frame = match window.set_size(frame.w, frame.h) {
            Ok(()) => frame,
            Err(_) => now.at(frame.origin()),
        };
        held.base = frame;
        held.origin = spot;
        held.now = frame;
    }

    /// The windows that share a border with a snapped window.
    fn neighbours(&self, window: &Window, start: Rect) -> Vec<Neighbour> {
        let snapshot = self.shared.get();
        let is_placed = self
            .histories
            .get(&window.element)
            .is_some_and(|history| history.placed(start).is_some());
        let display = snapshot.displays.of_window(start);
        let (true, true, Some(display)) = (snapshot.settings.linked_resize, is_placed, display)
        else {
            return Vec::new();
        };
        if self.tiled(Some(display)).is_some() && !self.is_tile(window) {
            // It lies in front of the others.
            return Vec::new();
        }
        let windows = open_windows(|pid| self.is_ignored(&snapshot, pid));
        on_display(windows, &snapshot.displays, display)
            .into_iter()
            .filter(|other| other.element != window.element && self.is_placed(other))
            .map(Neighbour::new)
            .collect()
    }

    fn follow(&mut self, at: Point) {
        let Some(held) = &mut self.held else { return };
        let delta = Point::new(at.x - held.origin.x, at.y - held.origin.y);
        let window = &held.window.element;
        match held.grab.hold {
            Hold::Moving => return,
            Hold::Resizing => {
                // The window server knows before the application answers.
                if let Some(surface) = surface(held.grab.surface.id) {
                    held.now = surface.frame;
                }
            }
            Hold::Carrying => {
                let to = Point::new(held.base.x + delta.x, held.base.y + delta.y);
                let to = held.base.at(to).rounded();
                if window.set_position(to.x, to.y).is_ok() {
                    held.now = to;
                }
                return;
            }
            Hold::Stretching => {
                let sides = pulled_sides(held.start, held.grab.at);
                // The border stops where a neighbour has no room left.
                let to = held.led_to(stretched(held.base, sides, delta)).frame;
                if nudge(window, held.now, to).is_err() {
                    return;
                }
                held.now = match window.frame() {
                    // The window has reached its smallest size. The opposite
                    // corner stays where it is.
                    Ok(actual) if !actual.same_size(to, 1.0) => {
                        let origin = anchored(held.base, sides, actual);
                        match window.set_position(origin.x, origin.y) {
                            Ok(()) => actual.at(origin),
                            Err(_) => actual,
                        }
                    }
                    _ => to,
                };
            }
        }
        let follow = held.led_to(held.now);
        held.lead(&follow);
    }

    fn release(&mut self, serial: u32, at: Point, target: Option<Target>) {
        if self
            .held
            .as_ref()
            .is_none_or(|held| held.grab.serial != serial)
        {
            return;
        }
        // The last movement may still be waiting.
        self.link.take_pointer();
        self.follow(at);
        let Some(held) = self.held.take() else { return };
        match held.grab.hold {
            Hold::Moving | Hold::Carrying => match target {
                Some(target) => self.land(&held, target),
                // A tile returns to its place.
                None if held.cancelled => {
                    let home = self.shared.get().displays.of_window(held.start);
                    self.retile_display(home);
                }
                None => self.dropped(&held.window.element, held.start, at),
            },
            Hold::Resizing | Hold::Stretching => self.finish_resize(held),
        }
    }

    /// Put a dropped window where the preview was.
    fn land(&mut self, held: &Held, target: Target) {
        let snapshot = self.shared.get();
        let landscape = snapshot
            .displays
            .get(target.display)
            .is_none_or(|display| display.is_landscape());
        let plan = Plan {
            frame: target.frame,
            display: target.display,
            region: target.region,
            action: target
                .region
                .and_then(|region| Action::filling(region, landscape)),
            step: 0,
            restores: false,
        };
        let mut window = held.window.clone();
        // The application may not know yet where its window is.
        window.state.frame =
            surface(held.grab.surface.id).map_or(held.now, |surface| surface.frame);
        let frame = match self.apply(&window, &plan, held.start) {
            Ok(frame) => frame,
            Err(trouble) => {
                (self.report)(Report::Trouble(trouble));
                return;
            }
        };
        self.verify_soon(Verify {
            window: window.clone(),
            plan,
            frame,
        });
        let home = snapshot.displays.of_window(held.start);
        self.sort_tile(&window.element, home, plan.display, Aim::Place);
        if snapshot.settings.assist != Assist::Off && leaves_space(&plan) {
            self.offer(plan.display);
        }
    }

    /// The application may still be busy with the end of the drag. Look again
    /// when it is done.
    fn verify_soon(&mut self, check: Verify) {
        self.later(AFTERMATH, Later::Verify(Box::new(check)));
    }

    /// A window and its neighbours have new sizes. Make sure that they fit
    /// exactly, and keep all of them linked.
    fn finish_resize(&mut self, mut held: Held) {
        let mut frame = held.window.element.frame().unwrap_or(held.now);
        if self.resized(&held.window.element, held.start, frame) {
            return;
        }
        let snapshot = self.shared.get();
        let mut follow = held.led_to(frame);
        if held.settle(&follow, &snapshot) {
            // Nobody knew that a neighbour could not shrink that far. The
            // border returns to where it still had room.
            follow = held.led_to(frame);
            held.settle(&follow, &snapshot);
        }
        let to = follow.frame;
        let limited = !to.near(frame, 0.5);
        if limited {
            let back = placement(frame, to, &snapshot.displays);
            let Window {
                app, element, pid, ..
            } = &held.window;
            match place(app, element, back, |actual| actual.at(to.origin())) {
                Ok(now) => frame = now,
                Err(reason) => self.missed("move a shared border back", *pid, reason.into()),
            }
        }
        let others = held.neighbours.iter().map(|other| {
            let element = &other.window.element;
            (element, other.linked.frame, other.now)
        });
        let own = (&held.window.element, held.start, frame);
        for (element, before, now) in others.chain([own]) {
            if let Some(history) = self.histories.get_mut(element)
                && !now.near(before, 0.5)
                && history.placed(before).is_some()
            {
                history.resize(now);
            }
        }
        if limited {
            self.verify_soon(Verify {
                window: held.window,
                plan: Plan {
                    frame: to,
                    display: snapshot.displays.of_window(to).unwrap_or(0),
                    region: None,
                    action: None,
                    step: 0,
                    restores: false,
                },
                frame,
            });
        }
    }

    /// Escape: a window we were moving returns to where it was.
    fn cancel(&mut self, serial: u32) {
        if self
            .held
            .as_ref()
            .is_none_or(|held| held.grab.serial != serial)
        {
            return;
        }
        let Some(held) = &mut self.held else { return };
        held.cancelled = true;
        if matches!(held.grab.hold, Hold::Carrying | Hold::Stretching) {
            let snapshot = self.shared.get();
            let window = &held.window;
            let back = placement(held.now, held.start, &snapshot.displays);
            let own = place(&window.app, &window.element, back, |actual| actual);
            let mut results = vec![(window.pid, own.map(drop))];
            results.extend(held.neighbours.iter().map(|other| {
                let Window { element, pid, .. } = &other.window;
                (*pid, nudge(element, other.now, other.linked.frame))
            }));
            let home = snapshot.displays.of_window(held.start);
            self.held = None;
            for (pid, result) in results {
                if let Err(reason) = result {
                    self.missed("take back a drag", pid, reason.into());
                }
            }
            self.retile_display(home);
        }
    }
}

/// Which sides move when a window is resized from the inside: the ones closest
/// to the pointer. `true` stands for the left and the top side.
fn pulled_sides(window: Rect, at: Point) -> (bool, bool) {
    let center = window.center();
    (at.x < center.x, at.y < center.y)
}

fn stretched(base: Rect, (left, top): (bool, bool), delta: Point) -> Rect {
    let (min_w, min_h) = SMALLEST;
    let (mut x, mut y, mut right, mut bottom) = (base.x, base.y, base.right(), base.bottom());
    if left {
        x = (x + delta.x).min(right - min_w);
    } else {
        right = (right + delta.x).max(x + min_w);
    }
    if top {
        y = (y + delta.y).min(bottom - min_h);
    } else {
        bottom = (bottom + delta.y).max(y + min_h);
    }
    Rect::from_edges(x, y, right, bottom).rounded()
}

/// Where a window of another size belongs so that the corner opposite to the
/// pulled sides stays in place.
fn anchored(base: Rect, (left, top): (bool, bool), actual: Rect) -> Point {
    Point::new(
        if left {
            base.right() - actual.w
        } else {
            base.x
        },
        if top {
            base.bottom() - actual.h
        } else {
            base.y
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Rect = Rect::new(100.0, 100.0, 800.0, 600.0);

    #[test]
    fn the_grabbed_spot_moves_with_the_window() {
        let grab = Grab {
            serial: 1,
            surface: Surface {
                id: 7,
                pid: 42,
                frame: BASE,
            },
            at: Point::new(500.0, 110.0),
            hold: Hold::Moving,
        };
        assert_eq!(grab.spot(BASE), grab.at);
        let trailing = BASE.at(Point::new(130.0, 160.0));
        assert_eq!(grab.spot(trailing), Point::new(530.0, 170.0));
    }

    #[test]
    fn the_nearest_corner_follows_the_pointer() {
        assert_eq!(pulled_sides(BASE, Point::new(150.0, 150.0)), (true, true));
        assert_eq!(pulled_sides(BASE, Point::new(850.0, 650.0)), (false, false));
        let delta = Point::new(50.0, -20.0);
        let frame = stretched(BASE, (true, true), delta);
        assert_eq!(frame, Rect::from_edges(150.0, 80.0, 900.0, 700.0));
        let frame = stretched(BASE, (false, false), delta);
        assert_eq!(frame, Rect::from_edges(100.0, 100.0, 950.0, 680.0));
    }

    #[test]
    fn windows_never_turn_inside_out() {
        let far = Point::new(5000.0, 5000.0);
        let frame = stretched(BASE, (true, true), far);
        assert_eq!((frame.w, frame.h), SMALLEST);
        assert_eq!((frame.right(), frame.bottom()), (900.0, 700.0));
        let back = Point::new(-5000.0, -5000.0);
        let frame = stretched(BASE, (false, false), back);
        assert_eq!((frame.w, frame.h), SMALLEST);
        assert_eq!(frame.origin(), BASE.origin());
    }

    #[test]
    fn a_window_that_stops_shrinking_keeps_its_far_corner() {
        let actual = Rect::new(400.0, 300.0, 500.0, 400.0);
        assert_eq!(
            anchored(BASE, (true, true), actual),
            Point::new(400.0, 300.0)
        );
        assert_eq!(
            anchored(BASE, (false, false), actual),
            Point::new(100.0, 100.0)
        );
    }
}
