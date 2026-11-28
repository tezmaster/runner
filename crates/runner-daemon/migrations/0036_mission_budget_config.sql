-- Spend budget for CR-014. One row per mission that sets one, plus an
-- optional crew-level default ("default per crew template"; crew templates
-- themselves are CR-030, so the crew row carries it for now).
--
-- limit_points is points of the Week allowance window; threshold (default
-- 0.85) is the fraction of the limit that pauses the mission's agents at
-- their next idle point. paused marks a mission the budget check stopped:
-- the dispatcher holds new deliveries until resumed. paused_question_id
-- ties the pause to its human_question card for audit.
-- NULL default_budget_points means no crew default: the mission is
-- unlimited until it sets its own limit.
-- Foreign keys are RESTRICT, as elsewhere: mission delete removes the
-- config row explicitly first.

CREATE TABLE mission_budget_config (
    mission_id TEXT PRIMARY KEY REFERENCES missions(id) ON DELETE RESTRICT,
    limit_points REAL,
    threshold REAL NOT NULL DEFAULT 0.85,
    paused INTEGER NOT NULL DEFAULT 0,
    paused_at TEXT,
    paused_reason TEXT,
    paused_question_id TEXT
);

ALTER TABLE crews ADD COLUMN default_budget_points REAL;
