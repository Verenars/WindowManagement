//! Follows the mouse while the user drags a window.
//!
//! This runs on the pointer thread and only decides what is going on. Moving
//! windows is the engine's work, drawing the preview the main thread's.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use window_core::{Change, Modifiers, Motion, Point, Rect, Scene, TOLERANCE, Tracker};
use window_macos::{Answer, PointerEvent, PointerKind, Surface};
use window_ui::Layer;

use crate::engine::{Grab, Hold, Mouse};
use crate::shared::{Shared, Snapshot};

/// How often to look at a window that may start to move, in seconds.
const LOOK: f64 = 0.012;
/// After this many looks it probably is another kind of drag, such as
/// selecting text.
const LOOKS: u32 = 16;
/// How often to look from then on.
const GLANCE: f64 = 0.1;
/// Keys can be pressed while the pointer rests, so look at them this often.
const HEARTBEAT: f64 = 0.05;
/// Windows are resized at most this far from their border.
const BORDER: f64 = 12.0;

/// What the threads share during a drag.
#[derive(Default)]
pub(crate) struct Link {
    /// The drag that is going on.
    current: AtomicU32,
    /// The drag the user has cancelled.
    cancelled: AtomicU32,
    /// The drag of a window that cannot be placed.
    refused: AtomicU32,
    /// The drag of a window that may take the place of a tile.
    joining: AtomicU32,
    /// The drag of a window that has left the tiling.
    floating: AtomicU32,
    /// The newest pointer position the engine has not seen yet.
    pointer: Mutex<Option<Point>>,
    /// Where windows are on displays that are tiled automatically.
    tiles: RwLock<HashMap<u32, Vec<Rect>>>,
}

impl Link {
    /// Cancel the drag that is going on.
    pub(crate) fn cancel(&self) {
        self.cancelled
            .store(self.current.load(Ordering::Acquire), Ordering::Release);
    }

    /// The window of this drag cannot be placed.
    pub(crate) fn refuse(&self, serial: u32) {
        self.refused.store(serial, Ordering::Release);
    }

    /// Say what the window of this drag does on a tiled display: take the
    /// place of a tile, or go anywhere because it has left the tiling.
    pub(crate) fn sort(&self, serial: u32, joins: bool) {
        let role = if joins { &self.joining } else { &self.floating };
        role.store(serial, Ordering::Release);
    }

    /// Whether the window of this drag may take the place of a tile, as soon
    /// as the engine knows.
    fn joins(&self, serial: u32) -> Option<bool> {
        let is = |role: &AtomicU32| role.load(Ordering::Acquire) == serial;
        match (is(&self.joining), is(&self.floating)) {
            (false, false) => None,
            (joins, _) => Some(joins),
        }
    }

    /// Leave a position for the engine. Returns whether it has to be told.
    fn leave_pointer(&self, at: Point) -> bool {
        self.pointer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(at)
            .is_none()
    }

    /// The newest pointer position, once.
    pub(crate) fn take_pointer(&self) -> Option<Point> {
        self.pointer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Say where the windows of a tiled display are, or that it is not tiled.
    pub(crate) fn set_tiles(&self, display: u32, frames: Option<Vec<Rect>>) {
        let mut tiles = self.tiles.write().unwrap_or_else(PoisonError::into_inner);
        match frames {
            Some(frames) => tiles.insert(display, frames),
            None => tiles.remove(&display),
        };
    }

    /// The window frame under a point on a tiled display. The outer option is
    /// empty if the display is not tiled.
    fn tile_at(&self, display: u32, at: Point) -> Option<Option<Rect>> {
        let tiles = self.tiles.read().unwrap_or_else(PoisonError::into_inner);
        tiles
            .get(&display)
            .map(|frames| frames.iter().copied().find(|frame| frame.contains(at)))
    }
}

/// What the user sees of a drag that can be cancelled.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct View {
    /// Where the window would land.
    pub(crate) target: Option<Rect>,
    /// Zones to choose from. Without zones and a target nothing is visible.
    pub(crate) zones: Vec<Rect>,
    /// The display they are on.
    pub(crate) display: Rect,
    /// How the preview relates to the window.
    pub(crate) layer: Layer,
    /// The modifier keys held down. Escape comes together with them.
    pub(crate) keys: Modifiers,
}

/// The view of the world the drag logic needs. Tests bring their own.
pub(crate) trait Sight {
    fn surface(&self, id: u32) -> Option<Surface>;
    fn surface_at(&self, at: Point) -> Option<Surface>;
    fn app_id(&self, pid: i32) -> String;
}

/// The real windows.
pub(crate) struct Screen;

impl Sight for Screen {
    fn surface(&self, id: u32) -> Option<Surface> {
        window_macos::surface(id)
    }

    fn surface_at(&self, at: Point) -> Option<Surface> {
        window_macos::surface_at(at)
    }

    fn app_id(&self, pid: i32) -> String {
        window_macos::app_id(pid)
    }
}

enum State {
    /// Nothing of interest.
    Idle,
    /// The button is down on a window that may start to move.
    Waiting {
        surface: Surface,
        at: Point,
        looked: f64,
        looks: u32,
    },
    /// A window moves with the pointer.
    Moving {
        surface: Surface,
        carried: bool,
        tracker: Tracker,
    },
    /// A window is being resized.
    Resizing,
    /// The user pressed Escape. The system may still move the window until the
    /// button goes up.
    Cancelled,
}

/// Decides what a mouse drag means.
pub(crate) struct Drag<S> {
    sight: S,
    shared: Shared,
    link: Arc<Link>,
    tell: Box<dyn Fn(Mouse) + Send>,
    show: Box<dyn Fn(Option<View>) + Send>,
    snapshot: Arc<Snapshot>,
    serial: u32,
    state: State,
    /// The events of this drag are ours and nobody else gets them.
    ours: bool,
    shown: Option<View>,
}

impl<S: Sight> Drag<S> {
    /// `tell` passes news to the engine, `show` changes the preview.
    pub(crate) fn new(
        sight: S,
        shared: Shared,
        link: Arc<Link>,
        tell: impl Fn(Mouse) + Send + 'static,
        show: impl Fn(Option<View>) + Send + 'static,
    ) -> Self {
        // A new tap must not mistake an old drag for its own.
        let serial = link.current.load(Ordering::Acquire);
        Self {
            sight,
            snapshot: shared.get(),
            shared,
            link,
            tell: Box::new(tell),
            show: Box::new(show),
            serial,
            state: State::Idle,
            ours: false,
            shown: None,
        }
    }

    /// Handle one mouse event.
    pub(crate) fn handle(&mut self, event: PointerEvent) -> Answer {
        match event.kind {
            PointerKind::Down => self.press(event),
            PointerKind::Drag | PointerKind::Tick => self.drag(event),
            PointerKind::Up => self.release(event),
        }
    }

    fn answer(&self, wake: Option<f64>) -> Answer {
        Answer {
            swallow: self.ours,
            wake,
        }
    }

    fn press(&mut self, event: PointerEvent) -> Answer {
        self.present(None);
        self.snapshot = self.shared.get();
        self.serial = self.serial.wrapping_add(1).max(1);
        self.link.current.store(self.serial, Ordering::Release);
        self.ours = false;
        self.state = State::Idle;
        let surface = if event.window == 0 {
            self.sight.surface_at(event.at)
        } else {
            self.sight.surface(event.window)
        };
        let Some(surface) = surface else {
            return self.answer(None);
        };
        let settings = &self.snapshot.settings;
        let held = |keys: Modifiers| !keys.is_empty() && keys == event.modifiers;
        let hold = if held(settings.move_keys) {
            Some(Hold::Carrying)
        } else if held(settings.resize_keys) {
            Some(Hold::Stretching)
        } else {
            None
        };
        match hold {
            Some(hold) if !self.is_ignored(surface) => {
                self.ours = true;
                self.state = if hold == Hold::Carrying {
                    State::Moving {
                        surface,
                        carried: true,
                        tracker: Tracker::default(),
                    }
                } else {
                    State::Resizing
                };
                self.grab(surface, event.at, hold);
                self.present(self.bare_view(event));
            }
            _ => {
                self.state = State::Waiting {
                    surface,
                    at: event.at,
                    looked: f64::NEG_INFINITY,
                    looks: 0,
                };
            }
        }
        self.answer(None)
    }

    fn is_ignored(&self, surface: Surface) -> bool {
        self.snapshot
            .settings
            .is_ignored(&self.sight.app_id(surface.pid))
    }

    fn grab(&self, surface: Surface, at: Point, hold: Hold) {
        (self.tell)(Mouse::Grab(Grab {
            serial: self.serial,
            surface,
            at,
            hold,
        }));
    }

    /// Go on with the displays as they are now. One can be connected or
    /// removed during a drag, and the Dock can take another part of them.
    fn keep_up(&mut self) {
        let newest = self.shared.get();
        if Arc::ptr_eq(&newest, &self.snapshot) || newest.displays == self.snapshot.displays {
            return;
        }
        self.snapshot = newest;
        if let State::Moving { tracker, .. } = &mut self.state {
            *tracker = Tracker::default();
        }
        // The preview was removed together with the old displays.
        self.shown = None;
    }

    fn drag(&mut self, event: PointerEvent) -> Answer {
        self.keep_up();
        if self.link.cancelled.load(Ordering::Acquire) == self.serial {
            if matches!(self.state, State::Moving { .. } | State::Resizing) {
                (self.tell)(Mouse::Cancel {
                    serial: self.serial,
                });
                self.state = State::Cancelled;
            }
        } else if self.link.refused.load(Ordering::Acquire) == self.serial {
            self.state = State::Idle;
        }
        match &mut self.state {
            State::Idle | State::Cancelled => {
                self.present(None);
                self.answer(None)
            }
            State::Waiting { looked, looks, .. } => {
                let pause = if *looks < LOOKS { LOOK } else { GLANCE };
                let left = *looked + pause - event.time;
                if left > 0.0 {
                    return self.answer(Some(left));
                }
                *looked = event.time;
                *looks += 1;
                if self.look(event.at) {
                    self.drag(event)
                } else {
                    self.answer(None)
                }
            }
            State::Moving { .. } => self.track(event),
            State::Resizing => {
                self.follow(event.at);
                if !self.ours {
                    return self.answer(None);
                }
                self.present(self.bare_view(event));
                self.answer(Some(HEARTBEAT))
            }
        }
    }

    /// A view without a preview, for a drag that only needs Escape.
    fn bare_view(&self, event: PointerEvent) -> Option<View> {
        let displays = &self.snapshot.displays;
        let display = displays.get(displays.nearest(event.at)?)?;
        Some(View {
            target: None,
            zones: Vec::new(),
            display: display.visible,
            layer: Layer::Front,
            keys: event.modifiers,
        })
    }

    /// Check whether the window under the pointer has started to move.
    fn look(&mut self, pointer: Point) -> bool {
        let State::Waiting { surface, at, .. } = self.state else {
            return false;
        };
        let Some(now) = self.sight.surface(surface.id) else {
            self.state = State::Idle;
            return false;
        };
        let (state, hold) = match motion(surface.frame, now.frame, at, pointer) {
            Motion::Still => return false,
            Motion::Moving => (
                State::Moving {
                    surface,
                    carried: false,
                    tracker: Tracker::default(),
                },
                Hold::Moving,
            ),
            Motion::Resizing => (State::Resizing, Hold::Resizing),
        };
        if self.is_ignored(surface) {
            self.state = State::Idle;
            return false;
        }
        self.state = state;
        self.grab(surface, at, hold);
        true
    }

    fn follow(&self, at: Point) {
        if self.link.leave_pointer(at) {
            (self.tell)(Mouse::Follow);
        }
    }

    /// Update the preview for a moving window.
    fn track(&mut self, event: PointerEvent) -> Answer {
        let State::Moving {
            surface,
            carried,
            tracker,
        } = &mut self.state
        else {
            return self.answer(None);
        };
        let (surface, carried) = (*surface, *carried);
        let Snapshot {
            settings, displays, ..
        } = &*self.snapshot;
        let keys = settings.snap.zone_keys;
        let zoning = !keys.is_empty() && event.modifiers.has(keys) && !settings.zones.is_empty();
        let display = displays.at(event.at).and_then(|index| displays.get(index));
        let tile = display
            .filter(|_| !zoning)
            .and_then(|display| self.link.tile_at(display.id, event.at))
            .and_then(|tile| match self.link.joins(self.serial) {
                Some(true) => Some(tile),
                Some(false) => None,
                // Show nothing until the engine has found out.
                None => Some(None),
            });
        let mut wake = HEARTBEAT;
        let target = if let Some(tile) = tile {
            // The window would change places with this one.
            *tracker = Tracker::default();
            tile.filter(|frame| !frame.near(surface.frame, TOLERANCE))
        } else {
            let change = tracker.update(
                event.at,
                event.modifiers,
                event.time,
                Scene {
                    displays,
                    rules: &settings.rules,
                    snap: &settings.snap,
                    zones: &settings.zones,
                },
            );
            if let Change::Wait(seconds) = change {
                wake = wake.min(seconds);
            }
            tracker.target().map(|target| target.frame)
        };
        let zones: Vec<Rect> = match display {
            Some(display) if zoning => settings
                .zones
                .iter()
                .map(|zone| settings.rules.region_frame(display.orient(*zone), display))
                .collect(),
            _ => Vec::new(),
        };
        let view = display
            .filter(|_| target.is_some() || !zones.is_empty() || carried)
            .map(|display| View {
                target,
                layer: if zones.is_empty() {
                    Layer::Behind(surface.id)
                } else {
                    Layer::Front
                },
                zones,
                display: display.visible,
                keys: event.modifiers,
            });
        self.present(view);
        if carried && event.kind == PointerKind::Drag {
            self.follow(event.at);
        }
        self.answer(Some(wake))
    }

    fn present(&mut self, view: Option<View>) {
        if self.shown != view {
            (self.show)(view.clone());
            self.shown = view;
        }
    }

    fn release(&mut self, event: PointerEvent) -> Answer {
        if matches!(self.state, State::Waiting { .. }) {
            // A quick flick can end before anyone had a look.
            self.look(event.at);
        }
        if !matches!(self.state, State::Idle) {
            // The last event before this one may have been a while ago.
            self.drag(event);
        }
        let target = match &self.state {
            State::Moving { tracker, .. } => tracker.target(),
            _ => None,
        };
        if !matches!(self.state, State::Idle | State::Waiting { .. }) {
            (self.tell)(Mouse::Release {
                serial: self.serial,
                at: event.at,
                target,
            });
        }
        self.state = State::Idle;
        self.present(None);
        let answer = self.answer(None);
        self.ours = false;
        answer
    }
}

/// What the user does with a window, judging by how it has changed since the
/// button went down at `grabbed`.
fn motion(start: Rect, now: Rect, grabbed: Point, pointer: Point) -> Motion {
    match Motion::between(start, now) {
        Motion::Still => Motion::Still,
        Motion::Resizing if is_border_pulled(start, now, grabbed) => Motion::Resizing,
        // macOS lets a new window grow to its size, which looks like this.
        Motion::Resizing if now.near(start, TOLERANCE) => Motion::Still,
        // The window follows the pointer, and some windows also get another
        // size once they are pulled out of their place.
        _ => {
            let moved = Point::new(now.x - start.x, now.y - start.y);
            let pulled = Point::new(pointer.x - grabbed.x, pointer.y - grabbed.y);
            let along = moved.x * pulled.x + moved.y * pulled.y;
            // Something else has moved it, for example a shortcut.
            if along <= 0.0 {
                Motion::Still
            } else {
                Motion::Moving
            }
        }
    }
}

/// Whether a border near `grabbed` has moved without the rest of the window:
/// the opposite one stays, or mirrors it while the Option key is held.
fn is_border_pulled(start: Rect, now: Rect, grabbed: Point) -> bool {
    let left = (grabbed.x - start.x, now.x - start.x);
    let right = (start.right() - grabbed.x, now.right() - start.right());
    let top = (grabbed.y - start.y, now.y - start.y);
    let bottom = (start.bottom() - grabbed.y, now.bottom() - start.bottom());
    [(left, right), (right, left), (top, bottom), (bottom, top)]
        .into_iter()
        .filter(|((distance, _), _)| *distance <= BORDER)
        .any(|((_, pulled), (_, opposite))| {
            let alone = opposite.abs() <= 0.5 && pulled.abs() > 0.5;
            let mirrored = (pulled + opposite).abs() <= 1.0 && pulled.abs() > TOLERANCE;
            alone || mirrored
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use window_core::{Display, Displays, Language, Settings, Target};

    const HOME: Rect = Rect::new(500.0, 400.0, 800.0, 600.0);
    /// The halves of the first display.
    const LEFT: Rect = Rect::new(0.0, 30.0, 1280.0, 1410.0);
    const RIGHT: Rect = Rect::new(1280.0, 30.0, 1280.0, 1410.0);

    /// Where a drag ends.
    fn landed(mouse: &Mouse) -> Option<Target> {
        match mouse {
            Mouse::Release { target, .. } => *target,
            _ => None,
        }
    }

    /// A display with a menu bar, and maybe a Dock at the bottom.
    fn display(id: u32, x: f64, dock: f64) -> Display {
        let frame = Rect::new(x, 0.0, 2560.0, 1440.0);
        Display {
            id,
            frame,
            visible: frame.inset(0.0, 30.0, 0.0, dock),
        }
    }

    /// One window that a test moves around.
    #[derive(Clone)]
    struct Fake(Arc<Mutex<Rect>>);

    impl Fake {
        fn frame(&self) -> Rect {
            *self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        fn put(&self, frame: Rect) {
            *self.0.lock().unwrap_or_else(PoisonError::into_inner) = frame;
        }
    }

    impl Sight for Fake {
        fn surface(&self, id: u32) -> Option<Surface> {
            (id == 9).then(|| Surface {
                id,
                pid: 1,
                frame: self.frame(),
            })
        }

        fn surface_at(&self, _: Point) -> Option<Surface> {
            self.surface(9)
        }

        fn app_id(&self, _: i32) -> String {
            "com.example.editor".into()
        }
    }

    struct Bench {
        drag: Drag<Fake>,
        shared: Shared,
        window: Fake,
        link: Arc<Link>,
        told: Receiver<Mouse>,
        views: Receiver<Option<View>>,
        time: f64,
        at: Point,
        keys: Modifiers,
    }

    impl Bench {
        fn new(settings: Settings) -> Self {
            let shared = Shared::new(Snapshot {
                settings,
                displays: Displays::new(vec![display(1, 0.0, 0.0)]),
                language: Language::English,
            });
            let window = Fake(Arc::new(Mutex::new(HOME)));
            let link = Arc::new(Link::default());
            let (tell, told) = channel();
            let (show, views) = channel();
            let drag = Drag::new(
                window.clone(),
                shared.clone(),
                Arc::clone(&link),
                move |mouse| tell.send(mouse).unwrap(),
                move |view| show.send(view).unwrap(),
            );
            Self {
                drag,
                shared,
                window,
                link,
                told,
                views,
                time: 1.0,
                at: Point::new(0.0, 0.0),
                keys: Modifiers::NONE,
            }
        }

        fn set_displays(&self, displays: Vec<Display>) {
            self.shared.set(Snapshot {
                settings: self.shared.get().settings.clone(),
                displays: Displays::new(displays),
                language: Language::English,
            });
        }

        fn event(&mut self, kind: PointerKind) -> Answer {
            self.time += 0.02;
            self.drag.handle(PointerEvent {
                kind,
                at: self.at,
                window: 9,
                modifiers: self.keys,
                time: self.time,
            })
        }

        fn press(&mut self, x: f64, y: f64) -> Answer {
            self.at = Point::new(x, y);
            self.event(PointerKind::Down)
        }

        /// Move the pointer, and the window with it.
        fn pull(&mut self, x: f64, y: f64) -> Answer {
            let frame = self.window.frame();
            self.window
                .put(frame.at(Point::new(frame.x + x - self.at.x, frame.y + y - self.at.y)));
            self.point(x, y)
        }

        /// Move only the pointer.
        fn point(&mut self, x: f64, y: f64) -> Answer {
            self.at = Point::new(x, y);
            self.event(PointerKind::Drag)
        }

        fn told(&self) -> Vec<Mouse> {
            self.told.try_iter().collect()
        }

        fn view(&self) -> Option<Option<View>> {
            self.views.try_iter().last()
        }
    }

    #[test]
    fn dragging_to_an_edge_shows_a_preview_and_lands_there() {
        let mut bench = Bench::new(Settings::default());
        bench.press(900.0, 410.0);
        assert_eq!(bench.told(), []);
        bench.pull(880.0, 420.0);
        let told = bench.told();
        assert!(matches!(told.as_slice(), [Mouse::Grab(grab)]
            if grab.hold == Hold::Moving && grab.surface.frame == HOME
                && grab.at == Point::new(900.0, 410.0)));
        assert_eq!(bench.view(), None);
        // A moving window keeps the tap awake for key presses.
        assert_eq!(bench.pull(2.0, 700.0).wake, Some(HEARTBEAT));
        let view = bench.view().flatten();
        assert_eq!(view.as_ref().and_then(|view| view.target), Some(LEFT));
        assert_eq!(view.map(|view| view.layer), Some(Layer::Behind(9)));
        bench.event(PointerKind::Up);
        let told = bench.told();
        assert_eq!(told.len(), 1);
        assert_eq!(told.first().and_then(landed).map(|t| t.frame), Some(LEFT));
        assert_eq!(bench.view(), Some(None));
    }

    #[test]
    fn leaving_the_edge_removes_the_preview() {
        let mut bench = Bench::new(Settings::default());
        bench.press(900.0, 410.0);
        bench.pull(2.0, 700.0);
        assert!(bench.view().flatten().is_some());
        bench.pull(300.0, 700.0);
        assert_eq!(bench.view(), Some(None));
        bench.event(PointerKind::Up);
        let told = bench.told();
        assert_eq!(told.last().and_then(landed), None);
        assert!(matches!(told.last(), Some(Mouse::Release { .. })));
    }

    #[test]
    fn the_preview_follows_displays_that_change_during_a_drag() {
        let target = |bench: &Bench| bench.view().map(|view| view?.target);
        let mut bench = Bench::new(Settings::default());
        bench.press(900.0, 410.0);
        bench.pull(2.0, 700.0);
        assert_eq!(target(&bench), Some(Some(LEFT)));
        // The Dock comes to this display.
        bench.set_displays(vec![display(1, 0.0, 44.0)]);
        bench.event(PointerKind::Tick);
        let shorter = LEFT.inset(0.0, 0.0, 0.0, 44.0);
        assert_eq!(target(&bench), Some(Some(shorter)));
        // Every change removes the preview, also if it stays the same.
        bench.set_displays(vec![display(1, 0.0, 44.0), display(2, 2560.0, 0.0)]);
        bench.event(PointerKind::Tick);
        assert_eq!(target(&bench), Some(Some(shorter)));
        bench.event(PointerKind::Tick);
        assert_eq!(target(&bench), None);
        bench.event(PointerKind::Up);
        let told = bench.told();
        let landed = told.last().and_then(landed);
        assert_eq!(landed.map(|target| target.frame), Some(shorter));
    }

    #[test]
    fn a_quick_flick_still_counts() {
        let mut bench = Bench::new(Settings::default());
        bench.press(900.0, 410.0);
        // The button goes up right after the window has moved.
        bench.window.put(HOME.at(Point::new(-398.0, 700.0)));
        bench.at = Point::new(2.0, 710.0);
        bench.event(PointerKind::Up);
        let told = bench.told();
        assert_eq!(told.len(), 2);
        assert!(told.last().and_then(landed).is_some());
    }

    #[test]
    fn selecting_text_is_not_dragging_a_window() {
        let mut bench = Bench::new(Settings::default());
        bench.press(900.0, 700.0);
        for step in 1..40 {
            bench.point(900.0 - f64::from(step) * 22.0, 700.0);
        }
        bench.event(PointerKind::Up);
        assert_eq!(bench.told(), []);
        assert_eq!(bench.view(), None);
    }

    #[test]
    fn a_window_moved_by_a_shortcut_is_not_being_dragged() {
        let mut bench = Bench::new(Settings::default());
        bench.press(900.0, 700.0);
        bench.point(950.0, 700.0);
        // A shortcut puts it on the left half meanwhile.
        bench.window.put(LEFT);
        bench.point(960.0, 700.0);
        bench.event(PointerKind::Up);
        assert_eq!(bench.told(), []);
    }

    #[test]
    fn resizing_at_the_border_is_passed_on_with_the_newest_position() {
        let mut bench = Bench::new(Settings::default());
        bench.press(1299.0, 700.0);
        bench.window.put(Rect::new(500.0, 400.0, 850.0, 600.0));
        bench.point(1349.0, 700.0);
        let told = bench.told();
        assert!(matches!(told.as_slice(), [Mouse::Grab(grab), Mouse::Follow]
            if grab.hold == Hold::Resizing));
        // The engine is only told once until it has caught up.
        bench.point(1360.0, 700.0);
        bench.point(1370.0, 700.0);
        assert_eq!(bench.told(), []);
        assert_eq!(bench.link.take_pointer(), Some(Point::new(1370.0, 700.0)));
        bench.point(1380.0, 700.0);
        assert_eq!(bench.told(), [Mouse::Follow]);
        bench.event(PointerKind::Up);
        assert!(matches!(
            bench.told().last(),
            Some(Mouse::Release { target: None, .. })
        ));
    }

    #[test]
    fn a_window_that_changes_size_while_it_moves_is_still_moving() {
        let grabbed = Point::new(700.0, 45.0);
        // macOS gives a tiled window its old size back once it is pulled away.
        let freed = Rect::new(320.0, 40.0, 800.0, 600.0);
        let pointer = Point::new(720.0, 60.0);
        assert_eq!(motion(LEFT, freed, grabbed, pointer), Motion::Moving);
        assert_eq!(motion(LEFT, LEFT, grabbed, pointer), Motion::Still);
        // Title bars reach up to the border.
        let grabbed = Point::new(700.0, 36.0);
        assert_eq!(motion(LEFT, freed, grabbed, pointer), Motion::Moving);
    }

    #[test]
    fn a_window_that_is_still_opening_is_not_being_resized() {
        // macOS lets new windows grow to their size.
        let opening = Rect::new(3421.0, 31.0, 838.0, 1408.0);
        let open = Rect::new(3420.0, 30.0, 840.0, 1410.0);
        let grabbed = Point::new(3840.0, 40.0);
        for pointer in [Point::new(3880.0, 62.0), Point::new(3800.0, 20.0)] {
            assert_eq!(motion(opening, open, grabbed, pointer), Motion::Still);
            let to = Point::new(
                open.x + pointer.x - grabbed.x,
                open.y + pointer.y - grabbed.y,
            );
            let moved = open.at(to);
            assert_eq!(motion(opening, moved, grabbed, pointer), Motion::Moving);
        }
    }

    #[test]
    fn a_border_is_pulled_alone_or_together_with_the_opposite_one() {
        let left = Point::new(502.0, 700.0);
        let top = Point::new(900.0, 401.0);
        for (now, grabbed, pointer) in [
            // Even by a very small amount.
            (Rect::new(498.0, 400.0, 802.0, 600.0), left, (500.0, 700.0)),
            (Rect::new(440.0, 400.0, 860.0, 600.0), left, (440.0, 710.0)),
            (Rect::new(500.0, 350.0, 800.0, 650.0), top, (930.0, 350.0)),
            // With the Option key held.
            (Rect::new(440.0, 400.0, 920.0, 600.0), left, (440.0, 700.0)),
            (Rect::new(500.0, 350.0, 800.0, 700.0), top, (900.0, 350.0)),
        ] {
            let pointer = Point::new(pointer.0, pointer.1);
            assert_eq!(motion(HOME, now, grabbed, pointer), Motion::Resizing);
        }
    }

    #[test]
    fn escape_ends_the_drag_without_landing() {
        let mut bench = Bench::new(Settings::default());
        bench.press(900.0, 410.0);
        bench.pull(2.0, 700.0);
        assert!(bench.view().flatten().is_some());
        bench.told();
        bench.link.cancel();
        bench.event(PointerKind::Tick);
        assert_eq!(bench.view(), Some(None));
        assert!(matches!(bench.told().as_slice(), [Mouse::Cancel { .. }]));
        bench.pull(3.0, 710.0);
        assert_eq!(bench.told(), []);
        // The engine waits for the button, because the window moves until then.
        bench.event(PointerKind::Up);
        assert!(matches!(
            bench.told().as_slice(),
            [Mouse::Release { target: None, .. }]
        ));
        assert_eq!(bench.view(), None);
        // The next drag works again.
        bench.window.put(HOME);
        bench.press(900.0, 410.0);
        bench.pull(2.0, 700.0);
        assert!(bench.view().flatten().is_some());
    }

    #[test]
    fn zones_appear_while_their_keys_are_held() {
        let mut bench = Bench::new(Settings::default());
        bench.press(900.0, 410.0);
        bench.pull(1200.0, 600.0);
        assert_eq!(bench.view(), None);
        // The key goes down while the pointer rests.
        bench.keys = Modifiers::SHIFT;
        bench.event(PointerKind::Tick);
        let view = bench.view().flatten();
        assert_eq!(view.as_ref().map(|view| view.zones.len()), Some(3));
        assert_eq!(view.as_ref().map(|view| view.layer), Some(Layer::Front));
        let middle = Rect::new(640.0, 30.0, 1280.0, 1410.0);
        assert_eq!(view.and_then(|view| view.target), Some(middle));
        bench.event(PointerKind::Up);
        assert_eq!(
            bench.told().last().and_then(landed).map(|t| t.frame),
            Some(middle)
        );
    }

    #[test]
    fn held_keys_move_a_window_from_anywhere() {
        let keys = Modifiers::CONTROL.with(Modifiers::OPTION);
        let mut bench = Bench::new(Settings {
            move_keys: keys,
            ..Settings::default()
        });
        bench.keys = keys;
        assert!(bench.press(900.0, 700.0).swallow);
        assert!(bench.point(950.0, 720.0).swallow);
        let told = bench.told();
        assert!(matches!(told.as_slice(), [Mouse::Grab(grab), Mouse::Follow]
            if grab.hold == Hold::Carrying));
        // The keys may be let go once the window moves.
        bench.keys = Modifiers::NONE;
        assert!(bench.point(2.0, 700.0).swallow);
        assert!(bench.event(PointerKind::Up).swallow);
        assert!(bench.told().last().and_then(landed).is_some());
        // An ordinary click afterwards reaches its application.
        assert!(!bench.press(900.0, 700.0).swallow);
    }

    #[test]
    fn escape_is_expected_with_the_keys_that_are_down() {
        let (carry, stretch) = (Modifiers::CONTROL, Modifiers::OPTION);
        let mut bench = Bench::new(Settings {
            move_keys: carry,
            resize_keys: stretch,
            ..Settings::default()
        });
        for keys in [carry, stretch] {
            bench.keys = keys;
            bench.press(900.0, 700.0);
            // Nothing is visible yet, but the drag can be cancelled.
            let view = bench.view().flatten();
            assert_eq!(view.as_ref().map(|view| view.keys), Some(keys));
            assert_eq!(
                view.map(|view| (view.target, view.zones.len())),
                Some((None, 0))
            );
            bench.keys = keys.with(Modifiers::SHIFT);
            // Look again soon, even if the pointer rests.
            assert_eq!(bench.event(PointerKind::Tick).wake, Some(HEARTBEAT));
            let view = bench.view().flatten();
            assert_eq!(view.map(|view| view.keys), Some(bench.keys));
            bench.told();
            bench.link.cancel();
            // The rest of the drag still belongs to nobody else.
            assert!(bench.event(PointerKind::Tick).swallow);
            assert_eq!(bench.view(), Some(None));
            assert!(matches!(bench.told().as_slice(), [Mouse::Cancel { .. }]));
            assert!(bench.event(PointerKind::Up).swallow);
        }
        // An ordinary drag without a preview leaves Escape to its application.
        bench.keys = Modifiers::NONE;
        bench.press(900.0, 410.0);
        bench.pull(880.0, 420.0);
        assert_eq!(bench.view(), None);
    }

    #[test]
    fn ignored_applications_are_left_alone() {
        let keys = Modifiers::COMMAND;
        let mut bench = Bench::new(Settings {
            ignored: vec!["com.example".into()],
            move_keys: keys,
            ..Settings::default()
        });
        bench.press(900.0, 410.0);
        bench.pull(2.0, 700.0);
        bench.event(PointerKind::Up);
        bench.keys = keys;
        assert!(!bench.press(900.0, 410.0).swallow);
        assert_eq!(bench.told(), []);
        assert_eq!(bench.view(), None);
    }

    /// The number of the drag that has just begun.
    fn grabbed(bench: &Bench) -> u32 {
        match bench.told().as_slice() {
            [Mouse::Grab(grab), ..] => grab.serial,
            _ => 0,
        }
    }

    #[test]
    fn tiled_displays_offer_the_tile_under_the_pointer() {
        let mut bench = Bench::new(Settings::default());
        bench.link.set_tiles(1, Some(vec![LEFT, RIGHT]));
        bench.window.put(LEFT);
        bench.press(600.0, 40.0);
        bench.pull(700.0, 60.0);
        // The engine has not found out yet what this window is.
        bench.pull(1900.0, 60.0);
        assert_eq!(bench.view(), None);
        bench.link.sort(grabbed(&bench), true);
        // Its own place is nothing new.
        bench.pull(700.0, 60.0);
        assert_eq!(bench.view(), None);
        bench.pull(1900.0, 60.0);
        let target = bench.view().flatten().and_then(|view| view.target);
        assert_eq!(target, Some(RIGHT));
        // The border does not snap here.
        bench.pull(2559.0, 700.0);
        assert_eq!(bench.view(), None);
        bench.event(PointerKind::Up);
        assert_eq!(bench.told().last().and_then(landed), None);
    }

    #[test]
    fn a_window_outside_the_tiling_snaps_as_everywhere() {
        let mut bench = Bench::new(Settings::default());
        bench.link.set_tiles(1, Some(vec![LEFT, RIGHT]));
        bench.press(900.0, 410.0);
        bench.pull(880.0, 420.0);
        bench.link.sort(grabbed(&bench), false);
        bench.pull(1900.0, 700.0);
        assert_eq!(bench.view(), None);
        bench.pull(2559.0, 700.0);
        let target = bench.view().flatten().and_then(|view| view.target);
        assert_eq!(target, Some(RIGHT));
        bench.event(PointerKind::Up);
        let landed = bench.told().last().and_then(landed);
        assert_eq!(landed.map(|target| target.frame), Some(RIGHT));
    }

    #[test]
    fn a_window_that_cannot_be_placed_shows_no_preview() {
        let mut bench = Bench::new(Settings::default());
        bench.press(900.0, 410.0);
        bench.pull(880.0, 420.0);
        bench.link.refuse(grabbed(&bench));
        bench.pull(2.0, 700.0);
        bench.event(PointerKind::Up);
        assert_eq!(bench.view(), None);
        assert_eq!(bench.told(), []);
    }
}
