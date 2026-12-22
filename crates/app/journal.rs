//! What went wrong in the background, written down for bug reports.
//!
//! The file appears with the first problem. Problems the user can do something
//! about are shown on the screen instead. Applications are named by their
//! bundle identifier; window titles do not belong here.

use std::fmt::Display;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use window_macos::time_stamp;

/// The journal starts over when it has grown to this many bytes.
const LIMIT: u64 = 64 * 1024;

static FILE: OnceLock<PathBuf> = OnceLock::new();

/// Keep the journal in this file from now on, and write down panics, too.
pub(crate) fn open(path: PathBuf) {
    FILE.get_or_init(|| path);
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        usual(panic);
        note(panic);
    }));
}

/// Write down a problem.
pub(crate) fn note(problem: impl Display) {
    let line = format!("{}  {problem}\n", time_stamp());
    eprint!("{line}");
    if let Some(path) = FILE.get()
        && let Err(error) = append(path, &line)
    {
        // There is no other place left to mention it.
        eprintln!("{}: {error}", path.display());
    }
}

fn append(path: &Path, line: &str) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)?;
    if file.metadata()?.len() > LIMIT {
        file.set_len(0)?;
    }
    file.write_all(line.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_long_journal_starts_over() {
        let name = format!("window-studio-journal-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        append(&path, "first\n").unwrap();
        append(&path, "second\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "first\nsecond\n");
        fs::write(&path, vec![b'x'; 70_000]).unwrap();
        append(&path, "third\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "third\n");
        fs::remove_file(&path).unwrap();
    }
}
