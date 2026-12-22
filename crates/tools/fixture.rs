//! Opens plain test windows, so that live tests never touch real ones.
//!
//! Usage: `ws-fixture [--agent|--background] X,Y,W,H[,min=WxH][,cell=WxH][,fixed] …`
//!
//! With `--agent` the program has no Dock icon. With `--background` its windows
//! do not take the keyboard focus either.
//!
//! Every line on standard input is answered on standard output: `frames` lists
//! the frames as the windows themselves see them, `open X,Y,W,H…` adds a window
//! and prints its number, `close NUMBER` closes one, and `quit` ends the
//! program.

use std::io::{BufRead, Write, stdin, stdout};

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use window_macos::{flipped, primary_height};

#[derive(Clone, Copy, Default)]
struct Spec {
    frame: [f64; 4],
    minimum: Option<(f64, f64)>,
    cell: Option<(f64, f64)>,
    fixed: bool,
}

fn parse(text: &str) -> Option<Spec> {
    let mut spec = Spec::default();
    let mut parts = text.split(',');
    for slot in &mut spec.frame {
        *slot = parts.next()?.parse().ok()?;
    }
    let pair = |text: &str| {
        let (w, h) = text.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    };
    for part in parts {
        match part.split_once('=') {
            Some(("min", size)) => spec.minimum = Some(pair(size)?),
            Some(("cell", size)) => spec.cell = Some(pair(size)?),
            None if part == "fixed" => spec.fixed = true,
            _ => return None,
        }
    }
    Some(spec)
}

fn open(spec: Spec, index: usize, mtm: MainThreadMarker) -> Retained<NSWindow> {
    let [x, y, w, h] = spec.frame;
    let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
    let frame = flipped(frame, primary_height(mtm));
    let mut style =
        NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable;
    if !spec.fixed {
        style |= NSWindowStyleMask::Resizable;
    }
    // SAFETY: The window is created on the main thread and kept until exit, so
    // it must not release itself when it is closed.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSWindow::contentRectForFrameRect_styleMask(frame, style, mtm),
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window
    };
    window.setTitle(&NSString::from_str(&format!("Test {}", index + 1)));
    let hue = index as f64 * 0.17 % 1.0;
    window.setBackgroundColor(Some(&NSColor::colorWithHue_saturation_brightness_alpha(
        hue, 0.35, 0.95, 1.0,
    )));
    if let Some((w, h)) = spec.minimum {
        window.setMinSize(NSSize::new(w, h));
    }
    if let Some((w, h)) = spec.cell {
        window.setContentResizeIncrements(NSSize::new(w, h));
    }
    window.setFrame_display(frame, true);
    window
}

fn main() {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let background = args.first().is_some_and(|arg| arg == "--background");
    let agent = background || args.first().is_some_and(|arg| arg == "--agent");
    if agent {
        args.remove(0);
    }
    let specs: Option<Vec<_>> = args.iter().map(|arg| parse(arg)).collect();
    let (Some(specs), Some(mtm)) = (specs, MainThreadMarker::new()) else {
        eprintln!(
            "usage: ws-fixture [--agent|--background] X,Y,W,H[,min=WxH][,cell=WxH][,fixed] …"
        );
        std::process::exit(2);
    };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(if agent {
        NSApplicationActivationPolicy::Accessory
    } else {
        NSApplicationActivationPolicy::Regular
    });
    app.finishLaunching();
    // The windows live until the process ends.
    let windows: Vec<_> = specs
        .iter()
        .enumerate()
        .map(|(index, spec)| open(*spec, index, mtm))
        .collect();
    let windows: &'static [_] = Box::leak(windows.into_boxed_slice());
    for window in windows {
        if background {
            window.orderFrontRegardless();
        } else {
            window.makeKeyAndOrderFront(None);
        }
    }
    if !background {
        #[expect(
            deprecated,
            reason = "the replacement does not work for background applications"
        )]
        app.activateIgnoringOtherApps(true);
    }
    let numbers: Vec<_> = windows.iter().map(|w| w.windowNumber()).collect();
    println!("ready {} {numbers:?}", std::process::id());
    std::thread::spawn(|| {
        for line in stdin().lock().lines() {
            let Ok(line) = line else { break };
            match line.split_once(' ').unwrap_or((&line, "")) {
                ("frames", _) => DispatchQueue::main().exec_async(report),
                ("open", spec) => {
                    let Some(spec) = parse(spec) else { break };
                    DispatchQueue::main().exec_async(move || add(spec));
                }
                ("close", number) => {
                    let Ok(number) = number.parse() else { break };
                    DispatchQueue::main().exec_async(move || close(number));
                }
                _ => break,
            }
        }
        std::process::exit(0);
    });
    app.run();
}

/// Open one more window and print its number.
fn add(spec: Spec) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let count = NSApplication::sharedApplication(mtm).windows().len();
    let window = open(spec, count, mtm);
    window.makeKeyAndOrderFront(None);
    answer(&window.windowNumber().to_string());
    // It lives until the process ends.
    std::mem::forget(window);
}

/// Close a window as if its red button was pressed.
fn close(number: isize) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if let Some(window) = NSApplication::sharedApplication(mtm).windowWithWindowNumber(number) {
        window.close();
    }
    answer(&format!("closed {number}"));
}

/// Print every frame in global coordinates.
fn report() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let height = primary_height(mtm);
    let mut windows: Vec<_> = NSApplication::sharedApplication(mtm)
        .windows()
        .iter()
        .map(|window| (window.windowNumber(), flipped(window.frame(), height)))
        .collect();
    windows.sort_by_key(|(number, _)| *number);
    let list: Vec<_> = windows
        .iter()
        .map(|(number, frame)| {
            format!(
                "{number}:{},{},{},{}",
                frame.origin.x, frame.origin.y, frame.size.width, frame.size.height
            )
        })
        .collect();
    answer(&list.join(" "));
}

/// Write one line to the test. Without a test there is nothing left to do.
fn answer(line: &str) {
    let mut out = stdout().lock();
    if let Err(error) = writeln!(out, "{line}").and_then(|()| out.flush()) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
