//! Where the window system, the config loader, and the hotkeys are plugged in.
//!
//! # Who owns what
//!
//! Everything that is not `Send` lives on the main thread, inside the closure handed
//! to [`MainLoop::run`]:
//!
//! ```text
//! MainLoop::run(closure)
//! └─ Server<P>                 P is MacDesktop, or DryRun<MacDesktop> with --dry-run
//!    ├─ Daemon<P>
//!    │  ├─ P ─ MacDesktop ─ Backend      (window system; one owner)
//!    │  ├─ Box<dyn HotkeySink> ─ CarbonSink ─ Hotkeys   (or Disabled)
//!    │  └─ Box<dyn ConfigSource> ─ FileConfig
//!    └─ the socket and the receiving end of the queue
//! ```
//!
//! The [`Backend`] has a single owner, the daemon's platform. What the wiring needs
//! from it after the hand-over goes through the [`Desktop`] trait instead of a second
//! handle: the Accessibility state and error counters ([`Desktop::status`], read for
//! every `server status` and after each wake until the permission is there), the
//! non-blocking sweep for `sync` ([`Desktop::list_windows`]), and the wait for the
//! last frame writes at shutdown ([`Desktop::flush`], called by the daemon itself
//! right after it put parked windows back).
//!
//! # Threads
//!
//! - **Main:** the `AppKit` run loop. Hotkey presses, menu bar clicks, and workspace
//!   notifications arrive here, and so does what the keyboard monitor sees in other
//!   apps ([`watch_keyboard`]). Each wake runs the closure, which pumps the server
//!   until the queue is empty, so coalesced wakes lose nothing. The model is only
//!   ever touched here.
//! - **`micwm-socket`, `micwm-client`:** turn request lines into queue inputs.
//! - **`micwm-signals`:** turns SIGINT and SIGTERM into a shutdown input.
//! - **`micwm-inputs`:** forwards the backend's [`micwm_core::Input`]s into the queue.
//! - **One per app** (inside the backend): all Accessibility calls for that app.
//! - **`hud delay`:** one per hold of the workspace modifier, then one after another
//!   while the workspace strip shows; sleeps 200 ms and then tells the daemon, which
//!   shows the strip or checks that the modifier is still held.
//! - **`micwm-grant`:** only while the permission is missing; looks once a second
//!   whether it was granted and then wakes the main thread.
//! - **`micwm-telemetry`:** sends anonymous usage and, with consent, crash reports
//!   ([`crate::telemetry`]); real runs of the official app only. Never touches the
//!   model.
//!
//! Every send on the queue wakes the main loop through its [`Waker`].
//!
//! # Start and stop
//!
//! The socket is bound first, so a second daemon fails before anything else exists.
//! `stop`, SIGINT, and SIGTERM all end in the daemon's shutdown: parked windows are
//! written back, the backend is flushed, hotkeys are released, the socket and the
//! state file are removed. Then the run loop is stopped and `server run` returns.
//! "Restart micwm" in the menu bar takes the same way out and then starts the daemon
//! again ([`restart`]).

pub(crate) mod config;
mod debug;
mod desktop;
mod hotkeys;
pub(crate) mod menu;
mod open;
pub(crate) mod restart;
mod service;
mod start;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::thread;
use std::time::Duration;

use anyhow::Context;
use micwm_macos::{Backend, InputMonitor, MainLoop, MenuBarItem, ReopenWatch, Waker, Watched};

use self::config::FileConfig;
use self::desktop::{MacDesktop, StatusMenu};
use self::hotkeys::{CarbonSink, Disabled};
use self::menu::{MenuContext, MenuRefresh};
use self::restart::AfterStop;
use crate::cli::Seams;
use crate::cli::args::{HotkeyMode, RunOptions, Verbosity, Writes};
use crate::daemon::Flow;
use crate::dry_run::DryRun;
use crate::hud::Gate;
use crate::queue::{DaemonInput, DaemonSender, queue_with_waker};
use crate::seams::{Desktop, HotkeySink};
use crate::server::{Bound, Server, ServerPaths, ServerSetup};
use crate::settings::{Files, Opener};
use crate::{log, signals};

/// The seams of this build: the macOS backend, `init.lua`, and Carbon hotkeys.
#[must_use]
pub fn seams() -> Seams<'static> {
    Seams {
        server: &run_server,
        start: &start::start_server,
        list_windows: &debug::list_windows,
        dump_window: &debug::dump_window,
        onboarding: &crate::onboarding::run_command,
        service: &service::run_service,
        open: &open::open_app,
    }
}

const GRANT_STEPS: &str = "\
micwm needs the Accessibility permission to see and move windows.
  1. Open System Settings > Privacy & Security > Accessibility
     (on macOS 27 the pane may be named \"Device Control and Data Access\").
  2. Turn on the entry for the app micwm runs in: your terminal when you started
     it from a shell, or micwm when you opened micwm.app.
  micwm keeps running and starts managing windows as soon as the permission is
  there. Until then it touches no window. If nothing happens after the grant, stop
  it (Ctrl-C) and start it again.";

/// Tells the user where the permission stands. Only a real run may show the system
/// prompt: a dry run reports and never asks.
fn report_permission(trusted: bool, writes: Writes) {
    if trusted {
        log::info("Accessibility permission: granted");
        return;
    }
    match writes {
        Writes::Real => {
            // The answer is known to be no; the call is made for its prompt.
            let _ = micwm_macos::request_accessibility();
            log::info(GRANT_STEPS);
        }
        Writes::DryRun => log::info(
            "Accessibility permission: missing. A dry run does not ask for it; \
             without it no window can be read, so there is nothing to show. \
             `micwm debug windows` explains how to grant it.",
        ),
    }
}

/// The sink for the active mode's bindings. Without hotkeys not even the Carbon event
/// handler is installed. A system that refuses the handler does not stop the daemon:
/// it runs without hotkeys and says so in the log and in `server status`.
fn hotkey_sink(options: RunOptions, presses: &DaemonSender) -> Box<dyn HotkeySink> {
    match (options.writes, options.hotkeys) {
        (Writes::DryRun, HotkeyMode::Register | HotkeyMode::Off) => {
            Box::new(Disabled::by_option("--dry-run"))
        }
        (Writes::Real, HotkeyMode::Off) => Box::new(Disabled::by_option("--no-hotkeys")),
        (Writes::Real, HotkeyMode::Register) => match CarbonSink::new(presses.clone()) {
            Ok(sink) => Box::new(sink),
            Err(error) => Box::new(Disabled::by_error(&error)),
        },
    }
}

/// Wakes the main thread once the Accessibility permission has been granted, so the
/// backend starts without waiting for the next request or app switch.
fn watch_for_grant(waker: Waker) {
    let spawned = thread::Builder::new()
        .name("micwm-grant".to_owned())
        .spawn(move || {
            while !micwm_macos::accessibility_trusted() {
                thread::sleep(Duration::from_secs(1));
            }
            waker.wake();
        });
    if let Err(error) = spawned {
        log::warn(&format!(
            "cannot watch for the Accessibility permission: {error}; \
             run `micwm sync` after granting it"
        ));
    }
}

/// What the keyboard monitor calls for each report: passes on to the daemon what the
/// [`Gate`] lets through. It runs for every key press in every app, and for one the
/// gate holds back it does nothing but the gate's check.
fn forward_watched(sender: DaemonSender) -> impl Fn(Watched) {
    let gate = Cell::new(Gate::default());
    move |watched| {
        let mut current = gate.get();
        let pass = current.pass(watched);
        gate.set(current);
        if pass {
            // The daemon may be stopping; nothing is lost.
            let _ = sender.send(DaemonInput::Watched(watched));
        }
    }
}

/// Watches modifiers, keys and the pointer in other apps for the workspace strip,
/// until the returned monitor is dropped. Without a monitor the strip never shows and
/// everything else works.
fn watch_keyboard(sender: DaemonSender) -> Option<InputMonitor> {
    let monitor = micwm_macos::watch_input(forward_watched(sender));
    if monitor.is_none() {
        log::warn("cannot watch the keyboard; the workspace strip stays off");
    }
    monitor
}

/// State shared between startup, the daemon and the restart handoff.
struct Updates {
    trial: Option<u64>,
    sender: DaemonSender,
    cache: PathBuf,
    handoff: crate::update::Handoff,
    writes: Writes,
}

/// Runs the main loop until the server stops. Takes the server, and with it the
/// backend and the hotkeys, into the loop's closure; they are dropped on the main
/// thread when the loop ends.
fn drive<P: Desktop + 'static>(main_loop: MainLoop, mut server: Server<P>, updates: Updates) {
    server.daemon_mut().update_boot = updates.trial;
    let policy = server.daemon().update_policy();
    match crate::update::Controller::start(
        updates.sender,
        updates.cache,
        updates.handoff,
        updates.writes,
        policy,
    ) {
        Ok(worker) => server.daemon_mut().updates = Some(worker),
        Err(error) => log::warn(&format!("cannot start update worker: {error:#}")),
    }
    let waker = main_loop.waker();
    let mut trusted = server.daemon().desktop_status().accessibility;
    if !trusted {
        watch_for_grant(waker.clone());
    }
    main_loop.run(move || {
        if !trusted && server.daemon().desktop_status().accessibility {
            trusted = true;
            log::info("Accessibility permission: granted; reading windows now");
        }
        if server.pump() == Flow::Stop {
            waker.stop();
        }
    });
}

/// What the menu bar item's menu acts on.
fn menu_context(
    daemon: DaemonSender,
    (config, state): (&Path, &Path),
    after_stop: Rc<Cell<AfterStop>>,
    open_settings: Rc<dyn Fn()>,
) -> MenuContext {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    MenuContext {
        daemon,
        config: config.to_owned(),
        log: crate::service::log_file(home.as_deref()),
        after_stop,
        plist: home
            .as_deref()
            .map_or_else(PathBuf::new, crate::service::plist_path),
        set_login: Box::new(service::set_login),
        telemetry: crate::telemetry::settings::path(state),
        telemetry_env: crate::telemetry::settings::environment(|name| std::env::var_os(name)),
        open_settings,
        refresh_menu: MenuRefresh::default(),
    }
}

/// Opens the settings window on the daemon's two files, for the `settings` command
/// and the menu's item alike. Both call it on the main thread.
fn settings_opener(files: Files, daemon: DaemonSender, menu: Weak<MenuContext>) -> Rc<dyn Fn()> {
    Rc::new(move || {
        // The context outlives the menu and the daemon that call this.
        let Some(menu) = menu.upgrade() else {
            return;
        };
        crate::settings::open(&Opener {
            files: files.clone(),
            daemon: daemon.clone(),
            menu,
        });
    })
}

/// The menu's context, which also opens the settings window. The menu opens the
/// window and the window uses the menu's context, so the opener holds the context
/// weakly: the caller keeps the context alive.
fn shared_context(
    sender: &DaemonSender,
    config: &FileConfig,
    state: &Path,
    after_stop: &Rc<Cell<AfterStop>>,
) -> Rc<MenuContext> {
    Rc::new_cyclic(|menu| {
        menu_context(
            sender.clone(),
            (config.path(), state),
            Rc::clone(after_stop),
            settings_opener(Files::of(config), sender.clone(), Weak::clone(menu)),
        )
    })
}

/// Logs the version, whether this is a dry run, and the files in use.
fn announce_start(writes: Writes, paths: &ServerPaths, config: &FileConfig) {
    log::info(&format!(
        "micwm {} starting{}: socket {}, state {}, config {}",
        env!("CARGO_PKG_VERSION"),
        match writes {
            Writes::Real => "",
            Writes::DryRun => " as a DRY RUN (no window is moved, focused, or closed)",
        },
        paths.socket.display(),
        paths.state.display(),
        config.path().display(),
    ));
}

fn prepare_start(writes: Writes) -> anyhow::Result<Option<u64>> {
    if writes == Writes::DryRun {
        return Ok(None);
    }
    let exe = std::env::current_exe()?;
    match crate::update::startup()? {
        crate::update::Startup::Trial(id) => Ok(Some(id)),
        crate::update::Startup::Normal => Ok(None),
        crate::update::Startup::Restored => {
            restart::at(&exe)?;
            Ok(None)
        }
    }
}

/// `micwm server run`.
fn run_server(options: RunOptions) -> anyhow::Result<()> {
    log::set_verbose(match options.verbosity {
        Verbosity::Verbose => true,
        Verbosity::Quiet => false,
    });
    let trial = prepare_start(options.writes)?;
    let paths = ServerPaths::for_current_user()?;
    let paths = match options.writes {
        Writes::Real => paths,
        Writes::DryRun => paths.for_dry_run(),
    };
    let main_loop = MainLoop::new().context("preparing the main loop")?;
    let waker = main_loop.waker();
    let wake = waker.clone();
    let (sender, inputs) = queue_with_waker(move || wake.wake());
    // Fails when a daemon is already running, before anything touches the desktop.
    let bound = Bound::bind(&paths, &sender, inputs)?;
    signals::forward_shutdown(&sender).context("installing the signal handler")?;

    let config = FileConfig::from_env();
    announce_start(options.writes, &paths, &config);
    // Inert in a dry run and in builds without an app key.
    crate::telemetry::start(&paths.state, options.writes);
    let platform_inputs = sender
        .platform_inputs()
        .context("starting the input thread")?;
    let backend = Backend::start(platform_inputs, waker).context("starting the backend")?;
    let trusted = backend.trusted();
    // The setup window asks for the permission itself, on its button.
    if trial.is_none()
        && !crate::onboarding::first_run(&paths, config.path(), options.writes, trusted)
    {
        report_permission(trusted, options.writes);
    }
    let hotkeys = hotkey_sink(options, &sender);
    let after_stop = Rc::new(Cell::new(AfterStop::Exit));
    // Lives until this function ends.
    let context = shared_context(&sender, &config, &paths.state, &after_stop);
    let open_settings = Rc::clone(&context.open_settings);
    let menu_bar = match MenuBarItem::new() {
        Ok(item) => Some(StatusMenu::new(item, Rc::clone(&context))),
        Err(error) => {
            log::warn(&format!("no menu bar item: {error}"));
            None
        }
    };
    // Both kept for as long as the daemon runs.
    let _reopen = ReopenWatch::new(show_setup);
    let _keyboard = watch_keyboard(sender.clone());
    let handoff = crate::update::Handoff::default();
    let overlay_sender = sender.clone();
    let updates = Updates {
        trial,
        sender,
        cache: paths.state.with_file_name("updates.json"),
        handoff: Rc::clone(&handoff),
        writes: options.writes,
    };

    let desktop = MacDesktop::new(backend, menu_bar, overlay_sender, open_settings);
    let config = Box::new(config);
    match options.writes {
        Writes::Real => drive(
            main_loop,
            bound.start(ServerSetup {
                platform: desktop,
                config,
                hotkeys,
            }),
            updates,
        ),
        Writes::DryRun => drive(
            main_loop,
            bound.start(ServerSetup {
                platform: DryRun::new(desktop),
                config,
                hotkeys,
            }),
            updates,
        ),
    }
    log::info("stopped");
    if let Some((session, saved)) = handoff.borrow_mut().take() {
        return session.restart(saved);
    }
    match after_stop.get() {
        AfterStop::Exit => Ok(()),
        AfterStop::Restart => restart::restart(),
    }
}

/// Opens the setup window when micwm.app is opened again from the Finder while the
/// daemon runs.
fn show_setup() {
    if let Err(error) = crate::onboarding::run_command(crate::cli::args::Place::Auto) {
        log::warn(&format!("cannot open the setup window: {error}"));
    }
}

#[cfg(test)]
mod tests {
    use micwm_core::{Modifier, Modifiers};

    use super::*;
    use crate::queue::queue;

    const ALT: Modifiers = Modifiers::NONE.with(Modifier::Alt);

    #[test]
    fn the_monitor_s_reports_reach_the_daemon_through_the_gate() {
        let (sender, inputs) = queue();
        let forward = forward_watched(sender);
        forward(Watched::Key);
        forward(Watched::Pointer);
        assert_eq!(inputs.try_iter().count(), 0, "nothing while typing");

        forward(Watched::Modifiers(ALT));
        forward(Watched::Key);
        forward(Watched::Key);
        forward(Watched::Pointer);
        forward(Watched::Modifiers(Modifiers::NONE));
        forward(Watched::Key);
        let mut got = Vec::new();
        for input in inputs.try_iter() {
            got.push(format!("{input:?}"));
        }
        assert_eq!(
            got,
            vec![
                format!("Watched(Modifiers({ALT:?}))"),
                "Watched(Key)".to_owned(),
                format!("Watched(Modifiers({:?}))", Modifiers::NONE),
            ]
        );
    }

    #[test]
    fn a_report_for_a_daemon_that_is_gone_is_dropped() {
        let (sender, inputs) = queue();
        drop(inputs);
        let forward = forward_watched(sender);
        forward(Watched::Modifiers(ALT));
        forward(Watched::Key);
    }

    #[test]
    fn off_the_main_thread_there_is_no_monitor() {
        let (sender, inputs) = queue();
        let installed = thread::spawn(move || watch_keyboard(sender).is_some()).join();
        assert_eq!(installed.ok(), Some(false));
        assert_eq!(inputs.try_iter().count(), 0);
    }
}
