//! What the current keyboard layout prints on a key.

use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use objc2_app_kit::NSEvent;
use objc2_core_foundation::{CFData, CFRetained, CFString, CFType, Type};
use window_core::{Key, Shortcut};

#[repr(C)]
struct InputSource {
    _opaque: [u8; 0],
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: &'static CFString;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *mut InputSource;
    fn TISGetInputSourceProperty(source: *mut InputSource, key: &CFString) -> *const c_void;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        code: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_state: *mut u32,
        capacity: usize,
        length: *mut usize,
        text: *mut u16,
    ) -> i32;
}

/// The Unicode layout data of the current keyboard layout.
fn layout() -> Option<CFRetained<CFData>> {
    /// macOS ends a program that asks for input sources on two threads at
    /// the same time.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: The copied input source is wrapped at once, so it is released
    // exactly once. The layout data is owned by the source and retained here
    // before the source goes away. No other thread asks meanwhile.
    unsafe {
        let source = std::ptr::NonNull::new(TISCopyCurrentASCIICapableKeyboardLayoutInputSource())?;
        let source: CFRetained<CFType> = CFRetained::from_raw(source.cast());
        let raw: *const CFData = TISGetInputSourceProperty(
            CFRetained::as_ptr(&source).as_ptr().cast(),
            kTISPropertyUnicodeKeyLayoutData,
        )
        .cast();
        raw.as_ref().map(|data| data.retain())
    }
}

/// The label of a key on the current layout. Arrows and other special keys
/// always have the same symbol.
pub fn key_label(key: Key) -> String {
    let fallback = || key.label().to_owned();
    if !key.is_printable() {
        return fallback();
    }
    layout()
        .and_then(|layout| translate(&layout, key.code()))
        .map_or_else(fallback, |text| match text.as_str() {
            // Turkish has two letters i. On its layouts this key has the dot.
            "i" if key.name() == "quote" => "İ".to_owned(),
            _ => text.to_uppercase(),
        })
}

fn translate(layout: &CFData, code: u16) -> Option<String> {
    const DISPLAY: u16 = 3;
    const NO_DEAD_KEYS: u32 = 1;
    let mut dead_state = 0;
    let mut length = 0;
    let mut text = [0u16; 8];
    let data = layout.byte_ptr();
    if data.is_null() || layout.length() == 0 {
        return None;
    }
    // SAFETY: The data is a UCKeyboardLayout that lives through the call. The
    // capacity matches the buffer, and every output is writable.
    let status = unsafe {
        UCKeyTranslate(
            data.cast(),
            code,
            DISPLAY,
            0,
            u32::from(LMGetKbdType()),
            NO_DEAD_KEYS,
            &mut dead_state,
            text.len(),
            &mut length,
            text.as_mut_ptr(),
        )
    };
    let text = String::from_utf16(text.get(..length)?).ok()?;
    let visible = status == 0 && !text.trim().is_empty() && !text.chars().any(char::is_control);
    visible.then_some(text)
}

/// The character a menu item needs to show and match a key.
pub fn key_character(key: Key) -> Option<String> {
    /// AppKit's private characters for keys without one of their own.
    const SPECIAL: [(&str, u32); 10] = [
        ("up", 0xf700),
        ("down", 0xf701),
        ("left", 0xf702),
        ("right", 0xf703),
        ("forwarddelete", 0xf728),
        ("home", 0xf729),
        ("end", 0xf72b),
        ("clear", 0xf739),
        ("pageup", 0xf72c),
        ("pagedown", 0xf72d),
    ];
    const F1: u32 = 0xf704;
    let plain = [
        (Key::RETURN, '\r'),
        (Key::ENTER, '\u{3}'),
        (Key::TAB, '\t'),
        (Key::SPACE, ' '),
        (Key::DELETE, '\u{8}'),
        (Key::ESCAPE, '\u{1b}'),
    ];
    let character = plain
        .into_iter()
        .find(|(other, _)| *other == key)
        .map(|(_, character)| character)
        .or_else(|| {
            let (_, code) = SPECIAL.iter().find(|(name, _)| *name == key.name())?;
            char::from_u32(*code)
        })
        .or_else(|| {
            let number: u32 = key.name().strip_prefix('f')?.parse().ok()?;
            char::from_u32(F1 + number.checked_sub(1)?)
        });
    match character {
        Some(character) => Some(character.to_string()),
        None => layout().and_then(|layout| translate(&layout, key.code())),
    }
}

/// A shortcut as it reads on the current keyboard, such as `⌃⌥←`.
pub fn shortcut_label(shortcut: Shortcut) -> String {
    format!(
        "{}{}",
        shortcut.modifiers.symbols(),
        key_label(shortcut.key)
    )
}

/// How a key repeats while it is held down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyRepeat {
    /// How long it has to be down until it repeats.
    pub delay: Duration,
    /// The time between two repetitions.
    pub interval: Duration,
}

impl KeyRepeat {
    fn new(delay: f64, interval: f64) -> Option<Self> {
        // Turning it off in System Settings only makes these times very long.
        let time = |seconds: f64| {
            (0.001..60.0)
                .contains(&seconds)
                .then(|| Duration::from_secs_f64(seconds))
        };
        Some(Self {
            delay: time(delay)?,
            interval: time(interval)?,
        })
    }
}

/// How keys repeat as chosen in System Settings, or `None` if they do not.
pub fn key_repeat() -> Option<KeyRepeat> {
    KeyRepeat::new(NSEvent::keyRepeatDelay(), NSEvent::keyRepeatInterval())
}

/// Whether the layout prints `-` on the key that has `=` in the US.
pub fn minus_on_equal() -> bool {
    Key::from_name("equal").is_some_and(|key| key_label(key) == "-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_only_repeat_if_that_is_turned_on() {
        let usual = KeyRepeat::new(0.5, 0.09).unwrap();
        assert_eq!(usual.delay, Duration::from_millis(500));
        assert_eq!(usual.interval, Duration::from_millis(90));
        assert_eq!(KeyRepeat::new(0.5, 4500.0), None);
        assert_eq!(KeyRepeat::new(0.0, 0.0), None);
    }

    #[test]
    fn special_keys_keep_their_symbols() {
        assert_eq!(key_label(Key::LEFT), "←");
        assert_eq!(key_label(Key::RETURN), "↩");
        assert_eq!(key_label(Key::SPACE), "␣");
    }

    #[test]
    fn menu_characters_cover_every_key() {
        assert_eq!(key_character(Key::LEFT).as_deref(), Some("\u{f702}"));
        assert_eq!(key_character(Key::RETURN).as_deref(), Some("\r"));
        let f12 = Key::from_name("f12").and_then(key_character);
        assert_eq!(f12.as_deref(), Some("\u{f70f}"));
        for code in 0..=126 {
            if let Some(key) = Key::from_code(code) {
                assert!(key_character(key).is_some(), "{}", key.name());
            }
        }
    }

    #[test]
    fn several_threads_may_ask_for_labels_at_once() {
        let key = Key::from_code(0).unwrap();
        let expected = key_label(key);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..50 {
                        assert_eq!(key_label(key), expected);
                    }
                });
            }
        });
    }

    #[test]
    fn printable_keys_have_a_single_visible_label() {
        for code in 0..=50 {
            let Some(key) = Key::from_code(code) else {
                continue;
            };
            let label = key_label(key);
            assert!(!label.trim().is_empty(), "key {code}");
            assert!(label.chars().count() <= 2, "key {code}: {label}");
        }
    }
}
