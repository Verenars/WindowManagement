//! Snapping a window by dragging it to the border of a display or into a zone.

use crate::action::{Action, Kind};
use crate::display::Displays;
use crate::geometry::{Direction, Point, Rect};
use crate::placement::Rules;
use crate::region::Region;
use crate::shortcut::Modifiers;

/// A part of the display border that reacts to a dragged window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot {
    /// The top left corner.
    TopLeft,
    /// The top edge.
    Top,
    /// The top right corner.
    TopRight,
    /// The left edge.
    Left,
    /// The right edge.
    Right,
    /// The bottom left corner.
    BottomLeft,
    /// The bottom edge.
    Bottom,
    /// The bottom right corner.
    BottomRight,
}

impl Spot {
    /// Every spot with its settings name, in reading order.
    pub const NAMED: [(Self, &'static str); 8] = [
        (Self::TopLeft, "top-left"),
        (Self::Top, "top"),
        (Self::TopRight, "top-right"),
        (Self::Left, "left"),
        (Self::Right, "right"),
        (Self::BottomLeft, "bottom-left"),
        (Self::Bottom, "bottom"),
        (Self::BottomRight, "bottom-right"),
    ];

    /// Position in [`Spot::NAMED`] and in a [`SnapMap`].
    const fn index(self) -> usize {
        self as usize
    }

    /// The edge this spot lies on, or `None` for a corner.
    pub const fn edge(self) -> Option<Direction> {
        match self {
            Self::Top => Some(Direction::Up),
            Self::Bottom => Some(Direction::Down),
            Self::Left => Some(Direction::Left),
            Self::Right => Some(Direction::Right),
            _ => None,
        }
    }

    /// The spot under a point, if it is close enough to the border.
    fn at(point: Point, frame: Rect, margin: f64, corner: f64) -> Option<Self> {
        if !frame.contains(point) {
            return None;
        }
        // Displays end one point before the next one starts.
        let left = point.x - frame.x;
        let right = frame.right() - 1.0 - point.x;
        let top = point.y - frame.y;
        let bottom = frame.bottom() - 1.0 - point.y;
        match () {
            () if left <= corner && top <= corner => Some(Self::TopLeft),
            () if right <= corner && top <= corner => Some(Self::TopRight),
            () if left <= corner && bottom <= corner => Some(Self::BottomLeft),
            () if right <= corner && bottom <= corner => Some(Self::BottomRight),
            () if top <= margin => Some(Self::Top),
            () if bottom <= margin => Some(Self::Bottom),
            () if left <= margin => Some(Self::Left),
            () if right <= margin => Some(Self::Right),
            () => None,
        }
    }
}

/// What dragging a window to a spot does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SnapAction {
    /// Nothing.
    Off,
    /// Always the same place.
    Fill(Action),
    /// Half of the display on this side. Near the ends of the edge it becomes
    /// the top or bottom half.
    Half,
    /// The edge is split into halves.
    Halves,
    /// The edge is split into thirds. Sliding on from the first or last one
    /// joins two of them.
    Thirds,
    /// The edge is split into fourths, which join in the same way.
    Fourths,
    /// Thirds of the edge at half depth.
    Sixths,
    /// Fourths of the edge at half depth.
    Eighths,
}

impl SnapAction {
    const NAMED: [(Self, &'static str); 7] = [
        (Self::Off, "off"),
        (Self::Half, "half"),
        (Self::Halves, "halves"),
        (Self::Thirds, "thirds"),
        (Self::Fourths, "fourths"),
        (Self::Sixths, "sixths"),
        (Self::Eighths, "eighths"),
    ];

    /// The name used in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            Self::Fill(action) => action.id(),
            _ => Self::NAMED
                .iter()
                .find(|(action, _)| *action == self)
                .map_or("off", |(_, name)| name),
        }
    }

    /// Look a name up. Actions without a fixed region are not accepted.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.trim();
        Self::NAMED
            .iter()
            .find(|(_, id)| id.eq_ignore_ascii_case(name))
            .map(|(action, _)| *action)
            .or_else(|| {
                Action::from_id(name)
                    .filter(|action| action.kind().region(true).is_some())
                    .map(Self::Fill)
            })
    }

    /// The choices that make sense for a spot.
    pub fn choices(spot: Spot) -> Vec<Self> {
        let mut list = vec![Self::Off];
        match spot.edge() {
            Some(Direction::Left | Direction::Right) => {
                list.extend([Self::Half, Self::Halves, Self::Thirds, Self::Fourths]);
            }
            Some(Direction::Up | Direction::Down) => {
                list.extend([
                    Self::Halves,
                    Self::Thirds,
                    Self::Fourths,
                    Self::Sixths,
                    Self::Eighths,
                ]);
            }
            None => {}
        }
        list.extend(
            Action::ALL
                .iter()
                .filter(|action| action.kind().region(true).is_some())
                .map(|action| Self::Fill(*action)),
        );
        list
    }
}

/// The snap action of every spot on one display orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapMap([SnapAction; 8]);

impl SnapMap {
    /// The layout Magnet and Rectangle use on landscape displays.
    pub const LANDSCAPE: Self = Self([
        SnapAction::Fill(Action::TopLeft),
        SnapAction::Fill(Action::Maximize),
        SnapAction::Fill(Action::TopRight),
        SnapAction::Half,
        SnapAction::Half,
        SnapAction::Fill(Action::BottomLeft),
        SnapAction::Thirds,
        SnapAction::Fill(Action::BottomRight),
    ]);

    /// The layout for portrait displays.
    pub const PORTRAIT: Self = Self([
        SnapAction::Fill(Action::TopLeft),
        SnapAction::Fill(Action::Maximize),
        SnapAction::Fill(Action::TopRight),
        SnapAction::Thirds,
        SnapAction::Thirds,
        SnapAction::Fill(Action::BottomLeft),
        SnapAction::Halves,
        SnapAction::Fill(Action::BottomRight),
    ]);

    /// The action of a spot.
    pub fn get(&self, spot: Spot) -> SnapAction {
        self.0.get(spot.index()).copied().unwrap_or(SnapAction::Off)
    }

    /// Change the action of a spot.
    pub fn set(&mut self, spot: Spot, action: SnapAction) {
        if let Some(slot) = self.0.get_mut(spot.index()) {
            *slot = action;
        }
    }
}

/// Settings for snapping by dragging.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapRules {
    /// Snap windows that are dragged to the border.
    pub enabled: bool,
    /// Spots on landscape displays.
    pub landscape: SnapMap,
    /// Spots on portrait displays.
    pub portrait: SnapMap,
    /// How close to an edge the pointer must be.
    pub margin: u16,
    /// Size of the corner spots.
    pub corner: u16,
    /// How far from its ends a side still gives the top or bottom half.
    pub ends: u16,
    /// Wait this long at an edge that continues on another display, so that
    /// simply crossing over does not flash a preview.
    pub crossing_ms: u16,
    /// Only snap while these keys are held. Empty means always.
    pub required: Modifiers,
    /// Show the custom zones while these keys are held. Empty turns it off.
    pub zone_keys: Modifiers,
    /// Give a snapped window its old size back when it is dragged away.
    pub release: bool,
    /// Tap the trackpad when the target changes.
    pub haptics: bool,
}

impl Default for SnapRules {
    fn default() -> Self {
        Self {
            enabled: true,
            landscape: SnapMap::LANDSCAPE,
            portrait: SnapMap::PORTRAIT,
            margin: 5,
            corner: 20,
            ends: 145,
            crossing_ms: 150,
            required: Modifiers::NONE,
            zone_keys: Modifiers::SHIFT,
            release: true,
            haptics: true,
        }
    }
}

/// Where a dragged window would land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// The display, by position in the display order.
    pub display: usize,
    /// The frame the window would get.
    pub frame: Rect,
    /// The region it would fill, unless several zones were joined.
    pub region: Option<Region>,
    /// The spot it comes from, or `None` for a zone.
    pub spot: Option<Spot>,
}

/// What changed after the pointer moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Nothing to do.
    Same,
    /// Show this target.
    Show(Target),
    /// Hide the preview.
    Hide,
    /// Look again after this many seconds even if the pointer stays put.
    Wait(f64),
}

/// The surroundings a drag happens in.
#[derive(Clone, Copy, Debug)]
pub struct Scene<'a> {
    /// Connected displays.
    pub displays: &'a Displays,
    /// Gaps and regions.
    pub rules: &'a Rules,
    /// Snap settings.
    pub snap: &'a SnapRules,
    /// User-defined zones.
    pub zones: &'a [Region],
}

/// Follows one drag and decides which target is active.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tracker {
    target: Option<Target>,
    waiting: Option<(Spot, usize, f64)>,
}

impl Tracker {
    /// The active target.
    pub fn target(&self) -> Option<Target> {
        self.target
    }

    /// Update the target for a pointer position. `now` is in seconds.
    pub fn update(&mut self, point: Point, held: Modifiers, now: f64, scene: Scene<'_>) -> Change {
        let zoning = !scene.snap.zone_keys.is_empty()
            && held.has(scene.snap.zone_keys)
            && !scene.zones.is_empty();
        if zoning {
            self.waiting = None;
            return self.switch(zone_target(point, scene));
        }
        let allowed = scene.snap.enabled && held.has(scene.snap.required);
        let found = if allowed {
            spot_target(point, scene, self.target)
        } else {
            None
        };
        let Some((target, spot)) = found else {
            self.waiting = None;
            return self.switch(None);
        };
        let crossing = spot
            .edge()
            .is_some_and(|edge| scene.displays.is_shared_edge(target.display, edge, point));
        let active = self.target.is_some_and(|old| old.display == target.display);
        if crossing && !active {
            let delay = f64::from(scene.snap.crossing_ms) / 1000.0;
            let since = match self.waiting {
                Some((old, display, since)) if old == spot && display == target.display => since,
                _ => now,
            };
            self.waiting = Some((spot, target.display, since));
            let left = delay - (now - since);
            if left > 0.0 {
                return match self.switch(None) {
                    Change::Same => Change::Wait(left),
                    change => change,
                };
            }
        }
        self.waiting = None;
        self.switch(Some(target))
    }

    fn switch(&mut self, target: Option<Target>) -> Change {
        if self.target == target {
            return Change::Same;
        }
        self.target = target;
        target.map_or(Change::Hide, Change::Show)
    }
}

/// The target for a pointer near the border of a display.
fn spot_target(point: Point, scene: Scene<'_>, previous: Option<Target>) -> Option<(Target, Spot)> {
    let index = scene.displays.at(point)?;
    let display = scene.displays.get(index)?;
    let frame = display.frame;
    let snap = scene.snap;
    let spot = Spot::at(point, frame, f64::from(snap.margin), f64::from(snap.corner))?;
    let map = if display.is_landscape() {
        snap.landscape
    } else {
        snap.portrait
    };
    let edge = spot.edge();
    let vertical = matches!(edge, Some(Direction::Left | Direction::Right));
    // Position along the edge from 0 to 1, and the distance to both ends.
    let (along, before, after) = if vertical {
        let y = point.y - frame.y;
        (y / frame.h, y, frame.h - y)
    } else {
        let x = point.x - frame.x;
        (x / frame.w, x, frame.w - x)
    };
    let split = |parts: u8, half_depth: bool| {
        let last = parts - 1;
        let cell = (along * f64::from(parts))
            .floor()
            .clamp(0.0, f64::from(last));
        // The clamp above keeps the value inside the range of u8.
        let cell = cell as u8;
        let (rows, row) = match (half_depth, edge) {
            (true, Some(Direction::Down)) => (2, 1),
            (true, _) => (2, 0),
            (false, _) => (1, 0),
        };
        let build = |start: u8, length: u8| {
            let region = Region::new(parts, rows, start, row, length, 1)?;
            Some(if vertical {
                region.transposed()
            } else {
                region
            })
        };
        let joined = previous
            .filter(|old| old.display == index && old.spot.and_then(Spot::edge) == edge)
            .and_then(|old| old.region)
            .map(|old| if vertical { old.transposed() } else { old })
            .filter(|old| old.grid() == (parts, rows))
            .map(Region::cells);
        match joined {
            Some((0, _, length, _)) if length < parts && cell > 0 && cell < last => {
                build(0, cell + 1)
            }
            Some((start, _, length, _))
                if start > 0 && start + length == parts && cell > 0 && cell < last =>
            {
                build(cell, parts - cell)
            }
            _ => build(cell, 1),
        }
    };
    let region = match map.get(spot) {
        SnapAction::Off => return None,
        SnapAction::Fill(action) => action.kind().region(display.is_landscape())?,
        SnapAction::Half => {
            let ends = f64::from(snap.ends).min(frame.h / 4.0);
            let side = match edge? {
                Direction::Left | Direction::Right if before <= ends => Direction::Up,
                Direction::Left | Direction::Right if after <= ends => Direction::Down,
                side => side,
            };
            Kind::Side(side).region(true)?
        }
        SnapAction::Halves => split(2, false)?,
        SnapAction::Thirds => split(3, false)?,
        SnapAction::Fourths => split(4, false)?,
        SnapAction::Sixths => split(3, true)?,
        SnapAction::Eighths => split(4, true)?,
    };
    let target = Target {
        display: index,
        frame: scene.rules.region_frame(region, display),
        region: Some(region),
        spot: Some(spot),
    };
    Some((target, spot))
}

/// The zone under the pointer. Close to the border between zones that form a
/// rectangle together, all of them are joined.
fn zone_target(point: Point, scene: Scene<'_>) -> Option<Target> {
    const REACH: f64 = 18.0;
    let index = scene.displays.at(point)?;
    let display = scene.displays.get(index)?;
    let frames: Vec<_> = scene
        .zones
        .iter()
        .map(|zone| display.orient(*zone))
        .map(|zone| (zone, scene.rules.region_frame(zone, display)))
        .collect();
    let single = |region, frame| Target {
        display: index,
        frame,
        region: Some(region),
        spot: None,
    };
    let near: Vec<_> = frames
        .iter()
        .filter(|(_, frame)| frame.inset(-REACH, -REACH, -REACH, -REACH).contains(point))
        .collect();
    if near.len() > 1 {
        let bounds = near
            .iter()
            .skip(1)
            .fold(near.first()?.1, |all, (_, frame)| {
                Rect::from_edges(
                    all.x.min(frame.x),
                    all.y.min(frame.y),
                    all.right().max(frame.right()),
                    all.bottom().max(frame.bottom()),
                )
            });
        if tiles_exactly(&near, bounds, f64::from(scene.rules.gaps.inner)) {
            return Some(Target {
                display: index,
                frame: bounds,
                region: None,
                spot: None,
            });
        }
    }
    let smallest = |list: &mut dyn Iterator<Item = &(Region, Rect)>| {
        list.min_by(|a, b| a.1.area().total_cmp(&b.1.area()))
            .copied()
    };
    smallest(&mut frames.iter().filter(|(_, frame)| frame.contains(point)))
        .or_else(|| smallest(&mut near.into_iter()))
        .map(|(region, frame)| single(region, frame))
}

/// Whether zones cover their common bounds without overlapping, apart from
/// the gaps between them.
fn tiles_exactly(zones: &[&(Region, Rect)], bounds: Rect, gap: f64) -> bool {
    let grown = |frame: Rect| {
        Rect::from_edges(
            frame.x,
            frame.y,
            if frame.right() < bounds.right() {
                frame.right() + gap
            } else {
                frame.right()
            },
            if frame.bottom() < bounds.bottom() {
                frame.bottom() + gap
            } else {
                frame.bottom()
            },
        )
    };
    let total: f64 = zones.iter().map(|(_, frame)| grown(*frame).area()).sum();
    let overlaps = zones.iter().enumerate().any(|(index, (_, a))| {
        zones
            .iter()
            .skip(index + 1)
            .any(|(_, b)| a.overlap(*b) > 0.0)
    });
    // Rounding may move a grid line by a point.
    !overlaps && (total - bounds.area()).abs() <= bounds.w.max(bounds.h) * 2.0
}

/// How a window changed since the mouse button went down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// It has not changed.
    Still,
    /// It is being moved.
    Moving,
    /// It is being resized.
    Resizing,
}

impl Motion {
    /// Compare the frame at mouse down with the current one.
    pub fn between(start: Rect, now: Rect) -> Self {
        if !start.same_size(now, 0.5) {
            Self::Resizing
        } else if start.near(now, 0.5) {
            Self::Still
        } else {
            Self::Moving
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::Display;
    use crate::placement::Gaps;

    fn displays(count: u32) -> Displays {
        Displays::new(
            (0..count)
                .map(|id| {
                    let frame = Rect::new(f64::from(id) * 2560.0, 0.0, 2560.0, 1440.0);
                    Display {
                        id,
                        frame,
                        visible: frame.inset(0.0, 30.0, 0.0, 44.0),
                    }
                })
                .collect(),
        )
    }

    fn portrait() -> Displays {
        let frame = Rect::new(0.0, 0.0, 1440.0, 2560.0);
        Displays::new(vec![Display {
            id: 1,
            frame,
            visible: frame,
        }])
    }

    struct Bench {
        displays: Displays,
        rules: Rules,
        snap: SnapRules,
        zones: Vec<Region>,
        tracker: Tracker,
        now: f64,
    }

    impl Bench {
        fn new(displays: Displays) -> Self {
            Self {
                displays,
                rules: Rules::default(),
                snap: SnapRules::default(),
                zones: Vec::new(),
                tracker: Tracker::default(),
                now: 0.0,
            }
        }

        fn go(&mut self, x: f64, y: f64, held: Modifiers) -> Change {
            let scene = Scene {
                displays: &self.displays,
                rules: &self.rules,
                snap: &self.snap,
                zones: &self.zones,
            };
            self.tracker.update(Point::new(x, y), held, self.now, scene)
        }

        fn region(&mut self, x: f64, y: f64) -> Option<String> {
            self.go(x, y, Modifiers::NONE);
            self.tracker
                .target()
                .and_then(|target| target.region)
                .map(|region| region.to_string())
        }
    }

    #[test]
    fn landscape_edges_match_magnet() {
        for (x, y, expected) in [
            (0.0, 700.0, "2x1:0,0,1,1"),
            (2559.0, 700.0, "2x1:1,0,1,1"),
            (0.0, 100.0, "1x2:0,0,1,1"),
            (2559.0, 1350.0, "1x2:0,1,1,1"),
            (1200.0, 0.0, "1x1:0,0,1,1"),
            (3.0, 12.0, "2x2:0,0,1,1"),
            (2550.0, 3.0, "2x2:1,0,1,1"),
            (12.0, 1439.0, "2x2:0,1,1,1"),
            (2555.0, 1430.0, "2x2:1,1,1,1"),
        ] {
            let mut bench = Bench::new(displays(1));
            assert_eq!(bench.region(x, y).as_deref(), Some(expected), "{x},{y}");
        }
        assert_eq!(Bench::new(displays(1)).region(1200.0, 700.0), None);
        assert_eq!(Bench::new(displays(1)).region(6.0, 700.0), None);
    }

    #[test]
    fn thirds_join_when_sliding_from_an_outer_one() {
        let mut bench = Bench::new(displays(1));
        let mut path = |x: f64| bench.region(x, 1439.0).unwrap();
        assert_eq!(path(1280.0), "3x1:1,0,1,1");
        assert_eq!(path(300.0), "3x1:0,0,1,1");
        assert_eq!(path(1000.0), "3x1:0,0,2,1");
        assert_eq!(path(1500.0), "3x1:0,0,2,1");
        assert_eq!(path(2300.0), "3x1:2,0,1,1");
        assert_eq!(path(1500.0), "3x1:1,0,2,1");
        assert_eq!(path(300.0), "3x1:0,0,1,1");
    }

    #[test]
    fn fourths_grow_from_the_side_they_started_at() {
        let mut bench = Bench::new(displays(1));
        bench.snap.landscape.set(Spot::Bottom, SnapAction::Fourths);
        let mut path = |x: f64| bench.region(x, 1439.0).unwrap();
        assert_eq!(path(300.0), "4x1:0,0,1,1");
        assert_eq!(path(900.0), "4x1:0,0,2,1");
        assert_eq!(path(1500.0), "4x1:0,0,3,1");
        assert_eq!(path(900.0), "4x1:0,0,2,1");
        assert_eq!(path(2400.0), "4x1:3,0,1,1");
        assert_eq!(path(900.0), "4x1:1,0,3,1");
    }

    #[test]
    fn sixths_use_the_half_next_to_the_edge() {
        let mut bench = Bench::new(displays(1));
        bench.snap.landscape.set(Spot::Top, SnapAction::Sixths);
        bench.snap.landscape.set(Spot::Bottom, SnapAction::Sixths);
        assert_eq!(bench.region(300.0, 0.0).as_deref(), Some("3x2:0,0,1,1"));
        assert_eq!(bench.region(300.0, 1439.0).as_deref(), Some("3x2:0,1,1,1"));
    }

    #[test]
    fn portrait_sides_give_rows() {
        let mut bench = Bench::new(portrait());
        assert_eq!(bench.region(0.0, 400.0).as_deref(), Some("1x3:0,0,1,1"));
        assert_eq!(bench.region(0.0, 1200.0).as_deref(), Some("1x3:0,0,1,2"));
        assert_eq!(bench.region(0.0, 2300.0).as_deref(), Some("1x3:0,2,1,1"));
        assert_eq!(bench.region(200.0, 2559.0).as_deref(), Some("2x1:0,0,1,1"));
    }

    #[test]
    fn crossing_to_another_display_waits_before_showing() {
        let mut bench = Bench::new(displays(2));
        let edge = (2558.0, 700.0);
        assert_eq!(
            bench.go(edge.0, edge.1, Modifiers::NONE),
            Change::Wait(0.15)
        );
        bench.now = 0.05;
        // Passing through resets the wait on the other side.
        assert!(matches!(
            bench.go(2561.0, 700.0, Modifiers::NONE),
            Change::Wait(_)
        ));
        assert_eq!(bench.go(2700.0, 700.0, Modifiers::NONE), Change::Same);
        bench.now = 1.0;
        bench.go(edge.0, edge.1, Modifiers::NONE);
        bench.now = 1.2;
        assert!(matches!(
            bench.go(edge.0, edge.1, Modifiers::NONE),
            Change::Show(_)
        ));
        // The outer edge reacts at once.
        assert!(matches!(
            bench.go(0.0, 700.0, Modifiers::NONE),
            Change::Show(_)
        ));
        assert_eq!(bench.go(600.0, 700.0, Modifiers::NONE), Change::Hide);
        assert_eq!(bench.go(601.0, 700.0, Modifiers::NONE), Change::Same);
    }

    #[test]
    fn modifiers_and_the_switch_are_respected() {
        let mut bench = Bench::new(displays(1));
        bench.snap.required = Modifiers::OPTION;
        assert_eq!(bench.go(0.0, 700.0, Modifiers::NONE), Change::Same);
        assert!(matches!(
            bench.go(0.0, 700.0, Modifiers::OPTION),
            Change::Show(_)
        ));
        bench.snap.enabled = false;
        assert_eq!(bench.go(0.0, 700.0, Modifiers::OPTION), Change::Hide);
    }

    #[test]
    fn zones_appear_while_their_key_is_held() {
        let mut bench = Bench::new(displays(1));
        bench.zones = vec![
            Region::fixed(4, 1, 0, 0, 1, 1),
            Region::fixed(4, 1, 1, 0, 2, 1),
            Region::fixed(4, 1, 3, 0, 1, 1),
        ];
        bench.rules.gaps = Gaps::uniform(10);
        assert_eq!(bench.go(300.0, 700.0, Modifiers::NONE), Change::Same);
        bench.go(300.0, 700.0, Modifiers::SHIFT);
        let zone = bench.tracker.target().and_then(|target| target.region);
        assert_eq!(zone, bench.zones.first().copied());
        // On the border of two zones both are joined, including the gap.
        bench.go(645.0, 700.0, Modifiers::SHIFT);
        let joined = bench.tracker.target().map(|target| target.frame);
        assert_eq!(
            joined.map(|frame| (frame.x, frame.right())),
            Some((10.0, 1913.0))
        );
        assert_eq!(bench.go(300.0, 700.0, Modifiers::NONE), Change::Hide);
    }

    #[test]
    fn overlapping_zones_prefer_the_smaller_one() {
        let mut bench = Bench::new(displays(1));
        let small = Region::fixed(4, 4, 1, 1, 2, 2);
        bench.zones = vec![Region::FULL, small];
        bench.go(1280.0, 700.0, Modifiers::SHIFT);
        assert_eq!(
            bench.tracker.target().and_then(|target| target.region),
            Some(small)
        );
    }

    #[test]
    fn snap_actions_have_stable_names() {
        for (spot, _) in Spot::NAMED {
            for action in SnapAction::choices(spot) {
                assert_eq!(SnapAction::from_name(action.name()), Some(action));
            }
        }
        assert_eq!(SnapAction::from_name("restore"), None);
        assert_eq!(SnapAction::from_name(""), None);
        for (index, (spot, _)) in Spot::NAMED.iter().enumerate() {
            assert_eq!(spot.index(), index);
        }
    }

    #[test]
    fn motion_tells_moving_from_resizing() {
        let start = Rect::new(10.0, 10.0, 400.0, 300.0);
        let moved = start.at(Point::new(50.0, 10.0));
        assert_eq!(Motion::between(start, start), Motion::Still);
        assert_eq!(Motion::between(start, moved), Motion::Moving);
        let resized = start.sized(420.0, 300.0);
        assert_eq!(Motion::between(start, resized), Motion::Resizing);
    }
}
