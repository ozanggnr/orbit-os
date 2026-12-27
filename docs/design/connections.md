# UI-7a design note: Connections

Status: decided before code (UI-7a, step 1). ADR-0036 records the security decisions. Screens for the Settings options are in the maintainers' working screenshots (a curated set is in `docs/screenshots/`).

## Product rules

- Orbit OS works fully with no Google account and no calendar. Calendars are optional extras.
- Release builds contain no Google client id or secret. The user brings their own Google Cloud client. Debug builds may still read `.env.local` (gitignored) as a developer convenience.
- Two optional sources: Google Calendar and Tasks through the user's own client, and calendar feed URLs (iCal/ICS), read-only, no OAuth.
- Scopes stay `calendar.readonly` and `tasks.readonly`. The connect flow builds its scope list from one function, so a later step can request the tasks read/write scope incrementally (a second consent with `include_granted_scopes=true`). That step is not built now.

## Data model

Migration `0006_connections.sql` (non-secret data only):

| Table | Columns | Purpose |
|---|---|---|
| `connection_settings` | `key` (PK), `value` | `google_client_id`, `google_token_client` (SHA-256 prefix of the client id that issued the stored refresh token) |
| `calendar_feeds` | `id` (PK, 16 hex), `name`, `enabled`, `position`, `added_at`, `last_ok_at`, `last_error` (closed kind), `etag`, `last_modified`, `event_count` | One row per feed. The URL is not here. |
| `feed_cache` | `feed_id` (PK, FK, cascade), `json` | Expanded events inside the window, for instant display after a restart |

`etag` and `last_modified` are validators sent back as `If-None-Match` / `If-Modified-Since`. They are not secrets.

## Credential keys

All in the platform credential store (Windows Credential Manager; Secret Service on Linux), target `OrbitOS:<provider>:<name>`:

| Key | Holds |
|---|---|
| `OrbitOS:google:client_secret` | The user's OAuth client secret (write-only from the UI) |
| `OrbitOS:google:oauth_refresh_token` | Existing refresh token (unchanged name) |
| `OrbitOS:ics:<feed-id>` | The feed URL (a secret: Google's "secret address" is a bearer link) |

Rules: with no store, saving is refused with a clear message, never a plaintext fallback. "Remove all connections" and `--cleanup` delete every key whose target starts with `OrbitOS:` (enumerated with `CredEnumerateW` on Windows; the Linux Secret Service backend has no prefix listing, so there the known keys plus every feed id from the database are deleted).

## Flows

Google (bring your own client):
1. Not configured: the page shows the setup guide and the two fields.
2. Save: client id to `connection_settings`, secret to the credential store. The id is checked for shape and the secret for length. Nothing is sent to Google yet.
3. Test connect: starts the existing PKCE loopback flow with the runtime client. The browser opens `accounts.google.com`. Success makes the account Connected and refreshes.
4. Refresh, calendar selection and Disconnect are unchanged from M9.
5. Remove: disconnects (revoke best effort), deletes the secret and the client id.
6. A changed client id while a refresh token exists: the token was issued to another client, so the state becomes Reconnect needed without a network call (fingerprint mismatch). A refresh that fails with `invalid_grant` or `unauthorized_client` has the same result. The owner's old token, issued to the previous build-time client, lands here.
7. In Testing mode Google ends refresh tokens after 7 days. The Reconnect copy says so plainly and says publishing the app is not required.

Feeds:
1. Add (name + URL, up to 5): the URL is validated and stored in the credential store, then a first fetch runs. A failed first fetch keeps the feed with its error so the user can fix or retry.
2. Refresh: on add, on start if stale (older than 15 minutes), every 15 minutes while running, after resume/unlock, with backoff on failure (15 s doubling to 30 min) and per-feed status. With no feeds there is no timer, no task and no network: the existing 5 s provider tick only asks `feeds.is_refresh_due()`, which returns at once for an empty list.
3. Enable/disable, rename, remove (removal deletes the credential entry, the row and the cache).
4. Events merge into the data model Agenda and the hub already read (`GoogleDataSnapshot.events` and the calendar planets), deduped by UID against Google events.

## States and status chips

| Source | States |
|---|---|
| Google | Not set up, Ready to connect, Connecting, Connected, Reconnect needed, Error (with kind) |
| Feed | Updated <time ago>, Updating, Paused (disabled), Error (kind), Never updated |

Chips use icon plus text, never colour alone. Errors carry an inline Retry.

## Settings layout (two options, pick one)

Mockups: the maintainers' working screenshots (a curated set is in `docs/screenshots/`). Both replace the "Accounts" nav item with "Connections".

- **Option A: stacked panels.** One page: a Google panel (status chip, fields, guide in a disclosure, actions) above a Calendar feeds panel (rows with chips, Add form). Everything is reached by scrolling; the guide stays collapsed once configured.
- **Option B: list and detail.** A compact list of connections (Google, each feed) with chips; the selected row opens its detail below. Fewer elements on screen, but two clicks to reach a feed, and the detail pane must keep focus and scroll position across selection changes.

**Pick: A.** At 200% zoom Option B's list plus detail needs two scroll regions inside the Settings column. A reflows into one column with no nested scrolling, matches the existing Settings pattern (panels in one scroll), and keeps every status visible without selection state. B's advantage (many feeds) does not apply with a cap of 5.

## Copy (UX copy pass)

Say what happened, why, and what to do. Name the exact button. Feed errors use the feed name only. Never a URL, token, code or client id in an error.

| Situation | Copy |
|---|---|
| Panel intro | "Add a calendar to see events in your Agenda. Orbit OS works fine without one." |
| Google not set up | "Google Calendar needs your own Google client. It takes about five minutes and you only do it once." |
| invalid_client | "Google did not accept this client id or secret. Check both against your Desktop app client and save again." |
| access_denied (not a test user) | "Google blocked sign-in. Add your Google account as a test user under Audience, then try again." |
| API not enabled | "Google Calendar API is not enabled for your project. Enable it, wait a minute, and try again." (same for Google Tasks API) |
| Network | "Could not reach Google. Showing saved events until you are back online." |
| Timeout | "Sign-in timed out. Try Test connect again." |
| Reconnect needed | "Reconnect Google. In Testing mode Google ends sign-in after 7 days. You do not need to publish the app." |
| Feed empty | "No calendar feeds yet. Paste a private iCal link from Google Calendar or Outlook." |
| Feed https only | "Use an https link. webcal:// links work too." |
| Feed refused address | "This link points to a private or local address, so Orbit OS will not fetch it." |
| Feed too big | "<Name> is larger than 5 MB, so it was skipped." |
| Feed unreadable | "<Name> is not a valid calendar file." |
| Agenda empty | "Add a calendar in Settings > Connections" with an "Open Connections" button |
| No secure store | "No secure storage is available, so connections are off. Windows needs Credential Manager; Linux needs a Secret Service such as GNOME Keyring or KWallet." |

## Accessibility

Labelled fields, helper text linked with `aria-describedby`, errors in a polite live region, the guide is a disclosure button with `aria-expanded` and focus stays on the button, forced-colors uses system colours for chips and borders, motion only on the disclosure and it honours reduced motion, 24 px targets, 11 px floor, tokens only. Specs: text-fit and axe for the new page at 100/150/200%, forced-colors, WebKit project.

## ICS parser decision

| | A: `icalendar` + `rrule` (+ `chrono-tz`) | B: small custom parser |
|---|---|---|
| Parsing | Vetted | About 480 lines (`ics.rs`), strict limits built in |
| Recurrence | `rrule` handles RRULE/EXDATE; no RECURRENCE-ID merge, no VTIMEZONE rule evaluation (IANA names only) | The subset we need: DAILY/WEEKLY/MONTHLY/YEARLY, INTERVAL, COUNT, UNTIL, BYDAY, BYMONTHDAY, BYMONTH, EXDATE, RECURRENCE-ID |
| Time zones | `chrono-tz` embeds the full tz database | VTIMEZONE STANDARD/DAYLIGHT evaluated from the file; unknown TZID falls back to floating |
| New dependencies | chrono, chrono-tz, rrule, icalendar, regex and more | None (`time` is already a dependency) |
| Bounds | Event and CPU caps need wrapping | Window, per-feed 5000-event cap and per-rule iteration cap live in the loop |
| Binary size | Not built. Estimated +0.5 to 1 MB; an estimate, not a measurement | Measured for the whole of UI-7a with B: release exe 22,127,616 to 23,061,504 bytes (+0.93 MB), which also holds the feed client, the new commands and the connection logic, so the parser alone is smaller |

**Pick: B (custom).** Real feeds from Google and Outlook ship VTIMEZONE blocks, which the crates ignore. Hostile-input limits (5 MB, 5000 events, iteration caps) are simpler in our own loop, and the cargo-deny/audit surface stays unchanged. Checked after the build: `cargo audit` reports no vulnerabilities (only the existing allowed unmaintained-crate warnings) and `cargo deny check` passes advisories, bans, licenses and sources. Risk: parser bugs, mitigated by the fixture suite in step 4.

HTTP: `reqwest` gets the `gzip` feature so decompression happens inside the client and the 5 MB cap counts decoded bytes (gzip-bomb safe).

## What shipped

Option A. Mockups of both options at 100%, 150% and 200% zoom are in the maintainers' working screenshots (a curated set is in `docs/screenshots/`). Screenshots of the built page are the maintainers' working screenshots (a curated set is in `docs/screenshots/`) (text-fit spec with `TEXTFIT_SHOTS`).
