# Development

[Reference](README.md) · [Build](#building-from-source) · [Try a build](#trying-a-build-safely) · [Install](#installing-a-build) · [Manual tests](#manual-test-checklist) · [Checks](#checks-and-previews)

## Building from source

Requires Rust 1.98 or later and macOS on Apple Silicon or Intel.

```sh
cargo build --release          # target/release/micwm
scripts/bundle.sh              # also builds dist/micwm.app
```

`scripts/bundle.sh` signs the bundle with the identity in `MICWM_SIGN_IDENTITY`, or ad
hoc when the variable is unset. macOS ties the Accessibility permission of an ad hoc
signed app to one exact build, so the permission is lost on every rebuild. Sign with a
certificate (a self-signed code signing certificate from Keychain Access is enough) to
keep it:

```sh
MICWM_SIGN_IDENTITY="my signing certificate" scripts/bundle.sh
```

To use this build's CLI, put it on your `PATH`, for example:

```sh
alias micwm="$PWD/target/release/micwm"
```

## Trying a build safely

Do these in order. Each step risks a little more than the one before.

### Look at how windows classify (changes nothing, needs no daemon)

```sh
micwm debug windows
```

```text
ID           PID   KIND      NATIVE  FRAME             APP
window:5121  412   tiled     normal  1280x775+0+25     com.apple.Safari
window:88    977   floating  normal  480x320+200+200   com.apple.systempreferences
```

`tiled` windows will get a place in the layout, `floating` ones are left where they
are, `ignored` ones are never touched. If a normal app window shows as `floating` or
`ignored`, or a popup shows as `tiled`, save its attributes so the rule can be fixed:

```sh
micwm debug dump-window --pid <PID>     # the focused window of that app
sleep 3; micwm debug dump-window        # the focused window of the frontmost app
```

### Watch what it would do (moves nothing, registers no hotkeys)

```sh
micwm server run --dry-run -v
```

The daemon reads the real windows and runs the whole pipeline, but every frame write,
focus change, and close is only logged (`dry run: would set frame of window:5121 to
...`). In a second terminal, try commands and watch the log:

```sh
micwm ls
micwm workspace 2
micwm workspace 1
micwm server stop
```

Check that the frames it would set look sensible for your screen. A dry run keeps its
own state and layout files (`state.json.dry-run`, `layout.json.dry-run`) and never
asks for the permission.

Only what touches windows is held back. The menu bar item and the settings window of a
dry run work for real: the window writes your real `settings.json` and telemetry
choices and can turn starting at login on or off, as the menu's items can.

### Run it for real, in a terminal

```sh
micwm server run --no-hotkeys -v      # first: commands from the CLI only
micwm server run -v                   # then: with hotkeys
```

Keep the terminal visible. Ctrl-C puts every parked window back and exits.

Once it works, `open dist/micwm.app` starts the daemon without a terminal (the app has
no Dock icon and no window; stop it with `micwm server stop`). The app needs its own
Accessibility grant. To install it with a LaunchAgent, see
[Installing a build](#installing-a-build).

## Installing a build

`scripts/install.sh` copies `dist/micwm.app` to `~/Applications` and runs its
`micwm service install`. It is prepared, not run for you: without `--yes` it only
prints what it would do.

1. Build and sign the app with a real identity, so the Accessibility grant survives
   rebuilds. List the identities you have, then build with one of them:

   ```sh
   security find-identity -v -p codesigning
   MICWM_SIGN_IDENTITY="<name from the list>" scripts/bundle.sh
   ```

   A self-signed code signing certificate made in Keychain Access is enough.
2. Look at the plan, then install:

   ```sh
   scripts/install.sh          # prints the steps, changes nothing
   scripts/install.sh --yes    # copies the app to ~/Applications/micwm.app and
                               # runs its `micwm service install`
   ```

3. Grant Accessibility to `~/Applications/micwm.app` in System Settings > Privacy &
   Security > Accessibility (add it with `+` if it is not listed). The grant your
   terminal has does not carry over. The daemon starts working as soon as the grant is
   there.

The agent runs `micwm.app/Contents/MacOS/micwm server run` with `RunAtLoad` and
restarts it only after a crash (`KeepAlive` with `SuccessfulExit` false). It reads
`~/.config/micwm/init.lua` and `~/.local/state/micwm/` as a shell-started daemon does
(launchd sets no `XDG_*` variables; if your shell does, the two disagree), and the CLI
finds its socket in the same per-user temp dir.

```sh
tail -f ~/Library/Logs/micwm/micwm.log                 # the daemon's log
micwm server status                                     # is it running?
micwm server stop                                       # stop until the next login
micwm server start                                      # start it again now, through launchd
scripts/uninstall.sh          # prints the steps, changes nothing
scripts/uninstall.sh --yes    # runs `micwm service uninstall`; the app, config,
                              # logs, and layout stay
```

After rebuilding, run `scripts/install.sh --yes` again to copy the new app; with the
same signing identity the grant stays.

## Manual test checklist

Ordered by risk. Run the daemon with `-v` in a visible terminal, and after each step
look at `micwm server status` (`ax errors`, `hotkeys`) and the log.

1. **Hotkeys arrive.** `micwm server run --dry-run -v` registers none, so use
   `micwm server run -v` with one or two normal windows open. Press `alt-h`: the log
   shows `hotkey <n>: focus left`. `micwm server status` shows `hotkeys ok` or the
   chords that were refused.
2. **Frame writes on normal windows.** Open two Safari or Terminal windows. They split
   the screen with 8-point gaps and no overlap. `alt-shift-l` exchanges them;
   `alt-r`, `h`, `escape` resizes.
3. **Fixed-size windows.** Open System Settings (cannot be resized freely) and
   Calculator. Check with `micwm debug windows` how each classifies. A window that is
   tiled and refuses its size keeps its own size, and the log shows no loop of writes
   to it.
4. **Parking and restore.** `alt-2`: the windows vanish to the bottom-right corner.
   `alt-1`: they come back to the same frames. Check
   `cat ~/.local/state/micwm/state.json` while on workspace 2, then Ctrl-C there: the
   windows return and the file is gone.
5. **Crash recovery.** On workspace 2 run `kill -9 <pid>`. The windows of workspace 1
   stay parked. Start the daemon again: they are written back on screen, then parked
   again, because the saved layout has workspace 2 on screen; `alt-1` shows them.
   `micwm server stop` puts them all on screen.
6. **Layout across a restart.** Spread windows over workspaces 1 and 2, `micwm server
   stop`, start again: the same windows are on the same workspaces, in the same
   places. Close one window while stopped: its split is gone after the start.
7. **Native tabs.** In Finder or Terminal open a second tab (`cmd-t`), switch tabs,
   drag a tab out into its own window. Expected: one tile per visible window, no tile
   for a background tab.
8. **Native fullscreen.** Put a window into fullscreen (green button) and back. It
   leaves the layout, the others fill the space, and it returns to the layout after.
9. **Focus commands.** `alt-h/j/k/l` between three windows of different apps; the
   right window is raised and takes keyboard input. `micwm focus finder`.
10. **Lock and unlock.** Lock the screen (`ctrl-cmd-q`), unlock. No window was dropped
    (`micwm ls` before and after), and the layout is unchanged.
11. **A hung app.** `kill -STOP <pid of an app>`, then `alt-2` and `alt-1`. Other
    windows move at once; `ax errors` counts timeouts; nothing is removed from
    `micwm ls`. `kill -CONT <pid>`, then `micwm sync`: the window is placed again.
12. **Dock show and hide.** Toggle Dock hiding (`alt-cmd-d`). The layout takes the new
    usable area; if not, `micwm sync` does it.
13. **A second Chrome profile.** With one Chrome window tiled, open a window of another
    profile from the Profiles menu, once with that profile already loaded and once
    after closing all its windows. Each time the two windows end up side by side
    without any action, and the log shows `window:<id> settled, by: Time` about a
    second after `window appeared`. Then open another window and drag it by its title
    bar within that second: it stays where you drop it, and the log shows
    `settled, by: User`.

With two displays, also:

14. **Two displays.** After the start each display shows a workspace of its own
    (`micwm ls` ends with the monitors). Put one window on each display. On the first
    display press `alt-3`, then `alt-1`: the window there is parked and comes back,
    and the window on the other display never moves. While workspace 3 is shown, look
    at both displays: no sliver of the parked window on the other display.
15. **Drag to the other display.** Drag a tiled window so that its center is on the
    other display. Nothing is tiled while you drag. On release it is tiled there, the
    display it left closes the gap, and `micwm ls` lists it on the workspace shown
    there.
16. **Monitor commands.** `micwm focus-monitor next`, `micwm move-to-monitor next`,
    and `micwm move-workspace-to-monitor next` each do what [Monitors](workspaces.md#monitors)
    says. With no display on that side (`micwm focus-monitor up` with displays side
    by side) nothing happens and the exit code is 0.
17. **Unplug and replug.** Unplug the second display: its windows are parked, and
    `micwm ls` lists its workspaces on the remaining display with `VISIBLE` `no`.
    Show one of them with `micwm workspace <name>`. Replug: the workspaces and their
    windows are back on the second display where they were.
18. **Crash with two displays.** With a hidden workspace that has windows on each
    display, run `kill -9 <pid>`, start again, then `micwm server stop`: every window
    is on screen on the display it was on.

If a window is classified incorrectly, `micwm debug dump-window --pid <PID>`
produces the same format as the [test fixtures](../crates/macos/fixtures/).
Remove private information before sharing the output.

## Checks and previews

To preview the native update window without a daemon, network requests or changes
to an installation, render the sample states in light and dark mode.

```sh
cargo run -p micwm-macos --example update -- /tmp/micwm-update-previews
```

```sh
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --workspace
cargo deny check
```

`cargo test` starts the real binary a few times as
`micwm server run --dry-run --no-hotkeys` on a socket in a temp directory. It moves no
window, registers no hotkey, and never asks for the permission.

Layout: `crates/core` (model and layout, no macOS code), `crates/ipc` (protocol),
`crates/macos` (Accessibility, hotkeys, main loop), `crates/config` (`init.lua`),
`crates/micwm` (daemon, CLI, wiring). The design is in
`docs/superpowers/specs/2026-12-14-micwm-design.md`, that of multiple displays in
`docs/superpowers/specs/2026-12-19-multi-monitor-design.md`.

To look at the setup window without a daemon: `cargo run -p micwm-macos --example
onboarding`, or `-- --snapshot <dir>` to render every step to PNG in light and dark.
