//! Arranging several windows, and finding windows by direction.

use crate::action::Arrangement;
use crate::display::span_overlap;
use crate::geometry::{Direction, Point, Rect};

/// Distance between cascaded windows, enough to show each title bar.
const CASCADE_STEP: f64 = 32.0;

/// Split `area` into `count` frames.
///
/// `ratio` is the share of the main window for [`Arrangement::Main`] and of
/// each new window for [`Arrangement::Spiral`].
pub fn arrange(layout: Arrangement, count: usize, area: Rect, gap: f64, ratio: f64) -> Vec<Rect> {
    let ratio = ratio.clamp(0.1, 0.9);
    let gap = gap.max(0.0).round();
    if count == 0 {
        return Vec::new();
    }
    match layout {
        Arrangement::Columns => split(area, count, gap, true),
        Arrangement::Rows => split(area, count, gap, false),
        Arrangement::Grid => grid(area, count, gap),
        Arrangement::Main => main_and_stack(area, count, gap, ratio),
        Arrangement::Spiral => spiral(area, count, gap, ratio),
        Arrangement::Cascade => cascade(area, count),
    }
}

/// Equal parts side by side, or stacked if `across` is false.
fn split(area: Rect, count: usize, gap: f64, across: bool) -> Vec<Rect> {
    let (start, length) = if across {
        (area.x, area.w)
    } else {
        (area.y, area.h)
    };
    let pitch = (length + gap) / count as f64;
    let line = |index: usize| (start + pitch * index as f64).round();
    (0..count)
        .map(|index| {
            let (from, to) = (line(index), line(index + 1) - gap);
            let size = (to - from).max(1.0);
            if across {
                Rect::new(from, area.y, size, area.h)
            } else {
                Rect::new(area.x, from, area.w, size)
            }
        })
        .collect()
}

/// Rows of equal height. When the windows do not fill the grid, the first
/// rows hold fewer and therefore wider windows, so no cell stays empty.
fn grid(area: Rect, count: usize, gap: f64) -> Vec<Rect> {
    // Prefer cells that are close to a comfortable window shape.
    const SHAPE: f64 = 1.4;
    let score = |rows: usize| {
        let columns = count.div_ceil(rows) as f64;
        let shape = (area.w / columns) / (area.h / rows as f64);
        (shape / SHAPE).ln().abs()
    };
    let rows = (1..=count)
        .min_by(|a, b| score(*a).total_cmp(&score(*b)))
        .unwrap_or(1);
    let (base, extra) = (count / rows, count % rows);
    split(area, rows, gap, false)
        .into_iter()
        .enumerate()
        .flat_map(|(row, frame)| {
            let columns = base + usize::from(row >= rows - extra);
            split(frame, columns, gap, true)
        })
        .collect()
}

fn main_and_stack(area: Rect, count: usize, gap: f64, ratio: f64) -> Vec<Rect> {
    if count == 1 {
        return vec![area.rounded()];
    }
    let (main, rest) = halves(area, gap, ratio, area.is_landscape());
    let mut frames = vec![main];
    frames.extend(split(rest, count - 1, gap, !area.is_landscape()));
    frames
}

fn spiral(area: Rect, count: usize, gap: f64, ratio: f64) -> Vec<Rect> {
    let mut frames = Vec::with_capacity(count);
    let mut rest = area.rounded();
    for index in 0..count {
        if index + 1 == count {
            frames.push(rest);
            break;
        }
        let (next, left) = halves(rest, gap, ratio, rest.is_landscape());
        // Alternate the side, which gives the spiral its shape.
        if index % 4 < 2 {
            frames.push(next);
            rest = left;
        } else {
            let (left, next) = halves(rest, gap, 1.0 - ratio, rest.is_landscape());
            frames.push(next);
            rest = left;
        }
    }
    frames
}

/// Split a frame in two along its width, or its height if `across` is false.
fn halves(area: Rect, gap: f64, ratio: f64, across: bool) -> (Rect, Rect) {
    if across {
        let first = ((area.w - gap) * ratio).round().max(1.0);
        let second = (area.w - gap - first).max(1.0);
        (
            Rect::new(area.x, area.y, first, area.h),
            Rect::new(area.x + first + gap, area.y, second, area.h),
        )
    } else {
        let first = ((area.h - gap) * ratio).round().max(1.0);
        let second = (area.h - gap - first).max(1.0);
        (
            Rect::new(area.x, area.y, area.w, first),
            Rect::new(area.x, area.y + first + gap, area.w, second),
        )
    }
}

fn cascade(area: Rect, count: usize) -> Vec<Rect> {
    // Start again at the corner once the windows would get too small.
    let room = (area.w.min(area.h) * 0.4 / CASCADE_STEP).floor().max(1.0);
    let per_run = (count - 1).min(room as usize);
    let spread = CASCADE_STEP * per_run as f64;
    let (w, h) = ((area.w - spread) * 0.9, area.h - spread);
    (0..count)
        .map(|index| {
            let offset = CASCADE_STEP * (index % (per_run + 1)) as f64;
            Rect::new(area.x + offset, area.y + offset, w, h).rounded()
        })
        .collect()
}

/// Match windows with slots so that they travel as little as possible.
///
/// Returns the slot of each window. There must be as many slots as windows.
/// Keeping windows near their place makes an arrangement feel stable: tiling
/// twice in a row changes nothing.
pub fn assign(windows: &[Rect], slots: &[Rect]) -> Vec<usize> {
    let count = windows.len().min(slots.len());
    let cost = |window: usize, slot: usize| match (windows.get(window), slots.get(slot)) {
        (Some(from), Some(to)) => {
            let (a, b) = (from.center(), to.center());
            // Squares punish one long trip more than several short ones.
            (a.x - b.x).powi(2) + (a.y - b.y).powi(2)
        }
        _ => 0.0,
    };
    if count > 10 {
        return assign_greedily(count, cost);
    }
    // Exact assignment: best[mask] is the cheapest way to give the first
    // `popcount(mask)` windows the slots in `mask`.
    let size = 1usize << count;
    let mut best = vec![(f64::INFINITY, 0usize); size];
    if let Some(first) = best.first_mut() {
        first.0 = 0.0;
    }
    for mask in 0..size {
        let Some(&(so_far, _)) = best.get(mask) else {
            continue;
        };
        let window = mask.count_ones() as usize;
        for slot in (0..count).filter(|slot| mask & (1 << slot) == 0) {
            let total = so_far + cost(window, slot);
            if let Some(entry) = best.get_mut(mask | (1 << slot))
                && total < entry.0
            {
                *entry = (total, slot);
            }
        }
    }
    let mut result = vec![0; count];
    let mut mask = size - 1;
    for window in (0..count).rev() {
        let slot = best.get(mask).map_or(0, |entry| entry.1);
        if let Some(entry) = result.get_mut(window) {
            *entry = slot;
        }
        mask &= !(1 << slot);
    }
    result
}

fn assign_greedily(count: usize, cost: impl Fn(usize, usize) -> f64) -> Vec<usize> {
    let mut free: Vec<_> = (0..count).collect();
    (0..count)
        .map(|window| {
            let nearest = free
                .iter()
                .enumerate()
                .min_by(|a, b| cost(window, *a.1).total_cmp(&cost(window, *b.1)))
                .map_or(0, |(position, _)| position);
            free.swap_remove(nearest)
        })
        .collect()
}

/// The window to reach from `from` in a direction.
///
/// Windows that overlap the current one sideways come first, then the nearest.
/// Windows on top of each other share a position, so the first in the list,
/// which is the frontmost, wins.
pub fn neighbour(from: Rect, windows: &[Rect], direction: Direction) -> Option<usize> {
    let start = from.center();
    let score = |rect: &Rect| {
        let to = rect.center();
        let (ahead, sideways, overlap) = match direction {
            Direction::Left => (
                start.x - to.x,
                to.y - start.y,
                vertical_overlap(from, *rect),
            ),
            Direction::Right => (
                to.x - start.x,
                to.y - start.y,
                vertical_overlap(from, *rect),
            ),
            Direction::Up => (
                start.y - to.y,
                to.x - start.x,
                horizontal_overlap(from, *rect),
            ),
            Direction::Down => (
                to.y - start.y,
                to.x - start.x,
                horizontal_overlap(from, *rect),
            ),
        };
        if ahead <= 1.0 {
            return None;
        }
        let penalty = if overlap > 0.0 { 1.0 } else { 4.0 };
        Some(penalty * (ahead + sideways.abs() * 0.5))
    };
    windows
        .iter()
        .enumerate()
        .filter_map(|(index, rect)| score(rect).map(|score| (index, score)))
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(index, _)| index)
}

fn vertical_overlap(a: Rect, b: Rect) -> f64 {
    span_overlap(a.y..a.bottom(), b.y..b.bottom())
}

fn horizontal_overlap(a: Rect, b: Rect) -> f64 {
    span_overlap(a.x..a.right(), b.x..b.right())
}

/// Reflect a frame left to right inside an area.
pub fn mirrored(frame: Rect, area: Rect) -> Rect {
    Rect::new(
        area.x + area.right() - frame.right(),
        frame.y,
        frame.w,
        frame.h,
    )
}

/// A window next to the one the user resizes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Linked {
    /// Its frame before anything changed.
    pub frame: Rect,
    /// The smallest width and height it accepts.
    pub smallest: (f64, f64),
}

/// What resizing one window does to all of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Follow {
    /// The frame the resized window can have. Its edges stop where a
    /// neighbour has no room left.
    pub frame: Rect,
    /// The neighbours that change, by index.
    pub neighbours: Vec<(usize, Rect)>,
}

impl Follow {
    /// The new frame of a neighbour, if it changes.
    pub fn of(&self, index: usize) -> Option<Rect> {
        self.neighbours
            .iter()
            .find(|(changed, _)| *changed == index)
            .map(|(_, frame)| *frame)
    }
}

/// Lets the neighbours of a window follow while the user resizes it.
///
/// Every window that shared the moved edge follows it, on both sides, so the
/// gap stays the same. `reach` is the widest gap across which windows count
/// as neighbours.
pub fn follow_resize(before: Rect, after: Rect, others: &[Linked], reach: f64) -> Follow {
    let mut frames: Vec<Rect> = others.iter().map(|other| other.frame).collect();
    let mut limited = |old: f64, new: f64, horizontal: bool, far_side: bool| {
        let wanted = new - old;
        if wanted.abs() < 1.0 {
            return new;
        }
        let linked = on_line(before, others, old, horizontal, far_side, reach);
        // The line stops at the first window that cannot shrink any further.
        let moved = linked.iter().fold(wanted, |moved, (index, starts)| {
            let Some(other) = others.get(*index) else {
                return moved;
            };
            let room = if horizontal {
                other.frame.w - other.smallest.0
            } else {
                other.frame.h - other.smallest.1
            };
            if *starts {
                moved.min(room.max(0.0))
            } else {
                moved.max(-room.max(0.0))
            }
        });
        for (index, starts) in linked {
            if let Some(rect) = frames.get_mut(index) {
                let (mut x, mut y) = (rect.x, rect.y);
                let (mut right, mut bottom) = (rect.right(), rect.bottom());
                match (horizontal, starts) {
                    (true, true) => x += moved,
                    (true, false) => right += moved,
                    (false, true) => y += moved,
                    (false, false) => bottom += moved,
                }
                *rect = Rect::from_edges(x, y, right, bottom);
            }
        }
        old + moved
    };
    let frame = Rect::from_edges(
        limited(before.x, after.x, true, false),
        limited(before.y, after.y, false, false),
        limited(before.right(), after.right(), true, true),
        limited(before.bottom(), after.bottom(), false, true),
    );
    let neighbours = frames
        .into_iter()
        .zip(others)
        .enumerate()
        .filter(|(_, (frame, other))| *frame != other.frame)
        .map(|(index, (frame, _))| (index, frame))
        .collect();
    Follow { frame, neighbours }
}

/// The windows that end or start on the line an edge of the resized window
/// sits on, and whether they start there. The line continues for as long as
/// windows lie next to each other along it.
fn on_line(
    resized: Rect,
    others: &[Linked],
    line: f64,
    horizontal: bool,
    far_side: bool,
    reach: f64,
) -> Vec<(usize, bool)> {
    let along = |rect: Rect| {
        if horizontal {
            (rect.x, rect.right(), rect.y, rect.bottom())
        } else {
            (rect.y, rect.bottom(), rect.x, rect.right())
        }
    };
    let (_, _, mut from, mut to) = along(resized);
    let mut waiting: Vec<_> = others
        .iter()
        .enumerate()
        .filter_map(|(index, other)| {
            let (start, end, from, to) = along(other.frame);
            let starts = near_line(start, end, line, far_side, reach)?;
            Some((index, starts, from, to))
        })
        .collect();
    let mut linked = Vec::new();
    while let Some(next) = waiting
        .iter()
        .position(|(_, _, first, last)| *last > from - reach && *first < to + reach)
    {
        let (index, starts, first, last) = waiting.swap_remove(next);
        (from, to) = (from.min(first), to.max(last));
        linked.push((index, starts));
    }
    linked
}

/// Whether a window starts (`true`) or ends (`false`) at the line an edge of
/// the resized window sits on.
fn near_line(start: f64, end: f64, line: f64, far_side: bool, reach: f64) -> Option<bool> {
    // Across the line there may be a gap; on the same side the edges coincide.
    let opposite = if far_side { start - line } else { line - end };
    let aligned = if far_side { line - end } else { start - line };
    if (-2.0..=reach).contains(&opposite) {
        Some(far_side)
    } else if aligned.abs() <= 2.0 {
        Some(!far_side)
    } else {
        None
    }
}

/// The largest empty part of `area` that is not covered by `taken` frames, or
/// `None` if nothing useful is left. Frames count as touching across `gap`.
pub fn free_area(area: Rect, taken: &[Rect], gap: f64) -> Option<Rect> {
    let mut xs = vec![area.x, area.right() + gap];
    let mut ys = vec![area.y, area.bottom() + gap];
    for frame in taken {
        xs.extend([frame.x, frame.right() + gap]);
        ys.extend([frame.y, frame.bottom() + gap]);
    }
    let tidy = |list: &mut Vec<f64>, low: f64, high: f64| {
        list.retain(|value| (low..=high).contains(value));
        list.sort_by(f64::total_cmp);
        list.dedup_by(|a, b| (*a - *b).abs() < 2.0);
    };
    tidy(&mut xs, area.x, area.right() + gap);
    tidy(&mut ys, area.y, area.bottom() + gap);
    let free = |rect: Rect| {
        taken.iter().all(|frame| {
            rect.intersection(*frame)
                .is_none_or(|shared| shared.w <= 3.0 || shared.h <= 3.0)
        })
    };
    let mut best: Option<Rect> = None;
    for (i, left) in xs.iter().enumerate() {
        for right in xs.iter().skip(i + 1) {
            for (j, top) in ys.iter().enumerate() {
                for bottom in ys.iter().skip(j + 1) {
                    let rect = Rect::from_edges(*left, *top, right - gap, bottom - gap);
                    let larger = best.is_none_or(|best| rect.area() > best.area() + 1.0);
                    if larger && rect.is_valid() && free(rect) {
                        best = Some(rect);
                    }
                }
            }
        }
    }
    best.filter(|rect| rect.w >= area.w / 8.0 && rect.h >= area.h / 8.0)
}

/// Pick the window whose frame contains the point, front to back.
pub fn window_at(point: Point, windows: &[Rect]) -> Option<usize> {
    windows.iter().position(|frame| frame.contains(point))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(0.0, 30.0, 2560.0, 1366.0);

    const LAYOUTS: [Arrangement; 5] = [
        Arrangement::Grid,
        Arrangement::Columns,
        Arrangement::Rows,
        Arrangement::Main,
        Arrangement::Spiral,
    ];

    fn grown_area(frames: &[Rect], area: Rect, gap: f64) -> f64 {
        frames
            .iter()
            .map(|frame| {
                let w = frame.w
                    + if frame.right() < area.right() {
                        gap
                    } else {
                        0.0
                    };
                let h = frame.h
                    + if frame.bottom() < area.bottom() {
                        gap
                    } else {
                        0.0
                    };
                w * h
            })
            .sum()
    }

    #[test]
    fn layouts_fill_the_area_without_overlapping() {
        for layout in LAYOUTS {
            for count in 1..=9 {
                for gap in [0.0, 8.0] {
                    let frames = arrange(layout, count, AREA, gap, 0.6);
                    assert_eq!(frames.len(), count);
                    for (index, frame) in frames.iter().enumerate() {
                        assert_eq!(frame.intersection(AREA), Some(*frame));
                        for other in frames.iter().skip(index + 1) {
                            assert_eq!(frame.overlap(*other), 0.0, "{layout:?} {count}");
                        }
                    }
                    let covered = grown_area(&frames, AREA, gap);
                    let missing = (covered - AREA.area()).abs();
                    assert!(missing < 4000.0, "{layout:?} {count} {gap}: {missing}");
                }
            }
        }
        assert!(arrange(Arrangement::Grid, 0, AREA, 0.0, 0.5).is_empty());
    }

    #[test]
    fn grids_choose_sensible_shapes() {
        let widths = |count| {
            arrange(Arrangement::Grid, count, AREA, 0.0, 0.5)
                .iter()
                .map(|frame| frame.w)
                .collect::<Vec<_>>()
        };
        assert_eq!(widths(1), [2560.0]);
        assert_eq!(widths(2), [1280.0, 1280.0]);
        assert_eq!(widths(4), [1280.0; 4]);
        // Five windows: two above, three below.
        assert_eq!(widths(5), [1280.0, 1280.0, 853.0, 854.0, 853.0]);
    }

    #[test]
    fn the_main_window_takes_its_share() {
        let frames = arrange(Arrangement::Main, 3, AREA, 0.0, 0.6);
        assert_eq!(frames.first().map(|frame| frame.w), Some(1536.0));
        assert!(frames.iter().skip(1).all(|frame| frame.w == 1024.0));
        let portrait = Rect::new(0.0, 0.0, 1000.0, 2000.0);
        let frames = arrange(Arrangement::Main, 3, portrait, 0.0, 0.5);
        assert_eq!(frames.first(), Some(&Rect::new(0.0, 0.0, 1000.0, 1000.0)));
    }

    #[test]
    fn cascades_show_every_title_bar_and_stay_inside() {
        for count in [1, 2, 7, 40] {
            let frames = arrange(Arrangement::Cascade, count, AREA, 0.0, 0.5);
            assert_eq!(frames.len(), count);
            for frame in &frames {
                assert_eq!(frame.intersection(AREA), Some(*frame));
            }
            for pair in frames.windows(2) {
                assert!((pair[0].y - pair[1].y).abs() >= CASCADE_STEP);
            }
        }
    }

    #[test]
    fn assignment_keeps_windows_near_their_place() {
        let slots = arrange(Arrangement::Columns, 4, AREA, 0.0, 0.5);
        let shuffled: Vec<_> = [2, 0, 3, 1]
            .iter()
            .filter_map(|index| slots.get(*index).copied())
            .collect();
        assert_eq!(assign(&shuffled, &slots), [2, 0, 3, 1]);
        for count in [1, 6, 14] {
            let slots = arrange(Arrangement::Grid, count, AREA, 0.0, 0.5);
            let same: Vec<_> = (0..count).collect();
            assert_eq!(assign(&slots, &slots), same);
        }
        assert!(assign(&[], &[]).is_empty());
    }

    #[test]
    fn every_slot_is_used_once() {
        let pile = vec![Rect::new(100.0, 100.0, 500.0, 400.0); 13];
        for count in [3, 10, 13] {
            let slots = arrange(Arrangement::Grid, count, AREA, 0.0, 0.5);
            let mut used = assign(pile.get(..count).unwrap_or(&pile), &slots);
            used.sort_unstable();
            assert_eq!(used, (0..count).collect::<Vec<_>>());
        }
    }

    #[test]
    fn neighbours_are_found_by_direction() {
        let left = Rect::new(0.0, 0.0, 500.0, 1000.0);
        let top = Rect::new(500.0, 0.0, 500.0, 500.0);
        let bottom = Rect::new(500.0, 500.0, 500.0, 500.0);
        let all = [left, top, bottom];
        assert_eq!(neighbour(top, &all, Direction::Down), Some(2));
        assert_eq!(neighbour(top, &all, Direction::Left), Some(0));
        assert_eq!(neighbour(bottom, &all, Direction::Up), Some(1));
        assert_eq!(neighbour(left, &all, Direction::Left), None);
        assert!(neighbour(left, &all, Direction::Right).is_some());
    }

    #[test]
    fn mirroring_twice_changes_nothing() {
        let frame = Rect::new(100.0, 200.0, 700.0, 300.0);
        let once = mirrored(frame, AREA);
        assert_eq!(once.right(), AREA.right() - 100.0);
        assert_eq!(mirrored(once, AREA), frame);
    }

    fn linked(frames: &[Rect]) -> Vec<Linked> {
        frames
            .iter()
            .map(|frame| Linked {
                frame: *frame,
                smallest: (200.0, 150.0),
            })
            .collect()
    }

    #[test]
    fn neighbours_follow_a_resized_window() {
        let left = Rect::new(0.0, 0.0, 500.0, 1000.0);
        let wider = left.sized(600.0, 1000.0);
        let top = Rect::new(510.0, 0.0, 490.0, 495.0);
        let bottom = Rect::new(510.0, 505.0, 490.0, 495.0);
        let far = Rect::new(1200.0, 0.0, 300.0, 1000.0);
        let others = linked(&[top, far, bottom]);
        let follow = follow_resize(left, wider, &others, 12.0);
        assert_eq!(follow.frame, wider);
        assert_eq!(
            follow.neighbours,
            [
                (0, Rect::new(610.0, 0.0, 390.0, 495.0)),
                (2, Rect::new(610.0, 505.0, 390.0, 495.0)),
            ]
        );
        let same = follow_resize(left, left, &others, 12.0);
        assert_eq!((same.frame, same.neighbours), (left, Vec::new()));
    }

    #[test]
    fn a_border_stops_where_a_neighbour_has_no_room_left() {
        let left = Rect::new(0.0, 0.0, 500.0, 1000.0);
        let top = Rect::new(500.0, 0.0, 500.0, 500.0);
        let bottom = Rect::new(500.0, 500.0, 500.0, 500.0);
        let mut others = linked(&[top, bottom]);
        others[1].smallest.0 = 350.0;
        let follow = follow_resize(left, left.sized(900.0, 1000.0), &others, 4.0);
        assert_eq!(follow.frame, left.sized(650.0, 1000.0));
        assert_eq!(
            follow.neighbours,
            [
                (0, Rect::new(650.0, 0.0, 350.0, 500.0)),
                (1, Rect::new(650.0, 500.0, 350.0, 500.0)),
            ]
        );
        // The other way round nobody has to shrink.
        let narrow = left.sized(100.0, 1000.0);
        assert_eq!(follow_resize(left, narrow, &others, 4.0).frame, narrow);
        // A window that is too small already only grows.
        others[1].smallest.0 = 700.0;
        let follow = follow_resize(left, left.sized(520.0, 1000.0), &others, 4.0);
        assert_eq!((follow.frame, follow.neighbours), (left, Vec::new()));
    }

    #[test]
    fn a_shared_line_moves_as_a_whole() {
        // Resizing the top left window also moves the edge of the bottom left
        // one, because all four windows meet on the same vertical line.
        let quarter = |x: f64, y: f64| Rect::new(x, y, 500.0, 500.0);
        let start = quarter(0.0, 0.0);
        let others = linked(&[
            quarter(500.0, 0.0),
            quarter(0.0, 500.0),
            quarter(500.0, 500.0),
        ]);
        let follow = follow_resize(start, start.sized(600.0, 500.0), &others, 4.0);
        assert_eq!(
            follow.neighbours,
            [
                (0, Rect::new(600.0, 0.0, 400.0, 500.0)),
                (1, Rect::new(0.0, 500.0, 600.0, 500.0)),
                (2, Rect::new(600.0, 500.0, 400.0, 500.0)),
            ]
        );
        // Pulling the corner moves both lines.
        let follow = follow_resize(start, start.sized(600.0, 400.0), &others, 4.0);
        assert_eq!(
            follow.neighbours,
            [
                (0, Rect::new(600.0, 0.0, 400.0, 400.0)),
                (1, Rect::new(0.0, 400.0, 600.0, 600.0)),
                (2, Rect::new(600.0, 400.0, 400.0, 600.0)),
            ]
        );
    }

    #[test]
    fn free_area_finds_the_rest_of_the_display() {
        let half = Rect::new(0.0, 30.0, 1280.0, 1366.0);
        let rest = Rect::new(1280.0, 30.0, 1280.0, 1366.0);
        assert_eq!(free_area(AREA, &[half], 0.0), Some(rest));
        assert_eq!(free_area(AREA, &[half, rest], 0.0), None);
        assert_eq!(free_area(AREA, &[], 0.0), Some(AREA));
        // With one quarter taken, a whole side is offered first.
        let quarter = Rect::new(0.0, 30.0, 1280.0, 683.0);
        let free = free_area(AREA, &[quarter], 0.0);
        assert_eq!(free.map(Rect::area), Some(AREA.area() / 2.0));
    }

    #[test]
    fn free_area_keeps_the_gap() {
        let area = Rect::new(10.0, 40.0, 2540.0, 1346.0);
        let half = Rect::new(10.0, 40.0, 1265.0, 1346.0);
        let rest = Rect::new(1285.0, 40.0, 1265.0, 1346.0);
        assert_eq!(free_area(area, &[half], 10.0), Some(rest));
    }

    #[test]
    fn hit_testing_goes_front_to_back() {
        let front = Rect::new(0.0, 0.0, 100.0, 100.0);
        let back = Rect::new(0.0, 0.0, 300.0, 300.0);
        assert_eq!(window_at(Point::new(50.0, 50.0), &[front, back]), Some(0));
        assert_eq!(window_at(Point::new(200.0, 50.0), &[front, back]), Some(1));
        assert_eq!(window_at(Point::new(400.0, 50.0), &[front, back]), None);
    }
}
