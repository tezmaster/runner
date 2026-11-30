-- Standing-crew schedules (KIRO-02): one heartbeat per standing crew.
--
-- A schedule fires its standing crew's spawn when the current wall-clock
-- minute (in the schedule's timezone) matches the cron expression and no
-- fire is recorded for that minute. At most one schedule per standing crew
-- (UNIQUE); multiple heartbeats per crew are a later extension.
--
-- standing_id is CASCADE: deleting the standing crew drops its schedule.
-- enabled = 0 holds firing without deleting the schedule. last_fire_at is
-- the minute-start instant (UTC, RFC3339) of the last fire; NULL = never.
-- last_spawn_mission_id guards pile-ups: a due minute is skipped while the
-- previously spawned mission is still active. A missing mission (deleted)
-- does not block: the guard only holds on a positively active mission.
-- NULL cron/timezone mean "not set" (same #54 convention as elsewhere).

CREATE TABLE standing_schedules (
    id TEXT PRIMARY KEY,
    standing_id TEXT NOT NULL UNIQUE REFERENCES standing_crews(id) ON DELETE CASCADE,
    cron_expr TEXT NOT NULL,
    timezone TEXT NOT NULL DEFAULT 'UTC',
    enabled INTEGER NOT NULL DEFAULT 1,
    last_fire_at TEXT,
    last_spawn_mission_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
