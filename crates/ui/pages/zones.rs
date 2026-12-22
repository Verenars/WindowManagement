//! Zones the user draws on a picture of the display.

mod editor;

use objc2::MainThreadOnly;
use objc2_app_kit::NSColor;
use window_core::{Action, Kind, MAX_ZONES, Region};

use super::refresh;
use crate::event::{change, settings, t};
use crate::form::{Form, INNER, MARGIN};
use crate::glyph::{region_image, regions_image};
use crate::kit::{REGULAR, icon, label, rect, tool};
use crate::recorder::{Recorder, SIZE};
use editor::Editor;

/// Zones people often want, as grids with their blocks.
const PRESETS: [&[&str]; 9] = [
    &["2x1:0,0,1,1", "2x1:1,0,1,1"],
    &["3x1:0,0,1,1", "3x1:1,0,1,1", "3x1:2,0,1,1"],
    &["4x1:0,0,1,1", "4x1:1,0,2,1", "4x1:3,0,1,1"],
    &["4x1:0,0,1,1", "4x1:1,0,1,1", "4x1:2,0,1,1", "4x1:3,0,1,1"],
    &["5x1:0,0,3,1", "5x1:3,0,2,1"],
    &["3x2:0,0,2,2", "3x2:2,0,1,1", "3x2:2,1,1,1"],
    &["2x2:0,0,1,1", "2x2:1,0,1,1", "2x2:0,1,1,1", "2x2:1,1,1,1"],
    &[
        "4x2:0,0,1,1",
        "4x2:0,1,1,1",
        "4x2:1,0,2,2",
        "4x2:3,0,1,1",
        "4x2:3,1,1,1",
    ],
    &[
        "3x2:0,0,1,1",
        "3x2:1,0,1,1",
        "3x2:2,0,1,1",
        "3x2:0,1,1,1",
        "3x2:1,1,1,1",
        "3x2:2,1,1,1",
    ],
];

fn preset(index: usize) -> Vec<Region> {
    PRESETS
        .get(index)
        .into_iter()
        .flat_map(|list| list.iter())
        .filter_map(|text| text.parse().ok())
        .collect()
}

/// Forget what is selected.
pub(super) fn start_over() {
    editor::select(None);
}

pub(super) fn build(form: &mut Form) {
    let settings = settings();
    let mtm = form.view.mtm();
    form.note(t(
        "Boş alanda sürükleyerek bölge çizin. Bölgeyi içinden taşıyın, kenarından boyutlandırın, ⌫ ile silin. ⌥ basılıyken üst üste de çizilir.",
        "Drag over free space to draw a zone. Move it from inside, resize it at an edge, delete it with ⌫. Hold ⌥ to draw over other zones.",
    ));

    // Zones are drawn on the shape of the first display.
    let (mut aspect, mut turned) = (0.5625, false);
    crate::with(|ui| {
        if let Some(display) = ui.displays.borrow().get(0) {
            aspect = (display.visible.h / display.visible.w).clamp(0.3, 3.0);
            turned = !display.is_landscape();
        }
    });
    let height = (INNER * aspect).round().min(380.0);
    let width = (height / aspect).round().min(INNER);
    let grid = if turned {
        (settings.grid_rows, settings.grid_columns)
    } else {
        (settings.grid_columns, settings.grid_rows)
    };
    form.custom(height, |page, top| {
        let frame = rect(MARGIN + ((INNER - width) / 2.0).round(), top, width, height);
        page.addSubview(&Editor::new(mtm, frame, grid, turned));
    });

    form.heading(t("Hazır bölgeler", "Ready-made zones"));
    form.custom(34.0, |page, top| {
        let step = INNER / PRESETS.len() as f64;
        for index in 0..PRESETS.len() {
            let zones = preset(index);
            let hint = match crate::language() {
                window_core::Language::Turkish => format!("{} bölge", zones.len()),
                window_core::Language::English => format!("{} zones", zones.len()),
            };
            let sizes: Vec<_> = zones.iter().copied().map(size).collect();
            let button = tool(
                page,
                rect(MARGIN + index as f64 * step, top, step - 6.0, 34.0),
                "",
                (&hint, &sizes.join(", ")),
                move || {
                    change(|settings| settings.zones = preset(index));
                    editor::select(None);
                    refresh();
                },
            );
            button.setImage(Some(&regions_image(&zones, (36.0, 23.0))));
        }
    });

    if settings.zones.is_empty() {
        form.note(t("Henüz bölge yok.", "There are no zones yet."));
    } else {
        form.heading(t("Bölgeler ve kısayolları", "Zones and their shortcuts"));
        form.group(|group| {
            for (index, zone) in settings.zones.iter().copied().enumerate() {
                group.custom(40.0, |page, top| {
                    let middle = top + 20.0;
                    icon(
                        page,
                        rect(MARGIN + 14.0, middle - 10.0, 28.0, 20.0),
                        Some(&region_image(zone, (27.0, 18.0))),
                        Some(&NSColor::secondaryLabelColor()),
                    );
                    let title = title(index);
                    label(
                        page,
                        rect(MARGIN + 54.0, middle - 9.0, 90.0, 18.0),
                        &title,
                        13.0,
                        REGULAR,
                    );
                    let size = label(
                        page,
                        rect(MARGIN + 144.0, middle - 8.0, 120.0, 17.0),
                        &size(zone),
                        12.0,
                        REGULAR,
                    );
                    size.setTextColor(Some(&NSColor::secondaryLabelColor()));
                    let mut right = MARGIN + INNER - 12.0;
                    tool(
                        page,
                        rect(right - 24.0, middle - 12.0, 24.0, 24.0),
                        "trash",
                        (t("Sil", "Delete"), &title),
                        move || editor::remove(index),
                    );
                    right -= 28.0;
                    if index + 1 < settings.zones.len() {
                        tool(
                            page,
                            rect(right - 24.0, middle - 12.0, 24.0, 24.0),
                            "arrow.down",
                            (t("Aşağı taşı", "Move down"), &title),
                            move || swap(index),
                        );
                    }
                    right -= 32.0;
                    if let Some(action) = action_of(index) {
                        let recorder = Recorder::new(mtm, &title, action);
                        recorder.setFrame(rect(
                            right - SIZE.0,
                            middle - SIZE.1 / 2.0,
                            SIZE.0,
                            SIZE.1,
                        ));
                        page.addSubview(&recorder);
                    }
                });
            }
        });
    }
    if settings.zones.len() < MAX_ZONES {
        form.buttons(vec![(t("Bölge ekle", "Add a zone"), Box::new(editor::add))]);
    }
    form.note(t(
        "Sürüklerken gösterilmesi için Yakalama sayfasındaki tuşu basılı tutun. Yönü farklı ekranlarda bölgeler de döner.",
        "To see them while dragging, hold the key set on the Snapping page. Zones turn along with the display.",
    ));
}

fn title(index: usize) -> String {
    match crate::language() {
        window_core::Language::Turkish => format!("{}. bölge", index + 1),
        window_core::Language::English => format!("Zone {}", index + 1),
    }
}

/// Exchange a zone with the next one, which also exchanges their shortcuts.
fn swap(index: usize) {
    change(|settings| {
        if index + 1 < settings.zones.len() {
            settings.zones.swap(index, index + 1);
        }
    });
    editor::select(None);
    refresh();
}

/// The part of a display a zone covers, as text.
fn size(zone: Region) -> String {
    let (cols, rows) = zone.grid();
    let (_, _, w, h) = zone.cells();
    let percent = |part: u8, whole: u8| (f64::from(part) / f64::from(whole) * 100.0).round();
    let (w, h) = (percent(w, cols), percent(h, rows));
    match crate::language() {
        window_core::Language::Turkish => format!("%{w} × %{h}"),
        window_core::Language::English => format!("{w}% × {h}%"),
    }
}

fn action_of(index: usize) -> Option<Action> {
    Action::ALL
        .iter()
        .copied()
        .find(|action| matches!(action.kind(), Kind::Zone(number) if usize::from(number) == index))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_valid_and_cover_the_display() {
        for (index, texts) in PRESETS.iter().enumerate() {
            let zones = preset(index);
            assert_eq!(zones.len(), texts.len());
            assert!(zones.len() <= MAX_ZONES);
            let covered: f64 = zones.iter().map(|zone| zone.coverage()).sum();
            assert!((covered - 1.0).abs() < 1e-9, "{index}: {covered}");
        }
    }

    #[test]
    fn every_zone_has_an_action() {
        assert!((0..MAX_ZONES).all(|index| action_of(index).is_some()));
        assert_eq!(action_of(MAX_ZONES), None);
    }
}
