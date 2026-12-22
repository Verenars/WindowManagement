//! Everything Window Studio needs from macOS, behind safe functions.
//!
//! Only public system interfaces are used. The crate knows how to read and
//! move windows, but not where they should go; that is decided in
//! `window-core`.
#![warn(missing_docs)]

mod apps;
mod ax;
mod displays;
mod hotkeys;
mod keyboard;
mod login;
mod looper;
mod observer;
mod permissions;
mod placing;
mod pointer;
mod surfaces;
mod system;
mod windows;

pub use apps::{
    App, app, app_id, app_name, app_path, find_app, frontmost, processes_of, running_apps,
};
pub use ax::{AxFailure, Element, WindowState, limit_waiting};
pub use displays::{display_bounds, display_name, displays, flipped, primary_height};
pub use hotkeys::{HotKeyError, HotKeys, KeyChange};
pub use keyboard::{
    KeyRepeat, key_character, key_label, key_repeat, minus_on_equal, shortcut_label,
};
pub use login::{LoginError, opens_at_login, set_opens_at_login};
pub use observer::{WindowChange, WindowObserver};
pub use permissions::{
    Access, access, open_access_settings, open_tiling_settings, request_access, reveal,
};
pub use placing::{Change, Placement, nudge, place, place_all};
pub use pointer::{
    Answer, PointerEvent, PointerKind, PointerTap, TapError, TapMode, held_modifiers,
    pointer_location, warp_pointer,
};
pub use surfaces::{Surface, active_frame, surface, surface_at, surfaces};
pub use system::{
    drag_opens_mission_control, set_system_tiling, system_tiling_enabled, time_stamp,
};
pub use windows::{Window, focused_window, open_surfaces, open_windows, window_of, windows_of};
