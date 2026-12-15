"""dmgbuild settings for the micwm disk image; scripts/dmg.sh passes the paths.

dmgbuild runs this file with `defines` holding the -D values from the command line.
"""
# ruff: noqa: F821 - dmgbuild provides `defines` when it runs this file

from pathlib import Path

app = defines["app"]
app_name = Path(app).name

format = "ULFO"  # noqa: A001 - dmgbuild reads this name
filesystem = "HFS+"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = defines["icon"]
background = defines["background"]

# The background is 660 x 400 points; the arrow on it points from the app to
# the Applications folder.
window_rect = ((200, 120), (660, 400))
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
show_icon_preview = False

icon_size = 128
text_size = 13
label_pos = "bottom"
arrange_by = None
icon_locations = {app_name: (165, 200), "Applications": (495, 200)}
