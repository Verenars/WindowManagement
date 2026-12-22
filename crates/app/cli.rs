//! The command line: the same binary controls the running application.

use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;

use window_core::{Action, Command, Group, Language, Shortcuts, Text};
use window_macos::shortcut_label;

use crate::controller::StartError;
use crate::server::{SendError, send};
use crate::store::Store;
use crate::trouble::Trouble;

/// What to do instead of starting the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    /// Print how the command line works.
    Help,
    /// Print the version.
    Version,
    /// Print every action.
    Actions,
    /// Pass a line on to the running application.
    Send(String),
    /// The arguments make no sense.
    Invalid(Trouble),
}

const USAGE: Text = Text::new(
    "Kullanım: window-studio [KOMUT]

Komut verilmezse uygulama açılır. Verilirse çalışan uygulamaya iletilir.

  EYLEM                 Öndeki pencereye bir eylem uygular, örneğin left-half
  region SxS:x,y,g,y    Ekranı böler ve bir parçasını doldurur, örneğin
                        region 3x2:0,0,2,1
  on UYGULAMA KOMUT     Komutu öndeki değil, bu uygulamanın penceresine
                        uygular, örneğin on com.apple.Safari left-half
  layout AD             Kayıtlı bir düzeni uygular
  settings              Ayarları açar
  status                Ekranları ve öndeki pencereyi yazar
  reload                Ayar dosyasını yeniden okur
  quit                  Uygulamadan çıkar
  actions               Bütün eylemleri kısayollarıyla listeler
  --help, --version     Bu metni ya da sürümü yazar

Eylemler bağlantı olarak da çalışır: open windowstudio://left-half
",
    "Usage: window-studio [COMMAND]

Without a command the application starts. A command goes to the running one.

  ACTION                Apply an action to the window in front, e.g. left-half
  region CxR:x,y,w,h    Split the display and fill a part of it, e.g.
                        region 3x2:0,0,2,1
  on APP COMMAND        Apply a command to this application instead of the one
                        in front, e.g. on com.apple.Safari left-half
  layout NAME           Apply a saved layout
  settings              Open the settings
  status                Describe the displays and the window in front
  reload                Read the settings file again
  quit                  Quit the application
  actions               List every action with its shortcut
  --help, --version     Print this text or the version

Actions also work as links: open windowstudio://left-half
",
);

/// Read the arguments. `None` starts the application.
pub(crate) fn parse(arguments: &[OsString]) -> Option<Request> {
    let words: Option<Vec<&str>> = arguments.iter().map(|word| word.to_str()).collect();
    let Some(words) = words else {
        return Some(Request::Invalid(Trouble::UnknownCommand));
    };
    let first = *words.first()?;
    Some(match first {
        "-h" | "--help" | "help" => Request::Help,
        "-V" | "--version" => Request::Version,
        "actions" if words.len() == 1 => Request::Actions,
        // macOS and Xcode pass defaults such as `-AppleLanguages (en)`.
        _ if first.starts_with("-NS") || first.starts_with("-Apple") => return None,
        _ => {
            let line = words.join(" ");
            match Command::parse(&line) {
                Ok(_) => Request::Send(line),
                Err(error) => Request::Invalid(error.into()),
            }
        }
    })
}

/// Carry the request out.
pub(crate) fn run(request: Request) -> ExitCode {
    let language = window_ui::language();
    match request {
        Request::Help => print(USAGE.get(language)),
        Request::Version => print(concat!("Window Studio ", env!("CARGO_PKG_VERSION"), "\n")),
        Request::Actions => print(&actions(&shortcuts(language), language)),
        Request::Send(line) => deliver(&line, language),
        Request::Invalid(trouble) => {
            eprint!(
                "{}\n\n{}",
                trouble.text().get(language),
                USAGE.get(language)
            );
            ExitCode::from(2)
        }
    }
}

fn print(text: &str) -> ExitCode {
    let mut out = io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        // A closed pipe, such as `| head`, is no reason to complain.
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
        _ => ExitCode::SUCCESS,
    }
}

fn deliver(line: &str, language: Language) -> ExitCode {
    let Some(store) = Store::locate() else {
        eprintln!("{}", StartError::NoHome.text(language));
        return ExitCode::FAILURE;
    };
    match send(&store.socket(), line) {
        Ok(text) if text.is_empty() => ExitCode::SUCCESS,
        Ok(text) => print(&format!("{}\n", text.trim_end())),
        Err(SendError::NotRunning) => {
            let text = Text::new("Window Studio çalışmıyor.", "Window Studio is not running.");
            eprintln!("{}", text.get(language));
            ExitCode::from(3)
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// The shortcuts of the user, or the usual ones without readable settings.
fn shortcuts(language: Language) -> Shortcuts {
    match Store::locate().map(|store| store.read()) {
        Some(Ok(Some(loaded))) => loaded.settings.shortcuts,
        Some(Err(error)) => {
            eprintln!("{}", error.text(language));
            Shortcuts::default()
        }
        Some(Ok(None)) | None => Shortcuts::default(),
    }
}

/// Every action with its identifier, name and shortcut.
fn actions(shortcuts: &Shortcuts, language: Language) -> String {
    let width = Action::ALL
        .iter()
        .map(|action| action.id().len())
        .max()
        .unwrap_or(0);
    let mut text = String::new();
    for group in Group::ALL {
        text.push_str(&format!("{}\n", group.title().get(language)));
        for action in Action::in_group(group) {
            let shortcut = shortcuts.get(action).map(shortcut_label);
            let line = format!(
                "  {:width$}  {:8}  {}",
                action.id(),
                shortcut.unwrap_or_default(),
                action.title(language)
            );
            text.push_str(line.trim_end());
            text.push('\n');
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Option<Request> {
        let words: Vec<OsString> = line.split_whitespace().map(OsString::from).collect();
        parse(&words)
    }

    #[test]
    fn arguments_become_requests() {
        assert_eq!(parsed(""), None);
        assert_eq!(parsed("-AppleLanguages (en)"), None);
        assert_eq!(parsed("-NSDocumentRevisionsDebugMode YES"), None);
        assert_eq!(parsed("--help"), Some(Request::Help));
        assert_eq!(parsed("--version"), Some(Request::Version));
        assert_eq!(parsed("actions"), Some(Request::Actions));
        for line in [
            "left-half",
            "region 3x2:0,0,2,1",
            "layout My desk",
            "status",
        ] {
            assert_eq!(parsed(line), Some(Request::Send(line.to_owned())));
        }
        for (line, trouble) in [
            ("fly", Trouble::UnknownCommand),
            ("layout", Trouble::UnknownCommand),
            ("--fast", Trouble::UnknownCommand),
            ("region 0x0:0,0,1,1", Trouble::InvalidRegion),
        ] {
            assert_eq!(parsed(line), Some(Request::Invalid(trouble)), "{line}");
        }
    }

    #[test]
    fn the_list_names_every_action() {
        for language in [Language::Turkish, Language::English] {
            let text = actions(&Shortcuts::default(), language);
            for action in Action::ALL {
                assert!(text.contains(action.id()));
                assert!(text.contains(action.title(language)));
            }
        }
    }
}
