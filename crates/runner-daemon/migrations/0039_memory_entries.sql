-- Memory entries (KIRO-03): corrections and context that carry forward.
--
-- Each row belongs to exactly one scope: 'global' (every standing crew's
-- spawns) or 'standing' (one crew, via scope_id). Readers always filter by
-- scope, so one crew's memory never leaks into another's missions.
--
-- scope_id references standing_crews with ON DELETE CASCADE: deleting the
-- crew drops its memory. Global rows carry NULL scope_id. text is capped
-- at 4 KiB by the ops layer (longer belongs in a doc, not a memory).
-- source_mission_id is provenance (which mission taught this), NULL when
-- the entry was written by hand.

CREATE TABLE memory_entries (
    id TEXT PRIMARY KEY,
    scope_kind TEXT NOT NULL,
    scope_id TEXT REFERENCES standing_crews(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    source_mission_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX memory_entries_scope ON memory_entries(scope_kind, scope_id);
