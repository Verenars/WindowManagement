//! Measurements with `cargo bench`.
//!
//! Times the steps between a key press and a moved window one by one. Nothing
//! is moved; `cargo live-studio keys` measures the whole way.
#![forbid(unsafe_code)]

use std::hint::black_box;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use objc2::MainThreadMarker;
use window_core::{
    Action, Arrangement, Displays, Modifiers, Placed, Point, Rect, Scene, Settings, Subject,
    Tracker, arrange, assign, plan,
};
use window_macos::{
    Access, access, displays, focused_window, frontmost, open_windows, surface, surfaces,
};

/// Run a step many times and print how long it takes once.
fn measure<T>(what: &str, mut step: impl FnMut() -> T) {
    const SAMPLES: usize = 200;
    // Long enough for reading the clock not to matter.
    const BATCH: Duration = Duration::from_micros(200);
    let mut batch = |rounds: u32| {
        let start = Instant::now();
        for _ in 0..rounds {
            black_box(step());
        }
        start.elapsed()
    };
    let mut rounds = 1;
    while batch(rounds) < BATCH && rounds < 1 << 20 {
        rounds *= 2;
    }
    let mut times: Vec<f64> = (0..SAMPLES)
        .map(|_| batch(rounds).as_secs_f64() * 1e6 / f64::from(rounds))
        .collect();
    times.sort_by(f64::total_cmp);
    let (median, slow) = (times[SAMPLES / 2], times[SAMPLES * 95 / 100]);
    println!("{what:<48}{median:>12.3}{slow:>12.3}");
}

/// What the engine works out itself.
fn planning(displays: &Displays, settings: &Settings) {
    let Some(display) = displays.get(0) else {
        return;
    };
    let area = display.visible;
    let window = Rect::new(area.x + 200.0, area.y + 100.0, 900.0, 700.0);
    let subject = Subject {
        window,
        placed: Some(Placed {
            action: Some(Action::LeftHalf),
            ..Placed::at(window, 0)
        }),
        original: Some(window),
        displays,
        zones: &settings.zones,
    };
    measure("Kısayolun yeni çerçevesi", || {
        plan(black_box(Action::LeftHalf), subject, &settings.rules)
    });

    let mut tracker = Tracker::default();
    let mut time = 0.0;
    measure("Sürüklemede bir fare hareketi", || {
        time += 0.001;
        let at = Point::new(area.x + 1.0, area.y + 300.0 + (time * 50.0) % 400.0);
        tracker.update(
            at,
            Modifiers::NONE,
            time,
            Scene {
                displays,
                rules: &settings.rules,
                snap: &settings.snap,
                zones: &settings.zones,
            },
        )
    });

    let windows: Vec<Rect> = (0..12_u32)
        .map(|index| {
            let step = f64::from(index) * 37.0;
            Rect::new(area.x + step, area.y + step / 2.0, 600.0, 400.0)
        })
        .collect();
    measure("12 pencereyi ızgaraya eşleme", || {
        let slots = arrange(Arrangement::Grid, windows.len(), area, 8.0, 0.6);
        assign(black_box(&windows), &slots)
    });

    let text = settings.to_string();
    measure("Ayar dosyasını çözümleme", || {
        Settings::parse(black_box(&text))
    });
}

/// What the engine asks macOS and the applications.
fn asking(mtm: MainThreadMarker) -> Option<()> {
    let front = frontmost()?;
    measure("Öndeki uygulama", frontmost);
    measure("Ekranlar", || displays(mtm));
    let id = surfaces().first()?.id;
    measure("Tek pencerenin yeri", || surface(id));
    measure("Bütün pencerelerin yeri", surfaces);
    if access() == Access::None {
        println!("Kalan ölçümler Erişilebilirlik izni ister.");
        return Some(());
    }
    measure("Öndeki pencere, uygulamasından", || focused_window(front));
    measure("Bütün pencereler, uygulamalarından", || {
        open_windows(|_| false)
    });
    Some(())
}

fn main() -> ExitCode {
    // `cargo test --all-targets` starts this program as well, without it.
    if !std::env::args().any(|argument| argument == "--bench") {
        return ExitCode::SUCCESS;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return ExitCode::FAILURE;
    };
    println!("{:<48}{:>12}{:>12}", "µs", "ortanca", "%95");
    planning(&displays(mtm), &Settings::default());
    if asking(mtm).is_none() {
        println!("Açık pencere yok, macOS çağrıları ölçülmedi.");
    }
    ExitCode::SUCCESS
}
