# SEC-1 Independent Security Review

Date: 2026-12-22. Reviewer: independent pass, code read first, then compared with the M9 review brief (maintainer working notes) and ADR-0027. No subagents were used (the owner declined them); all six scopes were done in order by one reviewer. No secret, token, title or file content appears in this report.

Method note: the review was driven by reading code, plus a few in-process scans. Not every file in the repository was read line by line. Scope 4 and scope 5 were read selectively (the unsafe blocks and entry points listed below), and the places that were not read in depth are named in "Could not be verified".

## Severity counts

| | Critical | High | Medium | Low | Info |
|---|---|---|---|---|---|
| Before fixes | 0 | 0 | 1 | 8 | 4 |
| After fixes | 0 | 0 | 0 | 8 | 4 |

## Scope 1: Google OAuth and keychain

| ID | Sev | Where | Finding | Status |
|---|---|---|---|---|
| S1-A | Medium | `google/callback.rs` `wait_once` | The listener was dropped after the first accepted connection, valid or not. Any local process, or a web page probing loopback ports, that reached the random port before the browser made the sign-in end as `Invalid`, and the real redirect then got "connection refused". No token theft is possible (state is 256-bit random, compared in constant time), so this is a local denial of the connect flow. | Fixed. The listener now keeps accepting until a request carries the right state, or cancel or the 180 s timeout. Each connection runs in its own task with the 5 s read timeout, at most 8 at once. Tests: `junk_first_does_not_end_the_flow_and_valid_callback_then_closes_the_port`, `an_idle_connection_does_not_block_the_real_callback`, `a_matching_state_with_a_google_error_ends_the_flow_as_invalid`, `oversized_client_is_rejected_and_the_flow_runs_until_timeout`. |
| S1-B | Low | `google/token.rs` `revoke_and_clear` | The keychain delete result is ignored (`let _`). If Credential Manager refuses the delete, Disconnect reports success while the refresh token stays stored, and the account could reappear connected on next start. | **Closed (M10b).** Disconnect retries the delete once, then reports `keychainCleanupFailed` and keeps the account in an error state with a "Retry disconnect" button; everything else is purged either way. Tests: `disconnect_retries_a_failed_keychain_delete_once`, `disconnect_never_reports_success_while_the_keychain_delete_fails`, `AccountsSection.test.tsx`. |
| S1-C | Low | `google/client.rs` `authed_get` | After a 401, each concurrent caller forces its own refresh (not coalesced). Wasteful, not exploitable; the refresh lock serializes them. | **Closed (M10b).** `TokenManager::access_token_replacing` takes the refresh lock and returns the token another caller already refreshed instead of refreshing again. Test: `concurrent_401s_cost_one_token_refresh`. |
| S1-D | Info | `secrets.rs` | `SecretValue::drop` zeroes the buffer with volatile writes, but `Clone` and `expose().to_owned()` copies are not zeroed, and `String::from_utf8(bytes.to_vec())` leaves one copy in the read buffer until drop. Best effort only; same-user processes can read process memory anyway. | Accepted. |
| S1-E | Info | `secrets.rs` | Entry is stored with `CRED_PERSIST_LOCAL_MACHINE`. Any process of the same Windows user can read it with `CredReadW`; this is inherent to Credential Manager (no per-app ACL). Target name `OrbitOS:google:oauth_refresh_token` is built from validated `[A-Za-z0-9_-]` parts of at most 64 bytes, so no collision or injection through the name. | Accepted, documented. |

Soundness verdicts (secrets.rs unsafe): `CredReadW` result is freed with `CredFree` on the success path including the oversize and invalid-UTF-8 branches; the null-pointer branch has nothing to free. `CredWriteW` borrows `target`, `user` and `blob`, which live past the call; the blob is zeroed after. `CredDeleteW` takes a NUL-terminated wide string. The blob has no terminator by design (size is explicit). Sound.

Other checks, all fine: PKCE verifier is 64 base64url characters from 48 OS-random bytes, S256 is correct; state is 32 random bytes; the authorization URL is built with `query_pairs_mut`; the listener binds `127.0.0.1` only; request parsing is strict (GET, HTTP/1.0 or 1.1, path `/callback`, 2048-byte line, 8192-byte headers, duplicate params rejected); responses are static and reflect nothing; the HTTP client is HTTPS-only with host pinning through the manifest allowlist, no redirects, 10 s connect and 20 s request timeouts, 2 MiB body cap, rustls with the ring provider; refresh is single-flight; `invalid_grant` clears the cache and the keychain entry; cached events, tasks and selected calendars are purged on Disconnect.

Client secret: present in the release exe (expected: `option_env!` compiles it in; a Google installed-app secret is not confidential). Absent from `dist/`, `src/`, `src-tauri/src/`, docs, scripts, tests, `test-results/` and the measurement scratch logs. `.env.local` exists and is ignored (`.gitignore:8`); it was never in git history. `build.rs` only emits `cargo:rustc-env` and `rerun-if` lines.

Verdict: sound after S1-A; S1-B open.

## Scope 2: Allowlists and link opening

| ID | Sev | Where | Finding | Status |
|---|---|---|---|---|
| S2-A | Low | `providers/ctx/http.rs` host lists | `calendar.google.com` and `www.google.com/calendar/` are allowed for any path under them. Those hosts serve redirectors only under other paths (`/url`, which is excluded and has a test); the risk of an open redirect under the allowed paths was not found but cannot be proven from code. A calendar event link is still just a browser navigation to Google-owned hosts. | **Closed (M10b).** Per-host path rules in `providers/ctx/links.rs` replace the host-only lists; encoded separators and redirect-style query names are refused. Test: `only_listed_paths_open_and_redirect_shapes_are_rejected` plus unit tests in `links.rs`. |
| S2-B | Info | `*.zoom.us` | Any subdomain of `zoom.us` is accepted. Subdomains are Zoom-controlled; user vanity URLs exist. | Accepted. |

Verdict on execution: the opener uses `ShellExecuteW` with verb `open`, the URL as the file argument, and null parameters, so no command line and no argument injection. Before it, the validator rejects non-lowercase scheme, userinfo, ports, IP literals, backslashes, control characters, trailing dots, punycode labels and anything longer than 2048. The platform opener re-checks `https://`, control characters, whitespace and quotes, and passes the re-serialized `Url`. A hostile event or task field cannot reach the opener except as an opaque `PlanetId` that Rust maps to an already validated URL. Folder and app launches pass `ShellExecuteW` a Rust-resolved path with no parameters. Terminal launch uses a fixed `wt.exe` alias path and a fixed argument shape; `;`, quotes and control characters are refused, and the session id must be a lowercase UUID. Verdict: sound.

## Scope 3: Tauri surface and frontend

| ID | Sev | Where | Finding | Status |
|---|---|---|---|---|
| S3-A | Low | `capabilities/island.json` | The island window can call `google_refresh_now` and `shell_open_settings_accounts`, and the notes and todos commands. None is dangerous (refresh is rate-limited by backoff in Rust; notes are length-capped). | Accepted. |
| S3-B | Info | `main.tsx` | `?surface=` accepts only `island` or `dock`, otherwise main UI. Capabilities are bound to window labels (`main`, `island`, `dock`), not to the query string, so loading another surface does not widen IPC access. | Accepted. |

Verified: three capability files grant only listed `allow-*` commands plus event listen/unlisten; the dock cannot reach Google, notes or provider-path commands. CSP in `tauri.conf.json` is `default-src 'self'` with `script-src 'self'`, `object-src 'none'`, `base-uri 'none'`, `frame-ancestors 'none'`, `form-action 'none'`; `freezePrototype` on; `withGlobalTauri` false. No `dangerouslySetInnerHTML`, `eval`, `new Function`, `window.open` or `postMessage` in app source; the only `innerHTML` read is in `renderer/atlas.ts` (reads, does not write). Pixi uses its `unsafe-eval` shim package instead of a CSP exception. Dev-tools feature is not enabled in `Cargo.toml`. Paths never cross IPC: folder/file pickers run in Rust and the page never supplies a path; icons use 16-hex keys.

Verdict: sound.

## Scope 4: Windows shell and process code

| ID | Sev | Where | Finding | Status |
|---|---|---|---|---|
| S4-A | Low | `shell/dock_win.rs` `focus_window`, `close_window_graceful` | The window id is revalidated by `IsWindow`, pid and exe-name hash, but there is a window between the check and the `PostMessageW`/`SetForegroundWindow` call where an HWND can be reused. The hash is of the exe base name only, so a different process with the same exe name passes. Impact is limited: the target is a visible top-level app window the user could close anyway; `WM_CLOSE` is a polite request; own-process and shell windows are filtered at enumeration. An elevated window's `WM_CLOSE` is blocked by UIPI. | **Closed (M10b).** Revalidation now also compares the process creation time, a hash of the full image path and a hash of the window class, and refuses a window recorded without a complete fingerprint. Tests in `dock_logic_tests.rs` and `dock_win.rs`. |
| S4-B | Low | `shell/dock_win.rs` `window_class_is_shell`, `GetClassNameW` | Class name buffer is 64 units; longer names are truncated, which only affects the shell-class filter. | Accepted. |
| S4-C | Info | unsafe blocks | `dock_win.rs`, `island_win.rs`, `win32.rs`, `platform/windows/com.rs` unsafe blocks are Win32 calls with stack-owned out-parameters; `EnumWindows`/`EnumDisplayMonitors` callbacks cast `lparam` to a context that outlives the synchronous call; `on_win_event` only stores to an atomic; the hook thread unhooks every hook after the message loop ends and `stop()` posts `WM_QUIT` and joins (also from `Drop`). `OpenProcess` handles are closed on all paths. A few blocks in `dock_win.rs` lack `// SAFETY` comments (`GetClassNameW`, `GetWindowText*`, the enumeration callback); `com.rs` and `win32.rs` deny undocumented unsafe. All judged sound. | Accepted. |

Logging: window titles and exe paths are held for the UI only; the enumeration code states it never logs titles. No title or path was seen reaching a log call in the files read. Icons are extracted through `IShellItemImageFactory` (Windows decodes the file, not this code). Verdict: sound, S4-A open.

## Scope 5: Providers and storage

| ID | Sev | Where | Finding | Status |
|---|---|---|---|---|
| S5-A | Low | `providers/ctx/ops.rs` `run` | The child inherits the parent's environment except `GIT_DIR` and `GIT_WORK_TREE`; a user-set `GIT_SSH_COMMAND`, `GIT_CONFIG_GLOBAL`, `GIT_EXTERNAL_DIFF` or similar would be honored. Git is invoked with `-c core.fsmonitor=false`, `core.hooksPath` null, `core.pager=cat`, `--ignore-submodules=all`, `GIT_ALLOW_PROTOCOL=none` and no network, and the hostile-repo fixture test (`hostile_repo_fixture_never_executes_configured_commands`) exists. The user's own environment is the owner's, not a hostile repo's, so this is hardening only. | **Closed (M10b).** Every inherited `GIT_*` variable is removed before the caller sets its own. The global git config is deliberately not suppressed. Test: `every_inherited_git_variable_is_removed_and_others_are_kept`; the hostile-repo fixture test still passes. |

Verified: notes and todos use parameterized SQL and caps (200 notes, 20 000 characters per note, id format check); migrations are append-only with `user_version` and a foreign-key check; the Claude sessions provider decodes only the listed metadata fields, and the sentinel test exists; skills and folders are read through configured paths with `check_path_form` (rejects `..`, UNC and device paths, alternate data streams) and canonicalization. The SQLite file location and its NTFS permissions were not inspected (default per-user app data directory).

Verdict: sound; S5-A open.

## Scope 6: Supply chain and repository hygiene

- `pnpm audit` and `pnpm audit --prod`: no known vulnerabilities.
- `cargo audit` and `cargo deny check` (M10b, tools installed with `cargo install --locked`, `src-tauri/deny.toml` added): **0 vulnerabilities**. `cargo audit` reports 3 "unmaintained" warnings (`zbus_names`, `zvariant`, `zvariant_derive`, RUSTSEC-2026-0370/0371/0372) that only the Linux windowing stack pulls in; they are not in the `x86_64-pc-windows-msvc` tree. `cargo deny check`: advisories, bans, licenses, sources all ok (duplicate versions only warn). Cargo.lock is unchanged. `security-framework` is not in the Windows tree; the two `jni` versions are Android/Tauri transitive crates and are not compiled for Windows.
- Git history (M10b: rescanned over all 33 commits on every ref for Google client id/secret shapes, `1//0` refresh tokens, `ya29.` tokens, private keys, cloud and chat tokens; only the fake `SENTINEL` test constants matched; `.env.example` is the only env file ever tracked). Earlier scan over the 200 most recent commits found only fake `ya29.SENTINEL...` test constants in `google/tests.rs`. `.env.local` was never committed. No private keys, refresh-token-shaped strings or Google secrets found. Docs and review files contain no tokens.
- `package.json` has no install, postinstall or prepare scripts (`scripts` for those names are empty).
- `build.rs`: injects client id and secret only through `cargo:rustc-env`; no tracked file is written.

Verdict: sound. Advisory scan complete as of M10b.

## Could not be verified without credentials or hardware

- A live Google connect, revoke and refresh-token rotation (no real credentials were used).
- That Credential Manager shows the entry `OrbitOS:google:oauth_refresh_token` and removes it on Disconnect.
- Killing the app mid-OAuth and the browser's behavior on a refused redirect.
- A hostile calendar event title or link through the real Google API.
- Whether TLS root trust uses the OS verifier as intended (code path not traced past the rustls provider install).
- `cargo audit`, `cargo deny`, license review.
- NTFS permissions on the SQLite file and icon cache.

## Disagreements with the M9 review brief (maintainer working notes) and ADR-0027

1. Brief threat 3 (port squatting) is graded "mitigated". The one-shot design let any local process end the sign-in; this was a real weakness (S1-A), now fixed. The brief's own test asserted the listener closes after the first connection, which encoded the flaw.
2. Brief threat 8/9 (allowlist bypass, open redirect) is graded fully mitigated. The validator is strong, but the broad path allowance on Google hosts (S2-A) is an assumption about Google's behavior, not something the code proves.
3. Threat 7 (cache leakage after disconnect) covers purge of caches but not a failed keychain delete (S1-B).
4. Threat 12 (single-flight refresh) is true for refresh, but forced refresh after 401 is not coalesced (S1-C).
5. ADR-0027's statement that the loopback listener is "one-shot" is superseded by this change: the listener is closed after the first valid-state callback, not the first connection.

## M10b closure

Closed: S1-B, S1-C, S2-A, S4-A, S5-A. Still open or accepted as before: S1-D, S1-E, S2-B, S3-A, S3-B, S4-B, S4-C (info or accepted). S1-A was closed in SEC-1. Wire change in M10b: one new `GoogleErrorKind` value, `keychainCleanupFailed`; no new commands or capabilities.

## M11 addendum: updater, installer and `--cleanup` (ADR-0033)

Written by the author of the code, so it is a threat model and a self-review, not an independent review. It should be read again by someone else before the first public release. No key, token or title appears here.

**Assets.** The user's machine (an update runs a program), the updater private key, the Google refresh token, the user's data folder.

**Trust boundaries.** (1) The release server (GitHub) and the network to it. (2) The signed installer bytes. (3) The main window's JavaScript calling Rust. (4) Other processes of the same Windows user (not a boundary Orbit OS can defend, see U-7).

| ID | Sev | Topic | Finding | Status |
|---|---|---|---|---|
| U-1 | Info | Key custody | One minisign key pair. The private key and its password live in `%USERPROFILE%\.orbit-os-signing` (outside the repo, never printed) and in two GitHub Actions secrets. `tauri.conf.json` holds only the public key. A leaked key lets its holder sign an update that every installed copy accepts. | Accepted, with a runbook (`docs/RELEASING.md`, "If the signing key is lost or leaked"). Owner must back the key up and protect the GitHub account (2FA). |
| U-2 | Low | Endpoint pinning | The only endpoint is `https://github.com/ozanggnr/orbit-os/releases/latest/download/latest.json`. The plugin refuses plain HTTP. Our code re-checks, before every check, that each configured endpoint is HTTPS on exactly `github.com`, no port, no user info (`policy::is_allowed_manifest_url`); the download URL from the manifest must be HTTPS on `github.com` or a subdomain of `githubusercontent.com` (look-alikes such as `evilgithubusercontent.com` and `github.com.evil.test` are tested and refused). Redirects are followed by the plugin's HTTP client, so the final host is not re-checked by our code. | Accepted: the signature, not the host, is what makes the bytes trusted; the host check narrows who can serve them. |
| U-3 | Info | Signature | The plugin verifies the minisign signature while it downloads. `manifest::verify_payload` verifies the same bytes again with the built-in key before they are staged, so a plugin regression cannot turn into an unsigned install. Tests: signature by another key refused, changed or empty payload refused, malformed key or signature refused. A real installer built by the pipeline verifies with the built-in key, and one flipped byte fails (ignored test `real_installer_verifies_with_the_built_in_key`, run by hand). | Closed. |
| U-4 | Low | Downgrade, freeze | A version that is not newer than the running one is never offered (`policy::evaluate_offer`, also with pre-release ordering), whatever the manifest says. A version on the health block list is never offered. An attacker who controls the GitHub account can still keep serving an older signed release that is newer than what a user runs (a freeze or a rollback to a known-bad but newer version); there is no signed expiry or version counter. | Accepted. The account holder is the root of trust; protect it with 2FA. |
| U-5 | Low | TOCTOU on the downloaded file | We keep the verified bytes in memory and hand exactly those to the plugin's installer (`Update::install`). Our code writes no temporary installer file. The plugin itself writes the bytes to a temp file and starts it, so a process of the same user that wins a race on that file could swap it. | Accepted: that process already runs as the user and could change the installed program directly. |
| U-6 | Info | IPC surface | Four commands, main window only (`guard::require(..., [MAIN])`), in `capabilities/default.json` only; the island and dock capabilities are unchanged. The plugin's own JavaScript commands (`updater:*`) are not in any capability. `update_install` can only install bytes already verified and staged; `update_open_previous_release` opens a URL fixed in Rust. The allowlist guard test and `tests/unit/capabilities.test.ts` were extended on purpose (60 to 64 registered, main 36 to 40). | Closed. |
| U-7 | Info | Same-user state | `update-state.json` (last check time, health trial, block list) and the installer marker `installer-autostart` are plain files in the data folder. A same-user process can edit them: clear the block list, or turn autostart on at next start. Such a process can already write the Run key itself. Writes of the state file are atomic (temporary file, rename) and happen only when something changed. | Accepted. |
| U-8 | Low | `--cleanup` | Honoured only as the **first** argument, so a document argument or a later flag cannot trigger it. It touches exactly two things: the `Orbit OS` value in `HKCU\...\Run` and the Credential Manager entry `OrbitOS:google:oauth_refresh_token`. It opens no window, no database, no network. The uninstaller runs it from the install folder, skipped while an update replaces the old version. Tested with a fake registry and fake store, and by hand against throwaway entries with the real names (both removed, exit 0, about 2 s). | Closed. |
| U-9 | Info | Run entry | Written as a quoted full path (no unquoted-path hijack of `C:\Program Files\...` style), only by release builds, never with `--data-dir`, never when elevated. Safe mode does not depend on it. | Closed. |
| U-10 | Info | Health trial | A pure state machine with an injected clock. A failing version cannot loop forever: after two failed runs it is blocked and the user is pointed to the previous release page. There is no automatic downgrade (M11b). | Closed. |
| U-11 | Info | Supply chain | `pnpm audit`, `cargo audit` and `cargo deny check` run in the release workflow. `cargo deny` allows the licenses in `src-tauri/deny.toml`; `THIRD_PARTY_NOTICES.md` is regenerated and checked in CI. New dependency: `tauri-plugin-updater` (rustls), `semver`, `minisign-verify`; `tauri-plugin-autostart` was removed. | Closed after release-gate checks. |

**Could not be verified.** (a) A real update from one published release to the next: it needs two releases on GitHub. (b) The installer on a clean Windows account with SmartScreen: it needs a second machine. (c) The uninstaller's "Delete the application data" box against a real profile (it was not run on the owner's real data folder on purpose). (d) The behaviour of the plugin's installer when the old version is running: read, not observed.

## M12a addendum: Linux port (ADR-0034)

Written by the author of the code: a threat model and self-review, not an independent review. Linux behavior was
checked with unit tests, WSL2 and a virtual X server only; nothing ran on a real desktop.

| ID | Sev | Topic | Finding | Status |
|---|---|---|---|---|
| L-1 | Medium | `.desktop` `Exec` parsing | `Exec` is attacker-influenced (any file in `XDG_DATA_DIRS`). `platform/desktop_entry.rs` follows the Desktop Entry quoting rules into an argument list, drops field codes, refuses NUL, unclosed quotes, unknown codes and lines over 4096 bytes, and keeps shell syntax as literal text. `platform/linux/apps.rs` starts the program with `Command` (no shell), resolves it from an absolute path or an absolute `PATH` folder only, and starts a new process group. Hostile-line tests, plus a test that a marker file is not created. | Closed in code; re-check on a real desktop (M12b step 2) |
| L-2 | Low | Launch ids | Planets carry the desktop-file id, never a path or a command. The id is validated (`is_valid_id`) and looked up in the catalog at action time; an id that is gone is refused. | Closed |
| L-3 | Medium | Token storage | The refresh token is stored only in the Secret Service (`secrets_linux.rs`, `keyring` with `sync-secret-service`). Any backend error becomes "unavailable"; Google sign-in refuses before the browser opens; there is no file fallback. WSL has no Secret Service, so the refusal path ran for real. The same service entry name as Windows (`OrbitOS:google:oauth_refresh_token`). | Closed in code; real keyring in M12b step 5 |
| L-4 | Low | Autostart file | `xdg_autostart::render` quotes the executable path, escapes it for the `Exec` key, refuses control characters, and for an AppImage points at `$APPIMAGE` (the file) instead of its temporary mount. Written only by release builds after consent; `--cleanup` removes it. A non-absolute `XDG_CONFIG_HOME` is ignored. | Closed |
| L-5 | Low | CLI commands | `--toggle-overlay`, `--toggle-island` and `--safe` reach the running instance through the single-instance plugin (same user, same session). They take no value, change no setting and cannot write a path. Only the first of `--cleanup` is special, as before. | Closed |
| L-6 | Info | Display backend | `GDK_BACKEND=x11` is set only when unset and `DISPLAY` exists; a user value is never changed. | Closed |
| L-7 | Low | X11 window ids | Closed in M12a-2. The frontend sees only opaque `win:<generation>-<index>` ids. At the time of an action the shell compares the process id, the process start time (`/proc/<pid>/stat`), the hash of the executable path and the hash of the window class with what it recorded, and refuses on a mismatch. Tests with two real X clients: a closed window's id is refused, and an id whose window now belongs to another process is refused. Raw window ids, titles and process names are not logged. | Closed |
| L-8 | Info | Supply chain | New Linux-only dependency `keyring` 3 with its D-Bus and crypto crates (see `Cargo.lock`). `cargo audit` and `cargo deny check` run on Linux in WSL; results in the maintainers' handoff notes. | See the maintainers' handoff notes |
| L-9 | Low | Release job | The Linux release job needs the same two signing secrets as Windows, builds on `ubuntu-22.04`, and only uploads to the existing draft (`--clobber` replaces `latest.json` with the draft's own manifest plus the Linux entry). It never publishes. | Closed in code; first tagged run is a manual check |
| L-10 | Info | /proc reads | The shell reads `/proc/<pid>/stat` (start time only) and the `/proc/<pid>/exe` link (hashed, never logged or sent) for windows that the window manager lists. It reads no command line, no environment and no file content of other processes. | Closed |
| L-11 | Info | X server and logind | The shell talks to the X server it was started on and to the system bus for logind signals (read only; it calls `GetSession` once). It sends no key or pointer events, and only ever asks the window manager to activate or close a window the user picked from a snapshot. Close is a request (`_NET_CLOSE_WINDOW`), never a kill. A bus or server that is not there turns the feature off. | Closed |

## UI-3b addendum: island feature tabs (ADR-0035)

Written by the author of the code: a threat model and self-review, not an independent review. Real power calls,
real volume writes and real media players were not run; they are manual checks.

| ID | Sev | Topic | Finding | Status |
|---|---|---|---|---|
| T-1 | High | Power actions | Real Lock, Sleep, `ExitWindowsEx` exist only in release builds. `PowerGate`: single-use 128-bit token from the system random source (a failing source refuses), 5 s life, bound to action and window, spent on any match, 10 s gap between actions. Windows are not forced closed. Gate tests: wrong window, late, reused, rate limit, unknown token changes nothing. Debug builds use a stand-in; tests use a fake backend. | Closed in code; real calls in the manual checks |
| T-2 | Medium | Window labels | Ten Controls and Music commands, two Widgets commands and two active-app commands are island-only. Guard-table rows check that main and dock are refused; the capability test checks that `default.json` and `dock.json` hold none of them. | Closed |
| T-3 | Medium | Volume | Writes refused in debug unless `ORBIT_ALLOW_VOLUME_WRITE=1`. The COM endpoint lives on its own thread with a 2 s reply timeout, so a stuck audio service cannot hang the UI. The level is refused above 100 and clamped again in the service. | Closed |
| T-4 | Medium | Media privacy | Titles, artists and art stay in memory, go only to the island window, are never logged or written to disk, and are released on unsubscribe. Thumbnails are scaled to 96 px and capped at 48 KiB; text is capped at 200 characters; at most 8 sessions. A test scans the media sources and fails if any logging or printing call appears in them. | Closed |
| T-5 | Low | Media commands | `media_command` needs a live subscription, an id of at most 256 characters and one of three verbs. An id that is gone is refused by the session manager. | Closed |
| T-6 | Medium | Active app | Off by default. The name comes from the program file name; window titles are never read (no `GetWindowText` on this path), so a document name cannot reach the pill. `active_app_icon` serves only the icon on show. The foreground flag is raised only while the setting is on. | Closed |
| T-7 | Low | Launchers | Fixed target names only; the program or URI is in the source. | Closed |
| T-8 | Info | Settings | World clock names are validated in Rust (letters first, letters, digits and `/ _ - +`, no `..`, unique, at most four, at most 64 characters) and again before use on screen; the zone list comes from `Intl`. | Closed |
| T-9 | Info | Supply chain | No new crates. New `windows` crate features: audio endpoint, shutdown, WinRT media control, imaging, storage streams, system information. `cargo audit` and `cargo deny check` results are in the maintainers' handoff notes. | See the maintainers' handoff notes |
| T-10 | Info | Memory and CPU | Widgets sample only while visible; Music listens only while mounted. Measured numbers are in the maintainers' handoff notes. | See the maintainers' handoff notes |

## UI-7a addendum: connections (ADR-0036)

Written by the author of the code: a threat model and self-review, not an independent review. Real Google sign-in,
real feed servers and the real Credential Manager were not exercised by automated tests; they are manual checks.

| ID | Sev | Topic | Finding | Status |
|---|---|---|---|---|
| C-1 | High | Feed fetching (SSRF) | A user-typed address is dialled. https only, no user info, port 443, every resolved address checked (loopback, private, link-local, CGNAT, multicast, ULA, mapped, NAT64, 6to4, Teredo), whole answer refused if any address is forbidden, connection pinned to the checked address (no second lookup), redirects by hand (3 max, each hop fully re-checked). Tests use injected fakes for DNS rebinding, redirect to a private address, http, user info and webcal. No runtime bypass. | Closed in code; real servers in the manual checks |
| C-2 | High | Feed address is a secret | Stored only in the credential store (`OrbitOS:ics:<id>`); never returned, logged or placed in an error; the page sees `host/••••`. No credential store: saving refused. | Closed |
| C-3 | Medium | Decompression and size | 5 MB cap counted after decompression while streaming; gzip bomb test. Parser limits on lines, nesting, components, recurrence output and 5000 events per feed. | Closed |
| C-4 | Medium | Google client secret | Write-only field, credential store only, never returned or logged; release builds hold no client (binary scan in the release workflow, self-tested). | Closed |
| C-5 | Medium | Window labels | Eight new commands plus three client commands are main-window only; the allowlist test lists them and asserts island and dock hold none. | Closed |
| C-6 | Low | Console links | The guide opens six fixed https pages on `console.cloud.google.com` by enum, never by an address from the page. | Closed |
| C-7 | Low | Rate limits | Adding a feed: 5 per minute. Connecting Google: 5 per minute. Applied after validation and before any secret is written. | Closed |
| C-8 | Low | Cleanup on Linux | The Secret Service backend cannot list entries by prefix; `--cleanup` removes only the known keys there. | Open, in the maintainers' handoff notes |
| C-9 | Info | Supply chain | `reqwest` gains the `gzip` feature (decompression is inside the size cap); `flate2` is a dev dependency for tests. Both already in the tree. `cargo audit`: no vulnerabilities, only the existing allowed unmaintained-crate warnings. `cargo deny check`: advisories, bans, licenses, sources ok. | Closed |

## UI-7b addendum: Google Tasks writing (ADR-0037)

Written by the author of the code: a threat model and self-review, not an independent review. Real Google consent and
writes were not exercised by automated tests (fake local server only); they are manual checks.

| ID | Sev | Topic | Finding | Status |
|---|---|---|---|---|
| W-1 | High | Scope escalation | Write scope is requested only after the user turns on "Allow editing tasks". Writes need Connected, switch on and the write scope present in the granted-scope string Google returned; losing any one blocks the write. Tests cover each case. | Closed in code; real consent in manual checks |
| W-2 | High | Request forging | The page sends list and task ids and text; Rust validates ids (`[A-Za-z0-9_-]{1,128}`), lengths and dates, and builds the URLs from pinned hosts and paths. No caller-supplied URL. | Closed |
| W-3 | Medium | Logging | Tokens, titles, notes and ids never reach logs or error text. | Closed |
| W-4 | Medium | Abuse and loops | At most 30 writes a minute; 429 and 5xx pause writing; no retry loop. | Closed |
| W-5 | Medium | Window labels | Six task commands: island and main only; `google_set_task_editing`: main only. The allowlist test lists them. | Closed |
| W-6 | Low | Stale broader grant | Turning editing off leaves Google's grant until sign-in again; the page offers "Reconnect with read-only access". | Closed, documented |
| W-7 | Info | Dependencies | No new crates or packages. | Closed |
