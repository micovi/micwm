#!/usr/bin/env bash
# Redraws the disk image background into assets/dmg/background.tiff.
#
# Needs uv and ImageMagick. The TIFF is committed, so releases use it as it is;
# run this only after changing make.py or meadow.webp.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
work="$(mktemp -d)"
trap 'trash "$work" 2>/dev/null || rm -r "$work"' EXIT

uv run "$here/make.py" "$work"
# One TIFF holding the 1x and 2x images, so Finder picks the sharp one on Retina.
tiffutil -cathidpicheck "$work/background.png" "$work/background@2x.png" \
	-out "$here/background.tiff"
echo "Wrote $here/background.tiff"
