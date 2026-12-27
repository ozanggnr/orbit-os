-- App-only orbit membership: user-picked favorites, launch history for the 14-day auto-add window,
-- and auto-added Frequent apps with one-time "new" seen tracking (UI-1, ADR-0022).

CREATE TABLE app_favorites (
    planet_id TEXT PRIMARY KEY NOT NULL
        CHECK (length(planet_id) <= 512 AND planet_id GLOB 'apps:?*'),
    added_at  INTEGER NOT NULL CHECK (added_at >= 0),
    last_seen INTEGER NOT NULL DEFAULT 0 CHECK (last_seen >= 0)
) STRICT, WITHOUT ROWID;

CREATE TABLE app_launches (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    planet_id   TEXT NOT NULL
        CHECK (length(planet_id) <= 512 AND planet_id GLOB 'apps:?*'),
    launched_at INTEGER NOT NULL CHECK (launched_at >= 0)
) STRICT;

CREATE INDEX idx_app_launches_planet_time ON app_launches (planet_id, launched_at);

CREATE TABLE app_auto_added (
    planet_id TEXT PRIMARY KEY NOT NULL
        CHECK (length(planet_id) <= 512 AND planet_id GLOB 'apps:?*'),
    added_at  INTEGER NOT NULL CHECK (added_at >= 0),
    seen      INTEGER NOT NULL DEFAULT 0 CHECK (seen IN (0, 1))
) STRICT, WITHOUT ROWID;
