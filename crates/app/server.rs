//! The control socket: how scripts and other tools talk to the running
//! application.
//!
//! One line comes in, one answer goes out. The socket belongs to the user and
//! nobody else may connect to it.

use std::fs;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread::sleep;
use std::time::Duration;

use thiserror::Error;
use window_core::{Command, Language, MAX_COMMAND};

use crate::journal;
use crate::store::remove;
use crate::trouble::{Outcome, Reply, Trouble};

/// A client that says nothing for this long is dropped.
const PATIENCE: Duration = Duration::from_millis(1000);
/// How long the application may work on a command.
const DEADLINE: Duration = Duration::from_secs(5);
/// A pause after a failed connection. Without free file handles the next one
/// would fail right away, too.
const PAUSE: Duration = Duration::from_millis(100);
/// The first line of an answer.
const DONE: &str = "ok";
const FAILED: &str = "error";

/// Why the socket could not be opened.
#[derive(Debug, Error)]
pub(crate) enum ServerError {
    /// Another instance answers on it.
    #[error("Window Studio is already running")]
    AlreadyRunning,
    /// The system reported a problem.
    #[error("{0}")]
    Io(#[from] io::Error),
}

/// The open socket. Dropping it removes the file.
pub(crate) struct Server {
    path: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Err(error) = remove(&self.path) {
            journal::note(format_args!("{}: {error}", self.path.display()));
        }
    }
}

impl Server {
    /// Listen on a thread of its own. `handle` runs there, too, and must pass
    /// the command on quickly.
    ///
    /// [`Command::Quit`] comes twice. The first time it only wants an answer.
    /// Once that has been sent it comes without a reply, and the application
    /// may end.
    pub(crate) fn start(
        path: PathBuf,
        language: impl Fn() -> Language + Send + 'static,
        handle: impl Fn(Command, Option<Reply>) + Send + 'static,
    ) -> Result<Self, ServerError> {
        if UnixStream::connect(&path).is_ok() {
            return Err(ServerError::AlreadyRunning);
        }
        match fs::symlink_metadata(&path) {
            // Left behind by a crash. Nobody answered on it.
            Ok(meta) if meta.file_type().is_socket() => fs::remove_file(&path)?,
            Ok(_) => return Err(io::Error::from(ErrorKind::AlreadyExists).into()),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let listener = UnixListener::bind(&path)?;
        let server = Self { path };
        fs::set_permissions(&server.path, fs::Permissions::from_mode(0o600))?;
        std::thread::Builder::new()
            .name("control".into())
            .spawn(move || {
                for client in listener.incoming() {
                    let served = client.and_then(|client| serve(&client, &language, &handle));
                    if let Err(error) = served {
                        journal::note(format_args!("a client of the control socket: {error}"));
                        sleep(PAUSE);
                    }
                }
            })?;
        Ok(server)
    }
}

fn serve(
    client: &UnixStream,
    language: &impl Fn() -> Language,
    handle: &impl Fn(Command, Option<Reply>),
) -> io::Result<()> {
    // macOS refuses a timeout once the other side has hung up. Then there is
    // nothing to wait for either, and what it has sent can still be read.
    let hung_up = ErrorKind::InvalidInput;
    unless(hung_up, client.set_read_timeout(Some(PATIENCE)))?;
    unless(hung_up, client.set_write_timeout(Some(PATIENCE)))?;
    let mut line = String::new();
    let limit = MAX_COMMAND as u64 + 1;
    if BufReader::new(client.take(limit)).read_line(&mut line)? == 0 {
        // Another instance looked whether anybody answers here.
        return Ok(());
    }
    let command = Command::parse(&line);
    let quits = command == Ok(Command::Quit);
    let answer = match command {
        Ok(command) => outcome(|reply| handle(command, Some(reply))),
        Err(error) => Err(error.into()),
    };
    let (status, text) = match &answer {
        Ok(text) => (DONE, text.as_str()),
        Err(trouble) => (FAILED, trouble.text().get(language())),
    };
    let mut client = client;
    let answered = client.write_all(format!("{status}\n{text}").as_bytes());
    if quits {
        handle(Command::Quit, None);
    }
    // Not every script waits for the answer.
    unless(ErrorKind::BrokenPipe, answered)
}

/// Take one kind of error for a success.
fn unless(expected: ErrorKind, result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == expected => Ok(()),
        result => result,
    }
}

/// Give a command to the application and wait for its answer.
fn outcome(ask: impl FnOnce(Reply)) -> Outcome {
    let (tell, answer) = channel();
    ask(Reply::new(move |outcome| {
        if tell.send(outcome).is_err() {
            journal::note("a command took too long, so nobody heard the answer");
        }
    }));
    match answer.recv_timeout(DEADLINE) {
        Ok(outcome) => outcome,
        // Hung up or still at it: either way there is nothing to report.
        Err(RecvTimeoutError::Disconnected | RecvTimeoutError::Timeout) => Err(Trouble::Busy),
    }
}

/// Why a command could not be delivered.
#[derive(Debug, Error)]
pub(crate) enum SendError {
    /// Nothing listens on the socket.
    #[error("Window Studio is not running")]
    NotRunning,
    /// The application refused, with the reason in the user's language.
    #[error("{0}")]
    Refused(String),
    /// The system reported a problem.
    #[error("{0}")]
    Io(io::Error),
}

/// Send one line to the running application and return its answer.
pub(crate) fn send(path: &Path, line: &str) -> Result<String, SendError> {
    let mut stream = UnixStream::connect(path).map_err(|error| match error.kind() {
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => SendError::NotRunning,
        _ => SendError::Io(error),
    })?;
    let mut exchange = || {
        stream.set_read_timeout(Some(DEADLINE + PATIENCE))?;
        stream.write_all(line.as_bytes())?;
        stream.write_all(b"\n")?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    };
    let answer = exchange().map_err(SendError::Io)?;
    match answer.split_once('\n') {
        Some((DONE, text)) => Ok(text.to_owned()),
        Some((_, text)) => Err(SendError::Refused(text.to_owned())),
        None => Err(SendError::Io(ErrorKind::UnexpectedEof.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU32, Ordering};
    use window_core::Action;

    fn path() -> PathBuf {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        // Socket paths are limited to 104 bytes.
        PathBuf::from("/tmp").join(format!("ws-{}-{number}.sock", std::process::id()))
    }

    fn answering(path: &Path) -> Result<Server, ServerError> {
        Server::start(
            path.to_owned(),
            || Language::English,
            |command, reply| {
                reply.unwrap().send(match command {
                    Command::Action(Action::LeftHalf) => Ok("moved".into()),
                    _ => Err(Trouble::NoWindow),
                });
            },
        )
    }

    #[test]
    fn commands_get_an_answer() -> Result<(), ServerError> {
        let path = path();
        let server = answering(&path)?;
        assert_eq!(send(&path, "left-half").unwrap(), "moved");
        assert!(matches!(
            send(&path, "right-half"),
            Err(SendError::Refused(_))
        ));
        assert!(matches!(send(&path, "fly"), Err(SendError::Refused(_))));
        let wrong = send(&path, "region 3x2").map_err(|error| error.to_string());
        let expected = Trouble::InvalidRegion.text().get(Language::English);
        assert_eq!(wrong, Err(expected.to_owned()));
        let endless = "x".repeat(MAX_COMMAND * 4);
        assert!(send(&path, &endless).is_err());
        // The server still works after a bad client.
        assert_eq!(send(&path, "left-half").unwrap(), "moved");
        drop(server);
        assert!(!path.exists());
        assert!(matches!(
            send(&path, "left-half"),
            Err(SendError::NotRunning)
        ));
        Ok(())
    }

    #[test]
    fn clients_may_hang_up_at_any_time() -> io::Result<()> {
        let served = |line: &str| -> io::Result<u32> {
            let (mut client, ours) = UnixStream::pair()?;
            client.write_all(line.as_bytes())?;
            drop(client);
            let commands = Cell::new(0);
            serve(&ours, &|| Language::English, &|_, reply| {
                commands.set(commands.get() + 1);
                reply.unwrap().send(Ok("moved".into()));
            })?;
            Ok(commands.get())
        };
        // Another instance looks whether anybody answers.
        assert_eq!(served("")?, 0);
        // A script does not wait for the answer.
        assert_eq!(served("left-half\n")?, 1);
        Ok(())
    }

    #[test]
    fn the_application_ends_after_its_last_answer() -> io::Result<()> {
        let (client, ours) = UnixStream::pair()?;
        (&client).write_all(b"quit\n")?;
        client.set_nonblocking(true)?;
        let arrived = || {
            let mut answer = [0; 8];
            (&client)
                .read(&mut answer)
                .map(|length| answer[..length].to_owned())
        };
        let last = Cell::new(None);
        serve(&ours, &|| Language::English, &|command, reply| {
            assert_eq!(command, Command::Quit);
            match reply {
                Some(reply) => reply.send(Ok(String::new())),
                None => last.set(arrived().ok()),
            }
        })?;
        assert_eq!(last.take().as_deref(), Some(b"ok\n".as_slice()));
        Ok(())
    }

    #[test]
    fn a_second_instance_notices_the_first() -> Result<(), ServerError> {
        let path = path();
        let _server = answering(&path)?;
        assert!(matches!(answering(&path), Err(ServerError::AlreadyRunning)));
        // The first one keeps its socket.
        assert!(send(&path, "left-half").is_ok());
        Ok(())
    }

    #[test]
    fn a_leftover_socket_is_replaced_but_a_file_is_not() -> Result<(), ServerError> {
        let path = path();
        drop(UnixListener::bind(&path)?);
        assert!(path.exists());
        drop(answering(&path)?);
        fs::write(&path, "important")?;
        assert!(matches!(answering(&path), Err(ServerError::Io(_))));
        assert_eq!(fs::read_to_string(&path)?, "important");
        fs::remove_file(&path)?;
        Ok(())
    }
}
