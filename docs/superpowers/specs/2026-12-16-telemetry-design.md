# Telemetry

How many people run micwm, which versions, and what breaks, without collecting
anything about what they do.

## What is sent

To Aptabase (EU region), `POST https://eu.aptabase.com/api/v0/events`, header
`App-Key: A-EU-…`, a JSON array of at most 25 events. Each event has `timestamp`
(UTC, `yyyy-MM-ddTHH:mm:ssZ`), `sessionId` (a fresh random value per send:
`epoch_seconds * 100000000 + random(0..=99999999)` as a string), `eventName`,
`systemProps` (`isDebug: false`, `osName: "macOS"`, `osVersion`, `locale` (language
code only), `appVersion`, `appBuildNumber` (same as version), `sdkVersion:
"micwm-raw@1"`, `deviceModel`: the architecture, `arm64`) and `props`.

| Event | When | `props` | Consent |
|---|---|---|---|
| `first_run` | once, the first daemon start with usage on | none | usage |
| `active` | at most once per 24 h while the daemon runs (checked at start and every hour) | none | usage |
| `updated` | the first start on a version other than the one recorded | `from` | usage |
| `crash` | the start after a panic | `location` (`file:line`), `message` (≤ 180 chars), `version` | crashes |
| `update_failed` | an update install fails | `stage`, `reason` (≤ 180 chars) | crashes |

Never sent: window titles, app names or bundle IDs, keys pressed, commands, the
config, paths, the user name, or any persistent identifier. Aptabase counts users with
a daily-rotated hash it computes server-side.

## Consent

- `usage` (first_run, active, updated): on by default; `crashes` (crash,
  update_failed): off by default.
- Stored in `telemetry.json` beside the state file (`~/.local/state/micwm/`):
  `{"usage": true, "crashes": false, "first_run_sent": true, "last_active": "<RFC
  3339>", "last_version": "0.1.6"}`. A missing or unreadable file means the defaults.
- Changed from the setup window (two checkboxes on the last step, with what each
  sends), the menu bar menu (two checkable items under Start at Login), and the CLI:
  `micwm telemetry status`, `micwm telemetry usage on|off`, `micwm telemetry crashes
  on|off`. The CLI writes the file directly; the daemon reads it before every send, so
  no restart is needed.
- `DO_NOT_TRACK=1` (or any non-empty value other than `0`) in the daemon's environment
  turns everything off, whatever the file says. `MICWM_TELEMETRY=0` does the same.
- Nothing is sent from dry runs, from builds without an App Key compiled in, or from an
  app that is not the official signed release (the updater's `bundle::official`).

## How

- The App Key comes from `option_env!("MICWM_APTABASE_KEY")` at build time; the
  release workflow sets it from a repository variable. Without it, telemetry is
  compiled in but inert.
- Sends happen on a background thread with `/usr/bin/curl` through the updater's
  bounded `tools::run` (POST, `--data-binary @-` or a temp-free stdin body, 10 s
  timeout, no retries; a failed send is logged at debug level and dropped, except
  `active`, which is retried at the next hourly check because `last_active` is only
  written after a 2xx).
- A panic hook (installed in the daemon only) writes `crash.json` beside the state
  file with location, message and version, then calls the previous hook. At the next
  start, if crashes consent is on, it is sent and deleted; if off, it is deleted
  unsent.
- `update_failed` is queued by the update worker where it already reports a failure.

## Testing

Pure parts (event JSON, consent resolution with env, the 24 h schedule, the state
file round trip, crash file handling, CLI parsing) are unit tested with fakes for the
clock, the environment and the sender. The curl call itself is tested against a
missing binary for its error path.
