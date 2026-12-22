//! The application under test.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::{fs, io};

use objc2_app_kit::NSRunningApplication;
use objc2_foundation::NSString;
use window_macos::running_apps;

use crate::{Result, pause, wait};

const ID: &str = "dev.verenars.WindowStudio";

/// Which copy of the application to test.
pub(crate) enum Origin {
    /// The program alone. macOS treats it as a part of the terminal, so it
    /// also has every permission the terminal has.
    Program(PathBuf),
    /// The package, opened by the system as if by the user. It has only the
    /// permissions it was given itself.
    Package(PathBuf),
}

impl Origin {
    fn program(&self) -> PathBuf {
        match self {
            Self::Program(program) => program.clone(),
            Self::Package(bundle) => bundle.join("Contents/MacOS/window-studio"),
        }
    }

    /// Start it. The child ends together with the application.
    fn start(&self, home: &Path) -> io::Result<Child> {
        let mut command = match self {
            Self::Program(program) => command(program, home),
            Self::Package(bundle) => {
                let mut variable = OsString::from("WINDOW_STUDIO_HOME=");
                variable.push(home);
                let mut open = Command::new("/usr/bin/open");
                open.args(["-g", "-n", "-W", "--env"]);
                open.arg(variable).arg(bundle);
                open
            }
        };
        command.stdin(Stdio::null()).spawn()
    }
}

/// The packaged copies that are running, whoever has opened them.
pub(crate) fn packages() -> Vec<i32> {
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(ID))
        .iter()
        .map(|app| app.processIdentifier())
        .collect()
}

/// Where the settings window of the user's own copy was last. macOS keeps
/// this for the package and not in the settings folder, so a test changes it.
/// Letting go of the value puts it back.
struct Remembered(Option<String>);

impl Remembered {
    const KEY: &str = "NSWindow Frame Settings";

    fn stored() -> io::Result<Option<String>> {
        let output = Command::new("/usr/bin/defaults")
            .args(["read", ID, Self::KEY])
            .output()?;
        // It fails if the window was never open.
        Ok(output.status.success().then(|| {
            let text = String::from_utf8_lossy(&output.stdout);
            text.trim_end_matches('\n').to_owned()
        }))
    }

    /// Returns whether it stayed: what the application stored last can arrive
    /// after its end.
    fn put_back(&self) -> io::Result<bool> {
        let mut defaults = Command::new("/usr/bin/defaults");
        match &self.0 {
            Some(frame) => defaults.args(["write", ID, Self::KEY, "-string", frame]),
            None => defaults.args(["delete", ID, Self::KEY]),
        };
        // There may be nothing to delete.
        defaults.stderr(Stdio::null()).status()?;
        pause(200);
        Ok(Self::stored()? == self.0)
    }
}

impl Drop for Remembered {
    fn drop(&mut self) {
        let stayed = || {
            self.put_back().unwrap_or_else(|error| {
                eprintln!("defaults: {error}");
                false
            })
        };
        if !wait(stayed) {
            eprintln!("ayarlar penceresinin yeri geri konamadı");
        }
    }
}

/// A running instance with its own settings folder.
pub(crate) struct Studio {
    child: Child,
    pid: i32,
    program: PathBuf,
    home: PathBuf,
    /// Settings that keep the windows of the user out of the test.
    ignored: String,
    /// Put back after the package has quit.
    _remembered: Option<Remembered>,
}

impl Studio {
    pub(crate) fn start(origin: &Origin, home: &Path) -> Result<Self> {
        let ignored: String = running_apps()
            .iter()
            .filter(|app| !app.id.is_empty())
            .map(|app| format!("app = {}\n", app.id))
            .collect();
        let home = home.to_owned();
        write(&home, &ignored, "")?;
        let remembered = match origin {
            Origin::Program(_) => None,
            Origin::Package(_) => Some(Remembered(Remembered::stored()?)),
        };
        let child = origin.start(&home)?;
        let mut studio = Self {
            pid: i32::try_from(child.id())?,
            child,
            program: origin.program(),
            home,
            ignored,
            _remembered: remembered,
        };
        if !wait(|| studio.run("status").is_ok()) {
            return Err("Window Studio açılmadı".into());
        }
        if matches!(origin, Origin::Package(_)) {
            // The child has only opened it.
            studio.pid = packages().pop().ok_or("açılan paket bulunamadı")?;
            if !studio.run("status")?.contains("access: all") {
                return Err("Paketin kendi Erişilebilirlik izni gerekli.".into());
            }
        }
        Ok(studio)
    }

    /// The process number, to recognize its windows.
    pub(crate) fn pid(&self) -> i32 {
        self.pid
    }

    /// Use these settings on top of the defaults.
    pub(crate) fn configure(&self, settings: &str) -> Result<()> {
        write(&self.home, &self.ignored, settings)?;
        self.run("reload")?;
        Ok(())
    }

    /// The settings file as it is now.
    pub(crate) fn settings(&self) -> Result<String> {
        Ok(fs::read_to_string(self.home.join("settings.conf"))?)
    }

    /// Run one command through the command line.
    pub(crate) fn run(&self, line: &str) -> Result<String> {
        let output = command(&self.program, &self.home)
            .args(line.split(' '))
            .output()?;
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
        if output.status.success() {
            Ok(text(&output.stdout))
        } else {
            Err(text(&output.stderr).into())
        }
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        // It has quit already unless the test ended early.
        if wait(|| matches!(self.child.try_wait(), Ok(Some(_)))) {
            return;
        }
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(self.pid) {
            app.forceTerminate();
        }
        end(&mut self.child);
    }
}

/// End a program that does not end by itself.
pub(crate) fn end(child: &mut Child) {
    if let Err(error) = child.kill().and_then(|()| child.wait()) {
        eprintln!("süreç {} kapatılamadı: {error}", child.id());
    }
}

fn command(program: &Path, home: &Path) -> Command {
    let mut command = Command::new(program);
    command.env("WINDOW_STUDIO_HOME", home);
    command
}

fn write(home: &Path, ignored: &str, settings: &str) -> Result<()> {
    let text = format!("[general]\nlanguage = en\nbeep = no\n{settings}\n[ignored]\n{ignored}");
    Ok(fs::write(home.join("settings.conf"), text)?)
}
