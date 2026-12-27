# ADR-0027 — Google OAuth (PKCE Loopback), Calendar & Tasks (Read-Only)

- **Status:** accepted
- **Date:** 2026-12-22
- **Milestone:** M9
- **Related:** ADR-0007 (secrets & OAuth), ADR-0016 (provider `Ctx` capabilities), ADR-0022 (apps-only orbit & Day ring), ADR-0025 (top island tabs), ADR-0028 (visual system v2)

## Context

Orbit OS needs read-only Google Calendar and Google Tasks integration so the Island Agenda tab, Day clock ring arcs, Hub next-meeting readout, and Island Todo tab (read-only Google group) reflect real schedules and tasks without ever weakening the zero-secrets-on-frontend, least-privilege `Ctx`, or read-only boundaries.

## Decision

1. **Desktop PKCE S256 OAuth + one-shot loopback listener (`src-tauri/src/google/`):**
   - Scopes strictly limited to `https://www.googleapis.com/auth/calendar.readonly` and `https://www.googleapis.com/auth/tasks.readonly`. No write scopes, no Gmail, no Microsoft 365.
   - Build-time client credentials read from `ORBIT_GOOGLE_CLIENT_ID` and `ORBIT_GOOGLE_CLIENT_SECRET` (env or gitignored `.env.local` via `src-tauri/build.rs`, `cargo:rustc-env` only — never passed to Vite or tracked in git). Missing values cleanly yield `GoogleAccountState::NotConfigured` ("Not configured in this build").
   - Every sign-in attempt generates a fresh 256-bit OS-CSPRNG `state` and 64-char PKCE verifier (S256 challenge via `sha2` + `base64` + `getrandom`), binds a one-shot `127.0.0.1:0` listener *before* launching `https://accounts.google.com/o/oauth2/v2/auth` (`access_type=offline`, `prompt=consent`), verifies `GET /callback` with constant-time `state` check and single-param checks, rejects malformed/duplicate/oversized (`>2 KiB` line / `>8 KiB` headers / `>5 s` slow client) requests with static HTML reflecting zero input and zero scripts/external assets, closes immediately after one request or a 3-minute timeout, cancels any prior flow on concurrent start, and closes unconditionally on cancel, shutdown, or panic (RAII drop).

2. **Token storage & single-flight refresh (`src-tauri/src/secrets.rs`, `src-tauri/src/google/token.rs`):**
   - Refresh token stored exclusively in Windows Credential Manager via `Win32_Security_Credentials` (`CredWriteW` / `CredReadW` / `CredDeleteW` / `CredFree`, `CRED_TYPE_GENERIC`, `CRED_PERSIST_LOCAL_MACHINE`, target `OrbitOS:google:oauth_refresh_token`) behind `#[cfg(windows)]` with a non-Windows unavailable stub so Linux compiles cleanly. Zero external keychain crates added.
   - Access token + expiry kept in RAM only (`SecretValue` zeroes its buffer on `Drop` and hides values in `Debug`). Single-flight `tokio::sync::Mutex` refreshes transparently 60 s before expiry and coalesces concurrent callers.
   - `invalid_grant` clears the keychain entry and moves to `ReauthNeeded`. Transient network/429/5xx errors keep cached data and mark it stale.
   - Disconnect revokes the token at `https://oauth2.googleapis.com/revoke` (best effort), deletes the keychain entry, purges SQLite `provider_cache` and `provider_state` for `calendar` and `tasks`, clears in-memory state, and works offline idempotently.

3. **Network & URL boundary (`src-tauri/src/providers/ctx/http.rs`):**
   - Outbound HTTPS uses `reqwest 0.13` (`default-features = false`, `rustls-no-provider`, `json`, `form`) + `rustls 0.23` (`ring`, `std`, `tls12`) — avoiding `aws-lc-rs`'s `cmake`/`nasm` build dependency on Windows MSVC — with `redirect::Policy::none()`, 10 s connect / 20 s request timeouts, and a streaming 2 MiB response body cap.
   - Manifest-declared exact host permissions: `accounts.google.com`, `oauth2.googleapis.com`, `www.googleapis.com`.
   - Meeting & task links are validated against strict lowercase ASCII HTTPS allowlists (`meet.google.com`, `zoom.us` / `*.zoom.us`, `teams.microsoft.com`, `calendar.google.com`, `www.google.com/calendar/*`, `tasks.google.com`), rejecting non-HTTPS schemes, userinfo, ports, IP literals, trailing dots, mixed case, IDN homographs, punycode (`xn--`), and lookalikes. URLs are kept in Rust only and opened via `planet_activate` with opaque `PlanetId`s.

4. **Refresh policy & data bounds:**
   - Refreshes on connect, on app start when connected, every 15 minutes while the main window or island is visible (never while fullscreen-hidden or in safe mode), and on manual refresh; single-flight mutex prevents overlapping refreshes; exponential backoff with jitter + `Retry-After` honoring on 429/5xx; `If-None-Match` ETag on `calendarList`.
   - Calendar window: 1 day ago to 14 days ahead (`singleEvents=true`, `orderBy=startTime`), capped at 50 calendars, 500 events, 20 task lists, 200 open tasks, 6 pages per feed, and 120–200 char text fields. All-day events carry `startDate` (`YYYY-MM-DD`) for exact local-timezone grouping; timed events use RFC3339 epoch ms.
   - Schema-versioned cache (`schemaVersion: 1`, stale-after 30 min) persists in `provider_state` / `provider_cache` without storing any credentials.

5. **Deliberately not built:**
   - Write scopes (creating, editing, or completing Google events or tasks), email/Gmail (M13), Microsoft 365 (M14), event attachments, full attendee lists/names, contact avatars/photos, and multiple simultaneous Google accounts.

## Consequences

- Zero secrets, tokens, authorization codes, or raw meeting/task URLs ever reach SQLite, logs, `src/ipc/generated.ts`, or the frontend bundle.
- `capabilities/default.json` gains only the 7 Google account/data commands; `capabilities/island.json` gains only `google_status`, `google_data`, `google_refresh_now`, and `shell_open_settings_accounts`; `capabilities/dock.json` is unchanged.
- Island bundle stays well under 60 kB gzip (`4.22 kB` gzip core; `~13.9 kB` gzip including all 5 lazy tabs).
- Live OAuth sign-in, consent screen, revocation at `myaccount.google.com`, and live 15-minute refresh require the owner's real `.env.local` credentials and are tracked in the manual verification checklist.
