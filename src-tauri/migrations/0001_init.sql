-- Initial schema (PLAN.md §1.4). Applied once, inside a transaction; PRAGMA user_version tracks it.
-- Timestamps are Unix milliseconds. Secrets are never stored here.

-- Exactly one row. Versions the shape of `settings` values, not the SQL schema.
CREATE TABLE meta (
    id                      INTEGER PRIMARY KEY CHECK (id = 1),
    settings_schema_version INTEGER NOT NULL CHECK (settings_schema_version >= 1)
) STRICT;

INSERT INTO meta (id, settings_schema_version) VALUES (1, 1);

-- One row per changed setting. Rust validates keys and values (store/settings.rs).
CREATE TABLE settings (
    key        TEXT PRIMARY KEY NOT NULL CHECK (length(key) BETWEEN 1 AND 64),
    value_json TEXT NOT NULL CHECK (json_valid(value_json))
) STRICT, WITHOUT ROWID;

-- User placement. No foreign key: a pin outlives a planet that is temporarily missing.
CREATE TABLE planet_pins (
    planet_id TEXT PRIMARY KEY NOT NULL
        CHECK (length(planet_id) <= 512 AND planet_id GLOB '?*:?*'),
    orbit     TEXT NOT NULL CHECK (length(orbit) BETWEEN 1 AND 64 AND orbit NOT GLOB '*[^a-z0-9_-]*'),
    slot      INTEGER CHECK (slot BETWEEN 0 AND 71),
    hidden    INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1)),
    -- A row that neither pins nor hides has no meaning; delete it instead.
    CHECK (slot IS NOT NULL OR hidden = 1)
) STRICT, WITHOUT ROWID;

-- No foreign key, for the same reason as planet_pins.
CREATE TABLE usage (
    planet_id TEXT PRIMARY KEY NOT NULL
        CHECK (length(planet_id) <= 512 AND planet_id GLOB '?*:?*'),
    last_used INTEGER NOT NULL CHECK (last_used >= 0),
    count     INTEGER NOT NULL CHECK (count >= 1)
) STRICT, WITHOUT ROWID;

CREATE TABLE provider_state (
    provider_id TEXT PRIMARY KEY NOT NULL CHECK (length(provider_id) BETWEEN 1 AND 64),
    enabled     INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    config_json TEXT NOT NULL DEFAULT '{}'
        CHECK (json_valid(config_json) AND json_type(config_json) = 'object'),
    last_sync   INTEGER CHECK (last_sync >= 0),
    cursor      TEXT
) STRICT, WITHOUT ROWID;

-- Last good planets per provider, so a failing provider can show stale data after a restart.
CREATE TABLE provider_cache (
    provider_id TEXT NOT NULL REFERENCES provider_state (provider_id) ON DELETE CASCADE,
    planet_id   TEXT NOT NULL CHECK (length(planet_id) <= 512 AND planet_id GLOB '?*:?*'),
    spec_json   TEXT NOT NULL CHECK (json_valid(spec_json)),
    fetched_at  INTEGER NOT NULL CHECK (fetched_at >= 0),
    PRIMARY KEY (provider_id, planet_id)
) STRICT, WITHOUT ROWID;
