//! Why a command did nothing, in words for the user.

use window_core::{InvalidCommand, Refusal, Text};
use window_macos::AxFailure;

/// What came of a command: text to print, or the reason for failing.
pub(crate) type Outcome = Result<String, Trouble>;

/// Tells whoever gave a command what came of it.
pub(crate) struct Reply(Box<dyn FnOnce(Outcome) + Send>);

impl Reply {
    pub(crate) fn new(tell: impl FnOnce(Outcome) + Send + 'static) -> Self {
        Self(Box::new(tell))
    }

    pub(crate) fn send(self, outcome: Outcome) {
        (self.0)(outcome);
    }

    /// Answer a command that has nothing to print.
    pub(crate) fn done(self, result: Result<(), Trouble>) {
        self.send(result.map(|()| String::new()));
    }
}

/// Why a command did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Trouble {
    /// macOS does not let us move windows.
    NoAccess,
    /// There is no window to work with.
    NoWindow,
    /// The application does not answer.
    Busy,
    /// The user has excluded the application.
    Ignored,
    /// Full screen windows stay where they are.
    FullScreen,
    /// The window does not support this.
    Unsupported,
    /// There is no such display.
    MissingDisplay,
    /// There is no zone with this number.
    MissingZone,
    /// There is no such layout.
    MissingLayout,
    /// None of the applications in the layout has a window.
    NothingInLayout,
    /// No further layouts can be saved.
    TooManyLayouts,
    /// The window has no earlier place.
    NothingToRestore,
    /// Nothing was placed that could be undone.
    NothingToUndo,
    /// Nothing was undone that could be done again.
    NothingToRedo,
    /// No window lies in that direction.
    NothingThere,
    /// The window is already there.
    Unchanged,
    /// The application is not running.
    MissingApp,
    /// The settings file cannot be read.
    UnreadableSettings,
    /// There is no settings file.
    MissingSettings,
    /// The command is not known.
    UnknownCommand,
    /// The cells of a region cannot be read.
    InvalidRegion,
}

impl Trouble {
    /// The explanation.
    pub(crate) const fn text(self) -> Text {
        match self {
            Self::NoAccess => Text::new(
                "Pencereleri taşımak için Erişilebilirlik izni gerekli.",
                "Moving windows needs the Accessibility permission.",
            ),
            Self::NoWindow => Text::new("Önde bir pencere yok.", "There is no window in front."),
            Self::Busy => Text::new(
                "Uygulama yanıt vermiyor.",
                "The application is not responding.",
            ),
            Self::Ignored => {
                Text::new("Bu uygulama yok sayılıyor.", "This application is ignored.")
            }
            Self::FullScreen => Text::new("Pencere tam ekranda.", "The window is in full screen."),
            Self::Unsupported => Text::new(
                "Pencere bunu desteklemiyor.",
                "The window does not support this.",
            ),
            Self::MissingDisplay => Text::new("Böyle bir ekran yok.", "There is no such display."),
            Self::MissingZone => Text::new("Böyle bir bölge yok.", "There is no such zone."),
            Self::MissingLayout => Text::new("Böyle bir düzen yok.", "There is no such layout."),
            Self::NothingInLayout => Text::new(
                "Düzendeki uygulamaların açık penceresi yok.",
                "No application of this layout has an open window.",
            ),
            Self::TooManyLayouts => Text::new(
                "Daha fazla düzen kaydedilemiyor.",
                "No more layouts can be saved.",
            ),
            Self::NothingToRestore => Text::new(
                "Pencerenin önceki yeri bilinmiyor.",
                "The window has no earlier place.",
            ),
            Self::NothingToUndo => Text::new(
                "Geri alınacak yerleşim yok.",
                "There is no placement to undo.",
            ),
            Self::NothingToRedo => Text::new(
                "Yinelenecek yerleşim yok.",
                "There is no placement to redo.",
            ),
            Self::NothingThere => Text::new("O yönde pencere yok.", "No window lies that way."),
            Self::Unchanged => Text::new("Pencere zaten orada.", "The window is already there."),
            Self::UnreadableSettings => Text::new(
                "Ayar dosyası okunamadı.",
                "The settings file could not be read.",
            ),
            Self::MissingSettings => Text::new(
                "Ayar dosyası bulunamadı.",
                "The settings file was not found.",
            ),
            Self::MissingApp => Text::new(
                "Bu uygulama çalışmıyor.",
                "This application is not running.",
            ),
            Self::UnknownCommand => Text::new("Bilinmeyen komut.", "Unknown command."),
            Self::InvalidRegion => Text::new(
                "Bölge 3x2:0,0,2,1 gibi yazılır: sütun x satır : x, y, en, boy.",
                "A region looks like 3x2:0,0,2,1: columns x rows : x, y, width, height.",
            ),
        }
    }

    /// Whether the reason is worth a message. The others are plain to see.
    pub(crate) const fn needs_words(self) -> bool {
        !matches!(
            self,
            Self::NoWindow | Self::Unchanged | Self::NothingThere | Self::NothingToRestore
        )
    }
}

impl From<AxFailure> for Trouble {
    fn from(failure: AxFailure) -> Self {
        match failure {
            AxFailure::Denied => Self::NoAccess,
            AxFailure::Busy => Self::Busy,
            AxFailure::Gone => Self::NoWindow,
            _ => Self::Unsupported,
        }
    }
}

impl From<InvalidCommand> for Trouble {
    fn from(error: InvalidCommand) -> Self {
        match error {
            InvalidCommand::Unknown => Self::UnknownCommand,
            InvalidCommand::Value(_) => Self::InvalidRegion,
        }
    }
}

impl From<Refusal> for Trouble {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::NoDisplay | Refusal::MissingDisplay => Self::MissingDisplay,
            Refusal::MissingZone => Self::MissingZone,
            Refusal::NothingToRestore => Self::NothingToRestore,
            Refusal::NotAPlacement => Self::UnknownCommand,
            Refusal::Unchanged => Self::Unchanged,
        }
    }
}
