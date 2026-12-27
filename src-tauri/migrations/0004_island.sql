-- UI-3: local plain-text notes and local-first todos (ADR-0025).
-- `todos.source` defaults to 'local' so Google Tasks can be synced alongside local tasks in M9.

CREATE TABLE IF NOT EXISTS notes (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) > 0 AND length(id) <= 64),
    body TEXT NOT NULL CHECK (length(body) <= 20000),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE INDEX IF NOT EXISTS idx_notes_updated_at ON notes (updated_at DESC);

CREATE TABLE IF NOT EXISTS todos (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) > 0 AND length(id) <= 64),
    text TEXT NOT NULL CHECK (length(trim(text)) > 0 AND length(text) <= 200),
    done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
    created_at INTEGER NOT NULL,
    source TEXT NOT NULL DEFAULT 'local' CHECK (source IN ('local', 'google'))
) STRICT;

CREATE INDEX IF NOT EXISTS idx_todos_order ON todos (done ASC, created_at DESC);
