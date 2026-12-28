# Troubleshooting and updates

[Reference](README.md) · [Restore windows](#restore-windows-and-release-shortcuts) · [Updates](#updates) · [Known limits](#known-limits)

If windows never tile, check [Accessibility](README.md#the-accessibility-permission).
If a shortcut does nothing, check `micwm server status` for conflicting bindings.

## Restore windows and release shortcuts

Windows of hidden workspaces sit in a corner of their display with one point visible.
To get them back:

1. `micwm server stop`, or Ctrl-C in the daemon's terminal, or `kill <pid>` (SIGTERM).
   All three write every parked window back to its on-screen frame and wait for the
   apps to carry that out before the process exits. Closing the daemon's terminal
   (SIGHUP) does the same. Frames an app did not confirm within three seconds stay
   in the state file and are written again at the next start.
2. If the daemon crashed or was killed with `kill -9`: the on-screen frame of every
   parked window is saved in `~/.local/state/micwm/state.json` each time it changes.
   Start the daemon again (`micwm server run --no-hotkeys`); it writes those frames
   back before it does anything else, and tries again after its first window scan.
   It then restores the saved layout (see [Workspaces](workspaces.md#workspaces)), which parks the
   windows of hidden workspaces again; `micwm server stop` puts everything on screen.
3. If that does not help: the window is still listed in Mission Control and in the
   app's Window menu. Window > Move & Resize > Fill (or Window > Zoom) brings it back.

If hotkeys get in the way, `micwm server stop` from any terminal releases them. If the
daemon does not answer, `pkill -TERM -x micwm` does the same.

## Updates

The signed Apple Silicon app checks GitHub for the latest stable release once
every 24 hours, including across restarts. A dot in the menu bar means a newer
version is available. Choose **Update to micwm …** to review it or **Check for
Updates…** for a fresh check. Background checks never open a window.

The update window shows the installed and available versions and a plain-text
preview of the release notes. Scroll in **What’s new** for longer notes or use
**View on GitHub** to read the full release. **Later** closes the window.
**Install and Restart** authorizes only the displayed version. You can reopen
the window from the menu to follow a download or verification in progress.

```sh
micwm update check
micwm update check --json
micwm update install
```

With `--json`, both commands return one final response, including on failure.
A check needs a public release. If the repository is private or no public release
exists yet, micwm reports that it cannot check. It never uses GitHub credentials.

To disable automatic checks, set `m.set { update_check = "manual" }` in
`init.lua` and run `micwm reload`. Use `"daily"` to resume. A startup config
error pauses automatic checks until the config loads successfully. A failed
reload keeps the previous setting. Dry runs and local development builds can
check manually.

For a Homebrew installation, use `brew upgrade --cask micovi/tap/micwm`.
For a direct installation, the app must be the official, user-owned
`micwm.app` in a writable directory. Run the CLI from that same app. If no
daemon is running, the updater tests the new version in isolation and leaves
the daemon stopped.

### If an update fails

micwm checks the ZIP checksum, signing identity, version and Gatekeeper assessment,
then tests startup before swapping bundles. It keeps the old app until the new one
responds correctly. If startup fails, it attempts to restore the previous version.
A running LaunchAgent restarts through launchd. Without an agent, micwm restarts
directly from its original path.

An interrupted update normally recovers on the next launch. If the new app cannot
launch and the installer is gone, keep both copies. With the daemon stopped, run
the retained executable using the installation directory and transaction ID
from the error or the log. For example, replace `<id>` in

```sh
"$HOME/Applications/.micwm.update/<id>/micwm.app/Contents/MacOS/micwm" update recover
```

Recovery checks the pending transaction, both directory identities and the
signature of the old copy before swapping back. It leaves the daemon stopped.
If recovery refuses, keep both copies and the transaction record for diagnosis.

## Known limits

- A parked window is put at the first of three places where it shows on no other
  display: the bottom-right corner of its display's usable area; else the bottom-left
  corner of that area; else the bottom-right corner of the display that reaches
  furthest right, then furthest down, which may be another display than its own. The
  corner is that of the usable area, so with the Dock at the bottom a parked window
  shows as a one-point strip beside the Dock.
- One set of workspaces serves all displays; there is no separate set per display. A
  workspace cannot be pinned to a display from `init.lua`: it belongs to the display
  that had the focus when it was created, until `move-workspace-to-monitor` moves it.
- `move <direction>` stays inside a workspace. Use `move-to-monitor` to cross to
  another display.
- A window dragged to another display is not tiled there before the pointer is
  released. At the release micwm reads the focused window of the app in front; a
  window dragged while its app stayed in the background may follow only at the next
  release.
- After a command focused an empty display, a click on the window macOS still counts
  as focused does not bring the focus back to it. Focus another window first, or use
  `focus-monitor`.
- Displays without the focus are not dimmed.
- A display for which macOS gives no UUID is left out and logged; a window on it
  counts as on the primary display.
- A window keeps the classification (tiled or floating) it got when it was first
  seen; only an ignored window is classified again. Use `float` to change it.
- Layout: binary split only. `layout niri` is refused.
- A window that refuses its size (fixed-size or with a minimum size) keeps the size it
  chose; the rest of the layout is not rearranged around it, so it can overlap.
- A new tiled window that its app moves within the first second is put back, up to four
  times. One that its app moves later stays where the app put it until `retile` or the
  next layout change.
- Parked windows leave a one-point sliver in a corner and appear small in Mission
  Control.
- Bound chords are taken from every app while the daemon runs (`alt-h` no longer types
  a character). A chord another app already holds is not registered; `micwm server
  status` names it.
- Native fullscreen and minimized windows leave the layout and return when that ends.
- After a restart only windows with the same window ID, process, and app return to
  their place (see [Workspaces](workspaces.md#workspaces)); after a reboot or an app restart they
  are new windows.
- Choosing a workspace named `back` in the menu bar shows it, but `workspace back`
  typed or bound always means the previous workspace.
- `micwm sync` answers at once; the window list follows within two seconds.

Less tested so far: more than two displays, displays with different scale factors,
"Displays have separate Spaces" turned off, native tabs, fullscreen and minimized
windows, lock, unlock and wake, hung apps, focus reports that arrive late (two
workspace switches within a fraction of a second may flip back once; closing the last
window of a workspace follows the focus macOS picks), and a window that a rule sends
to a hidden workspace. If you [report a problem](https://github.com/micovi/micwm/issues), include the
steps to reproduce it, the app involved and your macOS and micwm versions. Review
any logs or `micwm server status -v` output for private information before posting.
