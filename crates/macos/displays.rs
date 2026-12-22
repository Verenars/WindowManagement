//! Connected displays in global coordinates with the origin at the top left.

use std::cell::OnceCell;

use crate::system::stage_strip;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSBackingStoreType, NSScreen, NSWindow, NSWindowStyleMask};
use objc2_core_graphics::{CGDisplayBounds, CGError, CGGetActiveDisplayList};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use window_core::{Direction, Display, Displays, Rect};

/// Convert a Cocoa rectangle, whose origin is at the bottom left of the
/// primary display, to global coordinates and back. The conversion is its own
/// inverse.
pub fn flipped(rect: NSRect, primary_height: f64) -> NSRect {
    let mut out = rect;
    out.origin.y = primary_height - rect.origin.y - rect.size.height;
    out
}

/// Height of the primary display, the reference for [`flipped`].
pub fn primary_height(mtm: MainThreadMarker) -> f64 {
    NSScreen::screens(mtm)
        .iter()
        .next()
        .map_or(0.0, |screen| screen.frame().size.height)
}

fn rect(rect: NSRect) -> Rect {
    Rect::new(
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    )
}

/// An invisible window that answers how AppKit limits window frames.
fn ruler(mtm: MainThreadMarker) -> Retained<NSWindow> {
    thread_local! {
        static RULER: OnceCell<Retained<NSWindow>> = const { OnceCell::new() };
    }
    let create = || {
        let frame = NSRect::new(NSPoint::ZERO, NSSize::new(400.0, 300.0));
        // SAFETY: The window is created on the main thread. It never appears
        // and lives as long as the thread, so it must not release itself.
        unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Titled | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                true,
            );
            window.setReleasedWhenClosed(false);
            window
        }
    };
    RULER.with(|ruler| ruler.get_or_init(create).clone())
}

/// The part of a display that titled windows can cover.
///
/// `visibleFrame` alone is not enough: with one Space across all displays
/// AppKit also keeps windows below the height of the menu bar on displays that
/// do not show one. Planning with its real limit keeps rows from overlapping.
fn usable(screen: &NSScreen, ruler: &NSWindow, height: f64) -> Rect {
    let visible = rect(flipped(screen.visibleFrame(), height));
    let limit = ruler.constrainFrameRect_toScreen(screen.frame(), Some(screen));
    visible
        .intersection(rect(flipped(limit, height)))
        .unwrap_or(visible)
}

/// The displays as they are right now.
pub fn displays(mtm: MainThreadMarker) -> Displays {
    let height = primary_height(mtm);
    let strip = stage_strip();
    let ruler = ruler(mtm);
    let list = NSScreen::screens(mtm)
        .iter()
        .map(|screen| {
            let visible = usable(&screen, &ruler, height);
            Display {
                id: screen.CGDirectDisplayID(),
                frame: rect(flipped(screen.frame(), height)),
                visible: match strip {
                    Some((Direction::Right, width)) => visible.inset(0.0, 0.0, width, 0.0),
                    Some((_, width)) => visible.inset(width, 0.0, 0.0, 0.0),
                    None => visible,
                },
            }
        })
        .collect();
    Displays::new(list)
}

/// The name of a display, such as "Studio Display".
pub fn display_name(id: u32, mtm: MainThreadMarker) -> Option<String> {
    NSScreen::screens(mtm)
        .iter()
        .find(|screen| screen.CGDirectDisplayID() == id)
        .map(|screen| screen.localizedName().to_string())
}

/// The identifiers and frames of the active displays as the window server knows
/// them right now, from any thread.
pub fn display_bounds() -> Vec<(u32, Rect)> {
    const MOST: u32 = 32;
    let mut ids = [0; MOST as usize];
    let mut count = 0;
    // SAFETY: The list has room for as many displays as the call is told, and
    // the count is writable.
    let status = unsafe { CGGetActiveDisplayList(MOST, ids.as_mut_ptr(), &mut count) };
    if status != CGError::Success {
        return Vec::new();
    }
    ids.iter()
        .take(count as usize)
        .map(|id| {
            let bounds = CGDisplayBounds(*id);
            let (origin, size) = (bounds.origin, bounds.size);
            (*id, Rect::new(origin.x, origin.y, size.width, size.height))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::{NSPoint, NSSize};

    #[test]
    fn flipping_twice_changes_nothing() {
        let above = NSRect::new(NSPoint::new(-200.0, 1440.0), NSSize::new(1512.0, 982.0));
        let global = flipped(above, 1440.0);
        // A display above the primary one has negative coordinates.
        assert_eq!(global.origin.y, -982.0);
        assert_eq!(flipped(global, 1440.0), above);
    }
}
