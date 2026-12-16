//! The command line client: parse the arguments, talk to the daemon, print the answer.
//!
//! Answers go to stdout, errors to stderr with exit code 1; a command line that makes
//! no sense exits with 2. With `--json` the daemon's response line is printed
//! unchanged, also when it is an error.
//!
//! Without arguments and without a terminal on stdin, which is how the Finder and
//! `open` start `micwm.app`, the action is [`Action::Open`].

pub mod args;
pub mod client;
pub mod output;
#[cfg(test)]
mod tests;

use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use micwm_ipc::{Reply, Request, Response, encode};

use self::args::{
    Action, Detail, Format, Invocation, Place, RunOptions, Scope, ServiceCommand, TelemetryCommand,
};
use self::client::Client;
use crate::server::ServerPaths;
use crate::service::Report;

/// The exit code for a failed request or a daemon that is not running.
pub const EXIT_FAILURE: u8 = 1;
/// The exit code for a command line that makes no sense.
pub const EXIT_USAGE: u8 = 2;

/// Runs `micwm debug dump-window`: gets the arguments after `dump-window` and returns
/// the text to print, or the reason it failed.
pub type DumpWindow<'a> = &'a dyn Fn(&[String]) -> Result<String, String>;

/// Runs `micwm debug windows`: returns the listing in the given format, or the reason
/// it failed.
pub type ListWindows<'a> = &'a dyn Fn(Format) -> Result<String, String>;

/// Runs `micwm server start` for the daemon behind a socket: returns what to tell the
/// user, or why it did not start.
pub type StartServer<'a> = &'a dyn Fn(&Path) -> Result<String, String>;

/// Runs `micwm onboarding`: shows the setup window where the place says and returns what
/// to print, or why it could not.
pub type ShowOnboarding<'a> = &'a dyn Fn(Place) -> Result<String, String>;

/// Runs `micwm service <command>`: the report, or why it failed.
pub type RunService<'a> = &'a dyn Fn(ServiceCommand) -> Result<Report, String>;

/// Runs [`Action::Open`]: returns what to print, or why it failed.
pub type OpenApp<'a> = &'a dyn Fn() -> Result<String, String>;

/// What the client cannot do by itself; filled in by [`crate::wiring`].
#[derive(Clone, Copy)]
pub struct Seams<'a> {
    /// Runs `micwm server run` and returns when the daemon stopped.
    pub server: &'a dyn Fn(RunOptions) -> anyhow::Result<()>,
    /// Runs `micwm server start`.
    pub start: StartServer<'a>,
    /// Runs `micwm debug windows`.
    pub list_windows: ListWindows<'a>,
    /// Runs `micwm debug dump-window`.
    pub dump_window: DumpWindow<'a>,
    /// Runs `micwm onboarding`.
    pub onboarding: ShowOnboarding<'a>,
    /// Runs `micwm service`.
    pub service: RunService<'a>,
    /// Runs what opening the app from the Finder does.
    pub open: OpenApp<'a>,
}

/// The bundle identifier of `micwm.app`, as `scripts/bundle.sh` writes it.
pub const BUNDLE_ID: &str = "dev.micovi.micwm";

/// Whether this start is the app opened from the Finder or with `open`: no
/// arguments, and stdin is not a terminal (Launch Services connects it to
/// `/dev/null`). `micwm` typed in a terminal without arguments still gets the usage
/// hint.
#[must_use]
pub fn opened_as_app(args: &[String], terminal: bool) -> bool {
    args.is_empty() && !terminal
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

/// The entry point of the binary: the real arguments, the current user's socket (or
/// the one `MICWM_SOCKET` names), the real stdout and stderr.
#[must_use]
pub fn main(seams: Seams<'_>) -> ExitCode {
    let mut args = Vec::new();
    for arg in std::env::args_os().skip(1) {
        args.push(arg.to_string_lossy().into_owned());
    }
    if args == [crate::update::INTERNAL] {
        return match crate::update::helper() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                crate::log::warn(&format!("installer failed: {error:#}"));
                ExitCode::FAILURE
            }
        };
    }
    let terminal = io::stdin().is_terminal();
    let context = Context {
        socket: ServerPaths::socket_for_current_user(),
        pid: i32::try_from(std::process::id()).unwrap_or(0),
        seams,
    };
    let mut out = io::stdout().lock();
    // Do not hold the process-wide stderr lock while the daemon runs. Background
    // workers also log errors and must be able to finish their requests.
    let mut err = io::stderr();
    if opened_as_app(&args, terminal) {
        let open = Invocation {
            action: Action::Open,
            format: Format::Human,
        };
        return ExitCode::from(finish(execute(&open, &context, &mut out), &mut err));
    }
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
    finish(execute(&invocation, context, out), err)
}

/// The exit code of a run, after saying why it failed.
fn finish(result: Result<(), Failure>, err: &mut dyn Write) -> u8 {
    match result {
        Ok(()) => 0,
        Err(failure) => {
            // Nothing can be done when stderr is closed.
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
        Action::Update(action) => {
            let response = crate::update::execute(&context.socket, *action);
            return report(&response, invocation.format, Shape::default(), out);
        }
        Action::Recover => {
            return report(
                &crate::update::recovery_response(),
                invocation.format,
                Shape::default(),
                out,
            );
        }
        Action::Help => return print(out, args::USAGE),
        Action::Version => {
            return print(out, &format!("micwm {}\n", env!("CARGO_PKG_VERSION")));
        }
        Action::ServerRun(options) => {
            return (context.seams.server)(*options)
                .map_err(|error| Failure::new(format!("{error:#}")));
        }
        Action::ServerStart => {
            let message = (context.seams.start)(&context.socket).map_err(Failure::new)?;
            return print_lines(out, message);
        }
        Action::DebugWindows => {
            let listing = (context.seams.list_windows)(invocation.format);
            return print_lines(out, listing.map_err(Failure::new)?);
        }
        Action::DumpWindow(args) => {
            let dump = (context.seams.dump_window)(args);
            return print_lines(out, dump.map_err(Failure::new)?);
        }
        Action::Onboarding(place) => return onboarding(*place, context, out),
        Action::Service(command) => {
            return service(*command, invocation.format, context, out);
        }
        Action::Open => return open_app(context, out),
        Action::Telemetry(command) => return telemetry(*command, invocation.format, out),
        Action::Events => return events(invocation.format, context, out),
        Action::Command(text) => Request::Command { text: text.clone() },
        Action::Ls(_) => Request::Ls,
        Action::Inspect(target) => Request::Inspect {
            target: target.clone(),
        },
        Action::Whoami => Request::Whoami { pid: context.pid },
        Action::Sync => Request::Sync,
        Action::Reload => Request::Reload,
        Action::ServerStatus(_) => Request::Status,
        Action::ServerStop => Request::Stop,
    };
    let shape = match &invocation.action {
        Action::Ls(scope) => Shape {
            scope: *scope,
            detail: Detail::Summary,
        },
        Action::ServerStatus(detail) => Shape {
            scope: Scope::All,
            detail: *detail,
        },
        Action::Help
        | Action::Update(_)
        | Action::Recover
        | Action::Version
        | Action::Command(_)
        | Action::Inspect(_)
        | Action::Whoami
        | Action::Events
        | Action::Sync
        | Action::Reload
        | Action::ServerRun(_)
        | Action::ServerStart
        | Action::ServerStop
        | Action::DebugWindows
        | Action::DumpWindow(_)
        | Action::Onboarding(_)
        | Action::Service(_)
        | Action::Telemetry(_)
        | Action::Open => Shape {
            scope: Scope::All,
            detail: Detail::Summary,
        },
    };
    let mut client = Client::connect(&context.socket).map_err(Failure::new)?;
    let response = client.request(&request).map_err(Failure::new)?;
    report(&response, invocation.format, shape, out)
}

/// Runs `micwm onboarding`; prints nothing when there is nothing to say.
fn onboarding(place: Place, context: &Context<'_>, out: &mut dyn Write) -> Result<(), Failure> {
    let message = (context.seams.onboarding)(place).map_err(Failure::new)?;
    print_unless_empty(out, message)
}

/// Runs what opening the app from the Finder does; prints what it says, if anything.
fn open_app(context: &Context<'_>, out: &mut dyn Write) -> Result<(), Failure> {
    let message = (context.seams.open)().map_err(Failure::new)?;
    print_unless_empty(out, message)
}

/// Runs `micwm service`: the report for people, or the state as one line of JSON.
fn service(
    command: ServiceCommand,
    format: Format,
    context: &Context<'_>,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    let report = (context.seams.service)(command).map_err(Failure::new)?;
    match format {
        Format::Human => print_lines(out, report.message),
        Format::Json => print(out, &encode(&report.state).map_err(Failure::new)?),
    }
}

/// Runs `micwm telemetry` on the current user's `telemetry.json`, without a daemon.
fn telemetry(
    command: TelemetryCommand,
    format: Format,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    use crate::telemetry::{command, key, settings};
    let paths =
        ServerPaths::for_current_user().map_err(|error| Failure::new(format!("{error:#}")))?;
    let path = settings::path(&paths.state);
    let env = settings::environment(|name| std::env::var_os(name));
    let status = command::run(command, &path, env, key().is_some()).map_err(Failure::new)?;
    match format {
        Format::Human => print(out, &command::render(&status)),
        Format::Json => print(out, &encode(&status).map_err(Failure::new)?),
    }
}

/// Prints text as lines, or nothing when it is empty.
fn print_unless_empty(out: &mut dyn Write, text: String) -> Result<(), Failure> {
    if text.is_empty() {
        return Ok(());
    }
    print_lines(out, text)
}

/// How much of an answer is printed for people.
#[derive(Debug, Clone, Copy)]
struct Shape {
    /// What `ls` shows.
    scope: Scope,
    /// What `server status` shows.
    detail: Detail,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            scope: Scope::All,
            detail: Detail::Summary,
        }
    }
}

/// Prints a response and turns an error response into a failure.
fn report(
    response: &Response,
    format: Format,
    shape: Shape,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    let reply = response.clone().into_result();
    match format {
        Format::Json => print(out, &encode(response).map_err(Failure::new)?)?,
        Format::Human => {
            if let Ok(reply) = &reply {
                print(out, &render(reply, response.revision, shape))?;
            }
        }
    }
    reply.map(|_| ()).map_err(Failure::new)
}

fn render(reply: &Reply, revision: u64, shape: Shape) -> String {
    match reply {
        Reply::Done => String::new(),
        Reply::UpdatePending { id } => format!("update {id} pending\n"),
        Reply::Update(view) => crate::update::render(view),
        Reply::Listing(listing) => output::listing(listing, shape.scope),
        Reply::Window(view) => output::window(view),
        Reply::Workspace(view) => output::workspace(view),
        Reply::Status(view) => output::status(view, revision, shape.detail),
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

/// Prints text that must end with a line break.
fn print_lines(out: &mut dyn Write, mut text: String) -> Result<(), Failure> {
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
