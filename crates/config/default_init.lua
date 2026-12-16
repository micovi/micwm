-- micwm default config.
--
-- These are the built-in defaults. To change them, copy this file to
-- ~/.config/micwm/init.lua and run `micwm reload`.
--
-- The file is Lua 5.4. It is evaluated once at start and on reload. The value of a
-- binding is the exact text of a `micwm` command.

local m = require("micwm")

-- Use "manual" to check for releases only on request.
m.set { gaps = 8, default_layout = "bsp", update_check = "daily" }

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

m.mode("resize", function()
  for key, direction in pairs(directions) do
    m.bind(key, "resize " .. direction .. " 5")
  end
  m.bind("escape", "mode default")
end)

-- Run a shell command with /bin/sh -c, for example:
-- m.bind("alt-return", "exec open -na Terminal")

-- Per-app rules, for example:
-- m.rule { app = "com.apple.finder", float = true }
-- m.rule { app = "com.spotify.client", workspace = "media" }
