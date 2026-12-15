#!/usr/bin/env bash
# Undoes scripts/install.sh: runs `micwm service uninstall`, which stops the
# LaunchAgent and removes its plist.
#
# ~/Applications/micwm.app, the config, the logs, and the saved layout stay. Without
# --yes it only prints what it would do.
set -euo pipefail

readonly LABEL="dev.micovi.micwm"

usage() {
	cat <<USAGE
Usage: scripts/uninstall.sh [--yes]

Stops the LaunchAgent ${LABEL} (its daemon puts parked windows back on screen)
and removes ~/Library/LaunchAgents/${LABEL}.plist. The app, the config, and the
logs stay. Without --yes nothing is changed; the steps are only listed.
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
		echo "uninstall.sh: unknown argument '$arg'" >&2
		usage >&2
		exit 2
		;;
	esac
done

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
plist="$HOME/Library/LaunchAgents/${LABEL}.plist"

# Any micwm binary with the service command can uninstall: the build of this checkout
# first, as an older installed app may not have it.
binary=""
for candidate in \
	"$root/dist/micwm.app/Contents/MacOS/micwm" \
	"$root/target/release/micwm" \
	"$HOME/Applications/micwm.app/Contents/MacOS/micwm" \
	"/Applications/micwm.app/Contents/MacOS/micwm"; do
	if [[ -x "$candidate" ]]; then
		binary="$candidate"
		break
	fi
done
if [[ -z "$binary" ]]; then
	echo "uninstall.sh: no micwm binary found; build one with scripts/bundle.sh" >&2
	exit 1
fi

cat <<PLAN
uninstall.sh will run
  $binary service uninstall
which stops the agent (launchctl bootout) and removes
  $plist
It leaves ~/Applications/micwm.app, ~/.config/micwm, ~/Library/Logs/micwm, and
~/.local/state/micwm in place.
PLAN

if [[ ! -e "$plist" ]]; then
	echo
	echo "Note: $plist does not exist; the agent may not be installed."
fi

if [[ "$apply" != yes ]]; then
	echo
	echo "Nothing was changed. Run scripts/uninstall.sh --yes to do this."
	exit 0
fi

echo
"$binary" service uninstall
echo "Remove micwm.app by hand if you no longer want it."
