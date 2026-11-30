-- Standing crews (KIRO-01): durable owners for recurring work.
--
-- A standing crew names one specialty (e.g. pipeline health, issue triage),
-- points at a regular crew row for its roster template, and carries the goal
-- template plus action limits every mission it spawns inherits. Triggers
-- (KIRO-02) and per-crew memory (KIRO-03) attach to this row later; the
-- spawn path works manually from day one.
--
-- crew_id is RESTRICT (like mission_budget_config): deleting a roster crew
-- that still backs a standing crew fails instead of orphaning it.
-- action_limits is a JSON array of strings (e.g. ["comment","label"]);
-- empty array = no declared limits. Limits are stored and surfaced, and
-- stamped into spawned mission briefs; mechanical enforcement against the
-- runtime is a follow-up (see KIRO-01).
-- paused marks a standing crew whose spawning is held (manual or,
-- later, scheduled). Spawning from a paused crew is refused.
-- NULL specialty/goal_template mean "not set"; empty-after-trim writes NULL
-- on create/update, like crew system_prompt_addendum (#54).

CREATE TABLE standing_crews (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    specialty TEXT,
    crew_id TEXT NOT NULL REFERENCES crews(id) ON DELETE RESTRICT,
    goal_template TEXT,
    action_limits TEXT NOT NULL DEFAULT '[]',
    paused INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
