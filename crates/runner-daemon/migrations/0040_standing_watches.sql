-- Standing-crew watches (KIRO-02 slice 2): poll a command, spawn on change.
--
-- One watch per standing crew at most (UNIQUE), mirroring schedules. The
-- scheduler thread evaluates each enabled watch about once a minute: it
-- runs `command` (in `cwd` when set, else the daemon's working directory),
-- with stdout+stderr capped and a kill-on-timeout guard, and fires when
-- the run is "interesting": nonzero exit by default, or (`when` = 'match')
-- output matching `pattern` (Rust regex syntax; validated at set time).
-- A timeout is never interesting — it skips with a warning instead of
-- spawning on an ambiguous signal.
--
-- last_fire_at is the UTC instant of the last fire (no minute slots here:
-- every poll is its own moment). last_spawn_mission_id feeds the same
-- pile-up guard as schedules: no new mission while the previous one is
-- still active. Enabled/refs mirror the schedules table.

CREATE TABLE standing_watches (
    id TEXT PRIMARY KEY,
    standing_id TEXT NOT NULL UNIQUE REFERENCES standing_crews(id) ON DELETE CASCADE,
    command TEXT NOT NULL,
    cwd TEXT,
    trigger TEXT NOT NULL DEFAULT 'nonzero',
    pattern TEXT,
    enabled INTEGER NOT NULL DEFAULT 1,
    last_fire_at TEXT,
    last_spawn_mission_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
