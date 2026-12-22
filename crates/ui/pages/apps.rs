//! Applications that are left alone, and places for new windows.

use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSImage, NSWorkspace};
use window_core::{Action, AppRule, Place};
use window_macos::{app_name, app_path, running_apps};

use super::refresh;
use crate::event::{change, language, settings, t};
use crate::form::{Form, INNER, MARGIN};
use crate::kit::{REGULAR, about, align_right, icon, label, popup, rect, symbol, text, tool};

/// Name and icon of an application, looked up by its identifier.
fn describe(id: &str) -> (String, Option<Retained<NSImage>>) {
    let image = match app_path(id) {
        Some(path) => Some(NSWorkspace::sharedWorkspace().iconForFile(&text(&path))),
        // Not installed here, but the entry still counts.
        None => symbol("app.dashed", 16.0),
    };
    (app_name(id).unwrap_or_else(|| id.to_owned()), image)
}

pub(super) fn build(form: &mut Form) {
    let settings = settings();
    form.heading(t("Yok sayılan uygulamalar", "Ignored applications"));
    form.note(t(
        "Bu uygulamaların pencereleri kısayollarla da sürükleyerek de yerleştirilmez.",
        "Windows of these applications are not placed, neither by shortcut nor by dragging.",
    ));
    form.group(|group| {
        for (index, id) in settings.ignored.iter().enumerate() {
            group.custom(38.0, |page, top| {
                let (name, image) = describe(id);
                icon(
                    page,
                    rect(MARGIN + 12.0, top + 8.0, 22.0, 22.0),
                    image.as_deref(),
                    None,
                );
                label(
                    page,
                    rect(MARGIN + 44.0, top + 10.0, INNER - 100.0, 18.0),
                    &name,
                    13.0,
                    REGULAR,
                );
                tool(
                    page,
                    rect(MARGIN + INNER - 38.0, top + 7.0, 24.0, 24.0),
                    "minus.circle",
                    (t("Listeden çıkar", "Remove from the list"), &name),
                    move || {
                        change(|settings| {
                            if index < settings.ignored.len() {
                                settings.ignored.remove(index);
                            }
                        });
                        refresh();
                    },
                );
            });
        }
        let known = settings.ignored.clone();
        add_app(
            group,
            move |id| !known.iter().any(|other| other == id),
            |settings, id| {
                settings.ignored.push(id);
            },
        );
    });

    form.heading(t("Açılış yerleri", "Places for new windows"));
    form.note(t(
        "Bu uygulamaların yeni pencereleri doğrudan seçtiğiniz yere yerleşir.",
        "New windows of these applications go straight to the place you choose.",
    ));
    form.group(|group| {
        for (index, rule) in settings.app_rules.iter().enumerate() {
            group.custom(42.0, |page, top| {
                let middle = top + 21.0;
                let (name, image) = describe(&rule.app);
                icon(
                    page,
                    rect(MARGIN + 12.0, top + 10.0, 22.0, 22.0),
                    image.as_deref(),
                    None,
                );
                label(
                    page,
                    rect(MARGIN + 44.0, top + 12.0, 170.0, 18.0),
                    &name,
                    13.0,
                    REGULAR,
                );
                let mut right = MARGIN + INNER - 12.0;
                tool(
                    page,
                    rect(right - 24.0, middle - 12.0, 24.0, 24.0),
                    "minus.circle",
                    (t("Kuralı sil", "Delete the rule"), &name),
                    move || {
                        change(|settings| {
                            if index < settings.app_rules.len() {
                                settings.app_rules.remove(index);
                            }
                        });
                        refresh();
                    },
                );
                right -= 32.0;
                let selected = rule.display.map_or(0, |display| usize::from(display) + 1);
                let screens = display_names(selected);
                let screens: Vec<&str> = screens.iter().map(String::as_str).collect();
                let display = popup(page, &screens, selected, move |choice| {
                    edit(index, |rule| {
                        rule.display = u8::try_from(choice).ok().and_then(|n| n.checked_sub(1))
                    });
                });
                let what = about(t("Ekran", "Display"), &name);
                display.setAccessibilityLabel(Some(&text(&what)));
                align_right(&display, right, middle);
                right -= display.frame().size.width + 8.0;
                let places = places();
                let mut titles: Vec<&str> = places
                    .iter()
                    .map(|action| action.title(language()))
                    .collect();
                // The settings file allows more than this list.
                let other = match rule.place {
                    Place::Action(action) => action.title(language()).to_owned(),
                    Place::Region(region) => region.to_string(),
                };
                let selected = places
                    .iter()
                    .position(|action| rule.place == Place::Action(*action))
                    .unwrap_or_else(|| {
                        titles.push(&other);
                        places.len()
                    });
                let place = popup(page, &titles, selected, move |choice| {
                    if let Some(action) = places.get(choice) {
                        edit(index, |rule| rule.place = Place::Action(*action));
                    }
                });
                let what = about(t("Yer", "Place"), &name);
                place.setAccessibilityLabel(Some(&text(&what)));
                let width = place.frame().size.width.min(190.0);
                place.setFrameSize(objc2_foundation::NSSize::new(
                    width,
                    place.frame().size.height,
                ));
                align_right(&place, right, middle);
            });
        }
        let known: Vec<String> = settings
            .app_rules
            .iter()
            .map(|rule| rule.app.clone())
            .collect();
        add_app(
            group,
            move |id| !known.iter().any(|other| other == id),
            |settings, app| {
                settings.app_rules.push(AppRule {
                    app,
                    place: Place::Action(Action::Maximize),
                    display: None,
                });
            },
        );
    });
}

/// Actions that make sense for a window that has just opened.
fn places() -> Vec<Action> {
    let mut list = vec![Action::Maximize, Action::AlmostMaximize, Action::Center];
    list.extend(
        Action::ALL
            .iter()
            .copied()
            .filter(|action| *action != Action::Maximize && action.kind().region(true).is_some()),
    );
    list
}

/// Names for the displays, at least up to the number `most`.
fn display_names(most: usize) -> Vec<String> {
    let mut names = vec![t("Açıldığı ekran", "Its own display").to_owned()];
    crate::with(|ui| {
        for index in 1..=ui.displays.borrow().len().max(2).max(most) {
            names.push(match language() {
                window_core::Language::Turkish => format!("{index}. ekran"),
                window_core::Language::English => format!("Display {index}"),
            });
        }
    });
    names
}

fn edit(index: usize, edit: impl FnOnce(&mut AppRule)) {
    change(|settings| {
        if let Some(rule) = settings.app_rules.get_mut(index) {
            edit(rule);
        }
    });
}

/// A menu with the running applications.
fn add_app(
    group: &mut crate::form::Group,
    allowed: impl Fn(&str) -> bool,
    add: fn(&mut window_core::Settings, String),
) {
    let own = i32::try_from(std::process::id()).unwrap_or(0);
    let apps: Vec<_> = running_apps()
        .into_iter()
        .filter(|app| app.pid != own && !app.id.is_empty() && allowed(&app.id))
        .collect();
    let mut titles = vec![t("Uygulama ekle…", "Add an application…")];
    titles.extend(apps.iter().map(|app| app.name.as_str()));
    group.custom(44.0, |page, top| {
        let menu = popup(page, &titles, 0, {
            let ids: Vec<String> = apps.iter().map(|app| app.id.clone()).collect();
            move |index| {
                if let Some(id) = index.checked_sub(1).and_then(|index| ids.get(index)) {
                    change(|settings| add(settings, id.clone()));
                    refresh();
                }
            }
        });
        let size = menu.frame().size;
        menu.setFrame(rect(
            MARGIN + 12.0,
            top + 9.0,
            size.width.min(260.0),
            size.height,
        ));
    });
}
