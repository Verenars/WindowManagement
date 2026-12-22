//! Version, links and licenses.

use objc2::MainThreadOnly;
use objc2_app_kit::{NSApplication, NSColor, NSTextAlignment, NSWorkspace};
use objc2_foundation::NSURL;

use crate::event::{Event, emit, t};
use crate::form::{Form, INNER, MARGIN, WIDTH};
use crate::kit::{REGULAR, SEMIBOLD, icon, label, rect, text};

const HOME: &str = "https://github.com/Verenars/WindowManagement";

pub(super) fn build(form: &mut Form) {
    form.custom(196.0, |page, top| {
        let app = NSApplication::sharedApplication(page.mtm());
        let image = app.applicationIconImage();
        icon(
            page,
            rect((WIDTH - 112.0) / 2.0, top + 8.0, 112.0, 112.0),
            image.as_deref(),
            None,
        );
        let name = label(
            page,
            rect(MARGIN, top + 130.0, INNER, 26.0),
            "Window Studio",
            20.0,
            SEMIBOLD,
        );
        name.setAlignment(NSTextAlignment::Center);
        let version = format!("{} {}", t("Sürüm", "Version"), env!("CARGO_PKG_VERSION"));
        let version = label(
            page,
            rect(MARGIN, top + 158.0, INNER, 18.0),
            &version,
            12.0,
            REGULAR,
        );
        version.setAlignment(NSTextAlignment::Center);
        version.setTextColor(Some(&NSColor::secondaryLabelColor()));
    });
    form.group(|group| {
        group.buttons(
            t("Kaynak kodu", "Source code"),
            t("Tamamı Rust ile yazıldı.", "Written entirely in Rust."),
            vec![(
                "GitHub",
                Box::new(|| {
                    if let Some(url) = NSURL::URLWithString(&text(HOME)) {
                        NSWorkspace::sharedWorkspace().openURL(&url);
                    }
                }),
            )],
        );
        group.buttons(
            t("Sorun günlüğü", "Problem log"),
            t(
                "Yalnızca arka planda bir şey ters gidince yazılır.",
                "Only written when something goes wrong in the background.",
            ),
            vec![(t("Göster", "Show"), Box::new(|| emit(Event::RevealJournal)))],
        );
    });
    form.heading(t("Gizlilik", "Privacy"));
    form.note(t(
        "Window Studio internete bağlanmaz, tuş vuruşlarını okumaz ve pencere başlıklarını kaydetmez. Ayarlar ve sorun günlüğü yalnızca bu Mac’te durur.",
        "Window Studio never connects to the internet, reads no key presses and saves no window titles. The settings and the problem log stay on this Mac.",
    ));
    form.heading(t("Teşekkürler", "Acknowledgements"));
    form.note(t(
        "Ekranlar arasında taşıma, kenar algılama ve yok sayılan uygulamalar listesi Rectangle projesinden uyarlandı (MIT, © 2019–2026 Ryan Hanson). Rust ve objc2 topluluklarına teşekkürler.",
        "Moving between displays, edge detection and the list of ignored applications were adapted from Rectangle (MIT, © 2019–2026 Ryan Hanson). Thanks to the Rust and objc2 communities.",
    ));
}
