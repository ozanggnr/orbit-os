-- Track when planets in `planet_pins` and `usage` were last seen in a full provider refresh,
-- so rows for planets absent for 30 days can be pruned cleanly (M8).

ALTER TABLE planet_pins ADD COLUMN last_seen INTEGER NOT NULL DEFAULT 0 CHECK (last_seen >= 0);
ALTER TABLE usage ADD COLUMN last_seen INTEGER NOT NULL DEFAULT 0 CHECK (last_seen >= 0);

UPDATE usage SET last_seen = last_used WHERE last_seen = 0;
