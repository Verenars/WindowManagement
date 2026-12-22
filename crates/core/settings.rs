//! All settings, and the plain text file they are kept in.
//!
//! The file has `[sections]` with `key = value` lines, so it can be read,
//! edited and shared. A value that cannot be understood is reported and
//! replaced by its default; it never stops the rest from loading.

use crate::action::{Action, Arrangement};
use crate::layout::{AppRule, Layout, is_app_id};
use crate::placement::{Gaps, Repeat, Rules, Share};
use crate::region::Region;
use crate::shortcut::Modifiers;
use crate::shortcuts::Shortcuts;
use crate::snap::{SnapAction, SnapRules, Spot};
use crate::text::{Language, clean_name, folded};
use std::fmt;

/// The most zones, one per zone action.
pub const MAX_ZONES: usize = 9;
/// The most saved layouts.
pub const MAX_LAYOUTS: usize = 24;
/// The largest settings file that is read.
pub const MAX_FILE: usize = 1 << 20;

/// When other windows are offered for the space that is left on a display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assist {
    /// Never.
    Off,
    /// After a window was dragged into place.
    Dragging,
    /// After shortcuts and menu commands, too.
    Always,
}

impl Assist {
    /// Every choice with its settings name.
    pub const NAMED: [(Self, &'static str); 3] = [
        (Self::Off, "off"),
        (Self::Dragging, "dragging"),
        (Self::Always, "always"),
    ];
}

/// Everything the user can change.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Interface language, or `None` to follow the system.
    pub language: Option<Language>,
    /// Where actions put windows.
    pub rules: Rules,
    /// Snapping by dragging.
    pub snap: SnapRules,
    /// Keyboard shortcuts.
    pub shortcuts: Shortcuts,
    /// Zones the user drew.
    pub zones: Vec<Region>,
    /// Saved layouts.
    pub layouts: Vec<Layout>,
    /// Applications that are never touched.
    pub ignored: Vec<String>,
    /// Places for new windows of some applications.
    pub app_rules: Vec<AppRule>,
    /// Columns of the grid picker.
    pub grid_columns: u8,
    /// Rows of the grid picker.
    pub grid_rows: u8,
    /// Share of the main window when tiling, in percent.
    pub main_share: u8,
    /// The arrangement automatic tiling keeps.
    pub auto_layout: Arrangement,
    /// Displays that are kept tiled, by their system identifier.
    pub auto_tile: Vec<u32>,
    /// When to offer other windows for the free space.
    pub assist: Assist,
    /// Neighbours follow when a snapped window is resized.
    pub linked_resize: bool,
    /// Move the pointer along when a window changes displays.
    pub carry_pointer: bool,
    /// Put windows back when a display is connected again.
    pub remember_displays: bool,
    /// Hold these keys to move a window from anywhere inside it.
    pub move_keys: Modifiers,
    /// Hold these keys to resize a window from anywhere inside it.
    pub resize_keys: Modifiers,
    /// Play the alert sound when an action is not possible.
    pub beep: bool,
    /// Show the icon in the menu bar.
    pub menu_icon: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            rules: Rules::default(),
            snap: SnapRules::default(),
            shortcuts: Shortcuts::default(),
            zones: vec![
                Region::fixed(4, 1, 0, 0, 1, 1),
                Region::fixed(4, 1, 1, 0, 2, 1),
                Region::fixed(4, 1, 3, 0, 1, 1),
            ],
            layouts: Vec::new(),
            ignored: IGNORED.iter().map(|app| (*app).to_owned()).collect(),
            app_rules: Vec::new(),
            grid_columns: 12,
            grid_rows: 8,
            main_share: 60,
            auto_layout: Arrangement::Main,
            auto_tile: Vec::new(),
            assist: Assist::Dragging,
            linked_resize: true,
            carry_pointer: false,
            remember_displays: true,
            move_keys: Modifiers::NONE,
            resize_keys: Modifiers::NONE,
            beep: true,
            menu_icon: true,
        }
    }
}

/// Applications whose floating panels break when they are managed. The list
/// comes from Rectangle (MIT, © Ryan Hanson).
const IGNORED: [&str; 6] = [
    "com.install4j",
    "com.mathworks.matlab",
    "com.live2d.cubism.CECubismEditorApp",
    "com.aquafold.datastudio.DataStudio",
    "com.adobe.illustrator",
    "com.adobe.AfterEffects",
];

impl Settings {
    /// Whether windows of an application are left alone. An entry also covers
    /// identifiers that continue after a dot.
    pub fn is_ignored(&self, app: &str) -> bool {
        self.ignored.iter().any(|entry| {
            app.get(..entry.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(entry))
                && matches!(app.as_bytes().get(entry.len()), None | Some(b'.'))
        })
    }

    /// The layout with this name. Case and accents only matter if several
    /// layouts differ in nothing else.
    pub fn layout_named(&self, name: &str) -> Option<usize> {
        let name = clean_name(name);
        let find =
            |same: &dyn Fn(&str) -> bool| self.layouts.iter().position(|layout| same(&layout.name));
        find(&|other| other == name).or_else(|| {
            let name = folded(&name);
            find(&|other| folded(other) == name)
        })
    }

    /// Read a settings file. Unknown or invalid lines are reported and skipped.
    pub fn parse(text: &str) -> (Self, Vec<Problem>) {
        let mut settings = Self::default();
        let mut problems = Vec::new();
        let mut section = String::new();
        let mut seen: Vec<String> = Vec::new();
        for (index, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.trim().to_ascii_lowercase();
                // A list replaces its defaults once its section appears.
                let first = !seen.contains(&section);
                let full = settings.layouts.len() >= MAX_LAYOUTS;
                match section.as_str() {
                    "zones" if first => settings.zones.clear(),
                    "ignored" if first => settings.ignored.clear(),
                    "rules" if first => settings.app_rules.clear(),
                    "layout" if !full => settings.layouts.push(Layout::default()),
                    // Its lines must not end up in the last one that fits.
                    "layout" => section.clear(),
                    _ => {}
                }
                if first {
                    seen.push(section.clone());
                }
                continue;
            }
            let done = line
                .split_once('=')
                .and_then(|(key, value)| settings.read(&section, key.trim(), value.trim()));
            if done.is_none() {
                problems.push(Problem { line: index + 1 });
            }
        }
        settings
            .layouts
            .retain(|layout| !layout.name.is_empty() && !layout.slots.is_empty());
        (settings, problems)
    }

    fn read(&mut self, section: &str, key: &str, value: &str) -> Option<()> {
        match section {
            "" if key == "format" => Some(()),
            "shortcuts" => {
                let shortcut = match value {
                    "none" => None,
                    text => Some(
                        text.parse()
                            .ok()
                            .filter(|s: &crate::Shortcut| s.is_usable())?,
                    ),
                };
                self.shortcuts.load(Action::from_id(key)?, shortcut);
                Some(())
            }
            "zones" if key == "zone" && self.zones.len() < MAX_ZONES => {
                self.zones.push(value.parse().ok()?);
                Some(())
            }
            "ignored" if key == "app" && is_app_id(value) => {
                self.ignored.push(value.to_owned());
                Some(())
            }
            "rules" if key == "rule" => {
                self.app_rules.push(value.parse().ok()?);
                Some(())
            }
            "layout" => {
                let layout = self.layouts.last_mut()?;
                match key {
                    "name" => layout.name = clean_name(value),
                    "window" => layout.slots.push(value.parse().ok()?),
                    _ => return None,
                }
                Some(())
            }
            "snap-landscape" | "snap-portrait" => {
                let (spot, _) = Spot::NAMED.iter().find(|(_, name)| *name == key)?;
                let action = SnapAction::from_name(value)?;
                if section == "snap-landscape" {
                    self.snap.landscape.set(*spot, action);
                } else {
                    self.snap.portrait.set(*spot, action);
                }
                Some(())
            }
            _ => {
                let fields = SECTIONS.iter().find(|(name, _)| *name == section)?.1;
                let field = fields.iter().find(|field| field.key == key)?;
                (field.read)(self, value)
            }
        }
    }
}

/// A line of the settings file that could not be understood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Line number, starting at one.
    pub line: usize,
}

impl fmt::Display for Settings {
    /// Write the settings file.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "# Window Studio\nformat = 1")?;
        for (section, fields) in SECTIONS {
            writeln!(f, "\n[{section}]")?;
            for field in *fields {
                writeln!(f, "{} = {}", field.key, (field.write)(self))?;
            }
        }
        for (section, map) in [
            ("snap-landscape", self.snap.landscape),
            ("snap-portrait", self.snap.portrait),
        ] {
            writeln!(f, "\n[{section}]")?;
            for (spot, name) in Spot::NAMED {
                writeln!(f, "{name} = {}", map.get(spot).name())?;
            }
        }
        writeln!(f, "\n[shortcuts]")?;
        for (action, shortcut) in self.shortcuts.changes() {
            match shortcut {
                Some(shortcut) => writeln!(f, "{} = {shortcut}", action.id())?,
                None => writeln!(f, "{} = none", action.id())?,
            }
        }
        writeln!(f, "\n[zones]")?;
        for zone in &self.zones {
            writeln!(f, "zone = {zone}")?;
        }
        writeln!(f, "\n[ignored]")?;
        for app in &self.ignored {
            writeln!(f, "app = {app}")?;
        }
        writeln!(f, "\n[rules]")?;
        for rule in &self.app_rules {
            writeln!(f, "rule = {rule}")?;
        }
        for layout in &self.layouts {
            writeln!(f, "\n[layout]\nname = {}", layout.name)?;
            for slot in &layout.slots {
                writeln!(f, "window = {slot}")?;
            }
        }
        Ok(())
    }
}

/// One `key = value` line. Reading and writing live side by side, so they
/// cannot drift apart.
struct Field {
    key: &'static str,
    read: fn(&mut Settings, &str) -> Option<()>,
    write: fn(&Settings) -> String,
}

/// A setting that converts to and from one line of text.
trait Value: Sized {
    fn parse(text: &str) -> Option<Self>;
    fn print(&self) -> String;
}

impl Value for bool {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "yes" | "true" | "on" => Some(true),
            "no" | "false" | "off" => Some(false),
            _ => None,
        }
    }

    fn print(&self) -> String {
        if *self { "yes" } else { "no" }.to_owned()
    }
}

impl Value for Modifiers {
    fn parse(text: &str) -> Option<Self> {
        if text == "none" {
            return Some(Self::NONE);
        }
        text.parse().ok().filter(|keys: &Self| !keys.is_empty())
    }

    fn print(&self) -> String {
        if self.is_empty() {
            "none".to_owned()
        } else {
            self.to_string()
        }
    }
}

impl Value for Option<Language> {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "auto" => Some(None),
            "tr" => Some(Some(Language::Turkish)),
            "en" => Some(Some(Language::English)),
            _ => None,
        }
    }

    fn print(&self) -> String {
        match self {
            None => "auto",
            Some(Language::Turkish) => "tr",
            Some(Language::English) => "en",
        }
        .to_owned()
    }
}

impl Value for Repeat {
    fn parse(text: &str) -> Option<Self> {
        named(&Self::NAMED, text)
    }

    fn print(&self) -> String {
        name_of(&Self::NAMED, *self)
    }
}

impl Arrangement {
    /// Every arrangement with its settings name.
    pub const NAMED: [(Self, &'static str); 6] = [
        (Self::Main, "main"),
        (Self::Spiral, "spiral"),
        (Self::Grid, "grid"),
        (Self::Columns, "columns"),
        (Self::Rows, "rows"),
        (Self::Cascade, "cascade"),
    ];
}

impl Value for Assist {
    fn parse(text: &str) -> Option<Self> {
        named(&Self::NAMED, text)
    }

    fn print(&self) -> String {
        name_of(&Self::NAMED, *self)
    }
}

/// Displays by identifier.
impl Value for Vec<u32> {
    fn parse(text: &str) -> Option<Self> {
        if text == "none" {
            return Some(Self::new());
        }
        text.split(',')
            .map(|part| part.trim().parse().ok())
            .collect::<Option<Self>>()
            .filter(|list| list.len() <= 16)
    }

    fn print(&self) -> String {
        if self.is_empty() {
            return "none".to_owned();
        }
        let list: Vec<_> = self.iter().map(ToString::to_string).collect();
        list.join(", ")
    }
}

impl Value for Arrangement {
    fn parse(text: &str) -> Option<Self> {
        named(&Self::NAMED, text)
    }

    fn print(&self) -> String {
        name_of(&Self::NAMED, *self)
    }
}

impl Value for Vec<Share> {
    fn parse(text: &str) -> Option<Self> {
        if text == "none" {
            return Some(Self::new());
        }
        text.split(',')
            .map(|part| part.parse().ok())
            .collect::<Option<Self>>()
            .filter(|list| list.len() <= 8)
    }

    fn print(&self) -> String {
        if self.is_empty() {
            return "none".to_owned();
        }
        let list: Vec<_> = self.iter().map(ToString::to_string).collect();
        list.join(", ")
    }
}

fn named<T: Copy>(names: &[(T, &'static str)], text: &str) -> Option<T> {
    names
        .iter()
        .find(|(_, name)| *name == text)
        .map(|(value, _)| *value)
}

fn name_of<T: Copy + PartialEq>(names: &[(T, &'static str)], value: T) -> String {
    names
        .iter()
        .find(|(candidate, _)| *candidate == value)
        .map_or_else(String::new, |(_, name)| (*name).to_owned())
}

/// A setting stored through [`Value`].
macro_rules! value {
    ($key:literal, $($path:ident).+) => {
        Field {
            key: $key,
            read: |settings, text| {
                settings.$($path).+ = Value::parse(text)?;
                Some(())
            },
            write: |settings| Value::print(&settings.$($path).+),
        }
    };
}

/// A whole number, kept inside its range.
macro_rules! number {
    ($key:literal, $($path:ident).+, $range:expr) => {
        Field {
            key: $key,
            read: |settings, text| {
                let value: i64 = text.parse().ok()?;
                let range: std::ops::RangeInclusive<i64> = $range;
                let value = value.clamp(*range.start(), *range.end());
                settings.$($path).+ = value.try_into().ok()?;
                Some(())
            },
            write: |settings| settings.$($path).+.to_string(),
        }
    };
}

const MAX_GAP: i64 = Gaps::MAX as i64;

const SECTIONS: &[(&str, &[Field])] = &[
    (
        "general",
        &[
            value!("language", language),
            value!("menu-icon", menu_icon),
            value!("beep", beep),
            value!("carry-pointer", carry_pointer),
            value!("remember-displays", remember_displays),
            value!("move-keys", move_keys),
            value!("resize-keys", resize_keys),
        ],
    ),
    (
        "placement",
        &[
            value!("repeat", rules.repeat),
            value!("cycle", rules.cycle),
            number!("step", rules.step, 1..=500),
            number!("almost-maximize", rules.almost, 20..=100),
            value!("maximize-toggles", rules.maximize_toggles),
            value!("assist", assist),
            value!("linked-resize", linked_resize),
            number!("grid-columns", grid_columns, 2..=24),
            number!("grid-rows", grid_rows, 2..=24),
            number!("main-share", main_share, 20..=80),
            value!("auto-layout", auto_layout),
            value!("auto-tile", auto_tile),
        ],
    ),
    (
        "gaps",
        &[
            number!("inner", rules.gaps.inner, 0..=MAX_GAP),
            number!("top", rules.gaps.top, 0..=MAX_GAP),
            number!("bottom", rules.gaps.bottom, 0..=MAX_GAP),
            number!("left", rules.gaps.left, 0..=MAX_GAP),
            number!("right", rules.gaps.right, 0..=MAX_GAP),
            value!("when-maximized", rules.gaps_when_maximized),
        ],
    ),
    (
        "snapping",
        &[
            value!("enabled", snap.enabled),
            number!("margin", snap.margin, 1..=60),
            number!("corner", snap.corner, 4..=300),
            number!("ends", snap.ends, 0..=600),
            number!("crossing-ms", snap.crossing_ms, 0..=1000),
            value!("required-keys", snap.required),
            value!("zone-keys", snap.zone_keys),
            value!("release", snap.release),
            value!("haptics", snap.haptics),
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Slot;

    #[test]
    fn a_layout_is_found_by_its_name() {
        let named = |name: &str| Layout {
            name: name.into(),
            ..Layout::default()
        };
        let settings = Settings {
            layouts: vec![named("İş günü"), named("Ev"), named("ev")],
            ..Settings::default()
        };
        assert_eq!(settings.layout_named("iş günü"), Some(0));
        assert_eq!(settings.layout_named("  is  GUNU "), Some(0));
        assert_eq!(settings.layout_named("EV"), Some(1));
        assert_eq!(settings.layout_named("ev"), Some(2));
        assert_eq!(settings.layout_named("yok"), None);
        assert_eq!(settings.layout_named(""), None);
    }

    #[test]
    fn defaults_survive_a_round_trip() {
        let settings = Settings::default();
        let (read, problems) = Settings::parse(&settings.to_string());
        assert_eq!(problems, []);
        assert_eq!(read, settings);
    }

    #[test]
    fn every_change_survives_a_round_trip() {
        let mut settings = Settings {
            language: Some(Language::English),
            zones: vec![Region::fixed(6, 4, 1, 1, 3, 2)],
            ignored: vec!["com.example.App".into()],
            app_rules: "com.apple.Safari left-half 2".parse().into_iter().collect(),
            layouts: vec![Layout {
                name: "İş = günü #1".into(),
                slots: vec![Slot {
                    app: "a.b".into(),
                    display: 1,
                    share: [0.25, 0.0, 0.5, 1.0],
                }],
            }],
            grid_columns: 6,
            auto_layout: Arrangement::Spiral,
            auto_tile: vec![4, 7],
            assist: Assist::Always,
            move_keys: Modifiers::CONTROL.with(Modifiers::COMMAND),
            ..Settings::default()
        };
        settings.rules.gaps = Gaps {
            inner: 8,
            top: 1,
            bottom: 2,
            left: 3,
            right: 4,
        };
        settings.rules.repeat = Repeat::Displays;
        settings.rules.cycle = Share::CHOICES.to_vec();
        settings.snap.required = Modifiers::OPTION;
        settings.snap.zone_keys = Modifiers::NONE;
        settings
            .snap
            .landscape
            .set(Spot::Bottom, SnapAction::Eighths);
        settings.snap.portrait.set(Spot::Top, SnapAction::Off);
        settings.shortcuts.set(Action::LeftHalf, None);
        settings
            .shortcuts
            .set(Action::CenterHalf, "ctrl+alt+cmd+h".parse().ok());
        let (read, problems) = Settings::parse(&settings.to_string());
        assert_eq!(problems, []);
        assert_eq!(read, settings);
    }

    #[test]
    fn a_section_may_appear_more_than_once() {
        let text = "[ignored]\napp = a.b\n[gaps]\ninner = 3\n[ignored]\napp = c.d\n";
        let (settings, problems) = Settings::parse(text);
        assert_eq!(problems, []);
        assert_eq!(settings.ignored, ["a.b", "c.d"]);
    }

    #[test]
    fn bad_lines_are_reported_and_skipped() {
        let text = "nonsense\n[gaps]\ninner = 12\ntop = many\nleft = 9999\n\
                    [shortcuts]\nleft-half = a\nunknown = none\nmaximize = none\n\
                    [elsewhere]\nkey = value\n[zones]\nzone = 9x9:9,9,1,1\n";
        let (settings, problems) = Settings::parse(text);
        let lines: Vec<_> = problems.iter().map(|problem| problem.line).collect();
        assert_eq!(lines, [1, 4, 7, 8, 11, 13]);
        assert_eq!(settings.rules.gaps.inner, 12);
        assert_eq!(settings.rules.gaps.top, 0);
        assert_eq!(settings.rules.gaps.left, Gaps::MAX);
        assert_eq!(settings.shortcuts.get(Action::Maximize), None);
        assert!(settings.shortcuts.get(Action::LeftHalf).is_some());
        assert!(settings.zones.is_empty());
    }

    #[test]
    fn layouts_beyond_the_limit_do_not_touch_the_others() {
        let layouts: String = (0..=MAX_LAYOUTS)
            .map(|n| format!("[layout]\nname = {n}\nwindow = a.b 1 0 0 1 1\n"))
            .collect();
        let (settings, problems) = Settings::parse(&layouts);
        assert_eq!(settings.layouts.len(), MAX_LAYOUTS);
        let names: Vec<_> = settings.layouts.iter().map(|l| l.name.clone()).collect();
        let expected: Vec<_> = (0..MAX_LAYOUTS).map(|n| n.to_string()).collect();
        assert_eq!(names, expected);
        assert!(
            settings
                .layouts
                .iter()
                .all(|layout| layout.slots.len() == 1)
        );
        let lines: Vec<_> = problems.iter().map(|problem| problem.line).collect();
        assert_eq!(lines, [3 * MAX_LAYOUTS + 2, 3 * MAX_LAYOUTS + 3]);
    }

    #[test]
    fn missing_sections_keep_their_defaults() {
        let (settings, problems) = Settings::parse("");
        assert_eq!(problems, []);
        assert_eq!(settings, Settings::default());
        let (settings, _) = Settings::parse("[ignored]\n");
        assert!(settings.ignored.is_empty());
        assert_eq!(settings.zones, Settings::default().zones);
    }

    #[test]
    fn lists_are_bounded() {
        let zones = "zone = 2x1:0,0,1,1\n".repeat(20);
        let layouts = "[layout]\nname = a\nwindow = a.b 1 0 0 1 1\n".repeat(60);
        let (settings, problems) = Settings::parse(&format!("[zones]\n{zones}{layouts}"));
        assert_eq!(settings.zones.len(), MAX_ZONES);
        // Every line without an effect is reported, two for each layout.
        let expected = (20 - MAX_ZONES) + 2 * (60 - MAX_LAYOUTS);
        assert_eq!(problems.len(), expected);
        assert_eq!(settings.layouts.len(), MAX_LAYOUTS);
    }

    #[test]
    fn unnamed_and_empty_layouts_are_dropped() {
        let text = "[layout]\nname = a\n[layout]\nwindow = a.b 1 0 0 1 1\n";
        assert!(Settings::parse(text).0.layouts.is_empty());
    }

    #[test]
    fn ignoring_covers_related_identifiers() {
        let mut settings = Settings::default();
        assert!(settings.is_ignored("com.adobe.AfterEffects"));
        assert!(settings.is_ignored("com.install4j.1234-5678.launcher"));
        assert!(!settings.is_ignored("com.adobe.illustratorx"));
        assert!(!settings.is_ignored("com.apple.Safari"));
        settings.ignored.clear();
        assert!(!settings.is_ignored("com.install4j"));
        assert!(!settings.is_ignored("ş"));
    }

    #[test]
    fn numbers_are_clamped_to_their_range() {
        let text = "[placement]\nstep = 0\nalmost-maximize = 500\ngrid-rows = -3\n";
        let (settings, problems) = Settings::parse(text);
        assert_eq!(problems, []);
        assert_eq!(settings.rules.step, 1);
        assert_eq!(settings.rules.almost, 100);
        assert_eq!(settings.grid_rows, 2);
    }
}
