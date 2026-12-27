# ADR-0040: Opt-in synced lyrics via LRCLIB

**Date**: 2026-12-26
**Status**: accepted (live playback and real network lookups against lrclib.net are manual verification checks)
**Deciders**: owner
**Source**: UI-8c brief, ADR-0035 (media sessions), ADR-0036 (hardened HTTP client, user-owned connections), ADR-0027

## Context

The island Music tab shows the playing track (ADR-0035). The owner wants live synced lyrics under it, like Spotify:
the current line highlighted, the neighbours dimmed, moving in time with playback. Lyrics need a source on the
internet, and asking for them tells that source what the user is listening to. Orbit has so far contacted only GitHub
(updates) and Google (after the user connects). A new host, a new kind of untrusted input and a listening-data leak
are each a decision the user must make, not something to ship quietly.

## Decision

1. **One source, LRCLIB (`lrclib.net`), opt-in.** A setting `lyricsEnabled`, off by default. Turning it on in Settings
   first shows what is sent (song title, artist, album and length) and to whom (a community lyrics service that can
   see the user's IP address), with "Turn on" and "Not now". Nothing is requested before that, and turning the setting
   off stops all requests and empties the in-memory cache. Safe mode keeps it off.
2. **All networking in Rust.** The frontend never contacts any host. The command `lyrics_get_for_current` takes only the
   opaque session id; Rust reads the track from its own media session record, so the frontend cannot ask for an
   arbitrary lookup. The command is in the island capability only; `lyrics_clear_cache` is main-window only.
3. **Same hardened client policy as the calendar feeds:** https only, fixed host, no redirects, no proxy, 8 s timeout,
   256 KB cap counted per chunk, JSON content type required, a descriptive `User-Agent` of the form
   `OrbitOS/<version> (<repository url>)`. The query string is built with a URL builder, never by concatenation.
   Tests use an injected fake transport that exists only in test builds; there is no runtime bypass.
4. **Courtesy and limits.** Lookups start 800 ms after the track settles, a skipped track cancels its lookup, a track
   already being looked up is not asked for twice, at most 10 lookups a minute (a lookup can be two requests: an exact match, then a search), and failures back off from 5 s to 5 min.
   Found lyrics are cached in memory (50 tracks); "not found" is remembered for 10 minutes. One request per track.
5. **Untrusted parsing.** The response is parsed into plain text lines only: control characters dropped, 2000 lines and
   500 characters a line at most, timestamps validated, an `[offset:]` tag bounded, word-level tags stripped. Text is
   rendered as React text, never as HTML.
6. **Nothing persisted, nothing leaked.** Lyrics, titles, artists and albums are never written to disk, logged, put in
   a notification or title, copied to the clipboard or exported. Debug output of the track and result types prints
   no values. The cache lives in memory and ends with the process or when the user clears it.
7. **Timing.** Playback position comes from the media session timeline. The frontend interpolates with the monotonic
   clock, scales by the playback rate, freezes on pause and re-syncs on every report. One timer is armed for the next
   line change; nothing runs per frame. The user can shift timing by -2 s to +2 s in 250 ms steps.
8. **Attribution.** "Lyrics from LRCLIB" opens `https://lrclib.net/` in the default browser through the allowlisted
   opener, never in the app.

## Threat model

| Threat | Mitigation |
| --- | --- |
| New outbound host reveals the listening history and the IP address | Off by default; explicit one-time disclosure; one request per track; setting off stops everything; README privacy table lists the host |
| Hostile or broken response (huge, malformed, script text, odd encodings) | Size cap per chunk, timeout, JSON content type required, line and length caps, control characters dropped, rendered as text |
| Frontend or compromised page asks for arbitrary lookups or other hosts | The command takes only a session id; the host is a constant; capability is island-only |
| DNS answers pointing at a private address | Not guarded, unlike calendar feeds (which pin and check addresses): the host is fixed and TLS is validated, so a wrong address cannot present a valid certificate for lrclib.net. Accepted |
| Redirect or proxy to another host | Redirects off, proxy off, https only |
| Request flood from fast skipping or a bug | Debounce, cancellation, in-flight dedup, 10 per minute, back-off |
| Lyrics or track names end up in logs or files | No logging of track data; no disk cache; `Debug` prints placeholders; a redaction test covers the service |
| Copyright | See below |

## Copyright posture

Lyrics are copyrighted by third parties. Orbit does not host, bundle or redistribute any lyrics. Each user's own copy
of Orbit fetches text from a community database at the user's request, shows it transiently on that user's screen while
the song plays, and discards it. There is no disk cache, no export, no copy button and no sharing. The user is
responsible for turning the feature on and is told what it does first. The request rate is kept low and the source is
credited. This is a design that limits the project's exposure; it is not legal advice, and the owner should decide
whether it is acceptable before a public release.

## Deliberately not done

- No scraping of other sites; no Spotify, Genius or Musixmatch lookups; no API keys or accounts of any kind.
- No disk caching of lyrics or of "not found" answers.
- No word-by-word karaoke timing (word tags are dropped).
- No lyrics on the dock, the orbit or in notifications.
- No automatic retry loops while offline beyond the back-off above.

## Alternatives considered

- **Fetch from the frontend:** rejected; it would put a second network boundary in the webview and break "the frontend
  never calls external services".
- **Embed a lyrics database:** rejected; it would make the project a distributor of copyrighted text.
- **On by default with a small notice:** rejected; the leak is of what the user listens to.
- **Cache on disk for speed:** rejected; it would store copyrighted text and listening history.

## Consequences

- A new host, `lrclib.net`, appears in the privacy table and the allowlist of outbound hosts; the command count grows
  by four (island 47, main 55, dock 13, 105 in total).
- The media session record gained album, duration, position and rate (read from the SMTC timeline); they stay in memory.
- Linux has no media provider yet, so the lyrics code is compiled and inert there.
- LRCLIB can be slow, wrong or gone; the tab shows "No lyrics found" or "Lyrics unavailable offline" and the player
  keeps working.

## Security review addendum (2026-12-26)

A security review of this change covered the new host, the response parser and the IPC surface; all identified issues
(safe-mode lock, plain-lyrics fallback preservation on search error, and stripping bidi/zero-width characters) were
fixed. Accepted risks: LRCLIB sees the track metadata and the IP address
once the user opts in (disclosed); a wrong lyric match is possible because the lookup uses title, artist, album and
length only; the in-memory cache holds lyric text until exit or until cleared.
