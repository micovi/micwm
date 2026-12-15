//! Read-only sanity check against the real desktop.
//!
//! It never prompts, writes a frame, focuses, closes, or registers a hotkey, and it
//! prints no window titles.
//!
//! - No arguments: the screen rect, the number of managed apps, and, when the
//!   Accessibility permission is already granted, how each app's windows classify.
//! - `--dump <pid>`: the fixture JSON of that app's focused window.
//! - `--loop`: runs the main loop for a moment to check waking and stopping. Only
//!   without the Accessibility permission, so that no app is observed.
//!
//! ```sh
//! cargo run -p micwm-macos --example probe
//! ```

use std::cell::Cell;
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use micwm_core::{Input, Pid, Platform, WindowKind};
use micwm_macos::probe::{self, ExplainedReport};
use micwm_macos::{Backend, MainLoop};

fn kind_name(kind: WindowKind) -> &'static str {
    match kind {
        WindowKind::Tiled => "tiled",
        WindowKind::Floating => "floating",
        WindowKind::Ignored => "ignored",
    }
}

fn print_report(out: &mut impl Write, explained: &ExplainedReport) -> io::Result<()> {
    let report = &explained.report;
    writeln!(
        out,
        "apps asked: {}, windows: {}, timeouts: {}, failures: {}",
        report.apps,
        report.windows.len(),
        report.timeouts,
        report.failures
    )?;
    let mut counts: BTreeMap<(String, &str), usize> = BTreeMap::new();
    for window in &report.windows {
        let key = (window.attributes.bundle_id.clone(), kind_name(window.kind));
        *counts.entry(key).or_default() += 1;
    }
    for ((bundle_id, kind), count) in counts {
        writeln!(out, "{count:>3} {kind:<8} {bundle_id}")?;
    }
    for failure in &explained.failed {
        writeln!(out, "failed: {failure}")?;
    }
    Ok(())
}

/// Starts an inert backend and the main loop, wakes it from another thread, stops it.
fn check_loop(out: &mut impl Write) -> io::Result<()> {
    let main_loop = MainLoop::new().map_err(io::Error::other)?;
    let waker = main_loop.waker();
    let (tx, rx) = mpsc::channel::<Input>();
    let backend = Backend::start(tx, waker.clone()).map_err(io::Error::other)?;
    writeln!(out, "backend trusted: {}", backend.trusted())?;
    writeln!(out, "backend screen: {:?}", backend.screen())?;
    let wakes = Rc::new(Cell::new(0u32));
    let inputs = Rc::new(Cell::new(0usize));
    let (seen_wakes, seen_inputs) = (Rc::clone(&wakes), Rc::clone(&inputs));
    let pinger = thread::spawn(move || {
        for _ in 0..3 {
            thread::sleep(Duration::from_millis(100));
            waker.wake();
        }
        thread::sleep(Duration::from_millis(100));
        waker.stop();
    });
    main_loop.run(move || {
        let _keep = &backend;
        seen_wakes.set(seen_wakes.get() + 1);
        seen_inputs.set(seen_inputs.get() + rx.try_iter().count());
    });
    let _ = pinger.join();
    writeln!(
        out,
        "main loop returned after {} wakes and {} inputs",
        wakes.get(),
        inputs.get()
    )
}

fn main() -> io::Result<()> {
    let mut out = io::stdout().lock();
    let trusted = micwm_macos::accessibility_trusted();
    writeln!(out, "accessibility trusted: {trusted}")?;
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--loop") if trusted => writeln!(out, "--loop only runs without the permission"),
        Some("--loop") => check_loop(&mut out),
        Some("--dump") => {
            let pid = args.next().and_then(|pid| pid.parse().ok()).unwrap_or(0);
            match probe::dump_window(Pid(pid)) {
                Ok(json) => writeln!(out, "{json}"),
                Err(error) => writeln!(out, "dump failed: {error}"),
            }
        }
        Some(_) | None => {
            writeln!(out, "screen: {:?}", probe::screen())?;
            writeln!(out, "screen frame: {:?}", probe::screen_frame())?;
            writeln!(out, "managed apps: {}", probe::managed_apps().len())?;
            match probe::list_windows_explained() {
                Ok(report) => print_report(&mut out, &report),
                Err(error) => writeln!(out, "windows not read: {error}"),
            }
        }
    }
}
