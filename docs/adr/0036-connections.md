# ADR-0036: Connections: bring-your-own Google client, calendar feeds, release without credentials

**Date**: 2026-12-25
**Status**: accepted (real Google sign-in, real feed servers and live Credential Manager use are manual verification checks)
**Deciders**: owner
**Source**: UI-7a brief, ADR-0027 (Google), ADR-0031 to ADR-0035, `docs/review/security-review-1.md`, `docs/design/connections.md`

## Context

Until now a build that wanted Google Calendar had to be compiled with the project's own OAuth client id and secret.
That makes every release a carrier of someone's Google client, ties the project's Google quota and verification status
to every user, and means a build without those two values shows a dead "not configured" page. Meanwhile many people
only want to see a calendar and do not have, or do not want, a Google sign-in at all.

Orbit OS must work fully with no account and no calendar. Two optional sources are added:

1. Google Calendar and Tasks through a client that the user creates in their own Google Cloud project.
2. Calendar feed URLs (iCal/ICS), read-only, no sign-in.

## Decision

### Release builds hold no Google client

- `GoogleClientConfig::from_dev_env()` and the `option_env!` reads exist only under `cfg(debug_assertions)`;
  `build.rs` reads `.env.local` for debug builds only. A release build never embeds a client id or secret, whatever
  the environment holds.
- At runtime the client comes from (1) the credential store (`OrbitOS:google:client_secret`) plus the client id in the
  settings table (the id is not a secret), or (2) in debug builds only, `.env.local`.
- `node scripts/prepare-release.mjs --scan-binary <exe>` searches a release binary for the shapes of a Google client id
  and secret and fails the release workflow if it finds one. Its self-test is part of `pnpm check:release`. The release
  workflow no longer reads any Google secret.
- The existing refresh token was issued to the old client. A saved token records which client it belongs to
  (a fingerprint, never the id); a mismatch is treated as "reconnect needed", never as a network failure.

### Scopes stay read-only, and can grow

`calendar.readonly` and `tasks.readonly` are unchanged. The authorization URL sets `include_granted_scopes=true`, so
a later step can ask for a further scope (tasks write) and Google merges it with what was granted. Nothing is added
now.

### Credential custody

All secrets live in the system credential store, enumerated by one prefix, `OrbitOS:`:

| Key | Holds |
|---|---|
| `OrbitOS:google:client_secret` | the user's OAuth client secret |
| `OrbitOS:google:oauth_refresh_token` | the Google refresh token |
| `OrbitOS:ics:<feed-id>` | one feed address (the address is the secret: private iCal links grant read access) |

- The page can write a secret and can never read one back. `google_client_info` returns the client id, a boolean for
  "a secret is saved" and the source; feed commands return the site name with the rest hidden (`host/••••`).
- No credential store means saving is refused with a clear message. There is no file or database fallback.
- "Remove all connections" in Settings and `--cleanup` delete every `OrbitOS:` key by prefix (Windows enumerates with
  `CredEnumerateW`). On Linux the Secret Service backend in use cannot list entries by prefix, so `--cleanup` removes only the known keys
  (refresh token, client secret) there; feed addresses on Linux are removed one by one through "Remove" or "Remove all
  connections", which know the feed ids. This is a known gap (the maintainers' handoff notes).
- Nothing logs a token, a code, a client secret, a feed address, an event or task title.

### Feed fetching is the first place Orbit OS dials an address the user typed

That is a server-side-request-forgery surface (a feed URL can point at `127.0.0.1`, the router, a cloud metadata
address or a name that later resolves to one). Threat model and controls:

| Threat | Control |
|---|---|
| Plain http, downgrade | https only; `webcal://` is rewritten to `https://`; the HTTP client is built `https_only`. |
| Credentials in the URL | Any user info is rejected before storage. |
| Private targets | Every resolved address is checked: loopback, private, link-local, CGNAT, multicast, unspecified, documentation, benchmarking, broadcast, IPv6 ULA, link-local and site-local, IPv4-mapped, NAT64, 6to4 and Teredo forms. If any address of an answer is forbidden, the whole answer is refused. |
| DNS rebinding (check one address, connect to another) | The host is resolved once per hop and the connection is pinned to that exact address (`ClientBuilder::resolve`), with the original name kept for TLS. There is no second lookup. |
| Redirect to a private address | Redirects are followed by hand, at most 3, and every hop goes through the full URL and address checks again. |
| A system or environment proxy resolving the name itself and skipping the pin | The feed client is built with `no_proxy()`; it always connects to the checked address. |
| Non-standard ports | Port 443 only. |
| Slow or endless answers | 15 s total timeout; response capped at 5 MB, counted after decompression while streaming (a gzip bomb stops at the cap). |
| Parser abuse | Limits on line length, nesting, components, properties, recurrence expansion and 5000 events per feed; a malformed file fails with a closed error code. |
| Information in errors | Errors are a closed enum (`FeedErrorKind`); the page maps it to copy that names the feed, never the address or server text. |
| Resource use with nothing configured | No timer, no thread, no request when no feed exists; refresh piggybacks on the existing 5 s shell poll, which only acts when a feed is due. |
| Guessing and flooding | Adding a feed is limited to 5 attempts per minute. |
| Window confusion | All new commands are in the main window's capability only and each checks the window label. The island and dock capabilities hold none. |

The resolver and the transport are traits. Tests inject fakes (`cfg(test)` only); there is no runtime switch that
turns a check off.

### ICS parsing: our own parser

Compared in `docs/design/connections.md`: an existing crate (`icalendar`/`ical`) against a small parser written for the
subset we need. The crates would add a second date-time stack (`chrono`, `chrono-tz`), `rrule`, `icalendar` and their
transitive dependencies, each one more thing for `cargo audit` and `cargo deny`; the binary-size estimate of +0.5 to
1 MB is an estimate, not a measurement. The parser here is about 1,500 lines across `ics`, `tz`, `rrule` and `expand`,
uses the `time` crate that is already a dependency, and is exercised by fixture tests (hostile non-ASCII input, series that ended long ago, malformed, huge, gzip bomb,
nesting, recurrence with exceptions and moved instances, DST). The only dependency change is the `gzip` feature of `reqwest` (decompression inside the size cap) and
`flate2` as a dev dependency for tests; both were already in the dependency tree.

### Merge with Google

Feed events go through the same mapping as Google events (`map_events`), so the Agenda, the hub rows and the
meeting-link allowlist behave the same. Duplicates between Google and a feed are removed by calendar UID plus start.

## Consequences

- Releases need no Google secret. Users who want Google follow `docs/GOOGLE-SETUP.md`.
- While a user's Google app stays in Google's "Testing" mode, Google expires the refresh token after 7 days; the page
  says so and offers Reconnect. Publishing the app is not required.
- Floating times and unknown zones are read as UTC (the platform's local offset is not wired in); a multi-day all-day
  event shows on its first day. Both are listed in the maintainers' handoff notes.
- A feed address that the provider resets stops working; the page says the link may have been reset.

## Alternatives rejected

- Keep a baked-in client and ask users to trust it: puts one client's quota and review status on everyone.
- Store the client secret in the settings database: a plaintext secret on disk.
- A hosted relay for feeds: a server to run and a third party seeing every address.
