//! Live test with `cargo live-studio [--package] [NAME …]`.
//!
//! Starts the real application with settings of its own, opens plain test
//! windows, and checks where commands, keys and drags put them. The running
//! applications are on the ignore list of the tested instance, so their
//! windows stay where they are.
//!
//! With `--package` it tests the signed package the way a user has it: opened
//! by the system, with no permission but its own.
//!
//! The terminal needs the Accessibility permission. Leave the mouse and the
//! keyboard alone for about a minute.
#![deny(unsafe_code)]

mod dragging;
mod fixture;
mod input;
mod placing;
mod settings;
mod studio;
mod taps;
mod tiling;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use fixture::{Fixture, Style};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEventMask, NSRunningApplication};
use objc2_foundation::NSDefaultRunLoopMode;
use studio::{Origin, Studio, packages};
use window_core::{Display, Rect};
use window_macos::{Access, access, displays, pointer_location, warp_pointer};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// What every scenario works with.
struct Bench {
    studio: Studio,
    displays: Vec<Display>,
    /// The test windows as a program without and with a bundle.
    plain: PathBuf,
    bundled: PathBuf,
    passed: usize,
    failed: Vec<String>,
}

impl Bench {
    /// The display that the scenarios use.
    fn area(&self) -> Rect {
        self.displays[self.displays.len() - 1].visible
    }

    fn windows(&self, windows: &[&str]) -> Result<Fixture> {
        Fixture::open(&self.plain, Style::Background, windows)
    }

    /// Test windows that take the keyboard, from an application with an
    /// identifier.
    fn application(&self, windows: &[&str]) -> Result<Fixture> {
        Fixture::open(&self.bundled, Style::Application, windows)
    }

    /// The same application, but without a Dock icon.
    fn agent(&self, windows: &[&str]) -> Result<Fixture> {
        Fixture::open(&self.bundled, Style::Agent, windows)
    }

    fn check(&mut self, what: &str, result: std::result::Result<(), String>) {
        match result {
            Ok(()) => self.passed += 1,
            Err(problem) => {
                println!("  ✗ {what}: {problem}");
                self.failed.push(what.to_owned());
                PATIENCE.store(IMPATIENT, Ordering::Relaxed);
            }
        }
    }

    /// Wait until a window has the expected frame.
    fn expect(&mut self, what: &str, fixture: &Fixture, window: usize, expected: Rect) {
        let seen = wait(|| {
            fixture
                .frame(window)
                .is_some_and(|frame| near(frame, expected))
        });
        let actual = fixture.frame(window);
        self.check(
            what,
            if seen {
                Ok(())
            } else {
                Err(format!("{} yerine {}", show(Some(expected)), show(actual)))
            },
        );
    }

    /// Wait until the settings file has some text, or no longer has it.
    fn saved(&mut self, what: &str, text: &str, expected: bool) {
        let done = wait(|| {
            self.studio
                .settings()
                .is_ok_and(|file| file.contains(text) == expected)
        });
        self.check(
            what,
            match (done, expected) {
                (true, _) => Ok(()),
                (false, true) => Err(format!("dosyada “{text}” yok")),
                (false, false) => Err(format!("dosyada hâlâ “{text}” var")),
            },
        );
    }

    /// Run a command and note when it is refused.
    fn run(&mut self, line: &str) -> String {
        match self.studio.run(line) {
            Ok(text) => text,
            Err(error) => {
                self.check(line, Err(error.to_string()));
                String::new()
            }
        }
    }
}

fn show(frame: Option<Rect>) -> String {
    frame.map_or_else(
        || "yok".to_owned(),
        |r| format!("{},{} {}×{}", r.x, r.y, r.w, r.h),
    )
}

/// AppKit shortens some windows by a point.
fn near(a: Rect, b: Rect) -> bool {
    [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h]
        .iter()
        .all(|difference| difference.abs() <= 1.5)
}

/// How many milliseconds to wait for something. Once a scenario has failed, its
/// other checks only tell more about the problem and take less time.
static PATIENCE: AtomicU64 = AtomicU64::new(PATIENT);
const PATIENT: u64 = 1000;
const IMPATIENT: u64 = 250;

/// Wait up to a second for something to become true.
fn wait(mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    let patience = Duration::from_millis(PATIENCE.load(Ordering::Relaxed));
    while !done() {
        if start.elapsed() > patience {
            return false;
        }
        thread::sleep(Duration::from_millis(2));
    }
    true
}

/// Whether an application receives the keyboard.
///
/// The frontmost application of the workspace only changes while a run loop
/// runs, and this program has none.
fn is_front(pid: i32) -> bool {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
        .is_some_and(|app| app.isActive())
}

fn pause(milliseconds: u64) {
    thread::sleep(Duration::from_millis(milliseconds));
}

/// The displays as they are now. AppKit learns about changes from events, and
/// this program has no event loop that would handle them.
#[expect(unsafe_code, reason = "the mode is an exported constant")]
fn current_displays(mtm: MainThreadMarker) -> Vec<Display> {
    // SAFETY: The constant exists on every supported system.
    let mode = unsafe { NSDefaultRunLoopMode };
    let app = NSApplication::sharedApplication(mtm);
    while let Some(event) =
        app.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, None, mode, true)
    {
        app.sendEvent(&event);
    }
    let displays = displays(mtm);
    (0..)
        .map_while(|index| displays.get(index).copied())
        .collect()
}

type Scenario = (&'static str, &'static str, fn(&mut Bench) -> Result<()>);

const SCENARIOS: &[Scenario] = &[
    ("places", "Bütün yerleşimler", placing::places),
    ("sizes", "Boyut ve konum", placing::sizes),
    ("repeat", "Yineleme, geri alma, eski hâl", placing::repeat),
    ("displays", "Ekranlar arasında", placing::displays),
    ("stubborn", "Boyutu sınırlı pencereler", placing::stubborn),
    ("arrange", "Birden çok pencereyi dizme", tiling::arrange),
    ("focus", "Odak ve yer değiştirme", tiling::focus),
    ("layouts", "Düzen kaydetme ve uygulama", tiling::layouts),
    ("rules", "Uygulama kuralları ve yok sayma", tiling::rules),
    ("automatic", "Otomatik döşeme", tiling::automatic),
    ("retraced", "Otomatik döşemede geri alma", tiling::retraced),
    (
        "arrivals",
        "Döşenen ekrana gelen pencereler",
        tiling::arrivals,
    ),
    ("keys", "Klavye kısayolları", placing::keys),
    ("listener", "Fare dinleyicisi", dragging::listener),
    ("edges", "Kenarlara sürükleme", dragging::edges),
    ("cancel", "Bırakma, vazgeçme, eski boyut", dragging::cancel),
    ("zones", "Bölgelere sürükleme", dragging::zones),
    (
        "anywhere",
        "Tuşla taşıma ve boyutlandırma",
        dragging::anywhere,
    ),
    ("linked", "Komşu pencereyle boyutlandırma", dragging::linked),
    ("tiles", "Döşenen pencereleri sürükleme", dragging::tiles),
    ("settings", "Ayarlar penceresi", settings::settings),
    ("drawing", "Bölge çizme", settings::drawing),
    ("own", "Kendi penceresini yerleştirme", settings::own),
];

/// Asks for the test of the signed package.
const PACKAGE: &str = "--package";

/// Bring the application up to date. `cargo run` builds nothing but this
/// program, so an older application or none at all would be tested.
fn build(origin: &Origin, programs: &Path) -> Result<()> {
    let (Some(cargo), Some(target)) = (env::var_os("CARGO"), programs.parent()) else {
        // Started without Cargo: the programs beside this one belong to it.
        return Ok(());
    };
    let mut command = Command::new(cargo);
    match origin {
        Origin::Program(_) => {
            command.args(["build", "--locked", "--quiet", "-p", "window-studio"]);
            command.arg("--target-dir").arg(target);
            if !cfg!(debug_assertions) {
                command.arg("--release");
            }
        }
        // An ad hoc signature has no permission that lasts.
        Origin::Package(_) => {
            command.args(["run", "--locked", "--quiet", "-p", "window-tools"]);
            command.args(["--bin", "ws-package", "--", "--development"]);
        }
    }
    if command.status()?.success() {
        Ok(())
    } else {
        Err("uygulama derlenemedi".into())
    }
}

fn run() -> Result<bool> {
    let (flags, wanted): (Vec<String>, Vec<String>) =
        env::args().skip(1).partition(|word| word == PACKAGE);
    if let Some(name) = wanted
        .iter()
        .find(|name| SCENARIOS.iter().all(|(known, ..)| known != name))
    {
        let names: Vec<_> = SCENARIOS.iter().map(|(name, ..)| *name).collect();
        return Err(format!("{name} yok. Bilinenler: {}", names.join(" ")).into());
    }
    let mtm = MainThreadMarker::new().ok_or("ana iş parçacığı gerekli")?;
    if access() != Access::All {
        return Err("Terminal için Erişilebilirlik izni gerekli.".into());
    }
    if !packages().is_empty() {
        // Both copies would answer the same keys and drags.
        return Err("Window Studio açık. Canlı testten önce menüsünden kapatın.".into());
    }
    let programs = env::current_exe()?;
    let programs = programs.parent().ok_or("klasör bulunamadı")?;
    let origin = if flags.is_empty() {
        Origin::Program(programs.join("window-studio"))
    } else {
        let project = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        Origin::Package(Path::new(project).join("dist/Window Studio.app"))
    };
    build(&origin, programs)?;
    let home = env::temp_dir().join(format!("window-studio-live-{}", std::process::id()));
    fs::create_dir(&home)?;
    let plain = programs.join("ws-fixture");
    let pointer = pointer_location();
    let result = (|| {
        let mut bench = Bench {
            studio: Studio::start(&origin, &home)?,
            displays: Vec::new(),
            bundled: fixture::bundle(&plain, &home)?,
            plain,
            passed: 0,
            failed: Vec::new(),
        };
        for (name, title, scenario) in SCENARIOS {
            if !wanted.is_empty() && !wanted.iter().any(|wanted| wanted == name) {
                continue;
            }
            let (passed, failed, start) = (bench.passed, bench.failed.len(), Instant::now());
            PATIENCE.store(PATIENT, Ordering::Relaxed);
            // The Dock may have moved to the display where a drag has ended.
            bench.displays = current_displays(mtm);
            bench.studio.configure("")?;
            if let Err(error) = scenario(&mut bench) {
                bench.check(title, Err(error.to_string()));
            }
            println!(
                "{} {title}: {}/{} ({} ms)",
                if bench.failed.len() == failed {
                    "✓"
                } else {
                    "✗"
                },
                bench.passed - passed,
                bench.passed - passed + bench.failed.len() - failed,
                start.elapsed().as_millis()
            );
        }
        bench.studio.run("quit")?;
        println!("\n{} geçti, {} kaldı", bench.passed, bench.failed.len());
        Ok(bench.failed.is_empty())
    })();
    warp_pointer(pointer);
    fs::remove_dir_all(&home)?;
    result
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
