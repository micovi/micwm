#!/usr/bin/env bash
# Undoes scripts/install.sh: stops the LaunchAgent and removes its plist.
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

plist="$HOME/Library/LaunchAgents/${LABEL}.plist"
domain="gui/$(id -u)"

cat <<PLAN
uninstall.sh will:
  1. stop the agent:  launchctl bootout $domain/$LABEL
  2. remove           $plist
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

# Not loaded is fine.
launchctl bootout "$domain/$LABEL" 2>/dev/null || true
rm -f "$plist"

echo
echo "Uninstalled. Remove ~/Applications/micwm.app by hand if you no longer want it."
