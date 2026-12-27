# ADR-0033: Windows distribution: installer, updater, autostart consent, release pipeline

**Date**: 2026-12-23
**Status**: accepted
**Deciders**: owner
**Source**: the project plan M11, ADR-0014 (safe mode), ADR-0030 (budgets)

## Context

Until M10 Orbit OS ran from a build folder. M11 ships it to other people on Windows. That needs an installer that
asks for no administrator rights, a way to get fixes out, a clear consent model for starting at sign-in, and a
release process that one person can run without risking the users' machines. Owner choices: licence MIT, publisher
"ozanggnr", repository `ozanggnr/orbit-os`. No code-signing certificate has been bought.

## Decision

**Installer.** Tauri's NSIS bundle, `installMode: currentUser` (no elevation), Start menu shortcut, an uninstall
entry with publisher, version and icon, WebView2 through the silent bootstrapper. `windows/hooks.nsh` adds one
finish-page box, "Start Orbit OS when I sign in", unchecked; it replaces the template's "desktop shortcut" box. A
silent or passive install never shows the finish page, so it cannot enable autostart. The box only writes an empty
marker file; the app reads the marker once at start and sets its own `autostart` setting.

**Minimum system.** Windows 10 version 1809 (build 17763) and WebView2 Runtime 110. A pure check
(`src-tauri/src/requirements.rs`) runs before Tauri in release builds and shows one message box and exits when the
system is below that.

**Single instance.** The existing single-instance plugin stays the first plugin. A second start focuses the first.
The island and dock windows are not instances (only the process counts).

**Autostart consent.** Off until the owner chooses it in first-run onboarding or in Settings. Registration is the
`HKCU\...\Run` value `Orbit OS`, written by our own `RunKeyEntry` (replacing `tauri-plugin-autostart`), with the
executable path in quotes, in release builds only, never with `--data-dir`, never elevated. Disabling deletes it.
A Run entry is never what makes safe mode unreachable: the hotkey, Shift and `--safe` are read at every start.
`orbit-os.exe --cleanup` (first argument only, no window, no network, no database) removes the Run entry and the
Google refresh token in Credential Manager. The NSIS uninstall hook calls it, except while an update replaces the
old version, so an update never signs the owner out. The template's "Delete the application data" box (unchecked)
decides about the database, logs and backups.

**Updater.** The official Tauri updater plugin, configured with one endpoint,
`https://github.com/ozanggnr/orbit-os/releases/latest/download/latest.json`, and the public key of a minisign pair
whose private half lives outside the repository. The flow is in Rust (`src-tauri/src/update/`) and exposed to the
main window only through four commands (`update_status`, `update_check`, `update_install`,
`update_open_previous_release`); the plugin's own JavaScript commands are not in any capability.
- Rules in pure, tested modules: `policy` (versions, host pinning, once-a-day), `manifest` (parsing and the
  signature check), `health` (the trial).
- HTTPS only; manifest host `github.com`; download host `github.com` or `*.githubusercontent.com`; the
  configured endpoint is checked again at runtime. A signature that does not verify, a missing build for the
  system, a version that is not newer, or a blocked version ends the check as "up to date" or "failed", never an install.
- The downloaded bytes are verified by the plugin while it downloads and verified again by our code against the
  built-in key, then held in memory. "Restart to update" installs exactly those bytes. Nothing installs silently.
- Automatic checks: at most once in 24 hours, default on, one-line disclosure at first run, a switch and a
  "Check now" button in Settings. Offline ends in a quiet inline status line and a retry after an hour. Development
  builds never check by themselves.
- Health trial: after an update the new version must reach its first interactive frame and run 60 seconds
  without a main-window failure to count as healthy. A run that fails (watchdog failure, or a start that never
  ended cleanly) counts; two failed runs in a row put the version on a block list, show a notice (with a link to
  the previous release page) and stop offering it. There is no automatic downgrade (planned as M11b).

**Release pipeline.** `release.yml` runs on a `v*` tag on `windows-latest`: version agreement check, the CI gates,
`pnpm audit`, `cargo audit`, `cargo deny check`, the installer, `SHA256SUMS`, `latest.json`, and a **draft**
release. It never publishes. Authenticode signing is a hook (`ORBIT_WINDOWS_SIGN_COMMAND` becomes Tauri's
`signCommand`); without it the build is unsigned and says so. The options for a certificate are in
`docs/RELEASING.md`; none is chosen. Google credentials come from repository secrets; without them Settings shows
"Not configured in this build" and everything else works.

**Notices.** `THIRD_PARTY_NOTICES.md` is generated from `cargo metadata` and `pnpm licenses` by
`scripts/generate-notices.mjs`; CI fails when it is out of date.

## Alternatives considered

- **MSI (WiX):** per-machine by default and heavier to customise; NSIS gives per-user installs and hooks directly.
- **Keep `tauri-plugin-autostart`:** it hides the registry call behind a plugin and cannot be fed a fake
  registry; our own entry is 80 lines, tested with a fake and with a real throwaway key.
- **Write the Run entry from the installer:** the app removes stale entries when the setting is off, so the
  setting would fight the installer. A marker keeps one source of truth.
- **Auto-install updates:** rejected; an update restarts the app and changes the program without user consent.
- **Silent downgrade on a failed trial:** needs a stored copy of the previous installer and its own signature
  check; deferred (M11b).
- **A custom update server:** more to run and defend than GitHub Releases, which already has HTTPS and access control.

## Consequences

- Updates depend on one private key. Losing it ends updates for installed copies; leaking it is serious. The
  runbook is in `docs/RELEASING.md`.
- Unsigned installers trigger SmartScreen until a certificate is chosen. Updates are not affected: they are
  verified by the minisign key, not by Authenticode.
- The tray and the first-run screen stay the only places that offer autostart. Dev builds still never register it.
- A new IPC allowlist entry set (four commands) is covered by the guard test and `tests/unit/capabilities.test.ts`.
- The Linux CI job compiles the update module (the Windows-only parts are gated); AppImage updates come with M12.
