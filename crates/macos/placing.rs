//! Moving a window to a frame, whatever its application makes of it.

use std::thread::sleep;
use std::time::Duration;

use crate::ax::{AxFailure, Element};
use crate::looper::joined;
use window_core::Rect;

/// Frames closer than this are the same. Everything is set in whole points.
const EXACT: f64 = 1.0;

/// Pauses before asking again for a size the window did not take.
///
/// Some windows resize a moment later, and AppKit now and then drops a size
/// that arrives within a few milliseconds of the previous one. A window that
/// gives the same answer after the second pause has a limit of its own.
const PAUSES: [Duration; 4] = [
    Duration::from_millis(6),
    Duration::from_millis(14),
    Duration::from_millis(25),
    Duration::from_millis(40),
];

/// The part of a window [`drive`] works with, so that it can be tested against
/// windows that misbehave.
trait Movable {
    fn position(&self, x: f64, y: f64) -> Result<(), AxFailure>;
    fn size(&self, w: f64, h: f64) -> Result<(), AxFailure>;
    fn read(&self) -> Result<Rect, AxFailure>;
}

impl Movable for Element {
    fn position(&self, x: f64, y: f64) -> Result<(), AxFailure> {
        self.set_position(x, y)
    }

    fn size(&self, w: f64, h: f64) -> Result<(), AxFailure> {
        self.set_size(w, h)
    }

    fn read(&self) -> Result<Rect, AxFailure> {
        self.frame()
    }
}

/// A frame change for one window.
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    /// Where the window is now.
    pub from: Rect,
    /// Where it should go.
    pub to: Rect,
    /// The window changes displays on the way.
    pub crossing: bool,
}

/// One of several windows, of any application, and where it goes.
#[derive(Clone, Debug)]
pub struct Change {
    /// The application.
    pub app: Element,
    /// Its window.
    pub window: Element,
    /// The way from here to there.
    pub placement: Placement,
    /// A window that insists on a larger size stays inside this area.
    pub area: Option<Rect>,
}

/// Move a window and return the frame it really ended up with.
///
/// `settle` receives the actual frame if the application insisted on another
/// size, and answers where a window of that size belongs.
///
/// # Errors
///
/// Fails if the window is gone or its application does not let it move. A
/// window that keeps its size is no error.
pub fn place(
    app: &Element,
    window: &Element,
    placement: Placement,
    settle: impl Fn(Rect) -> Rect,
) -> Result<Rect, AxFailure> {
    let quiet = Quiet::start(app);
    let result = drive(window, placement, settle, sleep);
    let ended = quiet.end();
    let frame = result?;
    ended?;
    Ok(frame)
}

/// Follow a frame that keeps changing, such as the neighbour of a window that
/// is being resized. The result is not checked; [`place`] ends the movement.
///
/// # Errors
///
/// Fails if the window is gone or its application does not let it move.
pub fn nudge(window: &Element, from: Rect, to: Rect) -> Result<(), AxFailure> {
    if from.near(to, 0.5) {
        return Ok(());
    }
    write(window, from, to, false)
}

/// Move several windows of any applications, and return for each of them what
/// [`place`] says. Windows of different applications are moved at the same
/// time, so the slowest one sets the pace.
pub fn place_all(changes: &[Change]) -> Vec<Result<Rect, AxFailure>> {
    let mut pids: Vec<i32> = Vec::new();
    let owners: Vec<i32> = changes
        .iter()
        .map(|change| change.app.pid().unwrap_or(0))
        .collect();
    for pid in &owners {
        if !pids.contains(pid) {
            pids.push(*pid);
        }
    }
    let mut results: Vec<(usize, Result<Rect, AxFailure>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = pids
            .iter()
            .map(|pid| {
                let own: Vec<_> = changes
                    .iter()
                    .enumerate()
                    .zip(&owners)
                    .filter(|(_, owner)| *owner == pid)
                    .map(|((index, change), _)| (index, change.clone()))
                    .collect();
                scope.spawn(move || {
                    own.into_iter()
                        .map(|(index, change)| {
                            let Change {
                                app,
                                window,
                                placement,
                                area,
                            } = change;
                            let settle = |actual: Rect| {
                                let frame = actual.at(placement.to.origin());
                                area.map_or(frame, |area| frame.slid_into(area))
                            };
                            (index, place(&app, &window, placement, settle))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers.into_iter().flat_map(joined).collect()
    });
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

fn drive(
    window: &impl Movable,
    placement: Placement,
    settle: impl Fn(Rect) -> Rect,
    pause: impl Fn(Duration),
) -> Result<Rect, AxFailure> {
    let Placement { from, to, crossing } = placement;
    if from.near(to, 0.5) {
        return Ok(from);
    }
    write(window, from, to, crossing)?;
    let mut actual = window.read()?;
    for (round, wait) in PAUSES.into_iter().enumerate() {
        if actual.near(to, EXACT) {
            return Ok(actual);
        }
        // Put the window where its real size belongs right away, so that
        // nothing looks unfinished while it gets another chance.
        actual = align(window, actual, &settle)?;
        pause(wait);
        resize(window, to)?;
        let seen = window.read()?;
        let stubborn = seen.same_size(actual, 0.5) && !seen.same_size(to, EXACT);
        actual = seen;
        if stubborn && round > 0 {
            break;
        }
    }
    align(window, actual, &settle)
}

/// Move a window to where `settle` wants a window of its size, and return the
/// frame it has then.
fn align(
    window: &impl Movable,
    actual: Rect,
    settle: &impl Fn(Rect) -> Rect,
) -> Result<Rect, AxFailure> {
    let target = settle(actual);
    if actual.origin().distance(target.origin()) <= 0.5 {
        return Ok(actual);
    }
    window.position(target.x, target.y)?;
    window.read()
}

/// Ask for a size. The frame shows later what the window made of it: one of
/// fixed size refuses but can still be moved, and a slow application may
/// follow after the request has timed out.
fn resize(window: &impl Movable, to: Rect) -> Result<(), AxFailure> {
    match window.size(to.w, to.h) {
        Err(reason @ (AxFailure::Denied | AxFailure::Gone)) => Err(reason),
        _ => Ok(()),
    }
}

/// Set the frame in the order with the least visible motion: a window that
/// grows moves first, a window that shrinks is resized first.
fn write(window: &impl Movable, from: Rect, to: Rect, crossing: bool) -> Result<(), AxFailure> {
    let same_size = from.same_size(to, 0.5);
    let same_place = from.origin().distance(to.origin()) <= 0.5;
    if same_size {
        return window.position(to.x, to.y);
    }
    if same_place && !crossing {
        return resize(window, to);
    }
    let grows = to.w >= from.w && to.h >= from.h;
    let shrinks = to.w <= from.w && to.h <= from.h;
    if grows && !crossing {
        window.position(to.x, to.y)?;
        resize(window, to)
    } else {
        resize(window, to)?;
        window.position(to.x, to.y)?;
        if crossing || !shrinks {
            resize(window, to)?;
        }
        Ok(())
    }
}

/// Keeps the enhanced user interface mode of an application off while its
/// window moves. In that mode windows glide to their frame and report every
/// step in between, which breaks placing them.
#[must_use]
struct Quiet<'a> {
    /// Set if the mode was on.
    app: Option<&'a Element>,
}

impl<'a> Quiet<'a> {
    const FLAG: &'static str = "AXEnhancedUserInterface";

    fn start(app: &'a Element) -> Self {
        let on = app.flag(Self::FLAG) == Ok(true);
        let off = on && app.set_flag(Self::FLAG, false).is_ok();
        Self {
            app: off.then_some(app),
        }
    }

    /// Turn the mode on again if it was on.
    fn end(self) -> Result<(), AxFailure> {
        match self
            .app
            .map_or(Ok(()), |app| app.set_flag(Self::FLAG, true))
        {
            // A slow application still gets the request after it has timed
            // out, and one that has quit needs nothing.
            Err(AxFailure::Busy | AxFailure::Gone) => Ok(()),
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// A window with the habits real applications have.
    struct Fake {
        frame: Cell<Rect>,
        /// Smallest accepted size.
        minimum: (f64, f64),
        /// Sizes are rounded down to multiples of this.
        cell: (f64, f64),
        /// Resizing fails.
        fixed: bool,
        /// Number of reads until a new size shows up.
        delay: usize,
        /// Number of size changes that get lost.
        swallowed: Cell<usize>,
        pending: RefCell<Option<(usize, f64, f64)>>,
        /// Bottom of the display the window is on.
        floor: f64,
        writes: Cell<usize>,
    }

    impl Fake {
        fn new(frame: Rect) -> Self {
            Self {
                frame: Cell::new(frame),
                minimum: (100.0, 100.0),
                cell: (1.0, 1.0),
                fixed: false,
                delay: 0,
                swallowed: Cell::new(0),
                pending: RefCell::new(None),
                floor: f64::INFINITY,
                writes: Cell::new(0),
            }
        }
    }

    impl Movable for Fake {
        fn position(&self, x: f64, y: f64) -> Result<(), AxFailure> {
            self.writes.set(self.writes.get() + 1);
            let frame = self.frame.get();
            self.frame.set(Rect::new(x, y, frame.w, frame.h));
            Ok(())
        }

        fn size(&self, w: f64, h: f64) -> Result<(), AxFailure> {
            self.writes.set(self.writes.get() + 1);
            if self.fixed {
                return Err(AxFailure::Unsupported);
            }
            if self.swallowed.get() > 0 {
                self.swallowed.set(self.swallowed.get() - 1);
                return Ok(());
            }
            let frame = self.frame.get();
            let h = h.min(self.floor - frame.y);
            let fit =
                |value: f64, minimum: f64, cell: f64| ((value / cell).floor() * cell).max(minimum);
            let w = fit(w, self.minimum.0, self.cell.0);
            let h = fit(h, self.minimum.1, self.cell.1);
            let mut pending = self.pending.borrow_mut();
            if self.delay == 0 {
                self.frame.set(frame.sized(w, h));
            } else if pending.is_none_or(|(_, pw, ph)| (pw, ph) != (w, h)) {
                *pending = Some((self.delay, w, h));
            }
            Ok(())
        }

        fn read(&self) -> Result<Rect, AxFailure> {
            let mut pending = self.pending.borrow_mut();
            if let Some((left, w, h)) = *pending {
                if left == 0 {
                    self.frame.set(self.frame.get().sized(w, h));
                    *pending = None;
                } else {
                    *pending = Some((left - 1, w, h));
                }
            }
            Ok(self.frame.get())
        }
    }

    const FROM: Rect = Rect::new(300.0, 200.0, 800.0, 600.0);
    const RIGHT: Rect = Rect::new(1280.0, 30.0, 1280.0, 1366.0);

    fn run(window: &Fake, to: Rect) -> Result<Rect, AxFailure> {
        let placement = Placement {
            from: window.frame.get(),
            to,
            crossing: false,
        };
        // Keep the right edge, like a window snapped to the right half.
        let settle = |actual: Rect| Rect::new(to.right() - actual.w, to.y, actual.w, actual.h);
        drive(window, placement, settle, |_| {})
    }

    #[test]
    fn obedient_windows_take_two_writes() {
        let window = Fake::new(FROM);
        assert_eq!(run(&window, RIGHT), Ok(RIGHT));
        assert_eq!(window.writes.get(), 2);
        assert_eq!(run(&window, FROM), Ok(FROM));
        assert_eq!(window.writes.get(), 4);
        // Nothing to do, nothing written.
        assert_eq!(run(&window, FROM), Ok(FROM));
        assert_eq!(window.writes.get(), 4);
    }

    #[test]
    fn moving_without_resizing_takes_one_write() {
        let window = Fake::new(FROM);
        let to = Rect::new(0.0, 0.0, 800.0, 600.0);
        assert_eq!(run(&window, to), Ok(to));
        assert_eq!(window.writes.get(), 1);
    }

    #[test]
    fn windows_that_resize_late_are_awaited() {
        for delay in 1..=2 {
            let window = Fake {
                delay,
                ..Fake::new(FROM)
            };
            assert_eq!(run(&window, RIGHT), Ok(RIGHT), "delay {delay}");
        }
    }

    #[test]
    fn a_lost_size_is_asked_for_again() {
        for lost in 1..=2 {
            let window = Fake::new(FROM);
            window.swallowed.set(lost);
            assert_eq!(run(&window, RIGHT), Ok(RIGHT), "lost {lost}");
        }
    }

    #[test]
    fn terminals_keep_their_edge() {
        let window = Fake {
            cell: (7.0, 17.0),
            ..Fake::new(FROM)
        };
        let frame = run(&window, RIGHT).unwrap();
        assert_eq!((frame.w, frame.h), (1274.0, 1360.0));
        assert_eq!(frame.right(), RIGHT.right());
    }

    #[test]
    fn fixed_and_large_windows_are_settled() {
        let fixed = Fake {
            fixed: true,
            ..Fake::new(FROM)
        };
        let frame = run(&fixed, RIGHT).unwrap();
        assert_eq!(frame, Rect::new(1760.0, 30.0, 800.0, 600.0));
        let large = Fake {
            minimum: (1500.0, 100.0),
            ..Fake::new(FROM)
        };
        let frame = run(&large, RIGHT).unwrap();
        assert_eq!((frame.x, frame.w), (1060.0, 1500.0));
    }

    #[test]
    fn a_size_limited_by_the_old_place_is_set_again() {
        // The height is cut at the bottom of the display until the window has
        // moved up.
        let window = Fake {
            floor: 1396.0,
            ..Fake::new(Rect::new(300.0, 700.0, 1400.0, 600.0))
        };
        assert_eq!(run(&window, RIGHT), Ok(RIGHT));
    }
}
