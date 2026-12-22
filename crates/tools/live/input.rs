//! Keys and drags, posted the way a keyboard and a mouse would.
//!
//! All of them name the process they are meant for. Nothing is posted if they
//! would end up in a window of the user instead.

use std::time::Instant;

use objc2_core_foundation::CGPoint;
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGEventType, CGMouseButton,
};
use window_core::Point;
use window_macos::{pointer_location, surface_at};

use crate::{Result, is_front, pause, wait};

pub(crate) const NONE: CGEventFlags = CGEventFlags(0);
pub(crate) const COMMAND: CGEventFlags = CGEventFlags::MaskCommand;
/// The modifiers of nearly every default shortcut.
pub(crate) const CONTROL_OPTION: CGEventFlags =
    CGEventFlags(CGEventFlags::MaskControl.0 | CGEventFlags::MaskAlternate.0);

/// Key numbers, which are the same on every keyboard layout.
pub(crate) mod key {
    pub(crate) const A: u16 = 0x00;
    pub(crate) const L: u16 = 0x25;
    pub(crate) const O: u16 = 0x1F;
    pub(crate) const S: u16 = 0x01;
    pub(crate) const U: u16 = 0x20;
    pub(crate) const W: u16 = 0x0D;
    pub(crate) const Z: u16 = 0x06;
    pub(crate) const RETURN: u16 = 0x24;
    pub(crate) const TAB: u16 = 0x30;
    pub(crate) const DELETE: u16 = 0x33;
    pub(crate) const ESCAPE: u16 = 0x35;
    pub(crate) const LEFT: u16 = 0x7B;
    pub(crate) const RIGHT: u16 = 0x7C;
    pub(crate) const DOWN: u16 = 0x7D;
}

/// Press and release a key, and return when it went down.
pub(crate) fn press(to: i32, key: u16, modifiers: CGEventFlags) -> Result<Instant> {
    hold_down(to, key, modifiers, 0)
}

/// Press a key and release it after some milliseconds.
pub(crate) fn hold_down(
    to: i32,
    key: u16,
    modifiers: CGEventFlags,
    milliseconds: u64,
) -> Result<Instant> {
    if !wait(|| is_front(to)) {
        return Err("başka bir uygulama önde, tuşa basılmadı".into());
    }
    // Keyboards report arrows as part of the number pad, with the Fn key.
    let modifiers = match key {
        key::LEFT | key::RIGHT | key::DOWN => CGEventFlags(
            modifiers.0 | CGEventFlags::MaskNumericPad.0 | CGEventFlags::MaskSecondaryFn.0,
        ),
        _ => modifiers,
    };
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState);
    let begin = Instant::now();
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(source.as_deref(), key, down);
        CGEvent::set_flags(event.as_deref(), modifiers);
        CGEvent::post(CGEventTapLocation::HIDEventTap, event.as_deref());
        if down && milliseconds > 0 {
            pause(milliseconds);
        }
    }
    Ok(begin)
}

/// A drag with the left button. Letting go of the value releases the button.
pub(crate) struct Drag {
    at: Point,
    modifiers: CGEventFlags,
    held: bool,
}

impl Drag {
    /// Press the button on a window of this process.
    pub(crate) fn start(on: i32, at: Point, modifiers: CGEventFlags) -> Result<Self> {
        if !wait(|| surface_at(at).is_some_and(|surface| surface.pid == on)) {
            return Err("imlecin altında başka bir pencere var, sürüklenmedi".into());
        }
        let mut drag = Self {
            at,
            modifiers,
            held: false,
        };
        drag.post(CGEventType::MouseMoved, 0.0, 0.0);
        pause(30);
        drag.post(CGEventType::LeftMouseDown, 0.0, 0.0);
        drag.held = true;
        pause(50);
        Ok(drag)
    }

    /// Hold other keys from now on.
    pub(crate) fn hold(&mut self, modifiers: CGEventFlags) {
        self.modifiers = modifiers;
    }

    /// Move to a point within about a fifth of a second.
    pub(crate) fn to(&mut self, target: Point) -> Result<()> {
        const STEPS: u32 = 32;
        let start = self.at;
        for step in 1..=STEPS {
            let share = f64::from(step) / f64::from(STEPS);
            let next = Point {
                x: (start.x + (target.x - start.x) * share).round(),
                y: (start.y + (target.y - start.y) * share).round(),
            };
            let (dx, dy) = (next.x - self.at.x, next.y - self.at.y);
            self.at = next;
            self.post(CGEventType::LeftMouseDragged, dx, dy);
            pause(6);
        }
        let now = pointer_location();
        if (now.x - target.x).abs() > 2.0 || (now.y - target.y).abs() > 2.0 {
            return Err(format!(
                "imleç {},{} yerine {},{} noktasında, elle oynatılmış olabilir; sürükleme durduruldu",
                target.x, target.y, now.x, now.y
            )
            .into());
        }
        Ok(())
    }

    /// Release the button.
    pub(crate) fn drop_here(self) {}

    fn post(&self, kind: CGEventType, dx: f64, dy: f64) {
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState);
        let at = CGPoint::new(self.at.x, self.at.y);
        let event = CGEvent::new_mouse_event(source.as_deref(), kind, at, CGMouseButton::Left);
        let event = event.as_deref();
        CGEvent::set_flags(event, self.modifiers);
        CGEvent::set_integer_value_field(event, CGEventField::MouseEventClickState, 1);
        CGEvent::set_integer_value_field(event, CGEventField::MouseEventDeltaX, dx as i64);
        CGEvent::set_integer_value_field(event, CGEventField::MouseEventDeltaY, dy as i64);
        CGEvent::post(CGEventTapLocation::HIDEventTap, event);
    }
}

impl Drop for Drag {
    fn drop(&mut self) {
        if self.held {
            self.post(CGEventType::LeftMouseUp, 0.0, 0.0);
        }
    }
}
