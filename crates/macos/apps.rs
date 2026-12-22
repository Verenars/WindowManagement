//! Running applications.

use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace};
use objc2_foundation::{NSFileManager, NSString};

use crate::surfaces::surfaces;

/// A running application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    /// Process identifier.
    pub pid: i32,
    /// Bundle identifier, such as `com.apple.Safari`. Empty for programs that
    /// have none.
    pub id: String,
    /// Localized name.
    pub name: String,
}

fn describe(app: &NSRunningApplication) -> App {
    let id = app
        .bundleIdentifier()
        .map_or_else(String::new, |id| id.to_string());
    App {
        pid: app.processIdentifier(),
        name: app
            .localizedName()
            .map_or_else(|| id.clone(), |name| name.to_string()),
        id,
    }
}

/// The application with a process identifier.
pub fn app(pid: i32) -> Option<App> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid).map(|app| describe(&app))
}

/// The bundle identifier of a process, or an empty text if it has none.
pub fn app_id(pid: i32) -> String {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
        .and_then(|app| app.bundleIdentifier())
        .map_or_else(String::new, |id| id.to_string())
}

/// The process of a running application, by its bundle identifier or its
/// process number.
pub fn find_app(name: &str) -> Option<i32> {
    if let Ok(pid) = name.parse() {
        return app(pid).map(|app| app.pid);
    }
    processes_of(name).into_iter().next()
}

/// Every process of an application, by its bundle identifier in any case.
pub fn processes_of(id: &str) -> Vec<i32> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| {
            app.bundleIdentifier()
                .is_some_and(|other| other.to_string().eq_ignore_ascii_case(id))
        })
        .map(|app| app.processIdentifier())
        .collect()
}

/// The application that receives the keyboard.
pub fn frontmost() -> Option<i32> {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map(|app| app.processIdentifier())
}

/// Every application whose windows can be placed, sorted by name: those with
/// a Dock icon, and the others while they show a window.
pub fn running_apps() -> Vec<App> {
    let visible: Vec<i32> = surfaces().iter().map(|surface| surface.pid).collect();
    let mut apps: Vec<_> = NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| match app.activationPolicy() {
            NSApplicationActivationPolicy::Regular => true,
            NSApplicationActivationPolicy::Accessory => visible.contains(&app.processIdentifier()),
            _ => false,
        })
        .map(|app| describe(&app))
        .collect();
    apps.sort_by_key(|app| app.name.to_lowercase());
    apps
}

/// The name of an application with a bundle identifier, as Finder shows it.
pub fn app_name(id: &str) -> Option<String> {
    let running = processes_of(id).into_iter().find_map(app);
    running.map(|app| app.name).or_else(|| {
        let path = NSString::from_str(&app_path(id)?);
        let name = NSFileManager::defaultManager().displayNameAtPath(&path);
        // Finder can be told to show the endings of files.
        Some(name.to_string().trim_end_matches(".app").to_owned())
    })
}

/// Where the application with a bundle identifier is installed.
pub fn app_path(id: &str) -> Option<String> {
    let url = NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?;
    url.path().map(|path| path.to_string())
}
