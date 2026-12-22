//! Permission, startup, language and the settings file.

use dispatch2::DispatchQueue;
use objc2_app_kit::NSColor;
use window_core::{Language, Modifiers};
use window_macos::{Access, access, open_access_settings, opens_at_login};

use crate::event::{Event, emit, settings, t};
use crate::form::{Form, off};

pub(super) fn build(form: &mut Form) {
    let settings = settings();
    permission(form);

    form.heading(t("Başlangıç ve görünüm", "Startup and appearance"));
    form.group(|group| {
        group.toggle(
            t("Oturum açınca başlat", "Open at login"),
            "",
            opens_at_login(),
            |on| emit(Event::OpenAtLogin(on)),
        );
        group.switch(
            t("Menü çubuğunda göster", "Show in menu bar"),
            t(
                "Kapalıyken ayarları açmak için uygulamayı yeniden açın.",
                "While off, open the application again to get to the settings.",
            ),
            settings.menu_icon,
            |settings, on| settings.menu_icon = on,
        );
        group.choice(
            t("Dil", "Language"),
            "",
            &[t("Sistem dili", "System language"), "Türkçe", "English"],
            match settings.language {
                None => 0,
                Some(Language::Turkish) => 1,
                Some(Language::English) => 2,
            },
            |settings, index| {
                settings.language = match index {
                    1 => Some(Language::Turkish),
                    2 => Some(Language::English),
                    _ => None,
                };
            },
        );
    });

    form.heading(t("Pencereler", "Windows"));
    form.group(|group| {
        group.switch(
            t("Ekran bağlanınca pencereleri geri koy", "Put windows back when a display returns"),
            t(
                "Uykudan sonra ya da ekran yeniden takılınca pencereler eski yerlerine döner.",
                "After sleep, or when a display is connected again, windows return to where they were.",
            ),
            settings.remember_displays,
            |settings, on| settings.remember_displays = on,
        );
        group.switch(
            t("İmleci pencereyle birlikte taşı", "Move the pointer with the window"),
            t(
                "Kısayolla başka ekrana giden pencereyi imleç de izler.",
                "The pointer follows when a shortcut moves a window to another display.",
            ),
            settings.carry_pointer,
            |settings, on| settings.carry_pointer = on,
        );
        group.switch(
            t("Olmayan işlemde uyarı sesi çal", "Beep when an action is not possible"),
            "",
            settings.beep,
            |settings, on| settings.beep = on,
        );
    });

    form.heading(t("Herhangi bir yerinden tut", "Grab anywhere"));
    form.group(|group| {
        group.keys(
            t("Pencereyi taşı", "Move a window"),
            t(
                "Bu tuşlar basılıyken pencerenin her yerinden sürükleyebilirsiniz.",
                "While these keys are held, drag a window from any point inside it.",
            ),
            off(),
            settings.move_keys,
            |settings, keys| {
                settings.move_keys = keys;
                give_up(&mut settings.resize_keys, keys);
            },
        );
        group.keys(
            t("Pencereyi boyutlandır", "Resize a window"),
            t(
                "En yakın köşe imleci izler.",
                "The nearest corner follows the pointer.",
            ),
            off(),
            settings.resize_keys,
            |settings, keys| {
                settings.resize_keys = keys;
                give_up(&mut settings.move_keys, keys);
            },
        );
    });

    form.heading(t("Ayar dosyası", "Settings file"));
    form.group(|group| {
        group.buttons(
            t("Yedekle ve taşı", "Back up and move"),
            t(
                "Kısayollar, bölgeler ve düzenler tek bir metin dosyasında durur.",
                "Shortcuts, zones and layouts are kept in a single text file.",
            ),
            vec![
                (
                    t("Göster", "Reveal"),
                    Box::new(|| emit(Event::RevealSettings)),
                ),
                (
                    t("Dışa aktar…", "Export…"),
                    Box::new(|| emit(Event::ExportSettings)),
                ),
                (
                    t("İçe aktar…", "Import…"),
                    Box::new(|| emit(Event::ImportSettings)),
                ),
            ],
        );
        group.buttons(
            t("Tüm ayarları sıfırla", "Reset all settings"),
            "",
            vec![(
                t("Sıfırla…", "Reset…"),
                Box::new(|| emit(Event::ResetSettings)),
            )],
        );
    });
}

/// The same keys cannot do both, so the other row gives them up.
fn give_up(other: &mut Modifiers, keys: Modifiers) {
    if *other == keys && !keys.is_empty() {
        *other = Modifiers::NONE;
        // The other row shows it once the change has been made.
        DispatchQueue::main().exec_async(super::refresh);
    }
}

fn permission(form: &mut Form) {
    let access = access();
    form.group(|group| {
        let title = t("Erişilebilirlik izni", "Accessibility access");
        if access == Access::All {
            group.value(
                title,
                t(
                    "Pencereleri taşımak için macOS bu izni ister.",
                    "macOS requires this permission to move windows.",
                ),
                t("Verildi", "Granted"),
                &NSColor::systemGreenColor(),
            );
            return;
        }
        group.buttons(
            title,
            if access == Access::Some {
                t(
                    "İzin yalnızca bazı uygulamalar için verilmiş. Diğerlerinin pencereleri taşınamaz.",
                    "Access was granted for some applications only. Windows of the others cannot be moved.",
                )
            } else {
                t(
                    "Pencereleri taşımak için macOS bu izni ister. Sistem Ayarları’nda Window Studio’yu açın.",
                    "macOS requires this permission to move windows. Turn on Window Studio in System Settings.",
                )
            },
            vec![
                (t("İzin iste…", "Ask…"), Box::new(|| emit(Event::RequestAccess))),
                (t("Sistem Ayarları…", "System Settings…"), Box::new(open_access_settings)),
            ],
        );
    });
}
