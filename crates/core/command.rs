//! Commands from the command line, the control socket and URLs.

use crate::action::Action;
use crate::layout::is_app_id;
use crate::parse::InvalidText;
use crate::region::Region;
use std::fmt;

/// The URL scheme of the application.
pub const URL_SCHEME: &str = "windowstudio";
/// The longest command that is accepted, in bytes.
pub const MAX_COMMAND: usize = 512;

/// A request from outside the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Run a catalog action.
    Action(Action),
    /// Fill any block of cells.
    Region(Region),
    /// Apply a layout by name.
    Layout(String),
    /// Open the settings window.
    Settings,
    /// Describe the focused window and the displays.
    Status,
    /// Read the settings file again.
    Reload,
    /// Quit the application.
    Quit,
    /// Apply a command to an application that need not be in front. It is
    /// named by its bundle identifier or its process number.
    On(String, Box<Command>),
}

/// Why a line is not a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidCommand {
    /// There is no such command.
    Unknown,
    /// The command exists, but the text after it is wrong.
    Value(InvalidText),
}

impl fmt::Display for InvalidCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => f.write_str("unknown command"),
            Self::Value(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for InvalidCommand {}

impl From<InvalidText> for InvalidCommand {
    fn from(error: InvalidText) -> Self {
        Self::Value(error)
    }
}

impl Command {
    /// Parse one line, such as `left-half`, `region 3x1:0,0,2,1` or
    /// `on com.apple.Safari left-half`.
    ///
    /// # Errors
    ///
    /// Says whether the command or the text after it is wrong.
    pub fn parse(line: &str) -> Result<Self, InvalidCommand> {
        if line.len() > MAX_COMMAND {
            return Err(InvalidCommand::Unknown);
        }
        let line = line.trim();
        let (word, rest) = match line.split_once(char::is_whitespace) {
            Some((word, rest)) => (word, rest.trim()),
            None => (line, ""),
        };
        match (word, rest) {
            ("region", cells) => Ok(Self::Region(cells.parse()?)),
            ("layout", name) if !name.is_empty() => Ok(Self::Layout(name.to_owned())),
            ("on", rest) => {
                let (app, command) = rest
                    .split_once(char::is_whitespace)
                    .filter(|(app, _)| is_app_id(app))
                    .ok_or(InvalidCommand::Unknown)?;
                match Self::parse(command)? {
                    command @ (Self::Action(_) | Self::Region(_) | Self::Status) => {
                        Ok(Self::On(app.to_owned(), Box::new(command)))
                    }
                    _ => Err(InvalidCommand::Unknown),
                }
            }
            ("settings", "") => Ok(Self::Settings),
            ("status", "") => Ok(Self::Status),
            ("reload", "") => Ok(Self::Reload),
            ("quit", "") => Ok(Self::Quit),
            (id, "") => Action::from_id(id)
                .map(Self::Action)
                .ok_or(InvalidCommand::Unknown),
            _ => Err(InvalidCommand::Unknown),
        }
    }

    /// Parse a URL such as `windowstudio://left-half` or
    /// `windowstudio://layout/My%20desk`.
    ///
    /// # Errors
    ///
    /// Fails for every URL that is not a command, and for commands that are
    /// not meant for links.
    pub fn from_url(url: &str) -> Result<Self, InvalidCommand> {
        let (scheme, rest) = url.split_once(':').ok_or(InvalidCommand::Unknown)?;
        if !scheme.eq_ignore_ascii_case(URL_SCHEME) || url.len() > 4 * MAX_COMMAND {
            return Err(InvalidCommand::Unknown);
        }
        let path = rest.trim_matches('/');
        let path = path.split(['?', '#']).next().unwrap_or(path);
        let line = match path.split_once('/') {
            Some((word, rest)) if word.eq_ignore_ascii_case("on") => {
                format!("{word} {}", rest.replace('/', " "))
            }
            Some((word, rest)) => format!("{word} {rest}"),
            None => path.to_owned(),
        };
        // Any page can open a link, so links only move windows and open the
        // settings. The rest is for local tools.
        match Self::parse(&percent_decoded(&line).ok_or(InvalidCommand::Unknown)?)? {
            Self::Status | Self::Reload | Self::Quit => Err(InvalidCommand::Unknown),
            Self::On(_, command) if *command == Self::Status => Err(InvalidCommand::Unknown),
            command => Ok(command),
        }
    }
}

/// Decode `%20` and friends. `None` if the result is not valid text.
fn percent_decoded(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut out = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let digit = |byte: u8| char::from(byte).to_digit(16);
            let value = digit(bytes.next()?)? * 16 + digit(bytes.next()?)?;
            out.push(u8::try_from(value).ok()?);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out)
        .ok()
        .filter(|text| !text.chars().any(char::is_control))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_name_actions_regions_and_layouts() {
        assert_eq!(
            Command::parse(" left-half \n"),
            Ok(Command::Action(Action::LeftHalf))
        );
        assert_eq!(
            Command::parse("region 3x1:0,0,2,1").ok(),
            Region::new(3, 1, 0, 0, 2, 1).map(Command::Region)
        );
        assert_eq!(
            Command::parse("layout İş günü"),
            Ok(Command::Layout("İş günü".into()))
        );
        assert_eq!(Command::parse("status"), Ok(Command::Status));
        assert_eq!(Command::parse("reload"), Ok(Command::Reload));
        assert_eq!(Command::parse("quit"), Ok(Command::Quit));
        let left = || Box::new(Command::Action(Action::LeftHalf));
        assert_eq!(
            Command::parse("on com.apple.Safari  left-half"),
            Ok(Command::On("com.apple.Safari".into(), left()))
        );
        assert_eq!(
            Command::parse("on 4711 left-half"),
            Ok(Command::On("4711".into(), left()))
        );
        for line in [
            "on",
            "on 1",
            "on 1 fly",
            "on a/b left-half",
            "on 1 settings",
            "on 1 quit",
            "on 1 on 2 left-half",
        ] {
            assert_eq!(Command::parse(line), Err(InvalidCommand::Unknown), "{line}");
        }
        for line in ["", "layout", "left-half now", "quit now"] {
            assert_eq!(Command::parse(line), Err(InvalidCommand::Unknown), "{line}");
        }
        // Somebody who got this far should learn what is wrong with the cells.
        for line in [
            "region",
            "region 3",
            "region 3x2:3,0,1,1",
            "on 1 region 3x2",
        ] {
            let error = Command::parse(line).map_err(|error| error.to_string());
            assert_eq!(error, Err("expected COLSxROWS:X,Y,W,H".into()), "{line}");
        }
        assert_eq!(
            Command::parse(&"x".repeat(9999)),
            Err(InvalidCommand::Unknown)
        );
    }

    #[test]
    fn urls_are_decoded_and_checked() {
        assert_eq!(
            Command::from_url("windowstudio://left-half"),
            Ok(Command::Action(Action::LeftHalf))
        );
        assert_eq!(
            Command::from_url("WindowStudio://layout/%C4%B0%C5%9F%20g%C3%BCn%C3%BC/"),
            Ok(Command::Layout("İş günü".into()))
        );
        assert_eq!(
            Command::from_url("windowstudio:region/2x1:0,0,1,1?from=script").ok(),
            Region::new(2, 1, 0, 0, 1, 1).map(Command::Region)
        );
        assert_eq!(
            Command::from_url("windowstudio://on/com.apple.Safari/left-half"),
            Command::parse("on com.apple.Safari left-half")
        );
        for url in [
            "windowstudio://on/com.apple.Safari/status",
            "http://left-half",
            "windowstudio",
            "windowstudio://status",
            "windowstudio://reload",
            "windowstudio://quit",
            "windowstudio://layout/%0A",
            "windowstudio://layout/%FF",
            "windowstudio://layout/%2",
        ] {
            assert_eq!(
                Command::from_url(url),
                Err(InvalidCommand::Unknown),
                "{url}"
            );
        }
    }
}
