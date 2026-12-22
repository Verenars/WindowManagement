//! The settings file and the folder it lives in.

use std::cell::Cell;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::string::FromUtf8Error;
use std::time::SystemTime;

use thiserror::Error;
use window_core::{Language, MAX_FILE, Problem, Settings, Text};

use crate::journal;

/// Points to another folder. Used by the tests, which must never touch the
/// settings of the person running them.
const HOME_VARIABLE: &str = "WINDOW_STUDIO_HOME";

/// Why a settings file could not be used.
#[derive(Debug, Error)]
pub(crate) enum StoreError {
    /// The system reported a problem.
    #[error("{0}")]
    Io(#[from] io::Error),
    /// The file is larger than any settings file can be.
    #[error("the file is too large")]
    TooLarge,
    /// The file does not contain text.
    #[error("the file is not a text file: {0}")]
    NotText(#[from] FromUtf8Error),
    /// The file has no settings of this application.
    #[error("the file is not a Window Studio settings file")]
    Foreign,
}

impl StoreError {
    /// The explanation for the user.
    pub(crate) fn text(&self, language: Language) -> String {
        let known = match self {
            Self::Io(error) => match error.kind() {
                ErrorKind::NotFound => Text::new("Dosya bulunamadı.", "The file was not found."),
                ErrorKind::PermissionDenied => Text::new(
                    "Dosyaya erişim izni yok.",
                    "There is no permission to use the file.",
                ),
                ErrorKind::StorageFull => Text::new("Diskte yer kalmadı.", "The disk is full."),
                ErrorKind::ReadOnlyFilesystem => {
                    Text::new("Disk yazmaya kapalı.", "The disk is read-only.")
                }
                _ => return error.to_string(),
            },
            Self::TooLarge => Text::new("Dosya çok büyük.", "The file is too large."),
            Self::NotText(_) => Text::new(
                "Dosya bir metin dosyası değil.",
                "The file is not a text file.",
            ),
            Self::Foreign => Text::new(
                "Dosya bir Window Studio ayar dosyası değil.",
                "The file is not a Window Studio settings file.",
            ),
        };
        known.get(language).to_owned()
    }
}

/// One state of a file: when it was written, its length and its number.
type Stamp = (SystemTime, u64, u64);

/// What a settings file says.
#[derive(Debug, PartialEq)]
pub(crate) struct Loaded {
    /// The settings.
    pub(crate) settings: Settings,
    /// Lines that this version does not understand.
    pub(crate) problems: Vec<Problem>,
}

/// The folder with everything the application keeps on disk.
#[derive(Debug)]
pub(crate) struct Store {
    folder: PathBuf,
    journal: PathBuf,
    /// The settings file as it was last read or written here.
    known: Cell<Option<Stamp>>,
    /// The file has lines that would be lost, and nobody has a copy.
    unsaved: Cell<bool>,
}

impl Store {
    /// Use the folder of the current user.
    pub(crate) fn locate() -> Option<Self> {
        if let Some(folder) = std::env::var_os(HOME_VARIABLE).filter(|path| !path.is_empty()) {
            let folder = PathBuf::from(folder);
            let journal = folder.join("window-studio.log");
            return Some(Self::new(folder, journal));
        }
        let home = std::env::home_dir().filter(|home| home.is_absolute())?;
        Some(Self::new(
            home.join("Library/Application Support/Window Studio"),
            home.join("Library/Logs/Window Studio.log"),
        ))
    }

    fn new(folder: PathBuf, journal: PathBuf) -> Self {
        Self {
            folder,
            journal,
            known: Cell::new(None),
            unsaved: Cell::new(false),
        }
    }

    /// Where problems are written down.
    pub(crate) fn journal(&self) -> PathBuf {
        self.journal.clone()
    }

    /// Create the folder. Nobody else may look into it.
    pub(crate) fn prepare(&self) -> io::Result<()> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.folder)
    }

    /// Where the running application takes commands.
    pub(crate) fn socket(&self) -> PathBuf {
        self.folder.join("control.sock")
    }

    /// The settings file.
    pub(crate) fn file(&self) -> PathBuf {
        self.folder.join("settings.conf")
    }

    /// Copies of settings that were replaced.
    fn backup_file(&self) -> PathBuf {
        self.folder.join("settings.previous.conf")
    }

    /// Read the settings, or `None` on the first launch.
    pub(crate) fn read(&self) -> Result<Option<Loaded>, StoreError> {
        match read(&self.file()) {
            Err(StoreError::Io(error)) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
            Ok(text) => {
                let (settings, problems) = Settings::parse(&text);
                Ok(Some(Loaded { settings, problems }))
            }
        }
    }

    /// Read the settings to use them.
    ///
    /// A file with lines this version does not understand is copied first,
    /// because saving will drop them.
    pub(crate) fn load(&self) -> Result<Option<Loaded>, StoreError> {
        self.known.set(self.stamp());
        let result = self.read();
        let clean = match &result {
            Ok(Some(loaded)) => loaded.problems.is_empty(),
            Ok(None) => true,
            Err(_) => false,
        };
        if !clean {
            // `save` tries again, and stops if there still is no copy.
            self.unsaved.set(self.keep_copy().is_err());
        }
        result
    }

    /// Whether something else has written the file since.
    pub(crate) fn has_changed(&self) -> bool {
        let now = self.stamp();
        now.is_some() && now != self.known.get()
    }

    fn stamp(&self) -> Option<Stamp> {
        let meta = fs::metadata(self.file()).ok()?;
        Some((meta.modified().ok()?, meta.len(), meta.ino()))
    }

    /// Write the settings. The old file stays in place until the new one is
    /// complete.
    pub(crate) fn save(&self, settings: &Settings) -> io::Result<()> {
        // It may have been edited by hand in the meantime.
        if self.unsaved.get() || self.has_changed() {
            self.keep_copy()?;
            self.unsaved.set(false);
        }
        write(&self.file(), &settings.to_string())?;
        self.known.set(self.stamp());
        Ok(())
    }

    /// Keep the current file under another name before it is replaced.
    pub(crate) fn keep_copy(&self) -> io::Result<()> {
        match fs::copy(self.file(), self.backup_file()) {
            // Without a file there is nothing to keep.
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            result => result.map(drop),
        }
    }

    /// Read a file the user picked.
    pub(crate) fn import(path: &Path) -> Result<Settings, StoreError> {
        let text = read(path)?;
        let (settings, problems) = Settings::parse(&text);
        let lines = text.lines().filter(|line| line.contains('=')).count();
        // A few unknown lines may come from another version. Mostly unknown
        // lines mean that this is some other file.
        if lines == 0 || problems.len() * 2 > lines {
            return Err(StoreError::Foreign);
        }
        Ok(settings)
    }

    /// Write a copy for the user.
    pub(crate) fn export(path: &Path, settings: &Settings) -> io::Result<()> {
        write(path, &settings.to_string())
    }
}

fn read(path: &Path) -> Result<String, StoreError> {
    let limit = MAX_FILE as u64;
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_FILE {
        return Err(StoreError::TooLarge);
    }
    Ok(String::from_utf8(bytes)?)
}

/// Remove a file that may be missing.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn write(path: &Path, text: &str) -> io::Result<()> {
    let folder = path.parent().ok_or(ErrorKind::InvalidInput)?;
    let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
    let mut draft = std::ffi::OsString::from(".");
    draft.push(name);
    draft.push(format!(".{}", std::process::id()));
    let draft = folder.join(draft);
    let result = (|| {
        // A leftover of a crashed run with the same process number is ours.
        remove(&draft)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&draft)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&draft, path)
    })();
    if result.is_err()
        && let Err(error) = remove(&draft)
    {
        journal::note(format_args!("{}: {error}", draft.display()));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Folder(Store);

    impl Folder {
        fn new() -> io::Result<Self> {
            static COUNT: AtomicU32 = AtomicU32::new(0);
            let number = COUNT.fetch_add(1, Ordering::Relaxed);
            let folder = std::env::temp_dir().join(format!(
                "window-studio-test-{}-{number}",
                std::process::id()
            ));
            let journal = folder.join("window-studio.log");
            let store = Store::new(folder, journal);
            store.prepare()?;
            Ok(Self(store))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            if let Err(error) = fs::remove_dir_all(&self.0.folder) {
                eprintln!("{}: {error}", self.0.folder.display());
            }
        }
    }

    fn settings(store: &Store) -> Result<Option<Settings>, StoreError> {
        Ok(store.load()?.map(|loaded| loaded.settings))
    }

    #[test]
    fn settings_survive_a_round_trip_and_stay_private() -> Result<(), StoreError> {
        let folder = Folder::new()?;
        let store = &folder.0;
        assert!(store.load()?.is_none());
        let mut mine = Settings {
            grid_columns: 7,
            ..Settings::default()
        };
        store.save(&mine)?;
        assert_eq!(settings(store)?.as_ref(), Some(&mine));
        mine.grid_columns = 9;
        store.save(&mine)?;
        assert_eq!(settings(store)?.as_ref(), Some(&mine));
        let mode = |path: &Path| fs::metadata(path).map(|meta| meta.permissions().mode() & 0o777);
        assert_eq!(mode(&store.file())?, 0o600);
        assert_eq!(mode(&store.folder)?, 0o700);
        // No drafts are left behind.
        assert_eq!(fs::read_dir(&store.folder)?.count(), 1);
        Ok(())
    }

    #[test]
    fn lines_from_another_version_are_kept_in_a_copy() -> Result<(), StoreError> {
        let folder = Folder::new()?;
        let store = &folder.0;
        let text = "[general]\nfuture = 1\n";
        fs::write(store.file(), text)?;
        assert_eq!(
            store.load()?,
            Some(Loaded {
                settings: Settings::default(),
                problems: vec![Problem { line: 2 }],
            })
        );
        assert_eq!(fs::read_to_string(store.backup_file())?, text);
        Ok(())
    }

    #[test]
    fn edits_by_hand_are_noticed_and_never_lost() -> Result<(), StoreError> {
        let folder = Folder::new()?;
        let store = &folder.0;
        assert!(!store.has_changed());
        store.save(&Settings::default())?;
        assert!(!store.has_changed());
        let text = "# by hand\n[placement]\ngrid-rows = 5\n";
        fs::write(store.file(), text)?;
        assert!(store.has_changed());
        assert_eq!(settings(store)?.map(|settings| settings.grid_rows), Some(5));
        assert!(!store.has_changed());
        assert!(!store.backup_file().exists());
        // Saving over an edit that was not read yet keeps a copy of it.
        fs::write(store.file(), format!("{text}\n"))?;
        store.save(&Settings::default())?;
        assert_eq!(
            fs::read_to_string(store.backup_file())?,
            format!("{text}\n")
        );
        assert!(!store.has_changed());
        Ok(())
    }

    #[test]
    fn nothing_is_replaced_without_a_copy() -> Result<(), StoreError> {
        let folder = Folder::new()?;
        let store = &folder.0;
        let text = "[general]\nfuture = 1\n";
        fs::write(store.file(), text)?;
        // Something is in the way of the copy.
        fs::create_dir(store.backup_file())?;
        assert!(store.load()?.is_some());
        assert!(store.save(&Settings::default()).is_err());
        assert_eq!(fs::read_to_string(store.file())?, text);
        fs::remove_dir(store.backup_file())?;
        store.save(&Settings::default())?;
        assert_eq!(fs::read_to_string(store.backup_file())?, text);
        Ok(())
    }

    #[test]
    fn unreadable_files_are_reported_and_copied() -> Result<(), StoreError> {
        let folder = Folder::new()?;
        let store = &folder.0;
        fs::write(store.file(), [0xff, 0xfe, 0x00])?;
        assert!(matches!(store.load(), Err(StoreError::NotText(_))));
        assert!(store.backup_file().exists());
        fs::write(store.file(), "#".repeat(MAX_FILE + 1))?;
        assert!(matches!(store.load(), Err(StoreError::TooLarge)));
        Ok(())
    }

    #[test]
    fn only_settings_files_can_be_imported() -> Result<(), StoreError> {
        let folder = Folder::new()?;
        let path = folder.0.folder.join("export");
        let settings = Settings {
            grid_rows: 3,
            ..Settings::default()
        };
        Store::export(&path, &settings)?;
        assert_eq!(Store::import(&path)?, settings);
        for text in [
            "",
            "just some text",
            "[package]\nname = \"x\"\nversion = \"1\"\n",
        ] {
            fs::write(&path, text)?;
            assert!(
                matches!(Store::import(&path), Err(StoreError::Foreign)),
                "{text}"
            );
        }
        Ok(())
    }
}
