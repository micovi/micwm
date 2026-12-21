#!/usr/bin/env bash
# Installs dist/micwm.app so that launchd starts the daemon at login.
#
# Without --yes it only prints what it would do. With --yes it copies the app to
# ~/Applications and runs the copy's `micwm service install`, which writes the
# LaunchAgent and (re)loads it with launchctl. Build the app first with
# scripts/bundle.sh, signed with a real identity (see docs/development.md).
set -euo pipefail

readonly LABEL="dev.micovi.micwm"

usage() {
	cat <<USAGE
Usage: scripts/install.sh [--yes]

Copies dist/micwm.app to ~/Applications/micwm.app and starts it at login through
the LaunchAgent ~/Library/LaunchAgents/${LABEL}.plist. Without --yes nothing is
changed; the steps are only listed.
USAGE
}

apply=no
for arg in "$@"; do
	case "$arg" in
	--yes) apply=yes ;;
	-h | --help)
		usage
		exit 0
		;;
	*)
		echo "install.sh: unknown argument '$arg'" >&2
		usage >&2
		exit 2
		;;
	esac
done

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source_app="$root/dist/micwm.app"
app="$HOME/Applications/micwm.app"
binary="$app/Contents/MacOS/micwm"

if [[ ! -x "$source_app/Contents/MacOS/micwm" ]]; then
	echo "install.sh: $source_app is missing; build it with scripts/bundle.sh first" >&2
	exit 1
fi

cat <<PLAN
install.sh will:
  1. copy $source_app
     to   $app (replacing an older copy)
  2. run  $binary service install
     which stops a daemon that runs outside launchd, writes
     ~/Library/LaunchAgents/${LABEL}.plist, and (re)loads it with launchctl.
     launchd then starts the daemon now and at every login, and starts it
     again after a crash; \`micwm server stop\` stops it until the next login.
PLAN

if [[ "$apply" != yes ]]; then
	echo
	echo "Nothing was changed. Run scripts/install.sh --yes to do this."
	exit 0
fi

mkdir -p "$HOME/Applications"
if [[ -e "$app" ]]; then
	find "$app" -depth -delete
fi
cp -R "$source_app" "$app"
codesign --verify --strict "$app"

echo
"$binary" service install
echo "Grant Accessibility to $app if it is not granted yet."
