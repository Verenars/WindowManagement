//! System settings that affect window placement.

use objc2_core_foundation::{
    CFBoolean, CFNumber, CFPreferencesAppSynchronize, CFPreferencesCopyAppValue,
    CFPreferencesSetAppValue, CFString,
};
use objc2_foundation::NSDate;
use window_core::Direction;

const WINDOW_MANAGER: &str = "com.apple.WindowManager";
const DOCK: &str = "com.apple.dock";

/// Width macOS leaves for the Stage Manager strip.
const STRIP_WIDTH: f64 = 190.0;

fn flag(app: &'static str, key: &'static str) -> Option<bool> {
    let value = CFPreferencesCopyAppValue(
        &CFString::from_static_str(key),
        &CFString::from_static_str(app),
    )?;
    value
        .downcast_ref::<CFBoolean>()
        .map(CFBoolean::as_bool)
        .or_else(|| {
            value
                .downcast_ref::<CFNumber>()
                .and_then(CFNumber::as_i32)
                .map(|number| number != 0)
        })
}

fn text(app: &'static str, key: &'static str) -> Option<String> {
    CFPreferencesCopyAppValue(
        &CFString::from_static_str(key),
        &CFString::from_static_str(app),
    )?
    .downcast_ref::<CFString>()
    .map(ToString::to_string)
}

/// The side and width of the Stage Manager strip, if it is on screen.
pub(crate) fn stage_strip() -> Option<(Direction, f64)> {
    let on = flag(WINDOW_MANAGER, "GloballyEnabled").unwrap_or(false);
    let hidden = flag(WINDOW_MANAGER, "AutoHide").unwrap_or(false);
    if !on || hidden {
        return None;
    }
    let dock_left = text(DOCK, "orientation").is_some_and(|side| side == "left");
    let side = if dock_left {
        Direction::Right
    } else {
        Direction::Left
    };
    Some((side, STRIP_WIDTH))
}

/// The switches for window tiling that macOS does on its own. A missing value
/// means on.
const SYSTEM_TILING: [&str; 3] = [
    "EnableTilingByEdgeDrag",
    "EnableTopTilingByEdgeDrag",
    "EnableTilingOptionAccelerator",
];

/// Whether macOS also tiles windows that are dragged to an edge, which shows
/// two competing previews.
pub fn system_tiling_enabled() -> bool {
    SYSTEM_TILING
        .iter()
        .any(|key| flag(WINDOW_MANAGER, key).unwrap_or(true))
}

/// Turn the tiling of macOS off or on again. The same switches are in System
/// Settings under Desktop & Dock. Returns whether the change was saved.
#[must_use]
pub fn set_system_tiling(on: bool) -> bool {
    let app = CFString::from_static_str(WINDOW_MANAGER);
    for key in SYSTEM_TILING {
        // SAFETY: The value is a CFBoolean, which is a property list type.
        unsafe {
            CFPreferencesSetAppValue(
                &CFString::from_static_str(key),
                Some(CFBoolean::new(on)),
                &app,
            );
        }
    }
    CFPreferencesAppSynchronize(&app)
}

/// The current time as text, such as `2026-12-22 08:15:30 +0000`.
pub fn time_stamp() -> String {
    NSDate::now().description().to_string()
}

/// Whether dragging a window to the top of the display opens Mission Control.
pub fn drag_opens_mission_control() -> bool {
    flag(DOCK, "enterMissionControlByTopWindowDrag").unwrap_or(true)
}
