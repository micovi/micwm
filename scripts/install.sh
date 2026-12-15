#!/usr/bin/env bash
# Installs dist/micwm.app so that launchd starts the daemon at login.
#
# Without --yes it only prints what it would do. With --yes it copies the app to
# ~/Applications, writes a LaunchAgent, and (re)loads it with launchctl. Build the app
# first with scripts/bundle.sh, signed with a real identity (see README, "Autostart").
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
plist="$HOME/Library/LaunchAgents/${LABEL}.plist"
logs="$HOME/Library/Logs/micwm"
log_file="$logs/micwm.log"
domain="gui/$(id -u)"

if [[ ! -x "$source_app/Contents/MacOS/micwm" ]]; then
	echo "install.sh: $source_app is missing; build it with scripts/bundle.sh first" >&2
	exit 1
fi

# Escapes text for an XML string element.
xml() {
	local text="$1"
	text="${text//&/&amp;}"
	text="${text//</&lt;}"
	text="${text//>/&gt;}"
	printf '%s' "$text"
}

plist_text() {
	cat <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>${LABEL}</string>
	<key>AssociatedBundleIdentifiers</key>
	<string>${LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>$(xml "$binary")</string>
		<string>server</string>
		<string>run</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<dict>
		<key>SuccessfulExit</key>
		<false/>
	</dict>
	<key>LimitLoadToSessionType</key>
	<string>Aqua</string>
	<key>ProcessType</key>
	<string>Interactive</string>
	<key>StandardOutPath</key>
	<string>$(xml "$log_file")</string>
	<key>StandardErrorPath</key>
	<string>$(xml "$log_file")</string>
</dict>
</plist>
PLIST
}

# The pid launchd reports for the installed agent, or nothing.
agent_pid() {
	launchctl print "$domain/$LABEL" 2>/dev/null | awk '$1 == "pid" && $2 == "=" { print $3 }'
}

# Daemons that run outside the agent: `micwm server run`, or micwm.app opened
# without arguments. A second daemon cannot bind the socket.
other_daemons() {
	local own
	own="$(agent_pid)"
	ps -axo pid=,args= | awk -v own="$own" '
		$1 == own { next }
		/micwm server run/ || /micwm\.app\/Contents\/MacOS\/micwm$/ { print }
	'
}

running="$(other_daemons)"

cat <<PLAN
install.sh will:
  1. copy $source_app
     to   $app (replacing an older copy)
  2. create $logs
  3. write $plist:
$(plist_text | sed 's/^/       /')
  4. stop a loaded agent:  launchctl bootout $domain/$LABEL
  5. load the agent:       launchctl bootstrap $domain $plist
     launchd then starts the daemon now and at every login, and starts it
     again after a crash; \`micwm server stop\` stops it until the next login.
PLAN

if [[ -n "$running" ]]; then
	cat <<WARN

A micwm daemon runs outside launchd and holds the socket:
$(printf '%s\n' "$running" | sed 's/^/  /')
Stop it first (\`micwm server stop\`), or the agent's daemon cannot start.
WARN
fi

if [[ "$apply" != yes ]]; then
	echo
	echo "Nothing was changed. Run scripts/install.sh --yes to do this."
	exit 0
fi

if [[ -n "$running" ]]; then
	echo "install.sh: refusing to install while another daemon runs" >&2
	exit 1
fi

mkdir -p "$HOME/Applications" "$logs" "$(dirname "$plist")"
if [[ -e "$app" ]]; then
	find "$app" -depth -delete
fi
cp -R "$source_app" "$app"
codesign --verify --strict "$app"

plist_text >"$plist.tmp"
plutil -lint "$plist.tmp" >/dev/null
mv "$plist.tmp" "$plist"

# Not loaded yet is fine. bootout returns before launchd has finished removing the
# service, and a bootstrap in that window fails with "5: Input/output error", so wait
# until the service is gone (at most 10 s) and retry the bootstrap a few times.
launchctl bootout "$domain/$LABEL" 2>/dev/null || true
for _ in $(seq 1 50); do
	launchctl print "$domain/$LABEL" >/dev/null 2>&1 || break
	sleep 0.2
done
loaded=false
for _ in 1 2 3 4 5; do
	if launchctl bootstrap "$domain" "$plist" 2>/dev/null; then
		loaded=true
		break
	fi
	sleep 1
done
if [ "$loaded" != true ]; then
	launchctl bootstrap "$domain" "$plist"
fi

echo
echo "Installed. The daemon logs to $log_file."
echo "Grant Accessibility to $app if it is not granted yet."
