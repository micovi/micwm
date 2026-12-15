#!/usr/bin/env bash
# Packs dist/micwm.app into dist/micwm-<version>-arm64.dmg.
#
# The disk image opens a window with the app on the left, a shortcut to
# /Applications on the right, and the background from assets/dmg/ telling the
# user to drag one onto the other. It is built by dmgbuild, which writes the
# Finder layout itself, so it runs headless (no Finder, no AppleScript).
#
# With MICWM_SIGN_IDENTITY set, the image is signed with that identity.
# Needs uv; uvx fetches the pinned dmgbuild.
set -euo pipefail

readonly DMGBUILD="dmgbuild==2.0.0"

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
if [[ -z "$version" ]]; then
	echo "dmg.sh: no version found in Cargo.toml" >&2
	exit 1
fi

app="dist/micwm.app"
dmg="dist/micwm-${version}-arm64.dmg"
if [[ ! -d "$app" ]]; then
	echo "dmg.sh: $app is missing; run scripts/bundle.sh first" >&2
	exit 1
fi

rm -f "$dmg"
uvx "$DMGBUILD" \
	--settings scripts/dmg-settings.py \
	-D app="$app" \
	-D icon=assets/icon/micwm.icns \
	-D background=assets/dmg/background.tiff \
	micwm "$dmg"

if [[ -n "${MICWM_SIGN_IDENTITY:-}" ]]; then
	codesign --force --sign "$MICWM_SIGN_IDENTITY" --timestamp "$dmg"
	codesign --verify --strict "$dmg"
fi

echo "Built $dmg"
