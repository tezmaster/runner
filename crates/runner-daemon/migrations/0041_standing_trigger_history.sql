-- Standing-crew trigger firing history (KIRO-02 slice 3): one row per
-- schedule/watch fire, newest last. `trigger` is 'schedule' or 'watch';
-- `detail` is the cron expression or the watched command. `mission_id`
-- is the spawned mission; missions are deleted freely, so the link is
-- SET NULL rather than RESTRICT. Rows are pruned to the newest 50 per
-- crew on every insert (see repo::standing_history).

CREATE TABLE standing_trigger_history (
    id TEXT PRIMARY KEY,
    standing_id TEXT NOT NULL REFERENCES standing_crews(id) ON DELETE CASCADE,
    trigger TEXT NOT NULL,
    detail TEXT NOT NULL,
    mission_id TEXT REFERENCES missions(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX standing_trigger_history_standing ON standing_trigger_history(standing_id, created_at);
