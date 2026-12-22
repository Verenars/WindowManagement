//! Windows that exist only for the test.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use window_core::Rect;
use window_macos::{surface, surfaces};

use crate::studio::end;
use crate::{Result, is_front, wait};

/// The identifier of the bundled test application.
pub(crate) const ID: &str = "dev.verenars.WindowStudio.Fixture";

/// What kind of application owns the test windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    /// It has a Dock icon and comes to the front.
    Application,
    /// It has no Dock icon and comes to the front.
    Agent,
    /// Its windows appear without taking the keyboard.
    Background,
}

/// A program with test windows.
pub(crate) struct Fixture {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    pub(crate) pid: i32,
    /// Window numbers in the order they were opened.
    pub(crate) ids: Vec<u32>,
}

impl Fixture {
    /// Open windows described as `X,Y,W,H[,min=WxH][,cell=WxH][,fixed]`.
    pub(crate) fn open(program: &Path, style: Style, windows: &[&str]) -> Result<Self> {
        let flag = match style {
            Style::Application => None,
            Style::Agent => Some("--agent"),
            Style::Background => Some("--background"),
        };
        let mut child = Command::new(program)
            .args(flag)
            .args(windows)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // AppKit complains about bundles in temporary folders.
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().ok_or("giriş yok")?;
        let mut output = BufReader::new(child.stdout.take().ok_or("çıkış yok")?);
        let line = read(&mut output)?;
        let mut numbers = line
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|part| part.parse::<u32>().ok());
        let pid = numbers.next().ok_or("süreç numarası yok")?;
        let fixture = Self {
            child,
            input,
            output,
            pid: i32::try_from(pid)?,
            ids: numbers.collect(),
        };
        fixture.appear()?;
        // It would take the keyboard back from whatever the test opens next.
        if style != Style::Background && !wait(|| is_front(fixture.pid)) {
            return Err("test uygulaması öne gelmedi".into());
        }
        Ok(fixture)
    }

    /// Wait until every window is on the screen.
    fn appear(&self) -> Result<()> {
        let seen = wait(|| {
            let shown = surfaces();
            self.ids
                .iter()
                .all(|id| shown.iter().any(|surface| surface.id == *id))
        });
        if seen {
            Ok(())
        } else {
            Err("test penceresi görünmedi".into())
        }
    }

    /// The frame as the window server draws it.
    pub(crate) fn frame(&self, window: usize) -> Option<Rect> {
        surface(*self.ids.get(window)?).map(|surface| surface.frame)
    }

    /// Open another window.
    pub(crate) fn add(&mut self, window: &str) -> Result<()> {
        let number = self.ask(&format!("open {window}"))?;
        self.ids.push(number.trim().parse()?);
        self.appear()
    }

    /// Close a window.
    pub(crate) fn close(&mut self, window: usize) -> Result<()> {
        let number = self.ids.remove(window);
        self.ask(&format!("close {number}"))?;
        Ok(())
    }

    fn ask(&mut self, line: &str) -> Result<String> {
        writeln!(self.input, "{line}")?;
        read(&mut self.output)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        end(&mut self.child);
    }
}

fn read(output: &mut BufReader<ChildStdout>) -> Result<String> {
    let mut line = String::new();
    if output.read_line(&mut line)? == 0 {
        return Err("test pencereleri kapandı".into());
    }
    Ok(line)
}

/// Wrap the program in a bundle, because rules and layouts recognize an
/// application by its identifier.
pub(crate) fn bundle(program: &Path, home: &Path) -> Result<PathBuf> {
    let contents = home.join("Test Windows.app/Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::write(
        contents.join("Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "https://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>ws-fixture</string>
<key>CFBundleIdentifier</key><string>{ID}</string>
<key>CFBundleName</key><string>Test Windows</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
"#
        ),
    )?;
    let copy = contents.join("MacOS/ws-fixture");
    fs::copy(program, &copy)?;
    Ok(copy)
}
