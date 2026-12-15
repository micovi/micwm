# Updating micwm

Approved · 2026-12-15

## Contract

A check tells the user whether a newer release exists. Only an explicit install
downloads an app, changes files in the installation or restarts micwm. The target
always names a complete bundle. The old, verified bundle remains available until the
new daemon has demonstrated that it works.

The menu and CLI share one update module in `crates/micwm`. The user installs one
app containing one executable. A short-lived second process of the current executable
owns replacement and recovery. No privileged helper, persistent additional job,
authentication token or new permission request is part of this design.

## Checking

The default is daily. `m.set { update_check = "manual" }` in `init.lua` disables
background checks. `"daily"` re-enables them. Load this setting at startup and on
reload with the other settings. A failed reload keeps the previous policy. A broken
config at startup suppresses automatic checks until a valid config is loaded, so a
mistake in an opt-out cannot silently enable networking.

- After startup, check in the background if the last attempt was at least 24 hours
  ago or there is no record. Schedule the next attempt while the daemon stays up.
  After sleep, run at most one overdue check. A restart or wake cannot cause a burst.
- Keep the last attempt time and the last successful observation separately in
  `updates.json` beside the state file. Use an atomic write and a schema version.
  Ignore corrupt records or impossible future times. Cached data is a display hint.
  Never trust it for installation, a URL, a command or a filesystem path.
- A manual check bypasses the daily interval. Share an in-progress check, respect
  explicit rate limits and do not retry in a loop. A failed check records an error,
  never a false "up to date". A successful check clears the previous error.
  A cached offer applies only while strictly newer than the running version.
- No scheduled checks from a dry run, a development binary, an unsupported platform
  or a second copy of the CLI. Never install from a dry-run daemon.

## Release source and transport

Query the public [GitHub latest release endpoint][latest] for `micovi/micwm` without
credentials. A [404][private] means no public release is accessible. Explain that the
repository may still be private or have no published release. Distinguish rate
limits, connectivity and TLS failures, bad HTTP status, invalid metadata and missing
artifacts. Never fall back to local GitHub credentials.

Use `/usr/bin/curl` with OS-provided TLS verification, explicit arguments, no shell,
[`--disable` first][curl], and no inherited credentials or trust overrides. Use a
fixed user agent, HTTPS only, bounded redirects for release assets, timeouts and
byte limits enforced while reading. Construct the URLs from fixed HTTPS origins,
the repository and a validated version. Do not follow arbitrary URLs from release
JSON. Keep response bodies and temporary signed download URLs out of diagnostics.
Allow 5 seconds to connect, 15 seconds for metadata and 120 seconds for the ZIP.
Cap metadata at 1 MiB, checksums at 1 KiB and archives at 64 MiB. Allow at most
256 entries and 256 MiB expanded. Apply limits even without a content length.

This costs a process per request. The alternative, `ureq` with `rustls`, makes status
handling easier but brings a separate HTTP and TLS dependency tree for infrequent
requests. The existing JSON decoder is sufficient.

## Which release

Offer stable releases only. Accept canonical `vMAJOR.MINOR.PATCH` tags with unsigned
decimal components, no leading zeroes except zero itself, no suffixes, and no
overflow. Reject draft or prerelease metadata even for a stable-looking tag.
Compare the three numbers as a tuple. For example, 0.10.0 follows 0.9.9. An equal
or older release is a successful no-op. A malformed response is an error.

Follow the publisher's choice of latest stable release, without assuming GitHub
orders releases by version. Do not select an arbitrary older tag when latest is
unavailable. The release workflow currently publishes every version tag the same
way. A beta channel would need a separate publishing and selection policy. There
is no user-facing downgrade in this version. Recovery can restore only the original
bundle from the same transaction.

## What the user sees

- Place `Check for Updates…` near `Show Logs`. A menu check opens a single native
  window. A background check or CLI request may refresh an open window, without
  opening one or moving focus. Keep automatic errors in the log.
- When a newer version is available, show a dot after the workspace and mode
  labels. Keep the workspace selection unchanged. `Update to micwm 0.2.0…` opens
  the offer for review, using the actual version. `Later` dismisses it.
- Reuse the 600 × 470 pt Setup window design from the landing page. Use its
  meadow and dusk artwork for the offer, its ink and paper colors, serif emphasis,
  raised buttons and window glyph. Draw an animated pixel download arrow inside
  the glyph. The panel has no setup steps or permission checks.
- Show a scrollable plain-text preview under `What’s new`. Use the release body
  from the existing metadata request. Bound the text, strip formatting and
  generated attribution, and ignore links and embedded media. Include the
  preview in the display cache. `View on GitHub` always uses a locally constructed
  URL for the validated tag. The preview cannot select a link, command or version.
- `Install and Restart` authorizes exactly the displayed release. Recheck before
  downloading. If the selection changed, require a fresh review. Keep the notes
  and their scroll position while the footer shows download and verification
  progress. Reopening the window shows the current operation. Retry buttons only
  run another check.
- Homebrew users can copy `brew upgrade --cask micovi/tap/micwm` in place of
  installation. Never run Homebrew on the user's behalf. Other ineligible
  builds link to the public release.

## Which app may change

Resolve the app from the executable of the daemon behind the selected socket, with
a same-UID peer and a matching process, executable, bundle and version. If the CLI
itself belongs to a different app, fail on that mismatch. Never guess a target from
`PATH`, the bundle ID, the existence of a plist or a copy in `~/Applications`.
A path supplied in an IPC request cannot choose the target.

| Situation | Install behavior |
| --- | --- |
| Official app in `~/Applications` | Replace that exact app in place. |
| Official app elsewhere | Same rule if owned by the user and safely writable. |
| Homebrew cask | Give the upgrade command, leave the files and daemon alone. |
| Unknown owner, read-only or translocated | Explain how to update manually. |
| Loose executable, unsupported build or dry run | Checks only, no replacement. |
| No daemon | Target only the CLI's own eligible bundle. Keep the daemon stopped. |

Do not elevate or edit a LaunchAgent. Reject a symlink at the target, an unsafe
parent directory, mismatched launch job, a competing update or a different instance
using the bundle. Prefer refusing an ambiguous install to modifying the wrong copy.
When there is no listener, check against the CLI version. Only a confirmed absence
permits the stopped path. A timeout, protocol error, an active job between restarts
or an inaccessible socket is an error. Recheck before the swap. If the CLI belongs
to no bundle, do not go looking for one.

The planned cask installs the very same archive as a manual install. Compare the
resolved target with the [cask's backlink][moved] under `Caskroom/micwm/<version>`
in standard and configured prefixes. Check the linked binary as corroborating
evidence. The existence of another cask copy on its own does not make this one
managed. To cover custom prefixes and app directories even under launchd, have the
generated cask add a hidden sibling link `.micwm.homebrew` to its own staged
directory using [Homebrew's declarative steps][cask], removed on uninstall. Never
write inside the signed app. A conflicting, stale or unreadable marker blocks
self-installation until resolved. Never execute a marker or use it as a target.

[moved]: https://github.com/Homebrew/brew/blob/main/Library/Homebrew/cask/artifact/moved.rb
[cask]: https://docs.brew.sh/Cask-Cookbook#file-preparation-steps

## Establishing trust

The ZIP and SHA-256 file come from the same release. The hash detects damage or
a mix-up. Authenticity depends on Apple's signature checks and micwm's identity.

1. Before download, identify the installed app and the running executable. Require a
   valid Developer ID Application signature of team `2D75STN8J7` with the signed
   identifier and `CFBundleIdentifier` both equal to `dev.micovi.micwm`. Check the
   installed version against the daemon or the CLI for a stopped install. Reject
   ad hoc and self-signed builds.
2. Require exactly one uploaded `micwm-<version>-arm64.zip` and its matching
   `.zip.sha256`. Ignore other assets, including disk images. Parse the single
   checksum record in the format emitted by `scripts/release.sh`, including its
   exact filename. Compute SHA-256 over the downloaded bytes and compare before
   unpacking.
3. Stage in a new private directory beside the target, on its filesystem. Treat the
   archive as untrusted even after the checksum passes. Admit only the expected
   `micwm.app` tree and known packaging metadata. Enforce entry, compressed size and
   actual expanded byte limits. Reject absolute paths, traversal, ambiguous names,
   links, duplicates, special files and writes outside staging before they can occur.
   Keep the stapled ticket. Never execute a file to discover its version.
4. Require [`codesign --verify --deep --strict`][codesign] and a trusted Apple
   Developer ID Application requirement on the candidate. Verify the pinned team,
   identifier, bundle ID, hardened runtime and compatibility with the running app's
   [designated requirement][identity]. This preserves the signing identity used for
   Accessibility. Never change privacy settings or request permission as an update step.
5. Check the signed plist, executable name `micwm`, arm64 support and both version
   fields against the selected tag. Require a strictly newer version. Require
   `spctl --assess --type execute` to accept the top-level bundle. Missing evidence,
   a timeout or a failed tool stops installation. No force flag bypasses these checks.
6. Recheck ownership, bundle identities and version under the install lock immediately
   before exchanging directories. A local change invalidates the transaction.

[latest]: https://docs.github.com/en/rest/releases/releases#get-the-latest-release
[private]: https://docs.github.com/en/rest/using-the-rest-api/troubleshooting-the-rest-api
[curl]: https://curl.se/docs/manpage.html#-q
[codesign]: https://developer.apple.com/library/archive/technotes/tn2206/_index.html
[identity]:
  https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements

## CLI and daemon

- `micwm update check` makes a fresh check and prints the current version, the
  available version, the release link and how to upgrade. It never fetches the ZIP.
- `micwm update install` explicitly requests installation and a restart if running.
  It performs its own fresh check, waits and reports the final outcome. A Homebrew
  install request returns an actionable error even if GitHub is inaccessible.
- `--json` works in either position. Emit one final line in the existing
  `revision` and `result` envelope, with a typed update reply or a structured error.
  Include current and offered versions, outcome, distribution method and release
  URL when known. A restored previous version is a failed update. Keep diagnostics
  on stderr. Exit 0 for a successful check, no-op or confirmed install, 1 for
  failure and 2 for usage. Do not increment the layout revision for update work.
  With no daemon use revision zero.
- The daemon accepts typed update requests via the existing same-user socket.
  The menu submits the same intents to its main queue. Network and disk work run
  off the main thread. The queue carries results back and refreshes the indicator
  independent of changes in the window model. Lua bindings cannot run an installer.
- Return a short-lived operation ID promptly. The CLI follows that operation with
  bounded waits. Keep the final result available across restart in a private,
  atomically written record keyed by the operation ID in the user's runtime
  directory. Derive filenames locally. Validate ownership and IDs, bound retention,
  and ignore stale results. A dropped client cannot interrupt replacement. Never
  hold the existing ten-second request open across download or restart. A lost
  connection or missing result alone can never mean success.

## Replacement and recovery

### Before the handoff

The update module serializes installs with an OS lock per target, independent of
the daemon socket. The install process runs the current verified executable in an
internal mode. Start it before stopping the daemon. Use its own [process group][job]
so it can outlive a launchd restart. Pass control through a private inherited channel.
No public command accepts an arbitrary archive, path, process ID or command to run.

Capture the original absolute executable path, launch context, arguments and
socket before moving anything. The current restart code asks for `current_exe()`
after shutdown. After an exchange that can identify the old copy in staging.
For an update always restart through the **original installation path**. Confirm
launchd ownership using the job's PID and configured path. The environment
variable or presence of a plist alone is insufficient.

Download and verify while the old daemon continues to serve requests. A failure
here leaves it running. A quit before handoff cancels the prepared operation.
Probe the fully verified binary in staging on isolated paths in dry-run mode before
handoff. Require it to handle a status request and stop cleanly. This catches a bad
build while the old app is still in place. It cannot replace the post-swap check.

Prepare a durable transaction record next to the bundles with the original and new
file identities, versions, operation ID and phase. Sync staged contents and the
record before allowing shutdown. Write phase changes atomically and sync the
containing directory. Never use a path from a journal without validating it against
the locked target and the expected private staging directory.

### The exchange

1. After both sides signal readiness, reuse the normal clean shutdown. Save layout,
   restore parked windows, flush writes, release hotkeys and close the socket. Keep
   the old process waiting at a bounded handoff until the helper reports the result.
   If a required save or shutdown fails, abort before the swap and resume the old
   version. A stopped installation skips this handshake.
2. Exchange the verified directory with the target using
   [`renameatx_np(RENAME_SWAP)`][swap], relative to held directory descriptors.
   The old app is now at the staging location. Two successive renames would
   leave a gap if interrupted. If the volume cannot swap, leave the original in
   place and report that manual installation is required. Never delete then copy.
3. Sync the exchanged directories, then release the old process. If the handoff
   fails, reconcile both recorded directory identities and recover under lock.
   The ordinary Restart and Quit actions retain their current semantics.

| Original launch | Restart after the swap |
| --- | --- |
| Matching LaunchAgent | Exit 1 after clean shutdown. Let launchd respawn its job. |
| Direct run with a matching installed agent | Hand off to launchd using the existing plist. |
| Direct or detached run without an agent | Exec the saved path with the original arguments. |
| Previously stopped | Probe on an isolated socket, then stop only that probe. |

In the last case use `server run --dry-run --no-hotkeys` with private temporary
socket, config, layout and state paths. Verify status and clean exit. This tests
startup without activating a real window manager. Report that the app was updated
while stopped. A subsequent real start still needs normal user permissions.

### Confirm or revert

The helper waits up to 30 seconds from handoff, including launchd throttling.
Require a real `Status` round trip from the expected executable, user, selected
socket, new version and run mode. Correlate with the transaction and the expected
process. An exec can keep the old PID. A socket connection by itself is insufficient
because `Bound::bind` runs before `Daemon::start`. Check again after a short
two-second interval. For a live daemon, loss of a previously granted Accessibility
permission fails the check. Suppress onboarding and permission prompts during this
trial. Do not treat pre-existing config warnings as boot failure.

On success durably record confirmation before discarding the backup. Publish the
result even if cleanup has to be retried. Never automatically retry a failed install.

On exec failure, crash, failed health check or timeout, exchange the two bundles
back under the same lock. Prevent another launch of the bad copy by restoring the
path first. Request clean shutdown only of an identified candidate still running.
Do not kill unrelated processes or start two real daemons. For launchd, use the
same verified job and kickstart it only if needed. If exec failed and the original
process survives, have it exec the restored path. Otherwise the helper relaunches
the restored binary with the preserved arguments and I/O for a direct run. Verify
the old version's status before reporting a successful rollback. A stopped install
remains stopped. When an unresponsive candidate cannot be stopped safely, keep
the restored path, both bundles and the journal. Report the pending restart
explicitly instead of claiming success.

### Interruptions

Reconcile a pending transaction before normal startup or another installation.
A live helper with the lock owns the trial. A new process must not race it. If the
helper died, use a fresh lock and both file identities, even if the last journal
write never completed.

| Observed state | Action |
| --- | --- |
| Original at target | Keep it. Clean only proven transaction files. |
| Candidate at target, original staged, no confirmation | Swap back and use the original. |
| Confirmed candidate at target | Keep it and finish cleanup. |
| Unknown identity, busy process or failed recovery | Keep both copies and report paths. |

Recovery is idempotent. Never blindly repeat a swap. If the helper is lost and the
new executable cannot run at all, the next launch cannot perform recovery itself.
Document a recovery entry point in the retained old executable, restricted to its
verified local transaction. Run `update recover` from the exact retained app with
no active daemon. Do not install, edit or remove any service. Show that path in
diagnostics and keep the original until recovery succeeds. Atomic exchange
protects the path. It cannot guarantee automatic recovery from simultaneous
helper loss and an unlaunchable candidate, or from storage failure.

[swap]: https://github.com/apple-oss-distributions/xnu/blob/main/bsd/man/man2/rename.2
[job]: https://github.com/apple-oss-distributions/launchd/blob/main/man/launchd.plist.5

## Module responsibilities

The interface exposes checking, installing and observing an operation. The module
decides which release and installation qualify, when the old process may exit,
and what evidence completes or reverses the exchange. Its callers do not coordinate
download, verification or recovery. One worker handles automatic and manual checks,
with a separate short-lived process only for installation and recovery.

| Location | Responsibility |
| --- | --- |
| `micwm/src/update/` | Policy, worker, transport, verification, helper and recovery. |
| `micwm/src/wiring/` | Menu, window actions, daemon lifetime, shutdown and restart. |
| `macos/src/onboarding/pages/update/` | Native update panel using the Setup artwork and controls. |
| `micwm/src/sys.rs` | Small checked wrappers for the required Darwin calls. |
| `micwm/src/daemon/` | Serialize intents and observations on the main queue. |
| `micwm/src/cli/` and `ipc` | Commands, short requests, typed results and output. |
| `config` and `core` | Parse the setting and carry a typed policy. No networking in the model. |
| `scripts/release.sh` | Make the generated cask identify its own installation. |

All crate paths above are under `crates/`. Keep invariants in typed states. Only a
verified candidate for the locked target can enter replacement. Only a confirmed
transaction can release the backup. Use the existing JSON, error, property-testing
and libc dependencies. For stable triples a small checked parser suffices.

Three direct dependencies are pinned in the application. Use `sha2 =0.11.3` to
hash bytes directly. Use `zip =9.0.5` to inspect entries before writing and stream
only allowed files to newly created destinations. Disable default ZIP features
and enable `deflate-flate2`. Select `flate2 =1.1.11` with `rust_backend` to use
`miniz_oxide`. This avoids the advisories on the cached native zlib bindings and
fits the repository's existing license policy.

## Acceptance checks

Use a fake clock, HTTP responses, command runner, process lifecycle and signature
evidence. Test through the same module interface used by the menu and CLI. Exercise
real filesystem exchanges only with fake bundles in private temporary directories.
Trigger every handled failure. Include at least the following cases.

- Property tests for tag and checksum parsing, comparison, malformed input, overflow
  and the invariant that an offered version is strictly newer.
- First run, restart, sleep, time changes, reload, opt-out, failed checks, duplicate
  requests, private repository, no public release, rate limits and stale cache.
- Non-HTTPS redirects, excessive responses, missing assets, truncated downloads,
  checksum mismatch, escaping paths, links, duplicate names and expansion limits.
- Wrong signer, team, identifier, version, runtime, architecture and Gatekeeper
  rejection. Each failure leaves the original app and running daemon untouched.
- Homebrew in default and custom directories, a separate manual copy, a missing
  agent, multiple instances, an unwritable parent and a changed target.
- Inject failure on both sides of each durable write and swap. Cover unsupported
  filesystems, full disks, helper death, slow launchd, same-PID exec, early socket
  bind, wrong responder, crash loops, loss of grant, rollback and recovery failure.
  Reopen each interrupted transaction twice. Assert the target always names a
  complete bundle and the last known working copy survives.
- Round-trip IPC and verify human output, single-line JSON, exit codes, menu states,
  a dropped client and responsiveness to window commands during a stalled transfer.

Run the repository's formatting, lint and workspace test checks after implementation.
Check changed shell scripts with ShellCheck and shfmt. Use only temporary socket,
state and configuration paths for any isolated dry run. Never operate on the user's
installed bundle, launch jobs, daemon, permissions or credentials during development.

A full distribution test needs a public newer release and an older official signed
build containing the updater. On a disposable test account or machine, verify the
actual stapled archive, Accessibility continuity, cask detection, restart behavior
and rollback before claiming end-to-end coverage. No release or tag is part of this
work.
