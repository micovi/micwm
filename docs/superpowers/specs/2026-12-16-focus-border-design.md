# Focus border

A thin ring around the focused window, so the eye finds it at once.

## Behaviour

- Off by default. Configured in `init.lua`:

  ```lua
  m.set { border = true }                                          -- defaults
  m.set { border = { width = 4, radius = 12, color = "#ff8800" } }  -- any subset
  m.set { border = false }
  ```

  `width` is 1 to 20 points (default 3), `radius` the corner radius of the window
  it surrounds, 0 to 40 points (default 10), `color` `"accent"` (default: the macOS
  accent colour, followed live when it changes) or `"#rrggbb"`.
- Shown around the focused window of the visible workspace when that window is tiled
  or floating, zoomed included. Hidden when no managed window has focus, when the
  focused window is fullscreen, minimized or ignored, and while the screen is locked.
- Drawn outside the window's frame, in the gap, so the window never covers it. The
  ring window sits directly above the focused window in the window order, so windows
  that are above the focused one cover the ring as they cover the window.
- Follows the frame the app reports, so it trails a window dragged with the mouse.
- Never takes clicks, never appears in Mission Control's window list as a window of
  its own, and is not managed by micwm (the daemon's own windows are ignored).
- Dry runs draw nothing.

## Design

- `micwm-core`: `Settings.border: Option<BorderStyle>` with `BorderStyle { width,
  radius, color: BorderColor }` and `BorderColor::{Accent, Rgb { red, green, blue }}`.
  `World::locked()` joins the read API.
- `micwm-config`: `set { border = ... }` reads `true`, `false`, or a table with the
  three optional fields, with an error naming the field for wrong types and ranges.
- `micwm` daemon: after every input, next to the menu bar indicator, it works out the
  border to show (`border::of(&World) -> Option<Border>`, a pure function: window,
  observed frame, style) and calls the new `Desktop::show_border(Option<&Border>)`
  only when it differs from the last one. At shutdown it hides the border. The
  default implementation draws nothing, so the fake and the dry run need no code.
- `micwm-macos`: `FocusBorder`, one borderless, transparent, click-through `NSWindow`
  on the main thread whose view strokes a rounded rectangle. `show` sets its frame to
  the window frame grown by the width (converted from Accessibility to Cocoa
  coordinates), orders it above the target's `CGWindowID` with
  `orderWindow:relativeTo:` (verified by a prototype), and redraws. The view reads
  `controlAccentColor` when it draws and redraws on
  `NSSystemColorsDidChangeNotification`.

## Testing

- Config: every accepted form and every rejected value.
- Core: `locked()`.
- Daemon: the border follows focus, frame changes, workspace switches, floating,
  fullscreen, lock, a config that turns it on and off, and is not re-sent unchanged;
  shutdown hides it.
- macOS: the pure geometry (ring frame, Cocoa conversion) by unit tests; the window
  itself by running it.
