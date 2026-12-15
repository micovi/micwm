//! The client side of the socket.

use std::fmt;
use std::io::{self, BufReader};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use micwm_ipc::{CodecError, Event, Request, Response, read_message, write_message};

/// How long the client waits for an answer.
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// Why talking to the daemon failed.
#[derive(Debug)]
pub enum ClientError {
    /// Nothing listens on the socket.
    NotRunning(PathBuf),
    /// The daemon accepted the request and did not answer in time.
    TimedOut,
    /// The daemon closed the connection without an answer.
    Closed,
    /// The connection failed or carried something that is not the protocol.
    Protocol(CodecError),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRunning(path) => write!(
                f,
                "the daemon is not running (no answer on {}); start it with `micwm server start`",
                path.display()
            ),
            Self::TimedOut => f.write_str("the daemon did not answer in time"),
            Self::Closed => f.write_str("the daemon closed the connection without an answer"),
            Self::Protocol(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<CodecError> for ClientError {
    fn from(error: CodecError) -> Self {
        if let CodecError::Io(io_error) = &error {
            match io_error.kind() {
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => return Self::TimedOut,
                _ => {}
            }
        }
        Self::Protocol(error)
    }
}

/// One connection to the daemon.
#[derive(Debug)]
pub struct Client {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Client {
    /// Connects to the daemon's socket.
    ///
    /// # Errors
    ///
    /// [`ClientError::NotRunning`] when the socket is missing or nobody listens;
    /// [`ClientError::Protocol`] for any other failure.
    pub fn connect(path: &Path) -> Result<Self, ClientError> {
        let stream = match UnixStream::connect(path) {
            Ok(stream) => stream,
            Err(error) => {
                return Err(match error.kind() {
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
                        ClientError::NotRunning(path.to_path_buf())
                    }
                    _ => ClientError::Protocol(CodecError::Io(error)),
                });
            }
        };
        let io = |error: io::Error| ClientError::Protocol(CodecError::Io(error));
        stream.set_read_timeout(Some(ANSWER_TIMEOUT)).map_err(io)?;
        stream.set_write_timeout(Some(ANSWER_TIMEOUT)).map_err(io)?;
        let reader = BufReader::new(stream.try_clone().map_err(io)?);
        Ok(Self {
            reader,
            writer: stream,
        })
    }

    pub(crate) fn update_peer(&self) -> anyhow::Result<u32> {
        anyhow::ensure!(
            crate::sys::peer_uid(&self.writer)? == crate::sys::current_uid(),
            "another user owns the socket"
        );
        Ok(crate::sys::peer_pid(&self.writer)?)
    }

    pub(crate) fn probe_timeout(&self) -> io::Result<()> {
        self.writer
            .set_read_timeout(Some(Duration::from_millis(500)))
    }

    /// Sends a request and waits for its response.
    ///
    /// # Errors
    ///
    /// [`ClientError::TimedOut`], [`ClientError::Closed`], or
    /// [`ClientError::Protocol`].
    pub fn request(&mut self, request: &Request) -> Result<Response, ClientError> {
        write_message(&mut self.writer, request)?;
        read_message(&mut self.reader)?.ok_or(ClientError::Closed)
    }

    /// Waits for the next event after a successful [`Request::Events`]. `None` when
    /// the daemon ended the stream. Waits as long as it takes.
    ///
    /// # Errors
    ///
    /// [`ClientError::Protocol`] when the connection fails.
    pub fn next_event(&mut self) -> Result<Option<Event>, ClientError> {
        // macOS refuses socket options once the peer has closed (EINVAL). The answer
        // timeout then stays in force, which is harmless: a closed stream never blocks.
        let _ = self.writer.set_read_timeout(None);
        Ok(read_message(&mut self.reader)?)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, Write};
    use std::os::unix::net::UnixListener;
    use std::thread;

    use micwm_ipc::Reply;

    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn a_missing_socket_and_a_dead_socket_mean_not_running() {
        let dir = TempDir::new();
        let path = dir.path().join("d.sock");
        let error = Client::connect(&path).unwrap_err();
        assert!(
            error.to_string().starts_with("the daemon is not running"),
            "{error}"
        );
        assert!(
            error
                .to_string()
                .ends_with("start it with `micwm server start`")
        );
        drop(UnixListener::bind(&path).unwrap());
        let Err(ClientError::NotRunning(reported)) = Client::connect(&path) else {
            panic!("a dead socket must read as not running");
        };
        assert_eq!(reported, path);
    }

    #[test]
    fn connecting_to_something_that_is_not_a_socket_is_a_protocol_error() {
        let dir = TempDir::new();
        let path = dir.path().join("file");
        std::fs::write(&path, "").unwrap();
        let error = Client::connect(&path).unwrap_err();
        assert!(error.to_string().starts_with("connection error"), "{error}");
    }

    /// A one-connection server that answers each line with the next canned reply.
    fn serve(path: &Path, replies: Vec<&'static str>) -> thread::JoinHandle<Vec<String>> {
        let listener = UnixListener::bind(path).unwrap();
        thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut writer = stream;
            let mut seen = Vec::new();
            for reply in replies {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                seen.push(line);
                writer.write_all(reply.as_bytes()).unwrap();
            }
            seen
        })
    }

    #[test]
    fn a_request_gets_its_response_and_events_follow() {
        let dir = TempDir::new();
        let path = dir.path().join("d.sock");
        let server = serve(
            &path,
            vec![
                "{\"revision\":7,\"result\":{\"ok\":{\"type\":\"done\"}}}\n",
                concat!(
                    "{\"revision\":7,\"result\":{\"ok\":{\"type\":\"done\"}}}\n",
                    "{\"revision\":8,\"event\":\"mode_changed\",\"mode\":\"resize\"}\n"
                ),
            ],
        );
        let mut client = Client::connect(&path).unwrap();
        let response = client.request(&Request::Sync).unwrap();
        assert_eq!(response, Response::ok(7, Reply::Done));
        client.request(&Request::Events).unwrap();
        assert_eq!(client.next_event().unwrap().unwrap().revision, 8);
        assert_eq!(
            server.join().unwrap(),
            vec!["{\"type\":\"sync\"}\n", "{\"type\":\"events\"}\n"]
        );
        assert!(client.next_event().unwrap().is_none(), "the stream ended");
    }

    #[test]
    fn a_closed_connection_and_garbage_are_told_apart() {
        let dir = TempDir::new();
        let path = dir.path().join("d.sock");
        let server = serve(&path, vec!["not json\n", ""]);
        let mut client = Client::connect(&path).unwrap();
        let error = client.request(&Request::Ls).unwrap_err();
        assert!(error.to_string().starts_with("invalid message"), "{error}");
        let error = client.request(&Request::Ls).unwrap_err();
        server.join().unwrap();
        assert_eq!(
            error.to_string(),
            "the daemon closed the connection without an answer"
        );
    }

    #[test]
    fn a_read_timeout_reads_as_timed_out() {
        let timeout = CodecError::Io(io::Error::from(io::ErrorKind::WouldBlock));
        let error = ClientError::from(timeout);
        assert_eq!(error.to_string(), "the daemon did not answer in time");
        let other = CodecError::Io(io::Error::from(io::ErrorKind::BrokenPipe));
        assert!(
            ClientError::from(other)
                .to_string()
                .starts_with("connection error")
        );
    }
}
