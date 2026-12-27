-- UI-7b: a local task can have a due day (a plain calendar date, `YYYY-MM-DD`, no time and no zone).
-- Existing tasks keep a NULL due day. The new column is nullable, so the upgrade needs no table rebuild.

ALTER TABLE todos ADD COLUMN due TEXT CHECK (due IS NULL OR (length(due) = 10 AND due GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'));
