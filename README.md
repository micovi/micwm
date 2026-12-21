[![micwm](docs/banner.jpg)](https://wm.micovi.me/)

**micwm** is a small tiling window manager for macOS, written in Rust.
Open a window and the others make room. Use the keyboard to move between windows
and switch workspaces on each display. Your macOS Spaces stay as they are.

[Try it in your browser](https://wm.micovi.me/#play) · [Documentation](https://wm.micovi.me/docs.html) · [Releases](https://github.com/micovi/micwm/releases/latest)

## Install

On **Apple Silicon**, [download the DMG](https://wm.micovi.me/#setup) and drag
micwm to Applications, or install with Homebrew.

```sh
brew tap micovi/tap
brew trust micovi/tap
brew install --cask micovi/tap/micwm
```

On **Intel**, [build from source](docs/development.md#building-from-source).

Open **micwm** from Applications. Follow [Setup](https://wm.micovi.me/docs.html#first-run)
to grant **Accessibility** so micwm can move and resize windows. System Integrity
Protection stays enabled.

## Try it

Open two windows. Press **⌥ F** to zoom the focused window, then press it again
to bring back the split.

| Shortcut | Action |
| --- | --- |
| ⌥ H / J / K / L | Focus left, down, up or right |
| ⌥ ⇧ H / J / K / L | Move the focused window in that direction |
| ⌥ 1–9 | Switch workspaces |
| ⌥ ⇧ 1–9 | Send the focused window to another workspace |
| ⌥ Tab | Switch back to the previous workspace |
| ⌥ ⇧ / | Show all shortcuts |

⌥ is Option and ⇧ is Shift. To stop tiling, choose **Quit micwm** in the menu bar.

## Make it yours

Choose **Settings…** in the menu bar to adjust gaps, highlight the focused window
or start micwm at login. For custom shortcuts and app rules, choose **Open Config**,
edit [`~/.config/micwm/init.lua`](examples/init.lua), then choose **Reload Config**.

## Privacy

The official app shares anonymous usage data by default. Crash reports are off.
You can change both in the menu bar. [See what gets sent](docs/README.md#privacy).

---

[Command line](docs/README.md#command-line) · [Troubleshooting](docs/troubleshooting.md) · [Report a bug](https://github.com/micovi/micwm/issues/new?template=bug_report.md) · [Development](docs/development.md) · [MIT License](LICENSE)
