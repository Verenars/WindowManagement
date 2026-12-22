//! What dragging a window to the border of a display does.

use std::cell::Cell;

use objc2::MainThreadOnly;
use objc2_app_kit::{
    NSAccessibility, NSColor, NSMenuItem, NSPopUpButton, NSSegmentSwitchTracking,
    NSSegmentedControl,
};
use objc2_foundation::{NSArray, NSSize};
use window_core::{Assist, SnapAction, Spot};
use window_macos::{drag_opens_mission_control, open_tiling_settings, system_tiling_enabled};

use super::refresh;
use crate::event::{Event, change, emit, language, settings, t};
use crate::form::{Form, INNER, MARGIN, off};
use crate::glyph::action_image;
use crate::kit::{Surface, plate, rect, spaced, text};

thread_local! {
    /// The orientation the spots are shown for.
    static PORTRAIT: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn build(form: &mut Form) {
    let settings = settings();
    let snap = settings.snap;
    form.group(|group| {
        group.switch(
            t("Sürükleyerek yakala", "Snap by dragging"),
            t(
                "Pencereyi ekranın kenarına ya da köşesine sürükleyip bırakın.",
                "Drag a window to an edge or corner of a display and let go.",
            ),
            snap.enabled,
            |settings, on| settings.snap.enabled = on,
        );
        group.keys(
            t("Yalnızca bu tuşlar basılıyken", "Only while holding"),
            "",
            t("Her zaman", "Always on"),
            snap.required,
            |settings, keys| settings.snap.required = keys,
        );
        group.keys(
            t("Bölgelerimi göster", "Show my zones while holding"),
            t(
                "Sürüklerken basılı tutunca kendi bölgeleriniz görünür. İki bölgenin arasına gelince birleşirler.",
                "While dragging, your own zones appear. Between two zones, both are joined.",
            ),
            off(),
            snap.zone_keys,
            |settings, keys| settings.snap.zone_keys = keys,
        );
        group.switch(
            t("Sürükleyince eski boyutuna dönsün", "Restore the size when dragged away"),
            "",
            snap.release,
            |settings, on| settings.snap.release = on,
        );
        group.choice(
            t("Boş alan için pencere öner", "Offer windows for the free space"),
            t(
                "Yerleştirdikten sonra kalan alanı bir tıkla doldurursunuz.",
                "After placing a window, fill the rest with one click.",
            ),
            &[
                t("Kapalı", "Off"),
                t("Sürükleyince", "After dragging"),
                t("Kısayollarda da", "After shortcuts, too"),
            ],
            Assist::NAMED.iter().position(|(assist, _)| *assist == settings.assist).unwrap_or(0),
            |settings, index| {
                if let Some((assist, _)) = Assist::NAMED.get(index) {
                    settings.assist = *assist;
                }
            },
        );
        group.switch(
            t("İzleme dörtgeninde dokunuşla bildir", "Tap the trackpad on a new target"),
            "",
            snap.haptics,
            |settings, on| settings.snap.haptics = on,
        );
    });

    system_conflicts(form);

    form.heading(t("Kenarlar ve köşeler", "Edges and corners"));
    form.custom(SPOTS, spots);

    form.heading(t("Hassasiyet", "Sensitivity"));
    form.group(|group| {
        group.number(
            t("Kenar uzaklığı", "Distance from the edge"),
            "",
            "pt",
            snap.margin,
            1..=60,
            |settings, value| settings.snap.margin = value,
        );
        group.number(
            t("Köşe boyutu", "Size of the corners"),
            "",
            "pt",
            snap.corner,
            4..=300,
            |settings, value| settings.snap.corner = value,
        );
        group.number(
            t("Yan kenarların uçları", "Ends of the sides"),
            t(
                "Uca bu kadar yakınken yan kenar üst ya da alt yarıyı verir.",
                "This close to the end, a side gives the top or bottom half.",
            ),
            "pt",
            snap.ends,
            0..=600,
            |settings, value| settings.snap.ends = value,
        );
        group.number(
            t("Ekranlar arasında bekleme", "Delay between displays"),
            t(
                "Başka ekrana geçerken önizlemenin yanıp sönmesini önler.",
                "Keeps the preview from flashing while crossing to another display.",
            ),
            "ms",
            snap.crossing_ms,
            0..=1000,
            |settings, value| settings.snap.crossing_ms = value,
        );
    });
}

/// macOS has similar features that get in the way.
fn system_conflicts(form: &mut Form) {
    let tiling = system_tiling_enabled();
    if !tiling && !drag_opens_mission_control() {
        return;
    }
    form.heading(t("macOS ile çakışma", "Conflicts with macOS"));
    form.group(|group| {
        if tiling {
            group.buttons(
                t("macOS’in kendi döşemesi açık", "The tiling of macOS is on"),
                t(
                    "Aynı kenarlarda iki önizleme birden çıkar. macOS’inkini kapatmanızı öneririz.",
                    "Two previews appear at the same edges. Turning off the one of macOS is recommended.",
                ),
                vec![
                    (t("Kapat", "Turn off"), Box::new(|| emit(Event::SystemTiling(false)))),
                    (t("Sistem Ayarları…", "System Settings…"), Box::new(open_tiling_settings)),
                ],
            );
        } else {
            group.buttons(
                t("Üst kenar Mission Control’ü açabilir", "The top edge may open Mission Control"),
                t(
                    "Sistem Ayarları → Masaüstü ve Dock → Mission Control bölümünden kapatılır.",
                    "Turn it off in System Settings → Desktop & Dock → Mission Control.",
                ),
                vec![(t("Sistem Ayarları…", "System Settings…"), Box::new(open_tiling_settings))],
            );
        }
    });
}

const SPOTS: f64 = 250.0;

/// A display with a menu at each spot.
fn spots(page: &Surface, top: f64) {
    let mtm = page.mtm();
    plate(
        page,
        rect(MARGIN, top, INNER, SPOTS),
        10.0,
        &NSColor::quaternarySystemFillColor(),
    );
    let labels = [t("Yatay ekran", "Landscape"), t("Dikey ekran", "Portrait")].map(text);
    // SAFETY: The control has no target yet; `on` sets one right away.
    let tabs = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&labels),
            NSSegmentSwitchTracking::SelectOne,
            None,
            None,
            mtm,
        )
    };
    tabs.setSelectedSegment(isize::from(PORTRAIT.get()));
    page.on(&tabs, |sender| {
        if let Some(tabs) = sender.downcast_ref::<NSSegmentedControl>() {
            PORTRAIT.set(tabs.selectedSegment() == 1);
            refresh();
        }
    });
    tabs.sizeToFit();
    let size = tabs.frame().size;
    tabs.setFrame(rect(
        MARGIN + (INNER - size.width) / 2.0,
        top + 12.0,
        size.width,
        size.height,
    ));
    page.addSubview(&tabs);

    const WIDTH: f64 = 178.0;
    let center = MARGIN + INNER / 2.0;
    let (left, right) = (
        MARGIN + 14.0 + WIDTH / 2.0,
        MARGIN + INNER - 14.0 - WIDTH / 2.0,
    );
    let accent = NSColor::controlAccentColor();
    let (w, h) = if PORTRAIT.get() {
        (64.0, 104.0)
    } else {
        (WIDTH - 10.0, 96.0)
    };
    let screen = plate(
        page,
        rect(center - w / 2.0, top + 146.0 - h / 2.0, w, h),
        10.0,
        &accent.colorWithAlphaComponent(0.12),
    );
    screen.setBorderWidth(2.0);
    screen.setBorderColor(&accent.colorWithAlphaComponent(0.6));
    for (spot, _) in Spot::NAMED {
        let (x, y) = match spot {
            Spot::TopLeft => (left, 72.0),
            Spot::Top => (center, 72.0),
            Spot::TopRight => (right, 72.0),
            Spot::Left => (left, 146.0),
            Spot::Right => (right, 146.0),
            Spot::BottomLeft => (left, 220.0),
            Spot::Bottom => (center, 220.0),
            Spot::BottomRight => (right, 220.0),
        };
        let menu = spot_menu(page, spot);
        let height = menu.frame().size.height;
        menu.setFrame(rect(x - WIDTH / 2.0, top + y - height / 2.0, WIDTH, height));
    }
}

fn spot_menu(page: &Surface, spot: Spot) -> objc2::rc::Retained<NSPopUpButton> {
    let portrait = PORTRAIT.get();
    let snap = settings().snap;
    let current = if portrait {
        snap.portrait
    } else {
        snap.landscape
    }
    .get(spot);
    let choices = SnapAction::choices(spot);
    let titles: Vec<&str> = choices.iter().map(|action| name(*action)).collect();
    let selected = choices
        .iter()
        .position(|action| *action == current)
        .unwrap_or(0);
    let list = choices.clone();
    let menu = crate::kit::popup(page, &titles, selected, move |index| {
        if let Some(action) = list.get(index) {
            change(|settings| {
                let map = if portrait {
                    &mut settings.snap.portrait
                } else {
                    &mut settings.snap.landscape
                };
                map.set(spot, *action);
            });
        }
    });
    for (index, action) in choices.iter().enumerate() {
        let item = menu.itemAtIndex(isize::try_from(index).unwrap_or(0));
        if let (Some(item), SnapAction::Fill(action)) = (item, action) {
            let item: &NSMenuItem = &item;
            item.setImage(action_image(*action).map(spaced).as_deref());
        }
    }
    menu.setFrameSize(NSSize::new(menu.frame().size.width, 26.0));
    menu.setAccessibilityLabel(Some(&text(place(spot))));
    menu
}

fn place(spot: Spot) -> &'static str {
    match spot {
        Spot::TopLeft => t("Sol üst köşe", "Top left corner"),
        Spot::Top => t("Üst kenar", "Top edge"),
        Spot::TopRight => t("Sağ üst köşe", "Top right corner"),
        Spot::Left => t("Sol kenar", "Left edge"),
        Spot::Right => t("Sağ kenar", "Right edge"),
        Spot::BottomLeft => t("Sol alt köşe", "Bottom left corner"),
        Spot::Bottom => t("Alt kenar", "Bottom edge"),
        Spot::BottomRight => t("Sağ alt köşe", "Bottom right corner"),
    }
}

fn name(action: SnapAction) -> &'static str {
    match action {
        SnapAction::Off => t("Kapalı", "Off"),
        SnapAction::Fill(action) => action.title(language()),
        SnapAction::Half => t("Yarım", "Half"),
        SnapAction::Halves => t("İki yarım", "Two halves"),
        SnapAction::Thirds => t("Üçte birler", "Thirds"),
        SnapAction::Fourths => t("Dörtte birler", "Fourths"),
        SnapAction::Sixths => t("Altıda birler", "Sixths"),
        SnapAction::Eighths => t("Sekizde birler", "Eighths"),
    }
}
