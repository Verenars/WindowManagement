//! Keyboard shortcuts as physical keys plus modifiers.
//!
//! Keys are stored as macOS virtual key codes, so a shortcut stays on the same
//! physical key when the keyboard layout changes. The names in this file are
//! the ones used in the settings file and on the command line.

use crate::parse::InvalidText;
use std::fmt;
use std::str::FromStr;

/// The modifier keys held down with a shortcut or during a drag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Modifiers(u8);

impl Modifiers {
    /// No modifier.
    pub const NONE: Self = Self(0);
    /// ⌃
    pub const CONTROL: Self = Self(1);
    /// ⌥
    pub const OPTION: Self = Self(2);
    /// ⇧
    pub const SHIFT: Self = Self(4);
    /// ⌘
    pub const COMMAND: Self = Self(8);

    const NAMED: [(Self, &'static str, char); 4] = [
        (Self::CONTROL, "ctrl", '⌃'),
        (Self::OPTION, "alt", '⌥'),
        (Self::SHIFT, "shift", '⇧'),
        (Self::COMMAND, "cmd", '⌘'),
    ];

    /// Union with another set.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether every key of `other` is held.
    pub const fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether no modifier is held.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The symbols macOS shows for these keys, in its order.
    pub fn symbols(self) -> String {
        Self::NAMED
            .iter()
            .filter(|(key, ..)| self.has(*key))
            .map(|(_, _, symbol)| *symbol)
            .collect()
    }

    fn named(name: &str) -> Option<Self> {
        let name = name.trim();
        let alias = match name.to_ascii_lowercase().as_str() {
            "control" => "ctrl",
            "option" | "opt" => "alt",
            "command" => "cmd",
            _ => name,
        };
        Self::NAMED
            .iter()
            .find(|(_, id, _)| id.eq_ignore_ascii_case(alias))
            .map(|(key, ..)| *key)
    }
}

impl fmt::Display for Modifiers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for (key, name, _) in Self::NAMED {
            if self.has(key) {
                if !first {
                    f.write_str("+")?;
                }
                f.write_str(name)?;
                first = false;
            }
        }
        Ok(())
    }
}

impl FromStr for Modifiers {
    type Err = InvalidText;

    fn from_str(text: &str) -> Result<Self, InvalidText> {
        text.split('+')
            .filter(|part| !part.trim().is_empty())
            .try_fold(Self::NONE, |all, part| {
                Self::named(part).map(|key| all.with(key))
            })
            .ok_or(InvalidText {
                expected: "keys such as ctrl+alt",
            })
    }
}

/// Virtual key code, settings name and the label shown on a US keyboard.
type KeyName = (u16, &'static str, &'static str);

/// Every key a shortcut can use, except the ones that only modify.
const KEYS: &[KeyName] = &[
    (0, "a", "A"),
    (1, "s", "S"),
    (2, "d", "D"),
    (3, "f", "F"),
    (4, "h", "H"),
    (5, "g", "G"),
    (6, "z", "Z"),
    (7, "x", "X"),
    (8, "c", "C"),
    (9, "v", "V"),
    (10, "section", "§"),
    (11, "b", "B"),
    (12, "q", "Q"),
    (13, "w", "W"),
    (14, "e", "E"),
    (15, "r", "R"),
    (16, "y", "Y"),
    (17, "t", "T"),
    (18, "1", "1"),
    (19, "2", "2"),
    (20, "3", "3"),
    (21, "4", "4"),
    (22, "6", "6"),
    (23, "5", "5"),
    (24, "equal", "="),
    (25, "9", "9"),
    (26, "7", "7"),
    (27, "minus", "-"),
    (28, "8", "8"),
    (29, "0", "0"),
    (30, "rightbracket", "]"),
    (31, "o", "O"),
    (32, "u", "U"),
    (33, "leftbracket", "["),
    (34, "i", "I"),
    (35, "p", "P"),
    (36, "return", "↩"),
    (37, "l", "L"),
    (38, "j", "J"),
    (39, "quote", "'"),
    (40, "k", "K"),
    (41, "semicolon", ";"),
    (42, "backslash", "\\"),
    (43, "comma", ","),
    (44, "slash", "/"),
    (45, "n", "N"),
    (46, "m", "M"),
    (47, "period", "."),
    (48, "tab", "⇥"),
    (49, "space", "␣"),
    (50, "grave", "`"),
    (51, "delete", "⌫"),
    (53, "escape", "⎋"),
    (64, "f17", "F17"),
    (65, "pad.", "⌨."),
    (67, "pad*", "⌨*"),
    (69, "padplus", "⌨+"),
    (71, "clear", "⌧"),
    (75, "pad/", "⌨/"),
    (76, "enter", "⌅"),
    (78, "pad-", "⌨-"),
    (79, "f18", "F18"),
    (80, "f19", "F19"),
    (81, "pad=", "⌨="),
    (82, "pad0", "⌨0"),
    (83, "pad1", "⌨1"),
    (84, "pad2", "⌨2"),
    (85, "pad3", "⌨3"),
    (86, "pad4", "⌨4"),
    (87, "pad5", "⌨5"),
    (88, "pad6", "⌨6"),
    (89, "pad7", "⌨7"),
    (90, "f20", "F20"),
    (91, "pad8", "⌨8"),
    (92, "pad9", "⌨9"),
    (96, "f5", "F5"),
    (97, "f6", "F6"),
    (98, "f7", "F7"),
    (99, "f3", "F3"),
    (100, "f8", "F8"),
    (101, "f9", "F9"),
    (103, "f11", "F11"),
    (105, "f13", "F13"),
    (106, "f16", "F16"),
    (107, "f14", "F14"),
    (109, "f10", "F10"),
    (111, "f12", "F12"),
    (113, "f15", "F15"),
    (115, "home", "↖"),
    (116, "pageup", "⇞"),
    (117, "forwarddelete", "⌦"),
    (118, "f4", "F4"),
    (119, "end", "↘"),
    (120, "f2", "F2"),
    (121, "pagedown", "⇟"),
    (122, "f1", "F1"),
    (123, "left", "←"),
    (124, "right", "→"),
    (125, "down", "↓"),
    (126, "up", "↑"),
];

/// A physical key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(u16);

impl Key {
    /// Tab.
    pub const TAB: Self = Self(48);
    /// Space.
    pub const SPACE: Self = Self(49);
    /// Return.
    pub const RETURN: Self = Self(36);
    /// Backspace.
    pub const DELETE: Self = Self(51);
    /// Escape.
    pub const ESCAPE: Self = Self(53);
    /// Keypad enter.
    pub const ENTER: Self = Self(76);
    /// Forward delete.
    pub const FORWARD_DELETE: Self = Self(117);
    /// Left arrow.
    pub const LEFT: Self = Self(123);
    /// Right arrow.
    pub const RIGHT: Self = Self(124);
    /// Down arrow.
    pub const DOWN: Self = Self(125);
    /// Up arrow.
    pub const UP: Self = Self(126);

    /// Look a key up by its macOS virtual key code.
    pub fn from_code(code: u16) -> Option<Self> {
        KEYS.binary_search_by_key(&code, |key| key.0)
            .ok()
            .map(|_| Self(code))
    }

    /// Look a key up by its settings name.
    pub fn from_name(name: &str) -> Option<Self> {
        KEYS.iter()
            .find(|key| key.1.eq_ignore_ascii_case(name.trim()))
            .map(|key| Self(key.0))
    }

    /// The macOS virtual key code.
    pub const fn code(self) -> u16 {
        self.0
    }

    /// A function key, which may be used without a modifier.
    pub fn is_function(self) -> bool {
        matches!(self.0, 64 | 79 | 80 | 90 | 96..=101 | 103 | 105..=107 | 109 | 111 | 113 | 118 | 120 | 122)
    }

    /// Whether the label is a printed character that depends on the keyboard
    /// layout, rather than a fixed symbol such as an arrow.
    pub const fn is_printable(self) -> bool {
        self.0 <= 50 && !matches!(self.0, 36 | 48 | 49)
    }

    fn entry(self) -> Option<&'static KeyName> {
        KEYS.binary_search_by_key(&self.0, |key| key.0)
            .ok()
            .and_then(|index| KEYS.get(index))
    }

    /// The name used in the settings file.
    pub fn name(self) -> &'static str {
        self.entry().map_or("", |key| key.1)
    }

    /// The label shown on a US keyboard.
    pub fn label(self) -> &'static str {
        self.entry().map_or("", |key| key.2)
    }
}

/// A key pressed together with modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Shortcut {
    /// Modifiers that must be held.
    pub modifiers: Modifiers,
    /// The key that triggers the shortcut.
    pub key: Key,
}

impl Shortcut {
    /// Combine modifiers and a key.
    pub const fn new(modifiers: Modifiers, key: Key) -> Self {
        Self { modifiers, key }
    }

    /// Shorthand for the static catalog.
    pub(crate) const fn code(modifiers: Modifiers, code: u16) -> Self {
        Self::new(modifiers, Key(code))
    }

    /// Whether the shortcut can be registered without swallowing ordinary
    /// typing: it needs ⌃, ⌥ or ⌘ unless the key is a function key.
    pub fn is_usable(self) -> bool {
        let command_keys = Modifiers::CONTROL
            .with(Modifiers::OPTION)
            .with(Modifiers::COMMAND);
        self.key.is_function() || self.modifiers.0 & command_keys.0 != 0
    }

    /// Symbols for display, such as `⌃⌥←`.
    pub fn symbols(self) -> String {
        format!("{}{}", self.modifiers.symbols(), self.key.label())
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.modifiers.is_empty() {
            f.write_str(self.key.name())
        } else {
            write!(f, "{}+{}", self.modifiers, self.key.name())
        }
    }
}

impl FromStr for Shortcut {
    type Err = InvalidText;

    fn from_str(text: &str) -> Result<Self, InvalidText> {
        let (modifiers, key) = match text.trim().rsplit_once('+') {
            Some((modifiers, key)) => (modifiers.parse()?, key),
            None => (Modifiers::NONE, text),
        };
        let key = Key::from_name(key).ok_or(InvalidText {
            expected: "a shortcut such as ctrl+alt+left",
        })?;
        Ok(Self::new(modifiers, key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_table_is_sorted_and_unambiguous() {
        for pair in KEYS.windows(2) {
            assert!(pair[0].0 < pair[1].0, "{pair:?}");
        }
        for key in KEYS {
            assert_eq!(Key::from_name(key.1).map(Key::code), Some(key.0));
            assert_eq!(Key::from_code(key.0).map(Key::name), Some(key.1));
        }
        assert_eq!(Key::from_code(55), None);
    }

    #[test]
    fn every_key_round_trips_with_modifiers() {
        let modifiers = Modifiers::CONTROL
            .with(Modifiers::OPTION)
            .with(Modifiers::COMMAND);
        for key in KEYS {
            let shortcut = Shortcut::code(modifiers, key.0);
            assert_eq!(shortcut.to_string().parse(), Ok(shortcut));
        }
    }

    #[test]
    fn parsing_accepts_aliases_and_rejects_noise() {
        let expected = Shortcut::new(Modifiers::CONTROL.with(Modifiers::OPTION), Key::LEFT);
        for text in ["ctrl+alt+left", "Option + Control + LEFT", "opt+ctrl+left"] {
            assert_eq!(text.parse(), Ok(expected), "{text}");
        }
        for text in ["", "ctrl+", "hyper+left", "ctrl+alt", "ctrl+left+right"] {
            assert!(text.parse::<Shortcut>().is_err(), "{text}");
        }
    }

    #[test]
    fn plain_typing_is_never_captured() {
        let shift = Modifiers::SHIFT;
        assert!(!Shortcut::code(shift, 0).is_usable());
        assert!(!Shortcut::code(Modifiers::NONE, 49).is_usable());
        assert!(Shortcut::code(Modifiers::NONE, 96).is_usable());
        assert!(Shortcut::code(shift.with(Modifiers::COMMAND), 0).is_usable());
    }

    #[test]
    fn symbols_follow_the_system_order() {
        let all = Modifiers::COMMAND
            .with(Modifiers::SHIFT)
            .with(Modifiers::OPTION)
            .with(Modifiers::CONTROL);
        assert_eq!(Shortcut::new(all, Key::RIGHT).symbols(), "⌃⌥⇧⌘→");
    }
}
