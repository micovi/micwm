//! One client connection: request lines in, response lines out.

use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, RecvTimeoutError, sync_channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use micwm_ipc::{CodecError, ErrorKind, Request, Response, read_message, write_message};

use crate::queue::{DaemonInput, DaemonSender, EVENT_BUFFER};
use crate::sys;

/// How long a write to a client may take before the connection is dropped.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// How often an idle event stream checks whether its client is still there.
const HANGUP_POLL: Duration = Duration::from_millis(200);

/// Counts requests whose answer is not written yet, so a stopping server can wait for
/// the last answers (the one to `stop` among them) to reach their clients.
#[derive(Debug, Default)]
pub struct InFlight {
    count: Mutex<usize>,
    idle: Condvar,
}

/// One request in flight; ends when dropped.
#[derive(Debug)]
struct Ticket(Arc<InFlight>);

impl InFlight {
    fn enter(self: &Arc<Self>) -> Ticket {
        let mut count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        *count += 1;
        Ticket(Arc::clone(self))
    }

    /// Waits until no request is in flight, at most `timeout`.
    pub fn wait_idle(&self, timeout: Duration) {
        let count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        // Timing out is fine: the wait is a courtesy to clients.
        let _ = self
            .idle
            .wait_timeout_while(count, timeout, |count| *count > 0);
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut count = self.0.count.lock().unwrap_or_else(PoisonError::into_inner);
        *count = count.saturating_sub(1);
        self.0.idle.notify_all();
    }
}

/// Serves one client until it hangs up, breaks the protocol beyond repair, or the
/// daemon stops. Any number of requests may follow each other; `events` turns the
/// connection into a stream and is the last request on it.
pub fn serve(stream: UnixStream, daemon: &DaemonSender, in_flight: &Arc<InFlight>) {
    if stream.set_write_timeout(Some(WRITE_TIMEOUT)).is_err() {
        return;
    }
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    let mut writer = stream;
    loop {
        let request = match read_message::<_, Request>(&mut reader) {
            Ok(Some(request)) => Ok(request),
            Ok(None) | Err(CodecError::Io(_)) => return,
            Err(error @ CodecError::TooLong) => {
                // The rest of the oversized line cannot be skipped reliably; answer
                // and hang up.
                let response = Response::error(0, ErrorKind::Protocol, error.to_string());
                let _ = write_message(&mut writer, &response);
                return;
            }
            Err(error @ CodecError::Json(_)) => Err(error.to_string()),
        };
        let ticket = in_flight.enter();
        let done = match request {
            Ok(Request::Events) => {
                stream_events(&mut writer, daemon, ticket);
                true
            }
            Ok(Request::Update { action, .. }) => {
                let caller = sys::peer_pid(&writer).ok();
                let request = Request::Update { action, caller };
                !round_trip(&mut writer, daemon, |reply| DaemonInput::Request {
                    request,
                    reply,
                })
            }
            Ok(request) => !round_trip(&mut writer, daemon, |reply| DaemonInput::Request {
                request,
                reply,
            }),
            Err(message) => !round_trip(&mut writer, daemon, |reply| DaemonInput::Rejected {
                message,
                reply,
            }),
        };
        if done {
            return;
        }
    }
}

/// Sends one input to the daemon and writes its answer. False when the daemon or the
/// client is gone.
fn round_trip(
    writer: &mut UnixStream,
    daemon: &DaemonSender,
    input: impl FnOnce(mpsc::Sender<Response>) -> DaemonInput,
) -> bool {
    let (reply, answers) = mpsc::channel();
    if daemon.send(input(reply)).is_err() {
        return false;
    }
    let Ok(response) = answers.recv() else {
        return false;
    };
    write_message(writer, &response).is_ok()
}

/// Subscribes and copies events to the client until either side goes away.
fn stream_events(writer: &mut UnixStream, daemon: &DaemonSender, ticket: Ticket) {
    let (events, stream) = sync_channel(EVENT_BUFFER);
    let subscribed = round_trip(writer, daemon, |reply| DaemonInput::Subscribe {
        events,
        reply,
    });
    drop(ticket);
    if !subscribed {
        return;
    }
    loop {
        match stream.recv_timeout(HANGUP_POLL) {
            Ok(event) => {
                if write_message(writer, &event).is_err() {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if sys::peer_closed(writer) {
                    return;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, Write};
    use std::thread;

    use micwm_ipc::{Event, EventKind, Outcome, Reply, decode};

    use super::*;
    use crate::queue::queue;

    /// A connection served on a thread, a fake daemon end, and the client end.
    fn connect() -> (
        BufReader<UnixStream>,
        mpsc::Receiver<DaemonInput>,
        thread::JoinHandle<()>,
    ) {
        let (client, server) = UnixStream::pair().unwrap();
        let (sender, inputs) = queue();
        let in_flight = Arc::new(InFlight::default());
        let handle = thread::spawn(move || serve(server, &sender, &in_flight));
        (BufReader::new(client), inputs, handle)
    }

    fn read_line(client: &mut BufReader<UnixStream>) -> String {
        let mut line = String::new();
        client.read_line(&mut line).unwrap();
        line
    }

    #[test]
    fn several_requests_are_answered_on_one_connection() {
        let (mut client, inputs, handle) = connect();
        for revision in [4, 5] {
            client.get_mut().write_all(b"{\"type\":\"ls\"}\n").unwrap();
            let DaemonInput::Request { request, reply } = inputs.recv().unwrap() else {
                panic!("not a request");
            };
            assert_eq!(request, Request::Ls);
            reply.send(Response::ok(revision, Reply::Done)).unwrap();
            let response: Response = decode(&read_line(&mut client)).unwrap();
            assert_eq!(response, Response::ok(revision, Reply::Done));
        }
        drop(client);
        handle.join().unwrap();
    }

    #[test]
    fn a_line_that_is_not_a_request_goes_to_the_daemon_as_rejected() {
        let (mut client, inputs, handle) = connect();
        client
            .get_mut()
            .write_all(b"{\"type\":\"dance\"}\n")
            .unwrap();
        let DaemonInput::Rejected { message, reply } = inputs.recv().unwrap() else {
            panic!("not rejected");
        };
        assert!(message.starts_with("invalid message: unknown variant `dance`"));
        reply
            .send(Response::error(2, ErrorKind::Protocol, message))
            .unwrap();
        let response: Response = decode(&read_line(&mut client)).unwrap();
        assert_eq!(response.revision, 2);
        client
            .get_mut()
            .write_all(b"{\"type\":\"status\"}\n")
            .unwrap();
        assert!(inputs.recv().is_ok(), "the connection survives a bad line");
        drop(inputs);
        handle.join().unwrap();
        assert_eq!(read_line(&mut client), "", "closed when the daemon is gone");
    }

    #[test]
    fn an_oversized_line_is_answered_and_the_connection_closed() {
        let (mut client, _inputs, handle) = connect();
        let writer = client.get_ref().try_clone().unwrap();
        let feeder = thread::spawn(move || {
            let chunk = vec![b'x'; 1 << 16];
            let mut writer = writer;
            for _ in 0..17 {
                if writer.write_all(&chunk).is_err() {
                    break;
                }
            }
        });
        let response: Response = decode(&read_line(&mut client)).unwrap();
        let error = response.into_result().unwrap_err();
        assert_eq!(error.kind, ErrorKind::Protocol);
        handle.join().unwrap();
        drop(client);
        feeder.join().unwrap();
    }

    #[test]
    fn events_streams_until_the_daemon_drops_the_subscriber() {
        let (mut client, inputs, handle) = connect();
        client
            .get_mut()
            .write_all(b"{\"type\":\"events\"}\n")
            .unwrap();
        let DaemonInput::Subscribe { events, reply } = inputs.recv().unwrap() else {
            panic!("not a subscription");
        };
        reply.send(Response::ok(1, Reply::Done)).unwrap();
        let response: Response = decode(&read_line(&mut client)).unwrap();
        assert_eq!(response.result, Outcome::Ok(Reply::Done));
        for revision in [2, 3] {
            let event = Event {
                revision,
                kind: EventKind::ModeChanged {
                    mode: "resize".to_owned(),
                },
            };
            events.send(event.clone()).unwrap();
            assert_eq!(decode::<Event>(&read_line(&mut client)).unwrap(), event);
        }
        drop(events);
        handle.join().unwrap();
        assert_eq!(read_line(&mut client), "");
    }

    #[test]
    fn an_idle_stream_ends_when_the_client_hangs_up() {
        let (mut client, inputs, handle) = connect();
        client
            .get_mut()
            .write_all(b"{\"type\":\"events\"}\n")
            .unwrap();
        let DaemonInput::Subscribe { events, reply } = inputs.recv().unwrap() else {
            panic!("not a subscription");
        };
        reply.send(Response::ok(1, Reply::Done)).unwrap();
        read_line(&mut client);
        drop(client);
        handle.join().unwrap();
        let event = Event {
            revision: 2,
            kind: EventKind::ModeChanged {
                mode: "x".to_owned(),
            },
        };
        assert!(events.try_send(event).is_err(), "the receiver is gone");
    }

    #[test]
    fn wait_idle_returns_when_the_last_ticket_is_dropped_or_time_is_up() {
        let in_flight = Arc::new(InFlight::default());
        in_flight.wait_idle(Duration::from_secs(5));
        let ticket = in_flight.enter();
        in_flight.wait_idle(Duration::from_millis(10));
        let waiter = Arc::clone(&in_flight);
        let handle = thread::spawn(move || waiter.wait_idle(Duration::from_secs(30)));
        drop(ticket);
        handle.join().unwrap();
    }
}
