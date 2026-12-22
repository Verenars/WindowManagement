//! The window layout engine behind Window Studio.
//!
//! Nothing in this crate talks to macOS. It works out where windows go, keeps
//! their history and reads and writes the settings, so all of that can be
//! tested without a screen.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod action;
mod command;
mod display;
mod geometry;
mod history;
mod layout;
mod parse;
mod placement;
mod region;
mod settings;
mod shortcut;
mod shortcuts;
mod snap;
mod text;
mod tiled;
mod tiling;

pub use action::{Action, Arrangement, Group, Info, Kind, Resize};
pub use command::{Command, InvalidCommand, MAX_COMMAND, URL_SCHEME};
pub use display::{Display, Displays, transfer};
pub use geometry::{Direction, Edges, Point, Rect};
pub use history::{History, Placed, TOLERANCE, Turn, Way};
pub use layout::{AppRule, AppWindow, Layout, Place, Slot, is_app_id};
pub use parse::InvalidText;
pub use placement::{
    Gaps, Plan, Refusal, Repeat, Rules, Share, Subject, plan, plan_region, released, settled,
};
pub use region::{MAX_DIVISIONS, Region};
pub use settings::{Assist, MAX_FILE, MAX_LAYOUTS, MAX_ZONES, Problem, Settings};
pub use shortcut::{Key, Modifiers, Shortcut};
pub use shortcuts::Shortcuts;
pub use snap::{Change, Motion, Scene, SnapAction, SnapMap, SnapRules, Spot, Target, Tracker};
pub use text::{Language, Text, clean_name, folded};
pub use tiled::{Room, Tiling};
pub use tiling::{
    Follow, Linked, arrange, assign, follow_resize, free_area, mirrored, neighbour, window_at,
};
