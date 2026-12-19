//! Read-only sanity check against the real desktop.
//!
//! It never prompts, focuses, closes, or registers a hotkey, and it prints no window
//! titles. Only `park` writes a frame.
//!
//! - No arguments: the monitors the backend reports, the number of managed apps, and, when the
//!   Accessibility permission is already granted, how each app's windows classify.
//! - `--dump <pid>`: the fixture JSON of that app's focused window.
//! - `--loop`: runs the main loop for a moment to check waking and stopping. Only
//!   without the Accessibility permission, so that no app is observed.
//! - `displays`: every display with its number, UUID, frame, visible frame (both in
//!   Accessibility coordinates), and scale factor.
//! - `park <window-id> <x> <y>`: moves that window's top-left corner there through
//!   the backend, keeping its size, and prints the frame read back 500 ms later.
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

use micwm_core::{Input, Pid, Platform, PlatformError, Rect, WindowId, WindowKind};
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
    writeln!(out, "backend monitors: {:?}", backend.monitors())?;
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

fn print_displays(out: &mut impl Write) -> io::Result<()> {
    let displays = match probe::displays() {
        Ok(displays) => displays,
        Err(error) => return writeln!(out, "displays not read: {error}"),
    };
    for (index, display) in displays.iter().enumerate() {
        writeln!(
            out,
            "{index}: {:?} number={} uuid={} frame={:?} visible={:?} scale={}",
            display.name,
            display.number,
            display.uuid.as_deref().unwrap_or("none"),
            display.frame,
            display.visible,
            display.scale
        )?;
    }
    Ok(())
}

/// One line per monitor the backend would report to the model.
fn print_monitors(out: &mut impl Write) -> io::Result<()> {
    let monitors = match probe::monitors() {
        Ok(monitors) => monitors,
        Err(error) => return writeln!(out, "monitors not read: {error}"),
    };
    for monitor in &monitors {
        writeln!(
            out,
            "monitor: {:?} id={} primary={} frame={:?} usable={:?}",
            monitor.name, monitor.id, monitor.primary, monitor.frame, monitor.usable
        )?;
    }
    Ok(())
}

/// The frame of a window as a sweep of the backend reports it.
fn swept_frame(backend: &mut Backend, window: WindowId) -> Result<Rect, PlatformError> {
    let windows = backend.sweep()?;
    windows
        .iter()
        .find(|info| info.id == window)
        .map(|info| info.frame)
        .ok_or(PlatformError::NoSuchWindow(window))
}

/// Writes a position with the backend's `set_frame`, keeping the window's size, and
/// reads the frame back.
fn park_window(out: &mut impl Write, window: WindowId, x: i32, y: i32) -> io::Result<()> {
    let main_loop = MainLoop::new().map_err(io::Error::other)?;
    let (tx, _rx) = mpsc::channel::<Input>();
    let mut backend = Backend::start(tx, main_loop.waker()).map_err(io::Error::other)?;
    let before = swept_frame(&mut backend, window).map_err(io::Error::other)?;
    let written = Rect::new(x, y, before.w, before.h);
    writeln!(out, "before:    {before:?}")?;
    writeln!(out, "written:   {written:?}")?;
    backend
        .set_frame(window, written)
        .map_err(io::Error::other)?;
    thread::sleep(Duration::from_millis(500));
    let after = swept_frame(&mut backend, window).map_err(io::Error::other)?;
    writeln!(out, "read back: {after:?}")?;
    writeln!(out, "same as written: {}", after == written)
}

fn park(out: &mut impl Write, mut args: impl Iterator<Item = String>) -> io::Result<()> {
    let window = args.next().and_then(|id| id.parse().ok());
    let x = args.next().and_then(|x| x.parse().ok());
    let y = args.next().and_then(|y| y.parse().ok());
    let (Some(window), Some(x), Some(y)) = (window, x, y) else {
        return writeln!(out, "usage: probe park <window-id> <x> <y>");
    };
    match park_window(out, WindowId(window), x, y) {
        Ok(()) => Ok(()),
        Err(error) => writeln!(out, "park failed: {error}"),
    }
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
        Some("displays") => print_displays(&mut out),
        Some("park") => park(&mut out, args),
        Some(_) | None => {
            print_monitors(&mut out)?;
            writeln!(out, "managed apps: {}", probe::managed_apps().len())?;
            match probe::list_windows_explained() {
                Ok(report) => print_report(&mut out, &report),
                Err(error) => writeln!(out, "windows not read: {error}"),
            }
        }
    }
}
