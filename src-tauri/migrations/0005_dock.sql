-- Migration 0005: UI-4 bottom dock pinned apps and one-time Favorites seed marker (ADR-0026).
-- Never stores raw file paths or process names; pin_key is either `apps:<slug>` or `exe:<16-hex>`.

CREATE TABLE dock_pins (
    pin_key  TEXT PRIMARY KEY CHECK (length(trim(pin_key)) > 0 AND length(pin_key) <= 256),
    position INTEGER NOT NULL CHECK (position >= 0)
) STRICT;

CREATE INDEX idx_dock_pins_position ON dock_pins (position);

CREATE TABLE dock_meta (
    id     INTEGER PRIMARY KEY CHECK (id = 1),
    seeded INTEGER NOT NULL CHECK (seeded IN (0, 1))
) STRICT;

INSERT INTO dock_meta (id, seeded) VALUES (1, 0);
