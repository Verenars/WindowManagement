//! Windows as the window server sees them: front to back, without asking the
//! applications that own them.

use crate::apps::frontmost;
use objc2_core_foundation::{
    CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGRect,
};
use objc2_core_graphics::{
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
    kCGNullWindowID, kCGWindowAlpha, kCGWindowBounds, kCGWindowLayer, kCGWindowNumber,
    kCGWindowOwnerPID,
};
use window_core::{Point, Rect};

type Description = CFDictionary<CFString, CFType>;

/// A window on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    /// Identifier assigned by the window server.
    pub id: u32,
    /// Owning process.
    pub pid: i32,
    /// Current frame.
    pub frame: Rect,
}

/// Every ordinary window on the current Space, front to back.
pub fn surfaces() -> Vec<Surface> {
    query(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        kCGNullWindowID,
    )
}

/// One window by its identifier. This is much cheaper than the whole list.
pub fn surface(id: u32) -> Option<Surface> {
    if id == kCGNullWindowID {
        return None;
    }
    query(CGWindowListOption::OptionIncludingWindow, id)
        .into_iter()
        .find(|surface| surface.id == id)
}

/// The frontmost ordinary window under a point.
pub fn surface_at(point: Point) -> Option<Surface> {
    surfaces()
        .into_iter()
        .find(|surface| surface.frame.contains(point))
}

/// The frame of the window in front, without asking its application.
pub fn active_frame() -> Option<Rect> {
    let pid = frontmost()?;
    surfaces()
        .into_iter()
        .find(|surface| surface.pid == pid)
        .map(|surface| surface.frame)
}

fn query(options: CGWindowListOption, relative_to: u32) -> Vec<Surface> {
    let Some(list) = CGWindowListCopyWindowInfo(options, relative_to) else {
        return Vec::new();
    };
    decode(&list)
}

fn decode(list: &CFArray) -> Vec<Surface> {
    // SAFETY: CGWindow.h documents an array of dictionaries with string keys
    // and CF values. The type of every value is checked before use.
    let list = unsafe { list.cast_unchecked::<Description>() };
    let keys = Keys::get();
    list.iter()
        .filter_map(|entry| read(&entry, &keys))
        .collect()
}

struct Keys {
    layer: &'static CFString,
    alpha: &'static CFString,
    owner: &'static CFString,
    number: &'static CFString,
    bounds: &'static CFString,
}

impl Keys {
    fn get() -> Self {
        // SAFETY: These constants are exported by Core Graphics on every
        // supported system and live as long as the process.
        unsafe {
            Self {
                layer: kCGWindowLayer,
                alpha: kCGWindowAlpha,
                owner: kCGWindowOwnerPID,
                number: kCGWindowNumber,
                bounds: kCGWindowBounds,
            }
        }
    }
}

fn number(entry: &Description, key: &CFString) -> Option<CFRetained<CFNumber>> {
    entry.get(key)?.downcast().ok()
}

fn read(entry: &Description, keys: &Keys) -> Option<Surface> {
    // Ordinary windows are on layer zero. Menus, the Dock and overlays are not.
    if number(entry, keys.layer)?.as_i32()? != 0 || number(entry, keys.alpha)?.as_f64()? <= 0.0 {
        return None;
    }
    let pid = number(entry, keys.owner)?.as_i32()?;
    let id = number(entry, keys.number)?.as_i32()?.cast_unsigned();
    let bounds = entry.get(keys.bounds)?.downcast::<CFDictionary>().ok()?;
    let mut rect = CGRect::ZERO;
    // SAFETY: The value is a CGRect dictionary per CGWindow.h, and both the
    // dictionary and the output live through the call.
    if !unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut rect) } {
        return None;
    }
    let frame = Rect::new(
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    );
    // Tiny surfaces are helpers, not windows.
    let usable = frame.is_valid() && frame.w >= 60.0 && frame.h >= 40.0;
    (usable && pid > 0 && id != kCGNullWindowID).then_some(Surface { id, pid, frame })
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_foundation::{CGPoint, CGSize};
    use objc2_core_graphics::CGRectCreateDictionaryRepresentation;

    fn entry(layer: i32, alpha: f64, width: f64) -> CFRetained<Description> {
        let keys = Keys::get();
        let layer = CFNumber::new_i32(layer);
        let alpha = CFNumber::new_f64(alpha);
        let owner = CFNumber::new_i32(77);
        let id = CFNumber::new_i32(1234);
        let bounds = CGRectCreateDictionaryRepresentation(CGRect::new(
            CGPoint::new(-1500.0, 20.0),
            CGSize::new(width, 300.0),
        ));
        let values: [&CFType; 5] = [&layer, &alpha, &owner, &id, &bounds];
        Description::from_slices(
            &[keys.layer, keys.alpha, keys.owner, keys.number, keys.bounds],
            &values,
        )
    }

    #[test]
    fn ordinary_windows_are_decoded() {
        let surface = read(&entry(0, 1.0, 400.0), &Keys::get());
        assert_eq!(
            surface,
            Some(Surface {
                id: 1234,
                pid: 77,
                frame: Rect::new(-1500.0, 20.0, 400.0, 300.0),
            })
        );
    }

    #[test]
    fn overlays_hidden_and_tiny_surfaces_are_skipped() {
        for (layer, alpha, width) in [(25, 1.0, 400.0), (0, 0.0, 400.0), (0, 1.0, 10.0)] {
            assert_eq!(read(&entry(layer, alpha, width), &Keys::get()), None);
        }
        assert_eq!(surface(0), None);
    }
}
