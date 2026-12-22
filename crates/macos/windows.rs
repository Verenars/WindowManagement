//! Finding the windows an action applies to.

use crate::ax::{AxFailure, Element, WindowState};
use crate::looper::joined;
use crate::surfaces::{Surface, surfaces};
use window_core::{Point, Rect, TOLERANCE};

/// A window together with the application that owns it.
#[derive(Clone, Debug)]
pub struct Window {
    /// The application.
    pub app: Element,
    /// The window.
    pub element: Element,
    /// Process that owns the window.
    pub pid: i32,
    /// Its state when it was found.
    pub state: WindowState,
}

impl Window {
    fn new(app: &Element, element: Element, pid: i32) -> Result<Self, AxFailure> {
        let state = element.window_state()?;
        Ok(Self {
            app: app.clone(),
            element,
            pid,
            state,
        })
    }

    /// Whether the window can be moved around: an ordinary window that is
    /// neither in the Dock nor in full screen.
    pub fn is_manageable(&self) -> bool {
        self.state.standard && !self.state.minimized && !self.state.full_screen
    }

    /// Bring the window to the front and give it the keyboard.
    ///
    /// # Errors
    ///
    /// Fails if the window is gone or its application does not answer.
    pub fn focus(&self) -> Result<(), AxFailure> {
        // Raise first, so the application comes forward with the right window.
        let raised = self.element.perform("AXRaise");
        match self.element.set_flag("AXMain", true) {
            Err(reason @ (AxFailure::Denied | AxFailure::Gone | AxFailure::Busy)) => {
                return Err(reason);
            }
            // Panels refuse to become the main window. They still come forward.
            Ok(()) | Err(AxFailure::Unsupported | AxFailure::Other(_)) => {}
        }
        self.app.set_flag("AXFrontmost", true)?;
        raised
    }

    /// Enter or leave native full screen.
    ///
    /// # Errors
    ///
    /// Fails if the window does not support it or its application does not
    /// answer.
    pub fn toggle_full_screen(&self) -> Result<(), AxFailure> {
        self.element
            .set_flag("AXFullScreen", !self.state.full_screen)
    }
}

/// The window that has the keyboard in an application.
///
/// # Errors
///
/// Fails without a window, without access and if the application does not
/// answer.
pub fn focused_window(pid: i32) -> Result<Window, AxFailure> {
    let app = Element::application(pid).ok_or(AxFailure::Gone)?;
    let element = match app.element("AXFocusedWindow") {
        Ok(window) => window,
        // Report a missing permission or a hung application as such.
        Err(reason @ (AxFailure::Denied | AxFailure::Busy)) => return Err(reason),
        Err(_) => app.element("AXMainWindow").or_else(|_| {
            app.elements("AXWindows")?
                .into_iter()
                .next()
                .ok_or(AxFailure::Unsupported)
        })?,
    };
    Window::new(&app, element.window()?, pid)
}

/// The window behind a surface, given where the mouse button went down on it.
///
/// While the window server drags a window, its application still reports the
/// frame from before. So the surface should be the one from mouse down, too.
///
/// # Errors
///
/// Fails if the application does not answer or does not know the window.
pub fn window_of(surface: Surface, point: Point) -> Result<Window, AxFailure> {
    let app = Element::application(surface.pid).ok_or(AxFailure::Gone)?;
    let moved = crate::surfaces::surface(surface.id).map_or(surface.frame, |now| now.frame);
    let matches = |window: &Window, reach: f64| {
        let frame = window.state.frame;
        frame.near(surface.frame, reach) || frame.near(moved, reach)
    };
    let hit = app
        .at(point)
        .and_then(|element| element.window())
        .and_then(|element| Window::new(&app, element, surface.pid));
    if let Ok(window) = &hit
        && matches(window, 40.0)
    {
        return hit;
    }
    // Some applications do not answer hit tests in their title bar, and the
    // border of a window that is being resized may have left the point.
    let shown: Vec<Surface> = surfaces()
        .into_iter()
        .filter(|other| other.pid == surface.pid)
        .collect();
    paired(windows_of(surface.pid)?, &shown)
        .into_iter()
        .find_map(|(index, window)| (shown.get(index)?.id == surface.id).then_some(window))
        .ok_or(AxFailure::Gone)
}

/// Every window on the current Space that can be arranged, front to back.
pub fn open_windows(skip: impl Fn(i32) -> bool) -> Vec<Window> {
    open_surfaces(skip)
        .into_iter()
        .map(|(_, window)| window)
        .collect()
}

/// The same windows, together with how the window server sees them.
///
/// Applications are asked at the same time, so one slow application delays the
/// answer once instead of adding up. The ones that do not answer are left out.
pub fn open_surfaces(skip: impl Fn(i32) -> bool) -> Vec<(Surface, Window)> {
    let surfaces = surfaces();
    let mut pids: Vec<i32> = Vec::new();
    for surface in &surfaces {
        if !pids.contains(&surface.pid) && !skip(surface.pid) {
            pids.push(surface.pid);
        }
    }
    let found: Vec<(i32, Vec<Window>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = pids
            .iter()
            .map(|pid| scope.spawn(|| windows_of(*pid)))
            .collect();
        pids.iter()
            .copied()
            .zip(workers)
            .filter_map(|(pid, worker)| Some((pid, joined(worker).ok()?)))
            .collect()
    });
    // The window server knows the order and which Space a window is on. The
    // applications know which windows can be moved.
    let mut order: Vec<Option<Window>> = vec![None; surfaces.len()];
    for (pid, windows) in found {
        let (places, shown): (Vec<usize>, Vec<Surface>) = surfaces
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, surface)| surface.pid == pid)
            .unzip();
        for (index, window) in paired(windows, &shown) {
            if let Some(place) = places.get(index)
                && window.is_manageable()
            {
                order[*place] = Some(window);
            }
        }
    }
    surfaces
        .into_iter()
        .zip(order)
        .filter_map(|(surface, window)| Some((surface, window?)))
        .collect()
}

/// The windows of one application that are on screen, with the position of
/// their surface among all surfaces of this application.
fn paired(windows: Vec<Window>, shown: &[Surface]) -> Vec<(usize, Window)> {
    let windows: Vec<Window> = windows
        .into_iter()
        .filter(|window| !window.state.minimized)
        .collect();
    let reported: Vec<Rect> = windows.iter().map(|window| window.state.frame).collect();
    let frames: Vec<Rect> = shown.iter().map(|surface| surface.frame).collect();
    pair(&reported, &frames)
        .into_iter()
        .zip(windows)
        .filter_map(|(index, window)| Some((index?, window)))
        .collect()
}

/// Find the frame on screen for each frame an application reports. Both lists
/// run from front to back.
///
/// The frames agree when everything is at rest. While a window opens, the
/// window server draws it a little smaller. While a window moves or changes
/// its size, one side is a few milliseconds behind the other.
fn pair(reported: &[Rect], shown: &[Rect]) -> Vec<Option<usize>> {
    const ANIMATED: f64 = 64.0;
    let mut pairs = vec![None; reported.len()];
    let mut free: Vec<usize> = (0..shown.len()).collect();
    // Windows with equal frames keep their order.
    for (frame, pair) in reported.iter().zip(&mut pairs) {
        let found = free
            .iter()
            .position(|index| shown[*index].near(*frame, TOLERANCE));
        *pair = found.map(|at| free.remove(at));
    }
    // Then the closest frames, best match first.
    let distance = |a: Rect, b: Rect| {
        [
            a.x - b.x,
            a.y - b.y,
            a.right() - b.right(),
            a.bottom() - b.bottom(),
        ]
        .iter()
        .fold(0.0_f64, |most, edge| most.max(edge.abs()))
    };
    while let Some((_, window, at)) = pairs
        .iter()
        .enumerate()
        .filter(|(_, pair)| pair.is_none())
        .flat_map(|(window, _)| {
            free.iter()
                .enumerate()
                .map(move |(at, index)| (distance(reported[window], shown[*index]), window, at))
        })
        .filter(|(distance, ..)| *distance <= ANIMATED)
        .min_by(|a, b| a.0.total_cmp(&b.0))
    {
        pairs[window] = Some(free.remove(at));
    }
    // Applications only report windows of the current Space, so whatever is
    // left on both sides belongs together, too.
    for (pair, index) in pairs.iter_mut().filter(|pair| pair.is_none()).zip(free) {
        *pair = Some(index);
    }
    pairs
}

/// Every window of one application, on any Space. Windows that close while
/// they are being listed are left out.
///
/// # Errors
///
/// Fails without access and if the application does not answer.
pub fn windows_of(pid: i32) -> Result<Vec<Window>, AxFailure> {
    let app = Element::application(pid).ok_or(AxFailure::Gone)?;
    Ok(app
        .elements("AXWindows")?
        .into_iter()
        .filter_map(|element| Window::new(&app, element, pid).ok())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Rect = Rect::new(0.0, 30.0, 700.0, 500.0);
    const B: Rect = Rect::new(700.0, 30.0, 600.0, 500.0);

    fn smaller(frame: Rect, by: f64) -> Rect {
        Rect::new(
            frame.x + by,
            frame.y + by,
            frame.w - 2.0 * by,
            frame.h - 2.0 * by,
        )
    }

    #[test]
    fn stacked_windows_keep_their_order() {
        assert_eq!(pair(&[A, B, A], &[A, A, B]), [Some(0), Some(2), Some(1)]);
    }

    #[test]
    fn a_window_that_is_still_opening_is_found() {
        assert_eq!(pair(&[A, B], &[smaller(A, 20.0), B]), [Some(0), Some(1)]);
        // The better match wins, whatever the order.
        assert_eq!(
            pair(&[A, A], &[smaller(A, 30.0), smaller(A, 10.0)]),
            [Some(1), Some(0)]
        );
    }

    #[test]
    fn a_window_that_was_just_moved_is_found() {
        let far = A.at(Point::new(1500.0, 700.0));
        assert_eq!(pair(&[far, B], &[A, B]), [Some(0), Some(1)]);
        assert_eq!(pair(&[B, far], &[A, B]), [Some(1), Some(0)]);
    }

    #[test]
    fn a_window_that_changes_quickly_is_found() {
        // Its border has already moved on, further than any animation.
        let pulled = Rect::new(A.x, A.y, A.w - 180.0, A.h);
        assert_eq!(pair(&[pulled, B], &[A, B]), [Some(0), Some(1)]);
        // A palette without a window of its own stays alone.
        assert_eq!(pair(&[B], &[A, B]), [Some(1)]);
    }

    #[test]
    fn windows_that_are_not_on_screen_have_no_frame() {
        assert_eq!(pair(&[A, B], &[B]), [None, Some(0)]);
        assert_eq!(pair(&[A], &[]), [None]);
        assert_eq!(pair(&[], &[A]), []);
    }
}
