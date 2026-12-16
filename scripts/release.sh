#!/usr/bin/env bash
# Builds, signs, notarizes, and packages micwm.app for a release.
#
# Writes dist/micwm-<version>-arm64.zip and its .sha256, dist/micwm.rb (the
# Homebrew cask for that zip), and dist/micwm-<version>-arm64.dmg and its .sha256,
# the signed and notarized disk image people download by hand.
#
# Needs:
#   MICWM_SIGN_IDENTITY  a Developer ID Application identity in the keychain
#   NOTARY_KEY           path to an App Store Connect API key (.p8)
#   NOTARY_KEY_ID        that key's ID
#   NOTARY_ISSUER_ID     the issuer ID of the App Store Connect team
#   uv                   scripts/dmg.sh runs dmgbuild through uvx
# With MICWM_SKIP_NOTARIZE=1 it signs and packages without notarizing, to try the
# script without Apple's service.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

need() {
	if [[ -z "${!1:-}" ]]; then
		echo "release.sh: $1 is not set" >&2
		exit 1
	fi
}

need MICWM_SIGN_IDENTITY
if [[ "${MICWM_SKIP_NOTARIZE:-}" != 1 ]]; then
	need NOTARY_KEY
	need NOTARY_KEY_ID
	need NOTARY_ISSUER_ID
fi

if [[ "$(uname -m)" != arm64 ]]; then
	echo "release.sh: releases are built for Apple Silicon; run it on an arm64 Mac" >&2
	exit 1
fi

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
scripts/bundle.sh

app="dist/micwm.app"
zip="dist/micwm-${version}-arm64.zip"

if [[ "${MICWM_SKIP_NOTARIZE:-}" != 1 ]]; then
	ditto -c -k --keepParent "$app" "$zip"
	xcrun notarytool submit "$zip" \
		--key "$NOTARY_KEY" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER_ID" \
		--wait --timeout 30m
	xcrun stapler staple "$app"
	xcrun stapler validate "$app"
	spctl --assess --type execute --verbose "$app"
fi

# Writes <file>.sha256 in the format `shasum -c` reads and prints the digest.
checksum() {
	local sum
	sum="$(shasum -a 256 "$1" | cut -d ' ' -f 1)"
	echo "$sum  $(basename "$1")" >"$1.sha256"
	echo "$sum"
}

# Zip again so the archive holds the stapled ticket.
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
sha="$(checksum "$zip")"

# The disk image holds the stapled app; it is signed by dmg.sh and gets its own
# ticket, so Gatekeeper accepts it offline too.
dmg="dist/micwm-${version}-arm64.dmg"
scripts/dmg.sh
if [[ "${MICWM_SKIP_NOTARIZE:-}" != 1 ]]; then
	xcrun notarytool submit "$dmg" \
		--key "$NOTARY_KEY" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER_ID" \
		--wait --timeout 30m
	xcrun stapler staple "$dmg"
	xcrun stapler validate "$dmg"
	spctl --assess --type open --context context:primary-signature --verbose "$dmg"
fi
dmg_sha="$(checksum "$dmg")"

cat >dist/micwm.rb <<CASK
cask "micwm" do
  version "${version}"
  sha256 "${sha}"

  url "https://github.com/micovi/micwm/releases/download/v#{version}/micwm-#{version}-arm64.zip"
  name "micwm"
  desc "Small tiling window manager"
  homepage "https://github.com/micovi/micwm"

  depends_on arch: :arm64
  depends_on :macos

  app "micwm.app"
  binary "#{appdir}/micwm.app/Contents/MacOS/micwm"

  postflight_steps do
    symlink "{{staged_path}}", ".micwm.homebrew",
            target_base: :appdir, remove_on_uninstall: true
  end

  uninstall launchctl: "dev.micovi.micwm",
            quit:      "dev.micovi.micwm"

  zap trash: "~/Library/Logs/micwm"
end
CASK

echo "Packaged $zip ($sha)"
echo "Packaged $dmg ($dmg_sha)"
