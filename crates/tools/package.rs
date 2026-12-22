//! `cargo pack-studio` builds with an ad hoc signature in dist/adhoc/.
//! `cargo pack-studio --development [--install]` opts in to local signing
//! in dist/. Only this mode can install an application.
#![forbid(unsafe_code)]

use std::ffi::{OsStr, OsString};
use std::io::{self, ErrorKind};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

const APP: &str = "Window Studio.app";
const ID: &str = "dev.verenars.WindowStudio";
const EXECUTABLE: &str = "window-studio";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Development,
    Install,
    AdHoc,
}

impl Mode {
    fn parse(args: &[OsString], ci: bool) -> io::Result<Self> {
        match args {
            [] => Ok(Self::AdHoc),
            [flag] if flag == "--ad-hoc" => Ok(Self::AdHoc),
            [flag] if !ci && flag == "--development" => Ok(Self::Development),
            [mode, flag] if !ci && mode == "--development" && flag == "--install" => {
                Ok(Self::Install)
            }
            _ if ci => Err(io::Error::other(
                "CI için yalnızca cargo pack-studio [--ad-hoc] kullanılabilir.",
            )),
            _ => Err(io::Error::other(
                "Kullanım: cargo pack-studio [--ad-hoc | --development [--install]]",
            )),
        }
    }

    // Never silently fall back to an ad hoc signature for a development build.
    fn identity(self, configured: Option<OsString>) -> io::Result<OsString> {
        if self == Self::AdHoc {
            return Ok("-".into());
        }
        let Some(identity) = configured else {
            return Ok("Apple Development:".into());
        };
        match identity.to_str().map(str::trim) {
            None | Some("" | "-") => Err(io::Error::other("Apple Development kimliği gerekli.")),
            Some(_) => Ok(identity),
        }
    }
}

fn run(command: &mut Command) -> io::Result<()> {
    let status = command.status()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "{command:?} başarısız oldu ({status})"
        )));
    }
    Ok(())
}

fn verify(bundle: &Path) -> io::Result<()> {
    run(Command::new("/usr/bin/codesign")
        .args([
            "--verify",
            "--strict",
            "-R",
            &format!("=identifier \"{ID}\""),
        ])
        .arg(bundle))
}

// Copy only the data fork. Finder metadata on removable disks can break signing.
fn copy_data(from: &Path, to: &Path, mode: u32) -> io::Result<()> {
    let mut input = fs::File::open(from)?;
    let mut output = fs::File::create_new(to)?;
    io::copy(&mut input, &mut output)?;
    output.set_permissions(fs::Permissions::from_mode(mode))
}

fn assemble(executable: &Path, bundle: &Path, identity: &OsStr) -> io::Result<()> {
    let contents = bundle.join("Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::create_dir(contents.join("Resources"))?;
    copy_data(
        Path::new("assets/Info.plist"),
        &contents.join("Info.plist"),
        0o644,
    )?;
    copy_data(
        Path::new("assets/WindowStudio.icns"),
        &contents.join("Resources/WindowStudio.icns"),
        0o644,
    )?;
    copy_data(executable, &contents.join("MacOS").join(EXECUTABLE), 0o755)?;
    // Avoid printing a local identity in the command line on failure.
    let status = Command::new("/usr/bin/codesign")
        .args(["--force", "--sign"])
        .arg(identity)
        .args([
            "--options",
            "runtime",
            "--identifier",
            ID,
            "--timestamp=none",
        ])
        .arg(bundle)
        .status()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "İmzalama başarısız oldu ({status})"
        )));
    }
    verify(bundle)
}

fn is_directory(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(io::Error::other(format!(
            "Dizin bekleniyor. {}",
            path.display()
        ))),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

// Stage on the same filesystem. The old executable is never patched in place.
// An existing destination must be a verified Window Studio app.
fn publish(parent: &Path, executable: &Path, identity: &OsStr) -> io::Result<()> {
    if !is_directory(parent)? {
        fs::create_dir(parent)?;
    }
    let destination = parent.join(APP);
    let replacing = is_directory(&destination)?;
    if replacing {
        verify(&destination)?;
    }

    let staging = parent.join(format!(".window-studio-build-{}", std::process::id()));
    fs::create_dir(&staging)?;
    let next = staging.join(APP);
    let previous = staging.join("previous.app");
    let result = (|| {
        assemble(executable, &next, identity)?;
        if replacing {
            fs::rename(&destination, &previous)?;
        }
        if let Err(error) = fs::rename(&next, &destination) {
            if replacing {
                fs::rename(&previous, &destination).map_err(|rollback| {
                    io::Error::other(format!(
                        "{error}. Eski sürüm {} konumunda kaldı ({rollback}).",
                        previous.display()
                    ))
                })?;
            }
            return Err(error);
        }
        println!("İmzası doğrulanan paket hazır. {}", destination.display());
        Ok(())
    })();
    // If rollback failed the previous app must survive for manual recovery.
    if result.is_ok() || !previous.try_exists()? {
        fs::remove_dir_all(&staging)?;
    }
    result
}

/// Refuse to sign a stale manifest, even if it is valid XML.
fn check_manifest(plist: &Path) -> io::Result<()> {
    for (key, expected) in [
        ("CFBundleIdentifier", ID),
        ("CFBundleExecutable", EXECUTABLE),
        ("CFBundleVersion", env!("CARGO_PKG_VERSION")),
        ("CFBundleShortVersionString", env!("CARGO_PKG_VERSION")),
        ("LSMinimumSystemVersion", "26.0"),
    ] {
        let result = Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw"])
            .arg(plist)
            .output()?;
        if !result.status.success() || String::from_utf8_lossy(&result.stdout).trim() != expected {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                format!("Info.plist içinde {key} için {expected} bekleniyor."),
            ));
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))?;
    let args: Vec<_> = env::args_os().skip(1).collect();
    let ci = env::var_os("CI").is_some() || env::var_os("GITHUB_ACTIONS").is_some();
    let mode = Mode::parse(&args, ci)?;
    let identity = mode.identity(env::var_os("CODE_SIGN_IDENTITY"))?;
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err(io::Error::other("Apple Silicon üzerinde derleyin."));
    }
    let target =
        env::var_os("CARGO_TARGET_DIR").map_or_else(|| PathBuf::from("target"), PathBuf::from);
    check_manifest(Path::new("assets/Info.plist"))?;
    run(Command::new("cargo")
        .args([
            "build",
            "--release",
            "--locked",
            "--package",
            EXECUTABLE,
            "--bin",
            EXECUTABLE,
        ])
        .env("CARGO_TARGET_DIR", &target)
        .env_remove("CODE_SIGN_IDENTITY")
        .env("MACOSX_DEPLOYMENT_TARGET", "26.0"))?;
    let executable = target.join("release").join(EXECUTABLE);
    run(Command::new("/usr/bin/lipo")
        .arg(&executable)
        .args(["-verify_arch", "arm64"]))?;
    let dist = Path::new("dist");
    if mode == Mode::AdHoc {
        // Check the outer directory too, before creating the isolated subdirectory.
        if !is_directory(dist)? {
            fs::create_dir(dist)?;
        }
        return publish(&dist.join("adhoc"), &executable, &identity);
    }
    publish(dist, &executable, &identity)?;
    if mode == Mode::Install {
        publish(Path::new("/Applications"), &executable, &identity)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_ad_hoc_ignore_signing_identity() -> io::Result<()> {
        for ci in [false, true] {
            for args in [&[][..], &["--ad-hoc".into()]] {
                let mode = Mode::parse(args, ci)?;
                assert_eq!(mode, Mode::AdHoc);
                assert_eq!(mode.identity(None)?, "-");
                assert_eq!(mode.identity(Some("certificate".into()))?, "-");
            }
        }
        Ok(())
    }

    #[test]
    fn development_is_local_only_and_install_requires_explicit_development() {
        assert!(Mode::parse(&["--development".into()], true).is_err());
        assert!(Mode::parse(&["--development".into(), "--install".into()], true).is_err());
        for ci in [false, true] {
            assert!(Mode::parse(&["--install".into()], ci).is_err());
            assert!(Mode::parse(&["--install".into(), "--ad-hoc".into()], ci).is_err());
            assert!(Mode::parse(&["--ad-hoc".into(), "--install".into()], ci).is_err());
            assert!(Mode::parse(&["--development".into(), "--ad-hoc".into()], ci).is_err());
        }
    }

    #[test]
    fn development_and_install_always_require_an_identity() -> io::Result<()> {
        assert_eq!(
            Mode::parse(&["--development".into()], false)?,
            Mode::Development
        );
        assert_eq!(
            Mode::parse(&["--development".into(), "--install".into()], false)?,
            Mode::Install
        );
        for mode in [Mode::Development, Mode::Install] {
            assert_eq!(mode.identity(None)?, "Apple Development:");
            assert_eq!(mode.identity(Some("certificate".into()))?, "certificate");
            for invalid in ["", "  ", "-", " - "] {
                assert!(mode.identity(Some(invalid.into())).is_err());
            }
        }
        Ok(())
    }

    #[test]
    fn app_manifest_matches_workspace_release() -> io::Result<()> {
        check_manifest(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/Info.plist")
                .as_path(),
        )
    }

    #[test]
    fn refuses_to_follow_an_existing_link_or_overwrite_a_file() -> io::Result<()> {
        let dir = env::temp_dir().join(format!("ws-package-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let original = dir.join("original");
        let link = dir.join("link");
        fs::write(&original, b"old")?;
        std::os::unix::fs::symlink(&dir, &link)?;
        assert!(is_directory(&link).is_err());
        assert!(is_directory(&original).is_err());
        assert!(copy_data(&original, &original, 0o644).is_err());
        assert_eq!(fs::read(&original)?, b"old");
        fs::remove_dir_all(dir)
    }
}
