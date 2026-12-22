//! Shows single parts of the interface, to look at them without the engine.
//!
//! Commands on standard input: `target`, `zones`, `hide`, `grid`, `chooser`,
//! `toast`, `menu`, `welcome`, the name of a settings page, `ids`, `dark`,
//! `light`, `tr`, `en`, `quit`.
//!
//! For pictures, `height H` changes the height of the settings window, and
//! `backdrop X Y W H` puts a plain area behind the menu or a panel. What is
//! behind them shines through and would also be seen around them. Each display
//! needs its own area.

use std::cell::RefCell;
use std::io::BufRead;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor, NSMenu,
    NSMenuDidBeginTrackingNotification, NSScreen, NSStatusWindowLevel, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize};
use window_core::{Displays, Rect, Settings};
use window_ui::{Candidate, Layer, Page, Subject};

fn main() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    window_ui::start(mtm, |event| println!("{event:?}"));
    app.finishLaunching();
    show(None);
    // The menu follows the menu bar unless it is told otherwise.
    let paint = RcBlock::new(|notification: NonNull<NSNotification>| {
        // SAFETY: The notification is alive during the call.
        let menu = unsafe { notification.as_ref() }.object();
        let menu = menu.and_then(|menu| menu.downcast::<NSMenu>().ok());
        if let (Some(menu), Some(mtm)) = (menu, MainThreadMarker::new()) {
            menu.setAppearance(
                NSApplication::sharedApplication(mtm)
                    .appearance()
                    .as_deref(),
            );
        }
    });
    // SAFETY: The name is exported on every supported system, and the block
    // has the documented signature.
    let _watching = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSMenuDidBeginTrackingNotification),
            None,
            None,
            &paint,
        )
    };
    std::thread::spawn(|| {
        // Never stay on the screen longer than a test takes.
        std::thread::sleep(std::time::Duration::from_secs(30));
        std::process::exit(1);
    });
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            DispatchQueue::main().exec_async(move || run(line.trim()));
        }
        DispatchQueue::main().exec_async(|| run("quit"));
    });
    app.run();
}

fn displays() -> Displays {
    MainThreadMarker::new().map_or_else(|| Displays::new(Vec::new()), window_macos::displays)
}

fn show(language: Option<window_core::Language>) {
    let settings = Settings {
        language,
        ..Settings::default()
    };
    window_ui::with(|ui| ui.update(Rc::new(settings), &displays()));
}

thread_local! {
    static BACKDROPS: RefCell<Vec<Retained<NSWindow>>> = const { RefCell::new(Vec::new()) };
}

/// Cover a part of the screen, even the menu bar, with the color of a page on
/// GitHub. Only menus and panels stay in front of it.
fn show_backdrop(area: Rect, dark: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // AppKit counts from the bottom of the first screen.
    let screens = NSScreen::screens(mtm);
    let height = screens
        .firstObject()
        .map_or(0.0, |screen| screen.frame().size.height);
    let frame = NSRect::new(
        NSPoint::new(area.x, height - area.bottom()),
        NSSize::new(area.w, area.h),
    );
    // SAFETY: The window is created on the main thread, owned by Rust and
    // never closed.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window
    };
    let color = if dark {
        let [red, green, blue] = [13.0, 17.0, 23.0].map(|part| part / 255.0);
        NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.0)
    } else {
        NSColor::whiteColor()
    };
    window.setBackgroundColor(Some(&color));
    window.setLevel(NSStatusWindowLevel + 1);
    window.orderFrontRegardless();
    BACKDROPS.with_borrow_mut(|all| all.push(window));
}

fn run(line: &str) {
    let mut words = line.split_whitespace();
    let command = words.next().unwrap_or_default();
    let numbers: Vec<f64> = words.filter_map(|word| word.parse().ok()).collect();
    let displays = displays();
    let Some(display) = displays.as_slice().last().copied() else {
        return;
    };
    let area = display.visible;
    let settings = Settings::default();
    let zones: Vec<Rect> = settings
        .zones
        .iter()
        .map(|zone| settings.rules.region_frame(*zone, &display))
        .collect();
    let half = Rect::new(area.x, area.y, area.w / 2.0, area.h);
    let candidates: Vec<_> = window_macos::running_apps()
        .into_iter()
        .take(7)
        .map(|app| Candidate {
            pid: app.pid,
            title: format!("{} – örnek pencere başlığı", app.name),
            app: app.name,
        })
        .collect();
    let finder = window_macos::running_apps()
        .into_iter()
        .find(|app| app.id == "com.apple.finder");
    let subject = finder.map(|app| Subject {
        pid: app.pid,
        app: app.name,
        window: half,
    });
    window_ui::with(|ui| match command {
        "target" => ui.show_target(Some(half), &[], display.frame, Layer::Front),
        "zones" => ui.show_target(zones.get(1).copied(), &zones, display.frame, Layer::Front),
        "hide" => {
            ui.hide_target();
            ui.close_menu();
            BACKDROPS.take();
        }
        "grid" => {
            if let Some(subject) = subject {
                ui.show_grid(subject);
            }
        }
        "chooser" => ui.offer(half, &candidates),
        "toast" => ui.say(
            "Sürükleyerek yakalama kapalı",
            "cursorarrow.motionlines",
            area,
        ),
        "menu" => ui.open_menu(),
        "welcome" => ui.show_welcome(),
        "general" => ui.show_settings(Some(Page::General)),
        "shortcuts" => ui.show_settings(Some(Page::Shortcuts)),
        "snapping" => ui.show_settings(Some(Page::Snapping)),
        "placement" => ui.show_settings(Some(Page::Placement)),
        "drawing" => ui.show_settings(Some(Page::Zones)),
        "layouts" => ui.show_settings(Some(Page::Layouts)),
        "apps" => ui.show_settings(Some(Page::Apps)),
        "about" => ui.show_settings(Some(Page::About)),
        _ => {}
    });
    let app = MainThreadMarker::new().map(NSApplication::sharedApplication);
    let windows = app.iter().flat_map(|app| app.windows().to_vec());
    let windows: Vec<_> = windows
        .filter(|window| window.isVisible() && window.title().to_string() == "Window Studio")
        .collect();
    match command {
        "height" => {
            for window in windows {
                let mut frame = window.frame();
                let height = numbers.first().copied().unwrap_or(frame.size.height);
                // The top stays in place.
                frame.origin.y += frame.size.height - height;
                frame.size.height = height;
                window.setFrame_display(frame, true);
            }
        }
        "backdrop" => {
            let is_dark = app
                .and_then(|app| app.appearance())
                .is_some_and(|look| look.name().to_string().contains("Dark"));
            if let [x, y, w, h] = numbers[..] {
                show_backdrop(Rect::new(x, y, w, h), is_dark);
            }
        }
        "ids" => {
            for window in windows {
                println!("id {}", window.windowNumber());
            }
        }
        "dark" | "light" => {
            // SAFETY: Both names are exported on every supported system.
            let name = unsafe {
                if command == "dark" {
                    NSAppearanceNameDarkAqua
                } else {
                    NSAppearanceNameAqua
                }
            };
            if let Some(app) = app {
                app.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
            }
        }
        "tr" => show(Some(window_core::Language::Turkish)),
        "en" => show(Some(window_core::Language::English)),
        "quit" => std::process::exit(0),
        _ => {}
    }
}
