//! Renders the shortcuts overlay for a config, without a daemon.
//!
//! - `shortcuts <dir>`: writes `shortcuts-light.png` and `shortcuts-dark.png` for the
//!   config in `~/.config/micwm/init.lua`, or the defaults without one.
//! - `shortcuts --show <seconds>`: shows it at the right edge of the primary screen.
//!
//! ```sh
//! cargo run -p micwm --example shortcuts -- /tmp/shortcuts
//! ```

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use micwm::onboarding::keys::cheatsheet;
use micwm_core::DEFAULT_MODE;
use micwm_macos::{MainLoop, ShortcutsOverlay};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = micwm_config::load(&micwm_config::default_path())
        .unwrap_or_else(|_| micwm_config::default_config());
    let sheet = cheatsheet(&config, DEFAULT_MODE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let main_loop = MainLoop::new()?;
    let overlay = ShortcutsOverlay::new()?;
    if let [flag, seconds] = args.as_slice()
        && flag == "--show"
    {
        let monitors = micwm_macos::probe::monitors()?;
        let area = monitors
            .get(micwm_core::monitor::primary(&monitors))
            .ok_or("no screen")?
            .usable;
        overlay.show(&sheet, area);
        let waker = main_loop.waker();
        let seconds = seconds.parse()?;
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(seconds));
            waker.stop();
        });
        main_loop.run(|| {});
        return Ok(());
    }
    let dir = PathBuf::from(
        args.first()
            .ok_or("usage: shortcuts <dir> | --show <seconds>")?,
    );
    std::fs::create_dir_all(&dir)?;
    for (dark, name) in [(false, "light"), (true, "dark")] {
        let png = overlay
            .render(&sheet, 1100.0, dark)
            .ok_or("rendering failed")?;
        std::fs::write(dir.join(format!("shortcuts-{name}.png")), png)?;
    }
    Ok(())
}
