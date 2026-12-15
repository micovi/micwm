#!/usr/bin/env bash
# Builds, signs, notarizes, and packages micwm.app for a release.
#
# Writes dist/micwm-<version>-arm64.zip, its .sha256, and dist/micwm.rb, the
# Homebrew cask for that zip.
#
# Needs:
#   MICWM_SIGN_IDENTITY  a Developer ID Application identity in the keychain
#   NOTARY_KEY           path to an App Store Connect API key (.p8)
#   NOTARY_KEY_ID        that key's ID
#   NOTARY_ISSUER_ID     the issuer ID of the App Store Connect team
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

# Zip again so the archive holds the stapled ticket.
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
sha="$(shasum -a 256 "$zip" | cut -d ' ' -f 1)"
echo "$sha  $(basename "$zip")" >"$zip.sha256"

cat >dist/micwm.rb <<CASK
cask "micwm" do
  version "${version}"
  sha256 "${sha}"

  url "https://github.com/micovi/micwm/releases/download/v#{version}/micwm-#{version}-arm64.zip"
  name "micwm"
  desc "Small tiling window manager"
  homepage "https://github.com/micovi/micwm"

  depends_on arch: :arm64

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
