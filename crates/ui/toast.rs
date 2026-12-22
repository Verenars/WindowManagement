//! A short message that appears near the bottom of the display and leaves on
//! its own.

use std::cell::Cell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAnimatablePropertyContainer, NSColor, NSStatusWindowLevel};
use objc2_foundation::NSSize;
use window_core::Rect;

use crate::kit::{MEDIUM, Surface, announce, icon, label, rect, symbol};
use crate::panel::{KeyPanel, animate, float, later};

const HEIGHT: f64 = 46.0;

/// How long a message stays: long enough to read it.
fn seconds(message: &str) -> f64 {
    (1.0 + message.chars().count() as f64 / 20.0).clamp(1.6, 4.5)
}

pub(crate) struct Toast {
    panel: Retained<KeyPanel>,
    turn: Rc<Cell<u32>>,
}

impl Toast {
    pub(crate) fn new(mtm: MainThreadMarker) -> Self {
        let panel = KeyPanel::new(mtm, None);
        panel.setLevel(NSStatusWindowLevel);
        Self {
            panel,
            turn: Rc::default(),
        }
    }

    /// Show a message on the display with this visible frame.
    pub(crate) fn show(&self, message: &str, symbol_name: &str, display: Rect) {
        let mtm = self.panel.mtm();
        let content = Surface::new(mtm, rect(0.0, 0.0, 200.0, HEIGHT));
        let line = label(
            &content,
            rect(44.0, 14.0, 10.0, 19.0),
            message,
            13.5,
            MEDIUM,
        );
        let wide = line
            .sizeThatFits(NSSize::new(display.w * 0.6, 19.0))
            .width
            .ceil();
        line.setFrame(rect(44.0, 14.0, wide + 2.0, 19.0));
        icon(
            &content,
            rect(16.0, 13.0, 20.0, 20.0),
            symbol(symbol_name, 15.0).as_deref(),
            Some(&NSColor::controlAccentColor()),
        );
        let width = wide + 64.0;
        content.setFrame(rect(0.0, 0.0, width, HEIGHT));
        let frame = Rect::new(
            (display.center().x - width / 2.0).round(),
            display.bottom() - HEIGHT - 72.0,
            width,
            HEIGHT,
        );
        float(&self.panel, &content, HEIGHT / 2.0, frame);
        self.panel.setAlphaValue(1.0);
        self.panel.orderFrontRegardless();
        announce(message);

        self.turn.set(self.turn.get().wrapping_add(1));
        let expected = self.turn.get();
        let (panel, turn) = (self.panel.clone(), Rc::clone(&self.turn));
        later(mtm, seconds(message), move || {
            if turn.get() != expected {
                return;
            }
            animate(0.25, || panel.animator().setAlphaValue(0.0));
            let (panel, turn) = (panel.clone(), Rc::clone(&turn));
            later(panel.mtm(), 0.3, move || {
                if turn.get() == expected {
                    panel.orderOut(None);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longer_messages_stay_longer() {
        assert_eq!(seconds("Geri alındı"), 1.6);
        assert_eq!(seconds(&"a".repeat(40)), 3.0);
        assert_eq!(seconds(&"a".repeat(400)), 4.5);
    }
}
