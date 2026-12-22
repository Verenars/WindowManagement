//! Gaps, sizes and what repeated shortcuts do.

use window_core::{Arrangement, Gaps, Repeat, Share};

use crate::event::{settings, t};
use crate::form::Form;

pub(super) fn build(form: &mut Form) {
    let settings = settings();
    let rules = &settings.rules;

    form.heading(t("Boşluklar", "Gaps"));
    form.group(|group| {
        const LIMIT: u16 = 80;
        let limit = |value: u16| LIMIT.max(value).min(Gaps::MAX);
        let unit = "pt";
        group.number(
            t("Pencereler arasında", "Between windows"),
            "",
            unit,
            rules.gaps.inner,
            0..=limit(rules.gaps.inner),
            |settings, value| settings.rules.gaps.inner = value,
        );
        group.number(
            t("Üst kenarda", "At the top"),
            "",
            unit,
            rules.gaps.top,
            0..=limit(rules.gaps.top),
            |settings, value| settings.rules.gaps.top = value,
        );
        group.number(
            t("Alt kenarda", "At the bottom"),
            "",
            unit,
            rules.gaps.bottom,
            0..=limit(rules.gaps.bottom),
            |settings, value| settings.rules.gaps.bottom = value,
        );
        group.number(
            t("Sol kenarda", "At the left"),
            "",
            unit,
            rules.gaps.left,
            0..=limit(rules.gaps.left),
            |settings, value| settings.rules.gaps.left = value,
        );
        group.number(
            t("Sağ kenarda", "At the right"),
            "",
            unit,
            rules.gaps.right,
            0..=limit(rules.gaps.right),
            |settings, value| settings.rules.gaps.right = value,
        );
        group.switch(
            t(
                "Ekranı kaplarken de boşluk bırak",
                "Keep the gaps when maximizing",
            ),
            "",
            rules.gaps_when_maximized,
            |settings, on| settings.rules.gaps_when_maximized = on,
        );
    });

    form.heading(t("Kısayola tekrar basınca", "Pressing a shortcut again"));
    form.group(|group| {
        const MODES: [Repeat; 4] = [Repeat::Smart, Repeat::Cycle, Repeat::Displays, Repeat::Nothing];
        group.choice(
            t("Aynı kısayol", "The same shortcut"),
            t(
                "Örnek: ⌃⌥← tekrarlanınca pencere soldaki ekrana geçer; solda ekran yoksa boyutu değişir.",
                "Example: with ⌃⌥← again, the window moves to the display on the left, or changes size if there is none.",
            ),
            &[
                t("Ekran değiştir, yoksa boyut değiştir", "Change display, or else size"),
                t("Boyut değiştir", "Change size"),
                t("Ekran değiştir", "Change display"),
                t("Bir şey yapma", "Do nothing"),
            ],
            MODES.iter().position(|mode| *mode == rules.repeat).unwrap_or(0),
            |settings, index| {
                if let Some(mode) = MODES.get(index) {
                    settings.rules.repeat = *mode;
                }
            },
        );
        // The half is where every cycle starts, so it is not a choice.
        const SHARES: &[Share] = Share::CHOICES.split_at(1).1;
        let titles: Vec<String> = SHARES.iter().map(Share::to_string).collect();
        let choices: Vec<(&str, bool)> = titles
            .iter()
            .zip(SHARES)
            .map(|(title, share)| (title.as_str(), rules.cycle.contains(share)))
            .collect();
        group.several(
            t("Yarımdan sonraki boyutlar", "Sizes after one half"),
            t("Boyut değişirken sırayla denenir.", "Used in turn when the size changes."),
            &choices,
            |settings, index, on| {
                let Some(share) = SHARES.get(index) else {
                    return;
                };
                let cycle = &mut settings.rules.cycle;
                cycle.retain(|other| other != share);
                if on {
                    cycle.push(*share);
                    // Keep the order of the list, whatever came last.
                    cycle.sort_by_key(|share| Share::CHOICES.iter().position(|other| other == share));
                }
            },
        );
        group.switch(
            t("Kaplama kısayolu eski boyuta da döndürsün", "Maximize also restores"),
            t(
                "Ekranı kaplayan pencerede kısayola yeniden basınca eski yerine döner.",
                "Pressing the shortcut again returns a maximized window to its place.",
            ),
            rules.maximize_toggles,
            |settings, on| settings.rules.maximize_toggles = on,
        );
    });

    form.heading(t("Boyutlar", "Sizes"));
    form.group(|group| {
        group.number(
            t("Büyütme ve küçültme adımı", "Step for larger and smaller"),
            "",
            "pt",
            rules.step,
            5..=200.max(rules.step),
            |settings, value| settings.rules.step = value,
        );
        group.number(
            t("Neredeyse kapla", "Almost maximize"),
            "",
            "%",
            u16::from(rules.almost),
            50..=100,
            |settings, value| settings.rules.almost = u8::try_from(value).unwrap_or(90),
        );
        group.switch(
            t(
                "Komşu pencereler boyutu izlesin",
                "Neighbours follow a resize",
            ),
            t(
                "Yerleştirilmiş bir pencerenin kenarını çekince yanındaki pencere de uyar.",
                "Dragging the edge of a placed window also resizes the window next to it.",
            ),
            settings.linked_resize,
            |settings, on| settings.linked_resize = on,
        );
    });

    form.heading(t("Izgara ve döşeme", "Grid and tiling"));
    form.group(|group| {
        group.number(
            t("Izgara sütunları", "Grid columns"),
            t(
                "Izgaradan seçme ve bölge çizimi bu ızgarayı kullanır.",
                "Used by the grid picker and for drawing zones.",
            ),
            "",
            u16::from(settings.grid_columns),
            2..=24,
            |settings, value| settings.grid_columns = u8::try_from(value).unwrap_or(12),
        );
        group.number(
            t("Izgara satırları", "Grid rows"),
            "",
            "",
            u16::from(settings.grid_rows),
            2..=24,
            |settings, value| settings.grid_rows = u8::try_from(value).unwrap_or(8),
        );
        group.number(
            t("Ana pencerenin payı", "Share of the main window"),
            "",
            "%",
            u16::from(settings.main_share),
            20..=80,
            |settings, value| settings.main_share = u8::try_from(value).unwrap_or(60),
        );
        const LAYOUTS: [Arrangement; 5] = [
            Arrangement::Main,
            Arrangement::Spiral,
            Arrangement::Grid,
            Arrangement::Columns,
            Arrangement::Rows,
        ];
        group.choice(
            t("Otomatik döşeme düzeni", "Layout for automatic tiling"),
            t(
                "Menüden bir ekran için açılır. Yeni pencereler kendiliğinden yerleşir.",
                "Turned on per display from the menu. New windows are placed on their own.",
            ),
            &[
                t("Ana pencere ve yığın", "Main and stack"),
                t("Sarmal", "Spiral"),
                t("Izgara", "Grid"),
                t("Sütunlar", "Columns"),
                t("Satırlar", "Rows"),
            ],
            LAYOUTS
                .iter()
                .position(|layout| *layout == settings.auto_layout)
                .unwrap_or(0),
            |settings, index| {
                if let Some(layout) = LAYOUTS.get(index) {
                    settings.auto_layout = *layout;
                }
            },
        );
    });
}
