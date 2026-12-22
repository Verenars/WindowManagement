//! The menu bar shown while the settings window is in front. It also makes
//! the usual shortcuts work there, such as ⌘W and ⌘V.

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::{NSString, ns_string};

use crate::event::t;

struct Line {
    title: &'static str,
    action: Sel,
    key: &'static str,
    shift: bool,
}

const fn line(title: &'static str, action: Sel, key: &'static str) -> Line {
    Line {
        title,
        action,
        key,
        shift: false,
    }
}

fn menu(mtm: MainThreadMarker, bar: &NSMenu, title: &str, lines: &[Option<Line>]) {
    let menu = NSMenu::new(mtm);
    menu.setTitle(&NSString::from_str(title));
    for line in lines {
        let Some(line) = line else {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            continue;
        };
        // SAFETY: These are standard actions, which the responder chain
        // handles or ignores.
        let item = unsafe {
            menu.addItemWithTitle_action_keyEquivalent(
                &NSString::from_str(line.title),
                Some(line.action),
                &NSString::from_str(line.key),
            )
        };
        if line.shift {
            item.setKeyEquivalentModifierMask(
                NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
            );
        }
    }
    let holder: Retained<NSMenuItem> = NSMenuItem::new(mtm);
    holder.setSubmenu(Some(&menu));
    bar.addItem(&holder);
}

/// Build the menu bar in the current language.
pub(crate) fn install(mtm: MainThreadMarker) {
    let bar = NSMenu::new(mtm);
    bar.setTitle(ns_string!("Window Studio"));
    menu(
        mtm,
        &bar,
        "Window Studio",
        &[
            Some(line(
                t("Window Studio’yu Gizle", "Hide Window Studio"),
                sel!(hide:),
                "h",
            )),
            Some(line(
                t("Window Studio’dan Çık", "Quit Window Studio"),
                sel!(terminate:),
                "q",
            )),
        ],
    );
    menu(
        mtm,
        &bar,
        t("Düzen", "Edit"),
        &[
            Some(line(t("Geri Al", "Undo"), sel!(undo:), "z")),
            Some(Line {
                shift: true,
                ..line(t("Yinele", "Redo"), sel!(redo:), "z")
            }),
            None,
            Some(line(t("Kes", "Cut"), sel!(cut:), "x")),
            Some(line(t("Kopyala", "Copy"), sel!(copy:), "c")),
            Some(line(t("Yapıştır", "Paste"), sel!(paste:), "v")),
            Some(line(t("Tümünü Seç", "Select All"), sel!(selectAll:), "a")),
        ],
    );
    menu(
        mtm,
        &bar,
        t("Pencere", "Window"),
        &[
            Some(line(
                t("Küçült", "Minimize"),
                sel!(performMiniaturize:),
                "m",
            )),
            Some(line(t("Kapat", "Close"), sel!(performClose:), "w")),
        ],
    );
    NSApplication::sharedApplication(mtm).setMainMenu(Some(&bar));
}
