#!/usr/bin/env bash
# Redraws the app icon and packs it into assets/icon/micwm.icns.
#
# Needs uv. The PNGs in micwm.iconset/ and the .icns are committed, so builds and
# releases use them as they are; run this only after changing make.py.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
uv run "$here/make.py"
iconutil --convert icns --output "$here/micwm.icns" "$here/micwm.iconset"
echo "Wrote $here/micwm.icns"
