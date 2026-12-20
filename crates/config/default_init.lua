-- micwm default config.
--
-- These are the built-in defaults. To change them, copy this file to
-- ~/.config/micwm/init.lua and run `micwm reload`.
--
-- The file is Lua 5.4. It is evaluated once at start and on reload. The value of a
-- binding is the exact text of a `micwm` command.

local m = require("micwm")

-- Settings; these are the defaults. A setting given here wins over settings.json.
-- Use update_check = "manual" to check for releases only on request.
-- m.set { gaps = 8, default_layout = "bsp", update_check = "daily" }

local directions = { h = "left", j = "down", k = "up", l = "right" }

for key, direction in pairs(directions) do
  m.bind("alt-" .. key, "focus " .. direction)
  m.bind("alt-shift-" .. key, "move " .. direction)
end

for i = 1, 9 do
  m.bind("alt-" .. i, "workspace " .. i)
  m.bind("alt-shift-" .. i, "move-to-workspace " .. i)
end

m.bind("alt-tab", "workspace back")
m.bind("alt-f", "zoom")
m.bind("alt-shift-space", "float")
m.bind("alt-shift-r", "retile")
m.bind("alt-r", "mode resize")
m.bind("alt-shift-slash", "shortcuts") -- alt-shift-? shows every key
-- m.bind("alt-comma", "settings") -- the settings window

m.mode("resize", function()
  for key, direction in pairs(directions) do
    m.bind(key, "resize " .. direction .. " 5")
  end
  m.bind("escape", "mode default")
end)

-- A ring around the focused window; off by default. `true` uses the macOS accent
-- colour, 3 points wide; a table sets any of width (1-20), radius (0-40) and
-- color ("accent" or "#rrggbb"):
-- m.set { border = true }
-- m.set { border = { width = 4, radius = 20, color = "#ff8800" } }
-- m.set { hud = false } -- no workspace strip while the modifier is held

-- Run a shell command with /bin/sh -c, for example:
-- m.bind("alt-return", "exec open -na Terminal")

-- Per-app rules, for example:
-- m.rule { app = "com.apple.finder", float = true }
-- m.rule { app = "com.spotify.client", workspace = "media" }
