#!/usr/bin/env bash
# Builds a release binary and wraps it in dist/micwm.app.
#
# The bundle is signed with the identity named in MICWM_SIGN_IDENTITY, for example
# "Developer ID Application: Jane Doe (TEAMID)" or the name of a self-signed code
# signing certificate. Without the variable the signature is ad hoc.
set -euo pipefail

readonly BUNDLE_ID="dev.micovi.micwm"

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

# The workspace version: the first `version = "..."` in the root Cargo.toml.
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
if [[ -z "$version" ]]; then
	echo "bundle.sh: no version found in Cargo.toml" >&2
	exit 1
fi

cargo build --release --package micwm

app="$root/dist/micwm.app"
# Assemble next to the target and swap at the end, so a failed run leaves the
# previous bundle in place.
staging="$root/dist/.micwm.app.staging"
if [[ -e "$staging" ]]; then
	find "$staging" -depth -delete
fi
mkdir -p "$staging/Contents/MacOS" "$staging/Contents/Resources"
cp "$root/target/release/micwm" "$staging/Contents/MacOS/micwm"
cp "$root/assets/icon/micwm.icns" "$staging/Contents/Resources/micwm.icns"

cat >"$staging/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleExecutable</key>
	<string>micwm</string>
	<key>CFBundleIconFile</key>
	<string>micwm</string>
	<key>CFBundleIdentifier</key>
	<string>${BUNDLE_ID}</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>micwm</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>${version}</string>
	<key>CFBundleVersion</key>
	<string>${version}</string>
	<key>LSUIElement</key>
	<true/>
	<key>NSHighResolutionCapable</key>
	<true/>
</dict>
</plist>
PLIST

plutil -lint "$staging/Contents/Info.plist" >/dev/null

identity="${MICWM_SIGN_IDENTITY:--}"
if [[ "$identity" == "-" ]]; then
	codesign --force --sign - --identifier "$BUNDLE_ID" "$staging"
else
	# Notarization needs the hardened runtime and a secure timestamp.
	codesign --force --sign "$identity" --identifier "$BUNDLE_ID" \
		--options runtime --timestamp "$staging"
fi
codesign --verify --strict "$staging"

if [[ -e "$app" ]]; then
	find "$app" -depth -delete
fi
mv "$staging" "$app"

echo "Built $app (version $version)"
if [[ "$identity" == "-" ]]; then
	cat <<NOTE
Signed ad hoc. macOS ties the Accessibility permission of an ad hoc signed app to
this exact build, so the permission must be granted again after every rebuild
(remove the old micwm entry in System Settings first). To keep it across rebuilds,
sign with a certificate: MICWM_SIGN_IDENTITY="<certificate name>" scripts/bundle.sh
NOTE
else
	echo "Signed with: $identity"
fi
