//! Turns an action into the frame a window should get.

use crate::action::{Action, Kind, Resize, corner_region, side_region};
use crate::display::{Display, Displays, contact, transfer};
use crate::geometry::{Direction, Edges, Rect};
use crate::history::Placed;
use crate::parse::InvalidText;
use crate::region::Region;
use std::fmt;
use std::str::FromStr;

/// Empty space around and between windows, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gaps {
    /// Between neighbouring windows.
    pub inner: u16,
    /// Along the top edge of the display.
    pub top: u16,
    /// Along the bottom edge.
    pub bottom: u16,
    /// Along the left edge.
    pub left: u16,
    /// Along the right edge.
    pub right: u16,
}

impl Gaps {
    /// The largest accepted gap.
    pub const MAX: u16 = 200;

    /// The same gap on every side and between windows.
    pub const fn uniform(gap: u16) -> Self {
        Self {
            inner: gap,
            top: gap,
            bottom: gap,
            left: gap,
            right: gap,
        }
    }

    /// The part of a display windows may use.
    pub fn area(self, visible: Rect) -> Rect {
        visible.inset(
            f64::from(self.left),
            f64::from(self.top),
            f64::from(self.right),
            f64::from(self.bottom),
        )
    }

    /// How far from an edge a window may be and still count as touching it.
    fn tolerance(self) -> f64 {
        4.0 + f64::from(
            self.top
                .max(self.bottom)
                .max(self.left)
                .max(self.right)
                .max(self.inner),
        )
    }
}

/// What pressing the same shortcut again does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Repeat {
    /// Travel to the display in that direction, otherwise cycle sizes.
    #[default]
    Smart,
    /// Always cycle sizes.
    Cycle,
    /// Always travel through the displays.
    Displays,
    /// Do nothing.
    Nothing,
}

impl Repeat {
    /// Every mode with its settings name.
    pub const NAMED: [(Self, &'static str); 4] = [
        (Self::Smart, "smart"),
        (Self::Cycle, "cycle"),
        (Self::Displays, "displays"),
        (Self::Nothing, "nothing"),
    ];
}

/// A share of the display, such as 2/3.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Share {
    part: u8,
    whole: u8,
}

impl Share {
    /// One half, where every cycle starts.
    pub const HALF: Self = Self { part: 1, whole: 2 };
    /// The shares offered in the settings.
    pub const CHOICES: [Self; 5] = [
        Self::HALF,
        Self { part: 2, whole: 3 },
        Self { part: 3, whole: 4 },
        Self { part: 1, whole: 4 },
        Self { part: 1, whole: 3 },
    ];

    /// A share between zero and one, or `None`.
    pub const fn new(part: u8, whole: u8) -> Option<Self> {
        if part > 0 && part < whole && whole <= 24 {
            Some(Self { part, whole })
        } else {
            None
        }
    }
}

impl fmt::Display for Share {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.part, self.whole)
    }
}

impl FromStr for Share {
    type Err = InvalidText;

    fn from_str(text: &str) -> Result<Self, InvalidText> {
        let number = |text: &str| text.trim().parse().ok();
        text.split_once('/')
            .and_then(|(part, whole)| Self::new(number(part)?, number(whole)?))
            .ok_or(InvalidText {
                expected: "a share such as 2/3",
            })
    }
}

/// Settings that influence where windows go.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    /// Space around and between windows.
    pub gaps: Gaps,
    /// Keep the outer gaps when a window fills the display.
    pub gaps_when_maximized: bool,
    /// What a repeated shortcut does.
    pub repeat: Repeat,
    /// Shares visited after one half when a shortcut is repeated.
    pub cycle: Vec<Share>,
    /// Points added or removed by the resize actions.
    pub step: u16,
    /// Percentage of the display used by "almost maximize".
    pub almost: u8,
    /// Pressing maximize again returns to the previous frame.
    pub maximize_toggles: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            gaps: Gaps::default(),
            gaps_when_maximized: true,
            repeat: Repeat::Smart,
            cycle: vec![Share { part: 2, whole: 3 }, Share { part: 1, whole: 3 }],
            step: 30,
            almost: 90,
            maximize_toggles: false,
        }
    }
}

impl Rules {
    /// The share for a repeat count. The first press always gives one half.
    fn share(&self, step: u16) -> Share {
        let others: Vec<_> = self
            .cycle
            .iter()
            .copied()
            .filter(|share| *share != Share::HALF)
            .collect();
        match usize::from(step) % (others.len() + 1) {
            0 => Share::HALF,
            index => others.get(index - 1).copied().unwrap_or(Share::HALF),
        }
    }

    /// The frame of a region on a display.
    pub fn region_frame(&self, region: Region, display: &Display) -> Rect {
        if region == Region::FULL && !self.gaps_when_maximized {
            return display.visible.rounded();
        }
        let gap = f64::from(self.gaps.inner);
        region.frame(self.gaps.area(display.visible), gap)
    }
}

/// Everything known about the window an action applies to.
#[derive(Clone, Copy, Debug)]
pub struct Subject<'a> {
    /// The frame of the window right now.
    pub window: Rect,
    /// Its last placement, if it still sits there.
    pub placed: Option<Placed>,
    /// The frame to return to, if there is one.
    pub original: Option<Rect>,
    /// Connected displays.
    pub displays: &'a Displays,
    /// User-defined zones.
    pub zones: &'a [Region],
}

/// Where a window should go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// The frame to set.
    pub frame: Rect,
    /// The display it is on, by position in the display order.
    pub display: usize,
    /// The region it fills, if any.
    pub region: Option<Region>,
    /// The action whose place the window takes. A left half that travels to
    /// the previous display arrives as a right half.
    pub action: Option<Action>,
    /// How often the action has been repeated.
    pub step: u16,
    /// The window returns to its frame from before the first action.
    pub restores: bool,
}

impl Plan {
    /// The edges the window should keep touching if it cannot take the exact
    /// size.
    pub fn anchor(&self) -> Edges {
        self.region.map_or(Edges::NONE, Region::outer_edges)
    }

    /// The history entry for this plan.
    pub fn placed(&self, frame: Rect) -> Placed {
        Placed {
            action: self.action,
            region: self.region,
            step: self.step,
            ..Placed::at(frame, self.display)
        }
    }
}

/// Why an action could not be carried out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No display is connected.
    NoDisplay,
    /// There is no such display.
    MissingDisplay,
    /// There is no zone with this number.
    MissingZone,
    /// The window was never placed, so there is nothing to return to.
    NothingToRestore,
    /// The action does not move a single window.
    NotAPlacement,
    /// The window is already there.
    Unchanged,
}

/// Work out where `action` puts the window.
///
/// # Errors
///
/// Says why the window stays where it is.
pub fn plan(action: Action, subject: Subject<'_>, rules: &Rules) -> Result<Plan, Refusal> {
    let displays = subject.displays;
    let home = displays
        .of_window(subject.window)
        .ok_or(Refusal::NoDisplay)?;
    let screen = *displays.get(home).ok_or(Refusal::NoDisplay)?;
    let area = rules.gaps.area(screen.visible);
    let repeated = subject
        .placed
        .filter(|placed| placed.action == Some(action));
    let step = repeated.map_or(0, |placed| placed.step.wrapping_add(1));

    let free = |frame: Rect| Plan {
        frame: frame.rounded(),
        display: home,
        region: None,
        action: Some(action),
        step: 0,
        restores: false,
    };
    let fill = |region: Region, display: usize, action: Action, step: u16| {
        let target = displays.get(display).ok_or(Refusal::MissingDisplay)?;
        Ok(Plan {
            frame: rules.region_frame(region, target),
            display,
            region: Some(region),
            action: Some(action),
            step,
            restores: false,
        })
    };

    match action.kind() {
        Kind::Side(side) => {
            if repeated.is_some()
                && let Some(target) = travel(displays, home, side, rules.repeat)
            {
                let (landing, side) = match side {
                    Direction::Left => (Action::RightHalf, Direction::Right),
                    Direction::Right => (Action::LeftHalf, Direction::Left),
                    Direction::Up => (Action::BottomHalf, Direction::Down),
                    Direction::Down => (Action::TopHalf, Direction::Up),
                };
                return fill(side_region(side, 1, 2), target, landing, 0);
            }
            let step = cycle_step(rules.repeat, step);
            let share = rules.share(step);
            fill(
                side_region(side, share.part, share.whole),
                home,
                action,
                step,
            )
        }
        Kind::Corner(h, v) => {
            if repeated.is_some()
                && rules.repeat == Repeat::Displays
                && let Some(target) = displays.step(home, true)
            {
                return fill(corner_region(h, v, 1, 2), target, action, 0);
            }
            let step = cycle_step(rules.repeat, step);
            let share = rules.share(step);
            fill(
                corner_region(h, v, share.part, share.whole),
                home,
                action,
                step,
            )
        }
        Kind::Region { region, turns } => {
            let on = |display: usize| match displays.get(display) {
                Some(display) if turns => display.orient(region),
                _ => region,
            };
            if repeated.is_some()
                && rules.repeat == Repeat::Displays
                && let Some(target) = displays.step(home, true)
            {
                return fill(on(target), target, action, 0);
            }
            let step = cycle_step(rules.repeat, step);
            fill(advanced(on(home), step), home, action, step)
        }
        Kind::Maximize => {
            if repeated.is_some() && rules.maximize_toggles {
                return restore(&subject);
            }
            if repeated.is_some()
                && rules.repeat == Repeat::Displays
                && let Some(target) = displays.step(home, true)
            {
                return fill(Region::FULL, target, action, 0);
            }
            fill(Region::FULL, home, action, 0)
        }
        Kind::Zone(index) => {
            let zone = *subject
                .zones
                .get(usize::from(index))
                .ok_or(Refusal::MissingZone)?;
            let on = |display: usize| {
                displays
                    .get(display)
                    .map_or(zone, |display| display.orient(zone))
            };
            if repeated.is_some()
                && rules.repeat == Repeat::Displays
                && let Some(target) = displays.step(home, true)
            {
                return fill(on(target), target, action, 0);
            }
            fill(on(home), home, action, 0)
        }
        Kind::AlmostMaximize => {
            let share = f64::from(rules.almost.clamp(20, 100)) / 100.0;
            let (w, h) = (area.w * share, area.h * share);
            Ok(free(centered(area, w, h)))
        }
        Kind::Stretch(axis) => {
            let window = subject.window;
            Ok(free(match axis {
                Resize::Height => Rect::new(window.x, area.y, window.w, area.h),
                Resize::Width => Rect::new(area.x, window.y, area.w, window.h),
                Resize::Both => area,
            }))
        }
        Kind::Center { raised } => {
            let window = subject.window;
            let mut frame = centered(area, window.w.min(area.w), window.h.min(area.h));
            if raised {
                // A quarter of the free height above, three quarters below.
                frame.y = area.y + (area.h - frame.h) / 4.0;
            }
            Ok(free(frame))
        }
        Kind::Grow(axis) => Ok(free(resized(
            subject.window,
            area,
            axis,
            f64::from(rules.step),
            rules.gaps.tolerance(),
        ))),
        Kind::Shrink(axis) => Ok(free(resized(
            subject.window,
            area,
            axis,
            -f64::from(rules.step),
            rules.gaps.tolerance(),
        ))),
        Kind::Push(side) => {
            let window = subject.window;
            let frame = pushed(window, area, side);
            let there = frame.near(window, crate::history::TOLERANCE);
            if there
                && rules.repeat != Repeat::Nothing
                && let Some(target) = travel(displays, home, side, rules.repeat)
                && let Some(screen) = displays.get(target)
            {
                let area = rules.gaps.area(screen.visible);
                let moved = transfer(
                    window,
                    rules.gaps.area(display_visible(displays, home)?),
                    area,
                    4.0,
                );
                return Ok(Plan {
                    display: target,
                    ..free(pushed(moved, area, side.opposite()))
                });
            }
            Ok(free(frame))
        }
        Kind::CycleDisplay { forward } => {
            let target = displays
                .step(home, forward)
                .ok_or(Refusal::MissingDisplay)?;
            moved_to(&subject, rules, home, target)
        }
        Kind::Display(index) => {
            let target = usize::from(index);
            if displays.get(target).is_none() {
                return Err(Refusal::MissingDisplay);
            }
            if target == home {
                return Err(Refusal::Unchanged);
            }
            moved_to(&subject, rules, home, target)
        }
        Kind::Restore => restore(&subject),
        _ => Err(Refusal::NotAPlacement),
    }
}

/// Fill any region on the display the window is on.
///
/// # Errors
///
/// Fails if the window is not on any display.
pub fn plan_region(region: Region, subject: Subject<'_>, rules: &Rules) -> Result<Plan, Refusal> {
    let display = subject
        .displays
        .of_window(subject.window)
        .ok_or(Refusal::NoDisplay)?;
    let screen = subject.displays.get(display).ok_or(Refusal::NoDisplay)?;
    Ok(Plan {
        frame: rules.region_frame(region, screen),
        display,
        region: Some(region),
        action: None,
        step: 0,
        restores: false,
    })
}

/// Put a window that could not take the planned size in the best spot.
///
/// The window keeps touching the outer edges of its region. On an axis without
/// a single such edge it is centered, unless the difference is only the few
/// points a terminal rounds away. It never leaves the usable area.
pub fn settled(plan: &Plan, actual: Rect, area: Rect) -> Rect {
    const ROUNDING: f64 = 24.0;
    let anchor = plan.anchor();
    let axis = |start: f64, planned: f64, length: f64, near: Edges, far: Edges| {
        let slack = planned - length;
        match (anchor.has(near), anchor.has(far)) {
            (false, true) => start + slack,
            (true, false) => start,
            _ if slack.abs() <= ROUNDING => start,
            _ => start + (slack / 2.0).floor(),
        }
    };
    let target = plan.frame;
    Rect::new(
        axis(target.x, target.w, actual.w, Edges::LEFT, Edges::RIGHT),
        axis(target.y, target.h, actual.h, Edges::TOP, Edges::BOTTOM),
        actual.w,
        actual.h,
    )
    .slid_into(area)
}

/// The frame a window snapped earlier gets back when it is dragged away. The
/// pointer keeps its relative place on the title bar.
pub fn released(snapped: Rect, original: Rect, pointer: crate::geometry::Point) -> Rect {
    let share = ((pointer.x - snapped.x) / snapped.w).clamp(0.0, 1.0);
    // Stay clear of the rounded corner and the window buttons.
    let inset = (original.w / 2.0).min(40.0);
    let offset = (share * original.w).clamp(inset, original.w - inset);
    Rect::new(pointer.x - offset, snapped.y, original.w, original.h).rounded()
}

fn display_visible(displays: &Displays, index: usize) -> Result<Rect, Refusal> {
    displays
        .get(index)
        .map(|display| display.visible)
        .ok_or(Refusal::NoDisplay)
}

/// The display a repeated directional action goes to, if it travels at all.
fn travel(displays: &Displays, from: usize, side: Direction, repeat: Repeat) -> Option<usize> {
    match repeat {
        Repeat::Smart => displays.neighbour(from, side),
        Repeat::Displays => displays
            .neighbour(from, side)
            .or_else(|| displays.step(from, matches!(side, Direction::Right | Direction::Down))),
        Repeat::Cycle | Repeat::Nothing => None,
    }
}

fn cycle_step(repeat: Repeat, step: u16) -> u16 {
    match repeat {
        Repeat::Smart | Repeat::Cycle => step,
        Repeat::Displays | Repeat::Nothing => 0,
    }
}

/// The region a repeated press moves on to.
///
/// A block in the middle of the display changes its width. Every other block
/// walks over the grid, away from the edge it started at.
fn advanced(region: Region, step: u16) -> Region {
    if step == 0 {
        return region;
    }
    let (cols, rows) = region.grid();
    let (x, y, w, h) = region.cells();
    let middle = |start: u8, length: u8, count: u8| length < count && 2 * start + length == count;
    let widths = [
        Region::fixed(3, 1, 1, 0, 1, 1),
        Region::fixed(4, 1, 1, 0, 2, 1),
        Region::fixed(6, 1, 1, 0, 4, 1),
    ];
    if h == rows && middle(x, w, cols) {
        return cycled(&widths, region, step);
    }
    if w == cols && middle(y, h, rows) {
        return cycled(&widths.map(Region::transposed), region, step);
    }
    let (across, down) = (cols - w + 1, rows - h + 1);
    let total = u16::from(across) * u16::from(down);
    let index = u16::from(y) * u16::from(across) + u16::from(x);
    let step = step % total;
    let index = if index > 0 && index == total - 1 {
        (index + total - step) % total
    } else {
        (index + step) % total
    };
    let (row, column) = (index / u16::from(across), index % u16::from(across));
    let cell = |value: u16| u8::try_from(value).unwrap_or(0);
    Region::new(cols, rows, cell(column), cell(row), w, h).unwrap_or(region)
}

/// Walk a list that contains `start`, or begins with it otherwise.
fn cycled(list: &[Region], start: Region, step: u16) -> Region {
    let same = |a: Region, b: Region| (a.coverage() - b.coverage()).abs() < 1e-9;
    let mut all = Vec::with_capacity(list.len() + 1);
    match list.iter().position(|region| same(*region, start)) {
        Some(index) => {
            all.extend(list.iter().skip(index));
            all.extend(list.iter().take(index));
        }
        None => {
            all.push(start);
            all.extend(list);
        }
    }
    all.get(usize::from(step) % all.len())
        .copied()
        .unwrap_or(start)
}

fn centered(area: Rect, w: f64, h: f64) -> Rect {
    Rect::new(
        area.x + ((area.w - w) / 2.0).floor(),
        area.y + ((area.h - h) / 2.0).floor(),
        w,
        h,
    )
}

fn pushed(window: Rect, area: Rect, side: Direction) -> Rect {
    let mut frame = Rect::new(
        window.x,
        window.y,
        window.w.min(area.w),
        window.h.min(area.h),
    );
    match side {
        Direction::Left => frame.x = area.x,
        Direction::Right => frame.x = area.right() - frame.w,
        Direction::Up => frame.y = area.y,
        Direction::Down => frame.y = area.bottom() - frame.h,
    }
    frame.slid_into(area)
}

/// Grow or shrink around the center, keeping edges that touch the display.
fn resized(window: Rect, area: Rect, axis: Resize, delta: f64, tolerance: f64) -> Rect {
    let edges = contact(window, area, tolerance);
    let one = |start: f64, length: f64, low: f64, extent: f64, near: Edges, far: Edges| {
        // Never below a quarter of the display, unless it is smaller already.
        let floor = (extent / 4.0).min(length);
        let next = (length + delta).clamp(floor, extent);
        let start = match (edges.has(near), edges.has(far)) {
            (true, false) => start,
            (false, true) => start + length - next,
            _ => start - ((next - length) / 2.0).floor(),
        };
        (start.min(low + extent - next).max(low), next)
    };
    let (mut x, mut w) = (window.x, window.w);
    let (mut y, mut h) = (window.y, window.h);
    if axis != Resize::Height {
        (x, w) = one(x, w, area.x, area.w, Edges::LEFT, Edges::RIGHT);
    }
    if axis != Resize::Width {
        (y, h) = one(y, h, area.y, area.h, Edges::TOP, Edges::BOTTOM);
    }
    Rect::new(x, y, w, h)
}

/// Move to another display. A window that fills a region fills the same region
/// there; any other window keeps its size and place.
fn moved_to(subject: &Subject<'_>, rules: &Rules, from: usize, to: usize) -> Result<Plan, Refusal> {
    let source = subject.displays.get(from).ok_or(Refusal::NoDisplay)?;
    let target = subject.displays.get(to).ok_or(Refusal::MissingDisplay)?;
    if let Some(placed) = subject.placed
        && let Some(region) = placed.region
    {
        let turns = matches!(
            placed.action.map(Action::kind),
            Some(Kind::Region { turns: true, .. } | Kind::Zone(_))
        ) && source.is_landscape() != target.is_landscape();
        let region = if turns { region.transposed() } else { region };
        return Ok(Plan {
            frame: rules.region_frame(region, target),
            display: to,
            region: Some(region),
            action: placed.action,
            step: placed.step,
            restores: false,
        });
    }
    let frame = transfer(
        subject.window,
        rules.gaps.area(source.visible),
        rules.gaps.area(target.visible),
        rules.gaps.tolerance(),
    );
    Ok(Plan {
        frame,
        display: to,
        region: None,
        action: subject.placed.and_then(|placed| placed.action),
        step: 0,
        restores: false,
    })
}

fn restore(subject: &Subject<'_>) -> Result<Plan, Refusal> {
    let frame = subject.original.ok_or(Refusal::NothingToRestore)?;
    let display = subject
        .displays
        .of_window(frame)
        .ok_or(Refusal::NoDisplay)?;
    Ok(Plan {
        frame,
        display,
        region: None,
        action: None,
        step: 0,
        restores: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Point;
    use crate::history::{History, Turn};

    const FREE: Rect = Rect::new(400.0, 300.0, 900.0, 600.0);

    fn screen(id: u32, x: f64, y: f64, w: f64, h: f64) -> Display {
        let frame = Rect::new(x, y, w, h);
        Display {
            id,
            frame,
            visible: frame.inset(0.0, 30.0, 0.0, 0.0),
        }
    }

    fn single() -> Displays {
        Displays::new(vec![screen(1, 0.0, 0.0, 2560.0, 1440.0)])
    }

    fn pair() -> Displays {
        Displays::new(vec![
            screen(1, 0.0, 0.0, 2560.0, 1440.0),
            screen(2, 2560.0, 0.0, 2560.0, 1440.0),
        ])
    }

    /// A window that takes every planned frame exactly.
    struct Desk {
        window: Rect,
        history: History,
        displays: Displays,
        rules: Rules,
        zones: Vec<Region>,
    }

    impl Desk {
        fn new(displays: Displays) -> Self {
            Self {
                window: FREE,
                history: History::default(),
                displays,
                rules: Rules::default(),
                zones: Vec::new(),
            }
        }

        fn press(&mut self, action: Action) -> Result<Plan, Refusal> {
            let subject = Subject {
                window: self.window,
                placed: self.history.placed(self.window),
                original: self.history.original(self.window),
                displays: &self.displays,
                zones: &self.zones,
            };
            let plan = plan(action, subject, &self.rules)?;
            if plan.restores {
                self.history.restore(self.window, Turn::default());
            } else {
                let placed = plan.placed(plan.frame);
                self.history.record(self.window, placed, Turn::default());
            }
            self.window = plan.frame;
            Ok(plan)
        }

        fn frames(&mut self, action: Action, times: usize) -> Vec<(f64, f64)> {
            (0..times)
                .filter_map(|_| self.press(action).ok())
                .map(|plan| (plan.frame.x, plan.frame.w))
                .collect()
        }
    }

    #[test]
    fn halves_cycle_through_sizes_on_one_display() {
        let mut desk = Desk::new(single());
        let widths = [(0.0, 1280.0), (0.0, 1707.0), (0.0, 853.0), (0.0, 1280.0)];
        assert_eq!(desk.frames(Action::LeftHalf, 4), widths);
        let widths = [(1280.0, 1280.0), (853.0, 1707.0), (1707.0, 853.0)];
        assert_eq!(desk.frames(Action::RightHalf, 3), widths);
    }

    #[test]
    fn halves_travel_between_displays_then_cycle_at_the_end() {
        let mut desk = Desk::new(pair());
        let path = [
            (1280.0, 1280.0),
            (2560.0, 1280.0),
            (3840.0, 1280.0),
            (3413.0, 1707.0),
        ];
        assert_eq!(desk.frames(Action::RightHalf, 4), path);
        let path = [
            (2560.0, 1280.0),
            (1280.0, 1280.0),
            (0.0, 1280.0),
            (0.0, 1707.0),
        ];
        assert_eq!(desk.frames(Action::LeftHalf, 4), path);
    }

    #[test]
    fn the_displays_mode_wraps_around() {
        let mut desk = Desk::new(pair());
        desk.rules.repeat = Repeat::Displays;
        let path = [
            (0.0, 1280.0),
            (3840.0, 1280.0),
            (2560.0, 1280.0),
            (1280.0, 1280.0),
        ];
        assert_eq!(desk.frames(Action::LeftHalf, 4), path);
        let path = [(0.0, 2560.0), (2560.0, 2560.0), (0.0, 2560.0)];
        assert_eq!(desk.frames(Action::Maximize, 3), path);
    }

    #[test]
    fn repeating_can_be_turned_off() {
        let mut desk = Desk::new(pair());
        desk.rules.repeat = Repeat::Nothing;
        assert_eq!(desk.frames(Action::LeftHalf, 3), [(0.0, 1280.0); 3]);
        assert_eq!(desk.frames(Action::FirstThird, 3), [(0.0, 853.0); 3]);
        assert_eq!(desk.frames(Action::TopLeft, 3), [(0.0, 1280.0); 3]);
    }

    #[test]
    fn thirds_walk_and_middle_blocks_change_width() {
        let mut desk = Desk::new(single());
        let walk = [(0.0, 853.0), (853.0, 854.0), (1707.0, 853.0), (0.0, 853.0)];
        assert_eq!(desk.frames(Action::FirstThird, 4), walk);
        let walk = [(1707.0, 853.0), (853.0, 854.0), (0.0, 853.0)];
        assert_eq!(desk.frames(Action::LastThird, 3), walk);
        let walk = [(0.0, 1707.0), (853.0, 1707.0), (0.0, 1707.0)];
        assert_eq!(desk.frames(Action::FirstTwoThirds, 3), walk);
        let widths: Vec<_> = desk
            .frames(Action::CenterThird, 4)
            .into_iter()
            .map(|frame| frame.1)
            .collect();
        assert_eq!(widths, [854.0, 1280.0, 1706.0, 854.0]);
    }

    #[test]
    fn grid_cells_walk_backwards_from_the_last_cell() {
        let region = Action::BottomRightSixth.kind().region(true);
        let steps: Vec<_> = (0..4)
            .filter_map(|step| region.map(|region| advanced(region, step).cells()))
            .collect();
        assert_eq!(
            steps,
            [(2, 1, 1, 1), (1, 1, 1, 1), (0, 1, 1, 1), (2, 0, 1, 1)]
        );
    }

    #[test]
    fn moving_by_hand_resets_the_cycle() {
        let mut desk = Desk::new(single());
        desk.frames(Action::LeftHalf, 2);
        desk.window = FREE;
        assert_eq!(desk.frames(Action::LeftHalf, 1), [(0.0, 1280.0)]);
    }

    #[test]
    fn restore_and_toggling_maximize_return_to_the_original() {
        let mut desk = Desk::new(single());
        assert_eq!(desk.press(Action::Restore), Err(Refusal::NothingToRestore));
        desk.frames(Action::LeftHalf, 2);
        assert_eq!(desk.press(Action::Restore).map(|plan| plan.frame), Ok(FREE));
        desk.rules.maximize_toggles = true;
        desk.frames(Action::Maximize, 1);
        assert_eq!(
            desk.press(Action::Maximize).map(|plan| plan.frame),
            Ok(FREE)
        );
        // The next press fills the display again instead of toggling forever.
        assert_eq!(
            desk.press(Action::Maximize).map(|plan| plan.restores),
            Ok(false)
        );
    }

    #[test]
    fn gaps_apply_to_maximize_only_when_wanted() {
        let mut desk = Desk::new(single());
        desk.rules.gaps = Gaps::uniform(10);
        assert_eq!(desk.frames(Action::Maximize, 1), [(10.0, 2540.0)]);
        assert_eq!(desk.frames(Action::LeftHalf, 1), [(10.0, 1265.0)]);
        assert_eq!(desk.frames(Action::RightHalf, 1), [(1285.0, 1265.0)]);
        desk.rules.gaps_when_maximized = false;
        assert_eq!(desk.frames(Action::Maximize, 1), [(0.0, 2560.0)]);
    }

    #[test]
    fn regions_are_repeated_on_the_next_display() {
        let displays = Displays::new(vec![
            screen(1, 0.0, 0.0, 2560.0, 1440.0),
            screen(2, 2560.0, 0.0, 1080.0, 1920.0),
        ]);
        let mut desk = Desk::new(displays);
        desk.frames(Action::FirstThird, 1);
        let moved = desk.press(Action::NextDisplay).map(|plan| plan.frame);
        // A third of a portrait display is a row, not a sliver.
        assert_eq!(moved, Ok(Rect::new(2560.0, 30.0, 1080.0, 630.0)));
        // The third keeps cycling after the move.
        let next = desk.press(Action::FirstThird).map(|plan| plan.frame.y);
        assert_eq!(next, Ok(660.0));
    }

    #[test]
    fn free_windows_keep_their_place_on_the_next_display() {
        let mut desk = Desk::new(pair());
        let moved = desk.press(Action::NextDisplay).map(|plan| plan.frame);
        assert_eq!(moved, Ok(Rect::new(2960.0, 300.0, 900.0, 600.0)));
        let back = desk.press(Action::Display1).map(|plan| plan.frame);
        assert_eq!(back, Ok(FREE));
        assert_eq!(desk.press(Action::Display1), Err(Refusal::Unchanged));
        assert_eq!(desk.press(Action::Display4), Err(Refusal::MissingDisplay));
        let mut alone = Desk::new(single());
        assert_eq!(
            alone.press(Action::NextDisplay),
            Err(Refusal::MissingDisplay)
        );
    }

    #[test]
    fn resizing_keeps_edges_that_touch_the_display() {
        let mut desk = Desk::new(single());
        desk.frames(Action::LeftHalf, 1);
        let plan = desk.press(Action::Larger).map(|plan| plan.frame);
        assert_eq!(plan, Ok(Rect::new(0.0, 30.0, 1310.0, 1410.0)));
        let plan = desk.press(Action::Narrower).map(|plan| plan.frame);
        assert_eq!(plan, Ok(Rect::new(0.0, 30.0, 1280.0, 1410.0)));
        // Shrinking stops at a quarter of the display.
        desk.frames(Action::Smaller, 200);
        assert_eq!((desk.window.w, desk.window.h), (640.0, 352.5_f64.round()));
        desk.window = FREE;
        let plan = desk.press(Action::Larger).map(|plan| plan.frame);
        assert_eq!(plan, Ok(Rect::new(385.0, 285.0, 930.0, 630.0)));
    }

    #[test]
    fn pushing_twice_crosses_to_the_neighbouring_display() {
        let mut desk = Desk::new(pair());
        let xs: Vec<_> = desk
            .frames(Action::PushRight, 4)
            .into_iter()
            .map(|frame| frame.0)
            .collect();
        assert_eq!(xs, [1660.0, 2560.0, 4220.0, 4220.0]);
        assert_eq!(desk.window.y, FREE.y);
    }

    #[test]
    fn centering_shrinks_oversized_windows() {
        let mut desk = Desk::new(single());
        desk.window = Rect::new(-100.0, -50.0, 3000.0, 700.0);
        let plan = desk.press(Action::Center).map(|plan| plan.frame);
        assert_eq!(plan, Ok(Rect::new(0.0, 385.0, 2560.0, 700.0)));
        desk.window = FREE;
        let plan = desk.press(Action::CenterRaised).map(|plan| plan.frame.y);
        assert_eq!(plan, Ok(233.0));
    }

    #[test]
    fn zones_are_looked_up_by_number() {
        let mut desk = Desk::new(single());
        desk.zones = vec![Region::fixed(4, 1, 1, 0, 2, 1)];
        assert_eq!(desk.frames(Action::Zone1, 1), [(640.0, 1280.0)]);
        assert_eq!(desk.press(Action::Zone2), Err(Refusal::MissingZone));
    }

    #[test]
    fn zones_turn_on_portrait_displays() {
        let tall = Rect::new(0.0, 0.0, 1440.0, 2560.0);
        let mut desk = Desk::new(Displays::new(vec![Display {
            id: 1,
            frame: tall,
            visible: tall,
        }]));
        desk.zones = vec![Region::fixed(4, 1, 1, 0, 2, 1)];
        let plan = desk.press(Action::Zone1).map(|plan| plan.frame);
        assert_eq!(plan, Ok(Rect::new(0.0, 640.0, 1440.0, 1280.0)));
    }

    #[test]
    fn other_actions_are_not_placements() {
        for action in Action::ALL {
            let mut desk = Desk::new(single());
            desk.zones = vec![Region::FULL; 9];
            let refused = desk.press(*action) == Err(Refusal::NotAPlacement);
            assert_eq!(refused, !action.kind().is_placement(), "{action:?}");
        }
    }

    #[test]
    fn every_placement_stays_on_its_display() {
        let displays = pair();
        for action in Action::ALL.iter().filter(|a| a.kind().is_placement()) {
            for gap in [0, 7, 40] {
                let mut desk = Desk::new(displays.clone());
                desk.zones = vec![Region::FULL; 9];
                desk.rules.gaps = Gaps::uniform(gap);
                for _ in 0..6 {
                    let Ok(plan) = desk.press(*action) else { break };
                    let area = displays.get(plan.display).map(|d| d.visible);
                    let inside = area.and_then(|area| area.intersection(plan.frame));
                    assert_eq!(inside, Some(plan.frame), "{action:?} gap {gap}");
                }
            }
        }
    }

    #[test]
    fn stubborn_windows_stay_attached_to_their_edge() {
        let displays = single();
        let area = Rect::new(0.0, 30.0, 2560.0, 1410.0);
        let subject = Subject {
            window: FREE,
            placed: None,
            original: None,
            displays: &displays,
            zones: &[],
        };
        let rules = Rules::default();
        let settle = |action, w, h| {
            plan(action, subject, &rules).map(|plan| settled(&plan, plan.frame.sized(w, h), area))
        };
        // A terminal rounds its size down: the right half keeps its right edge.
        let right = settle(Action::RightHalf, 1274.0, 1402.0);
        assert_eq!(right, Ok(Rect::new(1286.0, 30.0, 1274.0, 1402.0)));
        // A window with a large minimum size is pulled back on screen.
        let wide = settle(Action::RightHalf, 1600.0, 1410.0);
        assert_eq!(wide, Ok(Rect::new(960.0, 30.0, 1600.0, 1410.0)));
        // A window that cannot grow is centered when maximized.
        let fixed = settle(Action::Maximize, 700.0, 500.0);
        assert_eq!(fixed, Ok(Rect::new(930.0, 485.0, 700.0, 500.0)));
    }

    #[test]
    fn released_windows_stay_under_the_pointer() {
        let snapped = Rect::new(0.0, 30.0, 1280.0, 1410.0);
        for x in [2.0, 640.0, 1270.0] {
            let pointer = Point::new(x, 42.0);
            let frame = released(snapped, FREE, pointer);
            assert_eq!((frame.w, frame.h, frame.y), (900.0, 600.0, 30.0));
            assert!(frame.contains(pointer), "{x}");
        }
        let middle = released(snapped, FREE, Point::new(640.0, 42.0));
        assert_eq!(middle.x, 190.0);
    }

    #[test]
    fn shares_parse_and_reject_nonsense() {
        assert_eq!("2/3".parse(), Ok(Share { part: 2, whole: 3 }));
        for text in ["", "1", "0/2", "3/3", "5/4", "1/99", "a/b"] {
            assert!(text.parse::<Share>().is_err(), "{text}");
        }
    }
}
