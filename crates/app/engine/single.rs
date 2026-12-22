//! Commands for one window.

use std::collections::HashMap;

use window_core::{
    Action, AppRule, Assist, Displays, History, Kind, Place, Plan, Rect, Refusal, Region, Rules,
    Subject, TOLERANCE, Turn, Way, free_area, plan, plan_region, settled, transfer,
};
use window_macos::{
    Access, AxFailure, Change, Element, Placement, Window, access, app, focused_window, place,
    place_all, pointer_location, warp_pointer,
};
use window_ui::Candidate;

use super::tiles::{Aim, Tiles};
use super::{Later, Report, SETTLED, Worker};
use crate::shared::Snapshot;
use crate::trouble::Trouble;

/// The most windows offered at once.
const MAX_OFFERED: usize = 12;

/// A window that has gone back to an earlier state, or forward again.
struct Stepped {
    window: Element,
    now: Rect,
    /// Its frame in that state.
    frame: Rect,
    /// The same within reach on the displays of today.
    to: Rect,
    is_tile: bool,
}

/// Windows that could fill the free part of a display.
pub(super) struct Offer {
    display: usize,
    area: Rect,
    windows: Vec<Window>,
}

/// A placement that is looked at again after a moment.
pub(super) struct Verify {
    pub(super) window: Window,
    pub(super) plan: Plan,
    pub(super) frame: Rect,
}

impl Worker {
    /// The window a command for an application applies to.
    pub(super) fn target(&self, pid: i32) -> Result<Window, Trouble> {
        let snapshot = self.shared.get();
        if self.is_ignored(&snapshot, pid) {
            return Err(Trouble::Ignored);
        }
        let window = focused_window(pid).map_err(|failure| match failure {
            AxFailure::Denied => Trouble::NoAccess,
            AxFailure::Busy => Trouble::Busy,
            // Applications without a window have different ways to say so.
            _ => Trouble::NoWindow,
        })?;
        if window.state.full_screen {
            Err(Trouble::FullScreen)
        } else if window.state.minimized {
            Err(Trouble::NoWindow)
        } else {
            Ok(window)
        }
    }

    /// Run an action on the front window of an application.
    pub(super) fn perform(&mut self, action: Action, pid: i32) -> Result<(), Trouble> {
        match action.kind() {
            Kind::Undo => self.step(pid, Way::Back),
            Kind::Redo => self.step(pid, Way::Forth),
            Kind::FullScreen => {
                let snapshot = self.shared.get();
                if self.is_ignored(&snapshot, pid) {
                    return Err(Trouble::Ignored);
                }
                Ok(focused_window(pid)?.toggle_full_screen()?)
            }
            Kind::Grid => self.open_grid(pid),
            Kind::Arrange { layout, app_only } => self.arrange(layout, app_only, pid),
            Kind::Mirror => self.mirror(pid),
            Kind::Gather => self.gather(pid),
            Kind::Focus(direction) => self.focus(direction, pid),
            Kind::FocusStack => self.focus_stack(pid),
            Kind::Swap(direction) => self.swap(direction, pid),
            Kind::Layout(index) => self.apply_layout(index.into(), pid),
            kind if kind.is_placement() => {
                let window = self.target(pid)?;
                let resizes = matches!(kind, Kind::Grow(_) | Kind::Shrink(_));
                if resizes && self.is_tile(&window) {
                    let snapshot = self.shared.get();
                    let subject = self.subject(&window, &snapshot);
                    let now = plan(action, subject, &snapshot.settings.rules)?.frame;
                    return self.resize_tile(&window, now);
                }
                let aim = match kind {
                    Kind::CycleDisplay { .. } | Kind::Display(_) => Aim::Display,
                    _ => Aim::Place,
                };
                self.place_by(&window, aim, |subject, rules| plan(action, subject, rules))
            }
            // The main thread takes care of the others.
            _ => Err(Trouble::UnknownCommand),
        }
    }

    /// Put the front window of an application into a part of its display.
    pub(super) fn fill_region(&mut self, region: Region, pid: i32) -> Result<(), Trouble> {
        let window = self.target(pid)?;
        self.place_by(&window, Aim::Place, |subject, rules| {
            plan_region(region, subject, rules)
        })
    }

    /// What planning needs to know about a window.
    fn subject<'a>(&self, window: &Window, snapshot: &'a Snapshot) -> Subject<'a> {
        let frame = window.state.frame;
        let history = self.histories.get(&window.element);
        Subject {
            window: frame,
            placed: history.and_then(|history| history.placed(frame)),
            original: history.and_then(|history| history.original(frame)),
            displays: &snapshot.displays,
            zones: &snapshot.settings.zones,
        }
    }

    /// Place a window as a command asks for.
    fn place_by(
        &mut self,
        window: &Window,
        aim: Aim,
        decide: impl Fn(Subject<'_>, &Rules) -> Result<Plan, Refusal>,
    ) -> Result<(), Trouble> {
        let snapshot = self.shared.get();
        let settings = &snapshot.settings;
        let frame = window.state.frame;
        let plan = decide(self.subject(window, &snapshot), &settings.rules);
        let returns = match &plan {
            Ok(plan) => plan.restores,
            Err(refusal) => *refusal == Refusal::NothingToRestore,
        };
        if returns {
            // On a tiled display its place there is what counts.
            if self.call_back(window) {
                return Ok(());
            }
            if self.is_tile(window) {
                return Err(Trouble::NothingToRestore);
            }
        }
        let plan = plan?;
        let home = snapshot.displays.of_window(frame);
        self.apply(window, &plan, frame)?;
        if settings.carry_pointer
            && home != Some(plan.display)
            && let Some(display) = snapshot.displays.get(plan.display)
            && !display.frame.contains(pointer_location())
        {
            let center = plan.frame.center();
            warp_pointer(center);
        }
        let aim = if plan.restores { Aim::Display } else { aim };
        self.sort_tile(&window.element, home, plan.display, aim);
        if settings.assist == Assist::Always && leaves_space(&plan) {
            self.offer(plan.display);
        }
        self.note_soon();
        Ok(())
    }

    /// Move a window and remember it. `before` is the frame to return to,
    /// which differs from the current one after a drag.
    pub(super) fn apply(
        &mut self,
        window: &Window,
        plan: &Plan,
        before: Rect,
    ) -> Result<Rect, Trouble> {
        let snapshot = self.shared.get();
        let from = window.state.frame;
        let area = snapshot
            .displays
            .get(plan.display)
            .map_or(plan.frame, |display| {
                snapshot.settings.rules.gaps.area(display.visible)
            });
        let placement = placement(from, plan.frame, &snapshot.displays);
        let frame = place(&window.app, &window.element, placement, |actual| {
            if plan.restores {
                actual.at(plan.frame.origin())
            } else {
                settled(plan, actual, area)
            }
        })?;
        let displays = &snapshot.displays;
        let turn = self.take_turn([
            displays.of_window(before),
            displays.of_window(from),
            Some(plan.display),
        ]);
        let history = self.histories.entry(window.element.clone()).or_default();
        if plan.restores {
            history.restore(before, turn);
        } else {
            history.record(before, plan.placed(frame), turn);
        }
        Ok(frame)
    }

    /// Look at a dropped window again. Some applications finish their own
    /// handling of the drag after we have placed the window.
    pub(super) fn verify(&mut self, check: &Verify) {
        let Verify {
            window,
            plan,
            frame,
        } = check;
        let still_there = self
            .histories
            .get(&window.element)
            .is_some_and(|history| history.placed(*frame).is_some());
        let Ok(now) = window.element.frame() else {
            return;
        };
        if self.held.is_some() || !still_there || now.near(*frame, TOLERANCE) {
            return;
        }
        let snapshot = self.shared.get();
        let area = snapshot
            .displays
            .get(plan.display)
            .map_or(plan.frame, |display| {
                snapshot.settings.rules.gaps.area(display.visible)
            });
        let placement = placement(now, plan.frame, &snapshot.displays);
        let placed = place(&window.app, &window.element, placement, |actual| {
            settled(plan, actual, area)
        });
        match placed {
            Ok(frame) => {
                if let Some(history) = self.histories.get_mut(&window.element) {
                    history.settle(frame);
                }
            }
            Err(reason) => self.missed("place a dropped window again", window.pid, reason.into()),
        }
    }

    /// Undo or redo the last command that has changed the front window, and
    /// everything else that this command has changed.
    fn step(&mut self, pid: i32, way: Way) -> Result<(), Trouble> {
        let front = self.target(pid);
        while let Some(turn) = self.next_turn(pid, front.as_ref().ok(), way) {
            // Without a visible change it was undone by hand already.
            if self.walk(turn, way)? {
                self.note_soon();
                return Ok(());
            }
        }
        front?;
        Err(match way {
            Way::Back => Trouble::NothingToUndo,
            Way::Forth => Trouble::NothingToRedo,
        })
    }

    /// The command to undo or redo while a window of an application is in
    /// front. The latest one is undone first, and done again last.
    fn next_turn(&self, pid: i32, front: Option<&Window>, way: Way) -> Option<Turn> {
        let window = front.map(|window| &window.element);
        let own = window
            .and_then(|window| self.histories.get_key_value(window))
            .and_then(|(window, history)| self.next_step(window, history, way));
        let shared = front
            .filter(|window| self.is_tile(window))
            .and_then(|window| {
                self.tiles
                    .values()
                    .find(|tiles| tiles.holds(&window.element))
            })
            .and_then(|tiles| tiles.tiling.next(way));
        let asked = self
            .asked
            .iter()
            .filter(|asked| asked.pid == pid && asked.undone == (way == Way::Forth))
            .map(|asked| asked.turn)
            .filter(|turn| self.is_next(way, *turn));
        let turns = own.into_iter().chain(shared).chain(asked);
        match way {
            Way::Back => turns.max(),
            Way::Forth => turns.min(),
        }
    }

    /// The step a window would take next. What a tile did before its display
    /// was tiled does not count, because its place there comes first.
    fn next_step(&self, window: &Element, history: &History, way: Way) -> Option<Turn> {
        let turn = history.next(way)?;
        let is_over = |tiles: &Tiles| turn <= tiles.since && tiles.holds(window);
        (!self.tiles.values().any(is_over)).then_some(turn)
    }

    /// Whether a command would be undone or done again next somewhere.
    fn is_next(&self, way: Way, turn: Turn) -> bool {
        let windows = self
            .histories
            .iter()
            .map(|(window, history)| self.next_step(window, history, way));
        let displays = self.tiles.values().map(|tiles| tiles.tiling.next(way));
        windows.chain(displays).any(|next| next == Some(turn))
    }

    /// Undo one command or do it again. Returns whether anything looks
    /// different then.
    fn walk(&mut self, turn: Turn, way: Way) -> Result<bool, Trouble> {
        let snapshot = self.shared.get();
        let displays = &snapshot.displays;
        let concerned: Vec<Element> = self
            .histories
            .iter()
            .filter(|(window, history)| self.next_step(window, history, way) == Some(turn))
            .map(|(window, _)| window.clone())
            .collect();
        let (mut stepped, mut changes, mut failure) = (Vec::new(), Vec::new(), None);
        for window in concerned {
            let app = window.pid().and_then(Element::application);
            let known = window
                .frame()
                .and_then(|now| Ok((app.ok_or(AxFailure::Gone)?, now)));
            let (app, now) = match known {
                Ok(known) => known,
                Err(reason) => {
                    failure = Some(reason);
                    continue;
                }
            };
            let history = self.histories.get_mut(&window);
            let Some((frame, is_tile)) = history.and_then(|history| {
                let frame = history.step(way, turn, now)?;
                let is_tile = history.placed(frame).is_some_and(|placed| placed.tiled);
                Some((frame, is_tile))
            }) else {
                continue;
            };
            let to = reachable(frame, displays);
            let (home, target) = (displays.of_window(now), displays.of_window(to));
            // The tiling moves its windows itself.
            if !is_tile || home != target || self.tiled(target).is_none() {
                changes.push(change(app, window.clone(), now, to, &snapshot));
            }
            stepped.push(Stepped {
                window,
                now,
                frame,
                to,
                is_tile,
            });
        }
        if !changes.is_empty()
            && let Err(trouble) = any_moved(&place_all(&changes))
        {
            for step in stepped {
                if let Some(history) = self.histories.get_mut(&step.window) {
                    history.step(way.opposite(), turn, step.frame);
                }
            }
            return Err(trouble);
        }
        let mut seen: HashMap<Element, Rect> = self.tiles.values().flat_map(Tiles::slots).collect();
        let mut found = !stepped.is_empty();
        for tiles in self.tiles.values_mut() {
            if tiles.tiling.step(way, turn) {
                tiles.start_over();
                found = true;
            }
        }
        for asked in self.asked.iter_mut().filter(|asked| asked.turn == turn) {
            asked.undone = way == Way::Back;
        }
        if !found {
            // Trying again would lead to the same.
            return Err(failure.unwrap_or(AxFailure::Gone).into());
        }
        let mut moved = false;
        for step in stepped {
            let tiled = self
                .tiled(displays.of_window(step.to))
                .and_then(|id| self.tiles.get(&id));
            if step.is_tile {
                self.floating.remove(&step.window);
            } else if tiled.is_some_and(|tiles| turn > tiles.since) {
                // It had left the tiling, or it would have been a tile.
                self.floating.insert(step.window.clone());
            }
            moved |= !step.is_tile && !step.now.near(step.to, TOLERANCE);
            seen.insert(step.window, step.now);
        }
        self.retile_now();
        moved |= self
            .tiles
            .values()
            .flat_map(Tiles::slots)
            .any(|(window, slot)| {
                seen.get(&window)
                    .is_none_or(|before| !before.near(slot, TOLERANCE))
            });
        // The tiling waits while the user holds a window.
        Ok(moved || self.held.is_some())
    }

    fn open_grid(&mut self, pid: i32) -> Result<(), Trouble> {
        let window = self.target(pid)?;
        (self.report)(Report::Grid(window_ui::Subject {
            pid,
            app: app(pid).map_or_else(String::new, |app| app.name),
            window: window.state.frame,
        }));
        self.grid = Some(window);
        Ok(())
    }

    /// Put the window the grid was opened for into a region.
    pub(super) fn pick(&mut self, region: Region, display: usize) -> Result<(), Trouble> {
        let mut window = self.grid.take().ok_or(Trouble::NoWindow)?;
        // It may have moved while the grid was open.
        window.state = window.element.window_state()?;
        self.place_by(&window, Aim::Place, |subject, rules| {
            let target = subject.displays.get(display).ok_or(Refusal::NoDisplay)?;
            Ok(Plan {
                frame: rules.region_frame(region, target),
                display,
                region: Some(region),
                action: Action::filling(region, target.is_landscape()),
                step: 0,
                restores: false,
            })
        })
    }

    /// Offer other windows for the space that is left on a display.
    pub(super) fn offer(&mut self, display: usize) {
        self.offer = None;
        if self.tiled(Some(display)).is_some() {
            // The tiling fills its display by itself.
            return;
        }
        let snapshot = self.shared.get();
        let rules = &snapshot.settings.rules;
        let Some(target) = snapshot.displays.get(display) else {
            return;
        };
        let windows = self.arrangeable(&snapshot);
        let (taken, others): (Vec<_>, Vec<_>) = windows.into_iter().partition(|window| {
            self.is_placed(window)
                && snapshot.displays.of_window(window.state.frame) == Some(display)
        });
        let taken: Vec<Rect> = taken.iter().map(|window| window.state.frame).collect();
        let area = rules.gaps.area(target.visible);
        let Some(free) = free_area(area, &taken, f64::from(rules.gaps.inner)) else {
            return;
        };
        let windows: Vec<Window> = others.into_iter().take(MAX_OFFERED).collect();
        if windows.is_empty() {
            return;
        }
        let candidates = windows
            .iter()
            .map(|window| Candidate {
                pid: window.pid,
                app: app(window.pid).map_or_else(String::new, |app| app.name),
                // Without a title the name of the application has to do.
                title: window
                    .element
                    .text("AXTitle")
                    .unwrap_or_else(|_| String::new()),
            })
            .collect();
        self.offer = Some(Offer {
            display,
            area: free,
            windows,
        });
        (self.report)(Report::Offer {
            area: free,
            candidates,
        });
    }

    /// Put an offered window into the free space, and offer the others again
    /// if there is still space left.
    pub(super) fn take(&mut self, index: usize) -> Result<(), Trouble> {
        let Offer {
            display,
            area,
            mut windows,
        } = self.offer.take().ok_or(Trouble::NoWindow)?;
        if index >= windows.len() {
            return Err(Trouble::NoWindow);
        }
        let mut window = windows.swap_remove(index);
        window.state = window.element.window_state()?;
        let snapshot = self.shared.get();
        let known = snapshot
            .displays
            .get(display)
            .and_then(|display| known_place(area, display, &snapshot.settings.rules));
        let plan = Plan {
            frame: area,
            display,
            region: known.and_then(|action| {
                action
                    .kind()
                    .region(snapshot.displays.get(display)?.is_landscape())
            }),
            action: known,
            step: 0,
            restores: false,
        };
        let home = snapshot.displays.of_window(window.state.frame);
        self.apply(&window, &plan, window.state.frame)?;
        self.sort_tile(&window.element, home, display, Aim::Place);
        window.focus()?;
        self.offer(display);
        self.note_soon();
        Ok(())
    }

    /// Whether a window still sits where we put it.
    pub(super) fn is_placed(&self, window: &Window) -> bool {
        self.histories
            .get(&window.element)
            .is_some_and(|history| history.placed(window.state.frame).is_some())
    }

    /// Apply the rule of an application to a new window. The window gets a
    /// second look, because many applications restore its last frame after
    /// they have opened it.
    pub(super) fn settle(&mut self, pid: i32, element: Element, tries: u8) {
        let snapshot = self.shared.get();
        let id = self.app_id(pid);
        let Some(rule) = snapshot
            .settings
            .app_rules
            .iter()
            .find(|rule| rule.app.eq_ignore_ascii_case(&id))
            .filter(|_| !snapshot.settings.is_ignored(&id))
        else {
            return;
        };
        let (Some(app), Ok(state)) = (Element::application(pid), element.window_state()) else {
            return;
        };
        let window = Window {
            app,
            element,
            pid,
            state,
        };
        if !window.is_manageable() {
            return;
        }
        let home = snapshot.displays.of_window(state.frame);
        if let Some(plan) = plan_rule(rule, state.frame, &snapshot)
            && !state.frame.near(plan.frame, TOLERANCE)
            // A tiled display has another place for it.
            && (home != Some(plan.display) || self.tiled(home).is_none())
        {
            // A window that refuses is left where its application put it.
            if let Err(trouble) = self.apply(&window, &plan, state.frame) {
                self.missed("follow the rule of an application", pid, trouble);
            }
        }
        if tries == 0 {
            self.later(
                SETTLED,
                Later::Settle {
                    pid,
                    element: window.element,
                    tries: 1,
                },
            );
        }
        self.note_soon();
    }

    /// The state of the displays and a window, for scripts.
    pub(super) fn status(&self, pid: i32) -> String {
        let snapshot = self.shared.get();
        let place =
            |rect: Rect| format!("{:.0}x{:.0} at {:.0},{:.0}", rect.w, rect.h, rect.x, rect.y);
        let access = match access() {
            Access::All => "all",
            Access::Some => "some",
            Access::None => "none",
        };
        let mut text = format!(
            "version: {}\naccess: {access}\nsnapping: {}\n",
            env!("CARGO_PKG_VERSION"),
            if snapshot.settings.snap.enabled {
                "on"
            } else {
                "off"
            },
        );
        for (index, display) in snapshot.displays.as_slice().iter().enumerate() {
            let tiled = if snapshot.settings.auto_tile.contains(&display.id) {
                ", tiled"
            } else {
                ""
            };
            text += &format!(
                "display {}: {}, usable {}{tiled}\n",
                index + 1,
                place(display.frame),
                place(display.visible)
            );
        }
        let window = match self.target(pid) {
            Ok(window) => {
                let frame = window.state.frame;
                let placed = self
                    .histories
                    .get(&window.element)
                    .and_then(|history| history.placed(frame));
                let action = placed
                    .and_then(|placed| placed.action)
                    .map_or("", |action| action.id());
                format!("{} {} {action}", self.app_id(pid), place(frame))
            }
            Err(trouble) => trouble.text().en.to_owned(),
        };
        text + "window: " + window.trim_end()
    }
}

/// Whether at least one window moved. If not, says what kept the first one.
pub(super) fn any_moved(results: &[Result<Rect, AxFailure>]) -> Result<(), Trouble> {
    match results.first() {
        Some(Err(reason)) if results.iter().all(Result::is_err) => Err((*reason).into()),
        _ => Ok(()),
    }
}

/// How a window gets from one frame to another.
pub(super) fn placement(from: Rect, to: Rect, displays: &Displays) -> Placement {
    Placement {
        from,
        to,
        crossing: displays.of_window(from) != displays.of_window(to),
    }
}

/// How one of several windows gets from one frame to another.
pub(super) fn change(
    app: Element,
    window: Element,
    from: Rect,
    to: Rect,
    snapshot: &Snapshot,
) -> Change {
    Change {
        app,
        window,
        placement: placement(from, to, &snapshot.displays),
        area: surroundings(to, snapshot),
    }
}

/// The part of the display that a window planned for this frame stays in, even
/// if it turns out to be larger.
fn surroundings(frame: Rect, snapshot: &Snapshot) -> Option<Rect> {
    let displays = &snapshot.displays;
    let visible = displays.get(displays.of_window(frame)?)?.visible;
    let inside_gaps = snapshot.settings.rules.gaps.area(visible);
    // A frame that hangs over the edge on purpose has no such area.
    [inside_gaps, visible]
        .into_iter()
        .find(|area| frame.slid_into(*area).near(frame, 0.5))
}

/// Keep a frame from the past within reach if the displays changed since.
fn reachable(frame: Rect, displays: &Displays) -> Rect {
    let Some(display) = displays
        .of_window(frame)
        .and_then(|index| displays.get(index))
    else {
        return frame;
    };
    // The title bar has to be somewhere the pointer can get hold of it.
    let title_bar = Rect::new(frame.x, frame.y, frame.w, 28.0);
    let seen = display.visible.intersection(title_bar);
    if seen.is_some_and(|seen| seen.w >= 80.0 && seen.h >= 14.0) {
        frame
    } else {
        frame.slid_into(display.visible)
    }
}

/// Whether a placement leaves a part of the display for other windows.
pub(super) fn leaves_space(plan: &Plan) -> bool {
    !plan.restores && plan.region.is_some_and(|region| region != Region::FULL)
}

/// The action that fills exactly this frame, so that shortcuts continue from
/// there.
fn known_place(frame: Rect, display: &window_core::Display, rules: &Rules) -> Option<Action> {
    Action::ALL.iter().copied().find(|action| {
        action
            .kind()
            .region(display.is_landscape())
            .is_some_and(|region| rules.region_frame(region, display).near(frame, 2.0))
    })
}

/// Where the rule of an application puts a window.
fn plan_rule(rule: &AppRule, frame: Rect, snapshot: &Snapshot) -> Option<Plan> {
    let displays = &snapshot.displays;
    let home = displays.of_window(frame)?;
    let wanted = rule
        .display
        .map(usize::from)
        .filter(|index| displays.get(*index).is_some())
        .unwrap_or(home);
    let (from, to) = (displays.get(home)?.visible, displays.get(wanted)?.visible);
    let subject = Subject {
        window: if wanted == home {
            frame
        } else {
            transfer(frame, from, to, 4.0)
        },
        placed: None,
        original: None,
        displays,
        zones: &snapshot.settings.zones,
    };
    let rules = &snapshot.settings.rules;
    match rule.place {
        Place::Action(action) => plan(action, subject, rules),
        Place::Region(region) => plan_region(region, subject, rules),
    }
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use window_core::{Display, Language, Settings};

    fn snapshot() -> Snapshot {
        let display = |id: u32, x: f64| {
            let frame = Rect::new(x, 0.0, 2560.0, 1440.0);
            Display {
                id,
                frame,
                visible: frame.inset(0.0, 30.0, 0.0, 0.0),
            }
        };
        Snapshot {
            settings: Settings::default(),
            displays: Displays::new(vec![display(1, 0.0), display(2, 2560.0)]),
            language: Language::English,
        }
    }

    #[test]
    fn frames_from_a_lost_display_come_back_into_view() {
        let snapshot = snapshot();
        let seen = Rect::new(2600.0, 200.0, 800.0, 600.0);
        assert_eq!(reachable(seen, &snapshot.displays), seen);
        let gone = Rect::new(9000.0, 200.0, 800.0, 600.0);
        let frame = reachable(gone, &snapshot.displays);
        assert_eq!(frame.right(), 5120.0);
        assert!(frame.same_size(gone, 0.0));
        // A title bar behind the menu bar cannot be grabbed either.
        let above = Rect::new(100.0, -300.0, 800.0, 600.0);
        assert_eq!(reachable(above, &snapshot.displays).y, 30.0);
    }

    #[test]
    fn a_command_fails_if_nothing_moved() {
        let (moved, busy) = (Ok(Rect::default()), Err(AxFailure::Busy));
        assert_eq!(any_moved(&[]), Ok(()));
        assert_eq!(any_moved(&[busy, moved]), Ok(()));
        assert_eq!(any_moved(&[busy, Err(AxFailure::Gone)]), Err(Trouble::Busy));
    }

    #[test]
    fn windows_that_turn_out_larger_stay_on_the_display() {
        let mut snapshot = snapshot();
        let corner = Rect::new(1290.0, 740.0, 1260.0, 690.0);
        let visible = Rect::new(0.0, 30.0, 2560.0, 1410.0);
        assert_eq!(surroundings(corner, &snapshot), Some(visible));
        // They keep the gap, too, unless they were planned without one.
        snapshot.settings.rules.gaps = window_core::Gaps::uniform(10);
        let inside = visible.inset(10.0, 10.0, 10.0, 10.0);
        assert_eq!(surroundings(corner, &snapshot), Some(inside));
        assert_eq!(surroundings(visible, &snapshot), Some(visible));
        let hanging = Rect::new(-200.0, 300.0, 700.0, 500.0);
        assert_eq!(surroundings(hanging, &snapshot), None);
    }

    #[test]
    fn rules_choose_the_place_and_the_display() {
        let snapshot = snapshot();
        let frame = Rect::new(100.0, 100.0, 800.0, 600.0);
        let planned = |text: &str| {
            text.parse()
                .ok()
                .and_then(|rule| plan_rule(&rule, frame, &snapshot))
                .map(|plan| (plan.display, plan.frame))
        };
        let left = Rect::new(0.0, 30.0, 1280.0, 1410.0);
        assert_eq!(planned("com.example.app left-half"), Some((0, left)));
        let other = Rect::new(2560.0, 30.0, 1280.0, 1410.0);
        assert_eq!(planned("com.example.app left-half 2"), Some((1, other)));
        assert_eq!(planned("com.example.app 2x1:0,0,1,1 2"), Some((1, other)));
        // A display that is not connected does not matter.
        assert_eq!(planned("com.example.app left-half 5"), Some((0, left)));
        let centered = planned("com.example.app center 2").map(|(_, frame)| frame.center());
        assert_eq!(centered.map(|center| center.x), Some(3840.0));
    }

    #[test]
    fn free_space_that_matches_an_action_gets_its_name() {
        let snapshot = snapshot();
        let rules = Rules::default();
        let display = snapshot.displays.get(0);
        let name = |frame| display.and_then(|display| known_place(frame, display, &rules));
        let right = Rect::new(1280.0, 30.0, 1280.0, 1410.0);
        assert_eq!(name(right), Some(Action::RightHalf));
        assert_eq!(name(Rect::new(500.0, 30.0, 900.0, 1410.0)), None);
    }
}
