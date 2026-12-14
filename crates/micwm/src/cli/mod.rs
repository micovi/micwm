//! The command line client: parse the arguments, talk to the daemon, print the answer.
//!
//! Answers go to stdout, errors to stderr with exit code 1; a command line that makes
//! no sense exits with 2. With `--json` the daemon's response line is printed
//! unchanged, also when it is an error.

pub mod args;
pub mod client;
pub mod output;
#[cfg(test)]
mod tests;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use micwm_ipc::{Reply, Request, Response, encode};

use self::args::{Action, Format, Invocation, Scope};
use self::client::Client;
use crate::sys;

/// The exit code for a failed request or a daemon that is not running.
pub const EXIT_FAILURE: u8 = 1;
/// The exit code for a command line that makes no sense.
pub const EXIT_USAGE: u8 = 2;

/// Runs `micwm debug dump-window`: gets the arguments after `dump-window` and returns
/// the text to print, or the reason it failed.
pub type DumpWindow<'a> = &'a dyn Fn(&[String]) -> Result<String, String>;

/// What the client cannot do by itself; filled in by [`crate::wiring`].
#[derive(Clone, Copy)]
pub struct Seams<'a> {
    /// Runs `micwm server run` and returns when the daemon stopped.
    pub server: &'a dyn Fn() -> anyhow::Result<()>,
    /// Runs `micwm debug dump-window`. `None` until a platform is wired in.
    pub dump_window: Option<DumpWindow<'a>>,
}

/// Everything a run of the client depends on, so tests can point it somewhere safe.
#[derive(Clone)]
pub struct Context<'a> {
    /// The daemon's socket.
    pub socket: PathBuf,
    /// The process `whoami` starts from: the client itself.
    pub pid: i32,
    /// The parts provided by the integrator.
    pub seams: Seams<'a>,
}

/// A failed run: what to say on stderr and the exit code.
#[derive(Debug)]
struct Failure {
    message: String,
    code: u8,
}

impl Failure {
    #[expect(
        clippy::needless_pass_by_value,
        reason = "taken by value so it can be passed to map_err as is"
    )]
    fn new(message: impl ToString) -> Self {
        Self {
            message: message.to_string(),
            code: EXIT_FAILURE,
        }
    }
}

/// The entry point of the binary: the real arguments, the current user's socket, the
/// real stdout and stderr.
#[must_use]
pub fn main(seams: Seams<'_>) -> ExitCode {
    let mut args = Vec::new();
    for arg in std::env::args_os().skip(1) {
        args.push(arg.to_string_lossy().into_owned());
    }
    let context = Context {
        socket: micwm_ipc::socket_path(sys::current_uid()),
        pid: i32::try_from(std::process::id()).unwrap_or(0),
        seams,
    };
    let mut out = io::stdout().lock();
    let mut err = io::stderr().lock();
    ExitCode::from(run(&args, &context, &mut out, &mut err))
}

/// Runs the client with the given arguments and returns the exit code.
pub fn run(args: &[String], context: &Context<'_>, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let invocation = match args::parse(args) {
        Ok(invocation) => invocation,
        Err(error) => {
            // Nothing can be done when stderr is closed.
            let _ = writeln!(err, "micwm: {error}\nTry `micwm --help`.");
            return EXIT_USAGE;
        }
    };
    match execute(&invocation, context, out) {
        Ok(()) => 0,
        Err(failure) => {
            let _ = writeln!(err, "micwm: {}", failure.message);
            failure.code
        }
    }
}

fn execute(
    invocation: &Invocation,
    context: &Context<'_>,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    let request = match &invocation.action {
        Action::Help => return print(out, args::USAGE),
        Action::Version => {
            return print(out, &format!("micwm {}\n", env!("CARGO_PKG_VERSION")));
        }
        Action::ServerRun => {
            return (context.seams.server)().map_err(|error| Failure::new(format!("{error:#}")));
        }
        Action::DumpWindow(args) => return dump_window(args, context, out),
        Action::Events => return events(invocation.format, context, out),
        Action::Command(text) => Request::Command { text: text.clone() },
        Action::Ls(_) => Request::Ls,
        Action::Inspect(target) => Request::Inspect {
            target: target.clone(),
        },
        Action::Whoami => Request::Whoami { pid: context.pid },
        Action::Sync => Request::Sync,
        Action::Reload => Request::Reload,
        Action::ServerStatus => Request::Status,
        Action::ServerStop => Request::Stop,
    };
    let scope = match &invocation.action {
        Action::Ls(scope) => *scope,
        Action::Help
        | Action::Version
        | Action::Command(_)
        | Action::Inspect(_)
        | Action::Whoami
        | Action::Events
        | Action::Sync
        | Action::Reload
        | Action::ServerRun
        | Action::ServerStatus
        | Action::ServerStop
        | Action::DumpWindow(_) => Scope::All,
    };
    let mut client = Client::connect(&context.socket).map_err(Failure::new)?;
    let response = client.request(&request).map_err(Failure::new)?;
    report(&response, invocation.format, scope, out)
}

/// Prints a response and turns an error response into a failure.
fn report(
    response: &Response,
    format: Format,
    scope: Scope,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    let reply = response.clone().into_result();
    match format {
        Format::Json => print(out, &encode(response).map_err(Failure::new)?)?,
        Format::Human => {
            if let Ok(reply) = &reply {
                print(out, &render(reply, response.revision, scope))?;
            }
        }
    }
    reply.map(|_| ()).map_err(Failure::new)
}

fn render(reply: &Reply, revision: u64, scope: Scope) -> String {
    match reply {
        Reply::Done => String::new(),
        Reply::Listing(listing) => output::listing(listing, scope),
        Reply::Window(view) => output::window(view),
        Reply::Workspace(view) => output::workspace(view),
        Reply::Status(view) => output::status(view, revision),
    }
}

/// Follows the event stream until the daemon ends it or stdout is closed.
fn events(format: Format, context: &Context<'_>, out: &mut dyn Write) -> Result<(), Failure> {
    let mut client = Client::connect(&context.socket).map_err(Failure::new)?;
    let response = client.request(&Request::Events).map_err(Failure::new)?;
    response.into_result().map_err(Failure::new)?;
    while let Some(event) = client.next_event().map_err(Failure::new)? {
        let line = match format {
            Format::Json => encode(&event).map_err(Failure::new)?,
            Format::Human => output::event(&event),
        };
        if !try_print(out, &line)? {
            break;
        }
    }
    Ok(())
}

fn dump_window(args: &[String], context: &Context<'_>, out: &mut dyn Write) -> Result<(), Failure> {
    let Some(dump) = context.seams.dump_window else {
        return Err(Failure::new(
            "debug dump-window is not available: this build has no window system backend",
        ));
    };
    let mut text = dump(args).map_err(Failure::new)?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    print(out, &text)
}

/// Writes to stdout. A reader that went away (`micwm ls | head -1`) is not an error.
fn print(out: &mut dyn Write, text: &str) -> Result<(), Failure> {
    try_print(out, text).map(|_| ())
}

/// Writes and flushes. `Ok(false)` when the reader went away.
fn try_print(out: &mut dyn Write, text: &str) -> Result<bool, Failure> {
    let result = out.write_all(text.as_bytes()).and_then(|()| out.flush());
    match result {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(error) => Err(Failure::new(format!("cannot write the answer: {error}"))),
    }
}
