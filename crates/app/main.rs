//! Window Studio, a window manager for macOS.
//!
//! Without arguments the binary runs as a menu bar application. With a
//! command it passes the command on to the running application.

mod cli;
mod controller;
mod drag;
mod engine;
mod journal;
mod lifecycle;
mod server;
mod shared;
mod store;
mod trouble;

use std::ffi::OsString;
use std::process::ExitCode;

use controller::StartError;
use objc2::MainThreadMarker;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

fn main() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    if let Some(request) = cli::parse(&arguments) {
        return cli::run(request);
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return ExitCode::FAILURE;
    };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    // Temporary objects of the start-up are released before the event loop.
    let lifecycle = autoreleasepool(|_| {
        controller::start(mtm)?;
        Ok(lifecycle::install(&app))
    });
    match lifecycle {
        Ok(_lifecycle) => {
            app.run();
            ExitCode::SUCCESS
        }
        Err(StartError::AlreadyRunning) => ExitCode::SUCCESS,
        Err(error) => {
            window_ui::problem(
                mtm,
                window_ui::t(
                    "Window Studio açılamadı",
                    "Window Studio could not be opened",
                ),
                &error.text(window_ui::language()),
            );
            ExitCode::FAILURE
        }
    }
}
