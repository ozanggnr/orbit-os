-- Migration 0006: UI-7a Connections (ADR-0036).
-- Non-secret data only. The Google client secret and every feed URL live in the OS credential store
-- (`OrbitOS:google:client_secret`, `OrbitOS:ics:<feed id>`), never here.

CREATE TABLE connection_settings (
    key   TEXT PRIMARY KEY CHECK (length(key) BETWEEN 1 AND 64),
    value TEXT NOT NULL CHECK (length(value) <= 512)
) STRICT;

CREATE TABLE calendar_feeds (
    id            TEXT PRIMARY KEY CHECK (length(id) = 16),
    name          TEXT NOT NULL CHECK (length(trim(name)) > 0 AND length(name) <= 60),
    enabled       INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    position      INTEGER NOT NULL CHECK (position >= 0),
    added_at      INTEGER NOT NULL,
    last_ok_at    INTEGER,
    last_error    TEXT CHECK (last_error IS NULL OR length(last_error) <= 32),
    etag          TEXT CHECK (etag IS NULL OR length(etag) <= 256),
    last_modified TEXT CHECK (last_modified IS NULL OR length(last_modified) <= 64),
    event_count   INTEGER NOT NULL DEFAULT 0 CHECK (event_count >= 0)
) STRICT;

CREATE INDEX idx_calendar_feeds_position ON calendar_feeds (position);

CREATE TABLE feed_cache (
    feed_id TEXT PRIMARY KEY REFERENCES calendar_feeds (id) ON DELETE CASCADE,
    json    TEXT NOT NULL
) STRICT;
