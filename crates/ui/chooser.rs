//! After a window has been snapped, the other windows are offered for the
//! space that is still free.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSBox, NSButton, NSButtonType, NSColor, NSFocusRingType, NSImageScaling,
    NSPopUpMenuWindowLevel, NSRunningApplication, NSTextAlignment,
};
use window_core::{Key, Rect};

use crate::event::{Event, emit, t};
use crate::kit::{MEDIUM, SEMIBOLD, Surface, icon, label, plate, rect, text};
use crate::panel::{KeyPanel, PanelEvent, float};

/// A window that could fill the free space.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// Process that owns the window.
    pub pid: i32,
    /// Name of its application.
    pub app: String,
    /// Title of the window. Only shown, never stored.
    pub title: String,
}

const CARD: (f64, f64) = (168.0, 132.0);
const GAP: f64 = 12.0;
const PADDING: f64 = 24.0;
const HEADER: f64 = 64.0;

struct Open {
    panel: Retained<KeyPanel>,
    cards: Vec<Retained<NSBox>>,
    columns: usize,
    selected: Cell<usize>,
}

#[derive(Default)]
pub(crate) struct Chooser {
    open: RefCell<Option<Open>>,
}

/// How many cards fit into an area, as columns and rows.
fn capacity(area: Rect) -> (usize, usize) {
    let fit = |space: f64, card: f64| {
        // Negative and huge values are clamped before the conversion.
        ((space + GAP) / (card + GAP)).floor().clamp(0.0, 8.0) as usize
    };
    (
        fit(area.w - 2.0 * PADDING - 24.0, CARD.0),
        fit(area.h - PADDING - HEADER - 24.0, CARD.1),
    )
}

impl Chooser {
    /// Offer `candidates` for `area`, both in global coordinates.
    pub(crate) fn show(&self, mtm: MainThreadMarker, area: Rect, candidates: &[Candidate]) {
        self.close();
        let (columns, rows) = capacity(area);
        let shown = candidates.len().min(columns * rows);
        if shown == 0 {
            return;
        }
        // A wide block looks better than a lonely card in a second row.
        let columns = columns.min(shown);
        let lines = shown.div_ceil(columns);
        let span = |count: usize, card: f64| count as f64 * (card + GAP) - GAP;
        let width = (span(columns, CARD.0) + 2.0 * PADDING).max(300.0);
        let height = HEADER + span(lines, CARD.1) + PADDING;
        let content = Surface::new(mtm, rect(0.0, 0.0, width, height));
        let title = label(
            &content,
            rect(PADDING, 18.0, width - 2.0 * PADDING, 20.0),
            t("Boş alanı doldur", "Fill the free space"),
            14.0,
            SEMIBOLD,
        );
        title.setAlignment(NSTextAlignment::Center);
        let hint = label(
            &content,
            rect(PADDING, 38.0, width - 2.0 * PADDING, 15.0),
            t(
                "Tıklayın ya da ok tuşları ve ↩  ·  esc kapatır",
                "Click, or arrow keys and ↩  ·  esc closes",
            ),
            11.0,
            0.0,
        );
        hint.setAlignment(NSTextAlignment::Center);
        hint.setTextColor(Some(&NSColor::secondaryLabelColor()));

        let left = ((width - span(columns, CARD.0)) / 2.0).round();
        let mut cards = Vec::with_capacity(shown);
        for (index, candidate) in candidates.iter().take(shown).enumerate() {
            let x = left + (index % columns) as f64 * (CARD.0 + GAP);
            let y = HEADER + (index / columns) as f64 * (CARD.1 + GAP);
            cards.push(card(&content, rect(x, y, CARD.0, CARD.1), index, candidate));
        }
        let panel = KeyPanel::new(
            mtm,
            Some(Box::new(|event| {
                crate::with(|ui| ui.chooser.handle(event));
            })),
        );
        panel.setLevel(NSPopUpMenuWindowLevel);
        let center = area.center();
        let frame = Rect::new(
            (center.x - width / 2.0).round(),
            (center.y - height / 2.0).round(),
            width,
            height,
        );
        float(&panel, &content, 26.0, frame);
        let open = Open {
            panel: panel.clone(),
            cards,
            columns,
            selected: Cell::new(0),
        };
        open.highlight();
        *self.open.borrow_mut() = Some(open);
        panel.makeKeyAndOrderFront(None);
    }

    pub(crate) fn close(&self) {
        let open = self.open.take();
        if let Some(open) = open {
            open.panel.orderOut(None);
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open.borrow().is_some()
    }

    fn choose(&self, index: usize) {
        self.close();
        emit(Event::Fill(index));
    }

    fn handle(&self, event: PanelEvent) {
        let PanelEvent::Key(key, _) = event else {
            self.close();
            return;
        };
        let chosen = {
            let open = self.open.borrow();
            let Some(open) = &*open else {
                return;
            };
            let now = open.selected.get();
            let last = open.cards.len().saturating_sub(1);
            let next = match key {
                Key::LEFT => now.saturating_sub(1),
                Key::RIGHT | Key::TAB => (now + 1).min(last),
                Key::UP => now.checked_sub(open.columns).unwrap_or(now),
                Key::DOWN => (now + open.columns).min(last),
                _ => now,
            };
            open.selected.set(next);
            open.highlight();
            now
        };
        match key {
            Key::ESCAPE => self.close(),
            Key::RETURN | Key::ENTER | Key::SPACE => self.choose(chosen),
            _ => {}
        }
    }
}

impl Open {
    fn highlight(&self) {
        let accent = NSColor::controlAccentColor();
        for (index, card) in self.cards.iter().enumerate() {
            let on = index == self.selected.get();
            card.setBorderWidth(if on { 2.0 } else { 0.0 });
            card.setBorderColor(&accent);
            let fill = if on {
                accent.colorWithAlphaComponent(0.18)
            } else {
                NSColor::labelColor().colorWithAlphaComponent(0.06)
            };
            card.setFillColor(&fill);
        }
    }
}

fn card(
    parent: &Surface,
    frame: objc2_foundation::NSRect,
    index: usize,
    candidate: &Candidate,
) -> Retained<NSBox> {
    let back = plate(parent, frame, 14.0, &NSColor::clearColor());
    let (x, y, w) = (frame.origin.x, frame.origin.y, frame.size.width);
    let image = NSRunningApplication::runningApplicationWithProcessIdentifier(candidate.pid)
        .and_then(|app| app.icon());
    icon(
        parent,
        rect(x + (w - 56.0) / 2.0, y + 16.0, 56.0, 56.0),
        image.as_deref(),
        None,
    )
    .setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    let name = label(
        parent,
        rect(x + 10.0, y + 80.0, w - 20.0, 17.0),
        &candidate.app,
        13.0,
        MEDIUM,
    );
    name.setAlignment(NSTextAlignment::Center);
    let title = label(
        parent,
        rect(x + 10.0, y + 99.0, w - 20.0, 15.0),
        &candidate.title,
        11.0,
        0.0,
    );
    title.setAlignment(NSTextAlignment::Center);
    title.setTextColor(Some(&NSColor::secondaryLabelColor()));

    // The whole card is one invisible button, which VoiceOver can press too.
    let button = NSButton::initWithFrame(NSButton::alloc(parent.mtm()), frame);
    button.setButtonType(NSButtonType::MomentaryChange);
    button.setBordered(false);
    button.setTransparent(true);
    // The card itself shows the selection.
    button.setFocusRingType(NSFocusRingType::None);
    button.setAccessibilityLabel(Some(&text(&format!(
        "{}, {}",
        candidate.app, candidate.title
    ))));
    parent.on(&button, move |_| {
        crate::with(|ui| ui.chooser.choose(index));
    });
    parent.addSubview(&button);
    back
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_fit_into_the_free_space() {
        assert_eq!(capacity(Rect::new(0.0, 0.0, 1280.0, 1366.0)), (6, 8));
        assert_eq!(capacity(Rect::new(0.0, 0.0, 250.0, 260.0)), (1, 1));
        assert_eq!(capacity(Rect::new(0.0, 0.0, 200.0, 1366.0)).0, 0);
        assert_eq!(capacity(Rect::new(0.0, 0.0, 800.0, 150.0)).1, 0);
    }
}
