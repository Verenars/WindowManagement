//! Every action with its shortcut.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSButton, NSColor, NSSearchField, NSTextField};
use objc2_foundation::NSSize;
use window_core::{Action, Group, Kind, Shortcut, folded};
use window_macos::shortcut_label;

use crate::event::{change, language, settings, t};
use crate::form::{END, Form, INNER, MARGIN, WIDTH};
use crate::glyph::action_image;
use crate::kit::{
    REGULAR, SEMIBOLD, Surface, align_right, button, icon, label, note, plate, rect, separator,
    text, tool,
};
use crate::recorder::{Recorder, SIZE};

const ROW: f64 = 34.0;
/// Height of the part above the list.
const HEAD: f64 = 64.0;

/// The actions that match the search. The page owns the list.
struct List {
    view: Retained<Surface>,
    /// The buttons that restore one shortcut.
    resets: RefCell<Vec<(Action, Retained<NSButton>)>>,
    /// Restores all of them.
    reset_all: Retained<NSButton>,
}

thread_local! {
    /// The list on the screen.
    static SHOWN: RefCell<Weak<List>> = RefCell::default();
    /// The search text, kept while the page is rebuilt.
    static WANTED: RefCell<String> = RefCell::default();
}

pub(super) fn start_over() {
    WANTED.take();
}

/// Offer to restore what has changed, if the page is open.
pub(super) fn update_shown() {
    if let Some(list) = SHOWN.with_borrow(Weak::upgrade) {
        list.update();
    }
}

pub(super) fn build(form: &mut Form) {
    let mtm = form.view.mtm();
    let page = form.view.clone();
    let top = form.reserve(HEAD);
    let search =
        NSSearchField::initWithFrame(NSSearchField::alloc(mtm), rect(MARGIN, top, 260.0, 28.0));
    let hint = text(t("Eylem ya da kısayol ara", "Search actions or shortcuts"));
    search.setPlaceholderString(Some(&hint));
    search.setAccessibilityLabel(Some(&hint));
    search.setSendsSearchStringImmediately(true);
    search.setStringValue(&WANTED.with_borrow(|wanted| text(wanted)));
    page.addSubview(&search);
    let reset_all = button(&page, t("Varsayılanlara dön", "Restore defaults"), || {
        change(|settings| settings.shortcuts.reset_all());
        super::shortcuts_changed();
    });
    align_right(&reset_all, MARGIN + INNER, top + 14.0);
    note(
        &page,
        MARGIN + 2.0,
        top + 33.0,
        INNER,
        t(
            "Kaydetmek için alana tıklayıp tuşlara basın. ⌫ siler, esc vazgeçer.",
            "Click a field and press the keys to record. ⌫ clears, esc cancels.",
        ),
    );

    let list = Rc::new(List {
        view: Surface::new(mtm, rect(0.0, top + HEAD, WIDTH, 10.0)),
        resets: RefCell::default(),
        reset_all,
    });
    page.addSubview(&list.view);
    list.fill();
    form.reserve(list.view.frame().size.height);
    SHOWN.set(Rc::downgrade(&list));
    page.on(&search, move |sender| {
        if let Some(field) = sender.downcast_ref::<NSTextField>() {
            WANTED.set(field.stringValue().to_string());
            list.fill();
            list.resize_page();
        }
    });
}

fn matches(action: Action, shortcut: Option<Shortcut>, wanted: &str) -> bool {
    if wanted.is_empty() {
        return true;
    }
    let wanted = folded(wanted);
    let found = |value: &str| folded(value).contains(&wanted);
    found(action.info().title.tr)
        || found(action.info().title.en)
        || found(action.id())
        || found(action.group().title().get(language()))
        || shortcut.is_some_and(|shortcut| found(&shortcut_label(shortcut)))
}

impl List {
    /// Build the rows that match the search text.
    fn fill(&self) {
        let list = &*self.view;
        let settings = settings();
        let wanted = WANTED.with_borrow(|wanted| wanted.trim().to_owned());
        self.resets.borrow_mut().clear();
        list.clear();
        let mut y = 0.0;
        for group in Group::ALL {
            let actions: Vec<Action> = Action::ALL
                .iter()
                .copied()
                .filter(|action| action.group() == group)
                // Zones that do not exist have nothing to do.
                .filter(|action| match action.kind() {
                    Kind::Zone(index) => usize::from(index) < settings.zones.len(),
                    _ => true,
                })
                .filter(|action| matches(*action, settings.shortcuts.get(*action), &wanted))
                .collect();
            if actions.is_empty() {
                continue;
            }
            label(
                list,
                rect(MARGIN + 4.0, y + 8.0, INNER, 18.0),
                group.title().get(language()),
                13.0,
                SEMIBOLD,
            );
            y += 33.0;
            let height = actions.len() as f64 * ROW;
            plate(
                list,
                rect(MARGIN, y, INNER, height),
                10.0,
                &NSColor::quaternarySystemFillColor(),
            );
            for (index, action) in actions.into_iter().enumerate() {
                let top = y + index as f64 * ROW;
                if index > 0 {
                    separator(list, MARGIN + 44.0, top, INNER - 58.0);
                }
                self.add(action, top);
            }
            y += height + 10.0;
        }
        if y == 0.0 {
            label(
                list,
                rect(MARGIN + 4.0, 12.0, INNER, 20.0),
                t("Eşleşen eylem yok", "No matching action"),
                13.0,
                REGULAR,
            );
            y = 40.0;
        }
        list.setFrameSize(NSSize::new(WIDTH, y));
        self.update();
    }

    /// Add the row of an action.
    fn add(&self, action: Action, top: f64) {
        let list = &*self.view;
        icon(
            list,
            rect(MARGIN + 14.0, top + 7.0, 21.0, 20.0),
            action_image(action).as_deref(),
            Some(&NSColor::secondaryLabelColor()),
        );
        let title = action.title(language());
        label(
            list,
            rect(MARGIN + 44.0, top + 8.0, INNER - 250.0, 18.0),
            title,
            13.0,
            REGULAR,
        );
        let recorder = Recorder::new(list.mtm(), title, action);
        let right = MARGIN + INNER - 38.0;
        recorder.setFrame(rect(right - SIZE.0, top + 5.0, SIZE.0, SIZE.1));
        list.addSubview(&recorder);
        let reset = tool(
            list,
            rect(right + 6.0, top + 5.0, 24.0, 24.0),
            "arrow.uturn.backward",
            (t("Varsayılana dön", "Restore the default"), title),
            move || {
                change(|settings| settings.shortcuts.reset(action));
                super::shortcuts_changed();
            },
        );
        self.resets.borrow_mut().push((action, reset));
    }

    fn update(&self) {
        let shortcuts = &settings().shortcuts;
        for (action, reset) in &*self.resets.borrow() {
            reset.setHidden(!shortcuts.is_changed(*action));
        }
        self.reset_all.setEnabled(shortcuts.has_changes());
    }

    /// Give the page the height its rows need.
    fn resize_page(&self) {
        // SAFETY: The superview is only read, on the main thread.
        if let Some(page) = unsafe { self.view.superview() } {
            let frame = self.view.frame();
            let height = frame.origin.y + frame.size.height + END;
            page.setFrameSize(NSSize::new(page.frame().size.width, height));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_covers_both_languages_and_shortcuts() {
        let shortcut = Action::LeftHalf.info().shortcut;
        assert!(matches(Action::LeftHalf, shortcut, ""));
        assert!(matches(Action::LeftHalf, shortcut, "sol"));
        assert!(matches(Action::LeftHalf, shortcut, "LEFT"));
        assert!(matches(Action::LeftHalf, shortcut, "←"));
        assert!(!matches(Action::LeftHalf, None, "←"));
        assert!(!matches(Action::LeftHalf, shortcut, "köşe"));
        for wanted in ["ilk", "İLK", "ucte", "üçte bir"] {
            assert!(matches(Action::FirstThird, None, wanted), "{wanted}");
        }
    }
}
