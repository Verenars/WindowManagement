//! Which shortcut belongs to which action.

use crate::action::Action;
use crate::shortcut::{Key, Shortcut};
use std::collections::BTreeMap;

/// Shortcut assignments. Only differences from the defaults are kept, so new
/// defaults reach everyone who did not change them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shortcuts {
    changes: BTreeMap<Action, Option<Shortcut>>,
    minus_on_equal: bool,
}

impl Shortcuts {
    /// The key with `=` on a US keyboard.
    const EQUAL: u16 = 24;
    /// The key with `-` on a US keyboard.
    const MINUS: u16 = 27;

    /// Adapt the defaults to the keyboard. Some layouts, Turkish Q among them,
    /// print `-` on the key that has `=` in the US. "Make smaller" should be on
    /// the key that says minus.
    pub fn set_minus_on_equal(&mut self, minus_on_equal: bool) {
        self.minus_on_equal = minus_on_equal;
    }

    /// The default shortcut of an action on this keyboard.
    pub fn default_for(&self, action: Action) -> Option<Shortcut> {
        let shortcut = action.info().shortcut?;
        let swapped = match shortcut.key.code() {
            Self::EQUAL => Key::from_code(Self::MINUS),
            Self::MINUS => Key::from_code(Self::EQUAL),
            _ => None,
        };
        Some(match swapped {
            Some(key) if self.minus_on_equal => Shortcut::new(shortcut.modifiers, key),
            _ => shortcut,
        })
    }

    /// The shortcut assigned to an action.
    pub fn get(&self, action: Action) -> Option<Shortcut> {
        match self.changes.get(&action) {
            Some(change) => *change,
            None => self.default_for(action),
        }
    }

    /// The action a shortcut belongs to.
    pub fn owner(&self, shortcut: Shortcut) -> Option<Action> {
        self.assigned()
            .find(|(_, assigned)| *assigned == shortcut)
            .map(|(action, _)| action)
    }

    /// Assign or clear a shortcut. If another action used it, that action
    /// loses it and is returned.
    pub fn set(&mut self, action: Action, shortcut: Option<Shortcut>) -> Option<Action> {
        let previous = shortcut
            .and_then(|shortcut| self.owner(shortcut))
            .filter(|owner| *owner != action);
        if let Some(owner) = previous {
            self.store(owner, None);
        }
        self.store(action, shortcut);
        previous
    }

    fn store(&mut self, action: Action, shortcut: Option<Shortcut>) {
        if shortcut == self.default_for(action) {
            self.changes.remove(&action);
        } else {
            self.changes.insert(action, shortcut);
        }
    }

    /// Return one action to its default, unless another action uses it now.
    pub fn reset(&mut self, action: Action) {
        let default = self.default_for(action);
        self.set(action, default);
    }

    /// Return every action to its default.
    pub fn reset_all(&mut self) {
        self.changes.clear();
    }

    /// Whether an action differs from its default.
    pub fn is_changed(&self, action: Action) -> bool {
        self.changes.contains_key(&action)
    }

    /// Whether anything differs from the defaults.
    pub fn has_changes(&self) -> bool {
        !self.changes.is_empty()
    }

    /// Every action that has a shortcut.
    pub fn assigned(&self) -> impl Iterator<Item = (Action, Shortcut)> {
        Action::ALL
            .iter()
            .filter_map(|action| self.get(*action).map(|shortcut| (*action, shortcut)))
    }

    /// The differences from the defaults, for the settings file.
    pub(crate) fn changes(&self) -> impl Iterator<Item = (Action, Option<Shortcut>)> {
        self.changes
            .iter()
            .map(|(action, shortcut)| (*action, *shortcut))
    }

    /// Take over an assignment from the settings file.
    pub(crate) fn load(&mut self, action: Action, shortcut: Option<Shortcut>) {
        self.changes.insert(action, shortcut);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(text: &str) -> Option<Shortcut> {
        text.parse().ok()
    }

    #[test]
    fn taking_a_shortcut_clears_its_old_owner() {
        let mut shortcuts = Shortcuts::default();
        let taken = shortcuts.set(Action::CenterHalf, keys("ctrl+alt+left"));
        assert_eq!(taken, Some(Action::LeftHalf));
        assert_eq!(shortcuts.get(Action::LeftHalf), None);
        assert_eq!(shortcuts.get(Action::CenterHalf), keys("ctrl+alt+left"));
        // Resetting takes it back.
        shortcuts.reset(Action::LeftHalf);
        assert_eq!(shortcuts.get(Action::LeftHalf), keys("ctrl+alt+left"));
        assert_eq!(shortcuts.get(Action::CenterHalf), None);
        assert!(!shortcuts.has_changes());
    }

    #[test]
    fn only_differences_are_kept() {
        let mut shortcuts = Shortcuts::default();
        shortcuts.set(Action::Maximize, keys("ctrl+alt+return"));
        assert!(!shortcuts.is_changed(Action::Maximize));
        shortcuts.set(Action::Maximize, None);
        assert!(shortcuts.is_changed(Action::Maximize));
        shortcuts.reset_all();
        assert_eq!(shortcuts, Shortcuts::default());
    }

    #[test]
    fn minus_follows_the_printed_key() {
        let mut shortcuts = Shortcuts::default();
        assert_eq!(shortcuts.get(Action::Smaller), keys("ctrl+alt+minus"));
        shortcuts.set_minus_on_equal(true);
        assert_eq!(shortcuts.get(Action::Smaller), keys("ctrl+alt+equal"));
        assert_eq!(shortcuts.get(Action::Larger), keys("ctrl+alt+minus"));
        assert_eq!(shortcuts.get(Action::LeftHalf), keys("ctrl+alt+left"));
        let unique: std::collections::HashSet<_> =
            shortcuts.assigned().map(|(_, shortcut)| shortcut).collect();
        assert_eq!(unique.len(), shortcuts.assigned().count());
    }
}
