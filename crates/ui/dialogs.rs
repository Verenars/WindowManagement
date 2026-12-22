//! Questions that need an answer before the application can go on.

use std::path::PathBuf;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication, NSModalResponseOK, NSOpenPanel,
    NSSavePanel,
};
use objc2_foundation::{NSString, NSURL};

use crate::event::t;

/// The name offered for an exported settings file.
const FILE_NAME: &str = "Window Studio.conf";

fn come_forward(mtm: MainThreadMarker) {
    // Without a window in front, a dialog would open behind other applications.
    NSApplication::sharedApplication(mtm).activate();
}

fn path(url: Option<Retained<NSURL>>) -> Option<PathBuf> {
    url?.path().map(|path| PathBuf::from(path.to_string()))
}

/// Ask where to write a copy of the settings.
pub fn choose_export(mtm: MainThreadMarker) -> Option<PathBuf> {
    come_forward(mtm);
    let panel = NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&NSString::from_str(FILE_NAME));
    panel.setCanCreateDirectories(true);
    panel.setMessage(Some(&NSString::from_str(t(
        "Ayarlar, bölgeler, düzenler ve kısayollar bu dosyaya yazılır.",
        "Settings, zones, layouts and shortcuts are written to this file.",
    ))));
    (panel.runModal() == NSModalResponseOK)
        .then(|| path(panel.URL()))
        .flatten()
}

/// Ask for a settings file to read.
pub fn choose_import(mtm: MainThreadMarker) -> Option<PathBuf> {
    come_forward(mtm);
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(false);
    panel.setAllowsMultipleSelection(false);
    panel.setMessage(Some(&NSString::from_str(t(
        "Window Studio ayar dosyasını seçin. Şu anki ayarların yerine geçer.",
        "Choose a Window Studio settings file. It replaces the current settings.",
    ))));
    (panel.runModal() == NSModalResponseOK)
        .then(|| path(panel.URL()))
        .flatten()
}

/// Ask before every setting returns to its default.
pub fn confirm_reset(mtm: MainThreadMarker) -> bool {
    come_forward(mtm);
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(t(
        "Bütün ayarlar sıfırlansın mı?",
        "Reset all settings?",
    )));
    alert.setInformativeText(&NSString::from_str(t(
        "Kısayollar, bölgeler, düzenler ve uygulama kuralları da ilk hâline döner. Eski ayarların bir kopyası ayar dosyasının yanında saklanır.",
        "Shortcuts, zones, layouts and application rules return to their defaults, too. A copy of the old settings is kept next to the settings file.",
    )));
    alert.addButtonWithTitle(&NSString::from_str(t("Sıfırla", "Reset")));
    alert.addButtonWithTitle(&NSString::from_str(t("Vazgeç", "Cancel")));
    alert.runModal() == NSAlertFirstButtonReturn
}

/// Tell the user about a problem.
pub fn problem(mtm: MainThreadMarker, title: &str, details: &str) {
    come_forward(mtm);
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(details));
    alert.runModal();
}
