// SQLite row types for the app binary.
//
// The on-the-wire event envelope (Event, EventKind, SignalType, EventDraft) lives
// in `runners-core` so the standalone CLI can reuse it without pulling in
// rusqlite. Those are re-exported at the bottom of this file for backward-
// compatible imports across the app code.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

// Re-exports from the shared core so `crate::model::Event` keeps working.
pub use crate::model::{Event, EventDraft, EventKind, SignalType};
pub type Timestamp = DateTime<Utc>;
pub type Ulid = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum CodexSpeed {
    Standard,
    Fast,
}

impl CodexSpeed {
    pub fn service_tier(self) -> &'static str {
        match self {
            Self::Standard => "default",
            Self::Fast => "fast",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Crew {
    pub id: String,
    pub name: String,
    /// Layer-2 team conventions text. Spliced between the platform
    /// preamble and the role persona on mission spawns only;
    /// direct chats ignore it. NULL / empty = no splice. See #54.
    #[serde(default)]
    pub system_prompt_addendum: Option<String>,
    /// Default spend budget for missions started with this crew, in points
    /// of the Week allowance window. None = unlimited until set.
    #[serde(default)]
    pub default_budget_points: Option<f64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

// A standing crew (KIRO-01): the durable owner for one slice of recurring
// work. Points at a regular crew row for its roster template; missions it
// spawns inherit the goal template and action limits. Lives in core (not
// the daemon) because it crosses the API wire.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StandingCrew {
    pub id: String,
    pub name: String,
    /// One specialty, e.g. "pipeline health". None = not set.
    #[serde(default)]
    pub specialty: Option<String>,
    /// Roster template: the regular crew row missions spawn with.
    pub crew_id: String,
    /// Goal text stamped onto every spawned mission. None = spawn bare
    /// (the human posts the goal later).
    #[serde(default)]
    pub goal_template: Option<String>,
    /// Declared action limits, e.g. ["comment","label"]. Empty = none
    /// declared. Stored, surfaced, and stamped into briefs; mechanical
    /// enforcement is a follow-up (see KIRO-01).
    #[serde(default)]
    pub action_limits: Vec<String>,
    /// Held crews refuse to spawn (manual now, scheduled later).
    #[serde(default)]
    pub paused: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
pub struct CreateStandingInput {
    pub name: String,
    /// Crew ID or exact name for the roster template.
    pub crew: String,
    #[serde(default)]
    pub specialty: Option<String>,
    #[serde(default)]
    pub goal_template: Option<String>,
    #[serde(default)]
    pub action_limits: Vec<String>,
}

// One memory entry (KIRO-03): a correction or context line that carries
// forward. Exactly one scope: `scope_kind` is "global" (every standing
// crew's spawns) with no scope_id, or "standing" with the crew's id.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryEntry {
    pub id: String,
    pub scope_kind: String,
    #[serde(default)]
    pub scope_id: Option<String>,
    pub text: String,
    #[serde(default)]
    pub source_mission_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

// Outcome of a memory harvest: which mission lines became crew memory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarvestResult {
    pub mission_id: String,
    pub standing_id: String,
    pub added: Vec<MemoryEntry>,
    pub skipped: u64,
}

// One command watch for a standing crew (KIRO-02 slice 2). At most one
// row per standing crew; `set` upserts it. `trigger` is "nonzero" (fire
// when the command exits nonzero) or "match" (fire when the capped
// combined output matches `pattern`, Rust regex). `None` pattern with
// the match trigger is rejected at set time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StandingWatch {
    pub id: String,
    pub standing_id: String,
    pub command: String,
    #[serde(default)]
    pub cwd: Option<String>,
    pub trigger: String,
    #[serde(default)]
    pub pattern: Option<String>,
    pub enabled: bool,
    #[serde(default)]
    pub last_fire_at: Option<Timestamp>,
    #[serde(default)]
    pub last_spawn_mission_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

// One recorded trigger firing for a standing crew (KIRO-02 slice 3).
// Append-only; pruned to the newest rows per crew on every insert.
// `trigger` is "schedule" or "watch"; `detail` is the cron expression
// or the watched command; `mission_id` is the spawned mission, if it
// still exists.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StandingTriggerFire {
    pub id: String,
    pub standing_id: String,
    pub trigger: String,
    pub detail: String,
    #[serde(default)]
    pub mission_id: Option<String>,
    pub created_at: Timestamp,
}

// One heartbeat for a standing crew (KIRO-02). At most one row per
// standing crew; `set` upserts it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StandingSchedule {
    pub id: String,
    pub standing_id: String,
    pub cron_expr: String,
    pub timezone: String,
    pub enabled: bool,
    /// Minute-start instant (UTC) of the last fire. None = never fired.
    #[serde(default)]
    pub last_fire_at: Option<Timestamp>,
    /// Mission the last fire spawned; guards pile-ups while active.
    #[serde(default)]
    pub last_spawn_mission_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
pub struct UpdateStandingInput {
    pub name: Option<String>,
    /// Outer None = leave untouched; outer Some(inner) = write inner
    /// (None clears; "" / whitespace-only collapses to None, like #54).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::double_option"
    )]
    pub specialty: Option<Option<String>>,
    pub crew: Option<String>,
    /// Same untouched/write/clear semantics as `specialty`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::double_option"
    )]
    pub goal_template: Option<Option<String>>,
    pub action_limits: Option<Vec<String>>,
    pub paused: Option<bool>,
}

// Global role definition. A role can be referenced by zero or more
// slots. A role is a config template — the agent CLI's runtime, command,
// args, env, optional system_prompt, optional working_dir, plus a
// globally-unique `handle` that names the template. Per-slot identity
// lives on `Slot` (see docs/impls/archive/0002-crew-slots.md): the same template
// can sit in multiple slots with distinct slot_handles even within
// one crew.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Role {
    pub id: String,
    pub handle: String,
    pub display_name: String,
    pub runtime: String,
    pub command: String,
    pub args: Vec<String>,
    pub working_dir: Option<String>,
    pub system_prompt: Option<String>,
    pub env: HashMap<String, String>,
    /// Optional pinned model name (e.g. `claude-opus-4-7`,
    /// `gpt-5`). When set, the runtime adapter passes it through as
    /// the agent CLI's model flag (claude-code: `--model`). NULL =
    /// inherit the agent's own default. Column lives in `0001_init.sql`.
    #[serde(default)]
    pub model: Option<String>,
    /// Optional thinking-effort hint (e.g. `xhigh`, `high`,
    /// `medium`). claude-code accepts an effort flag; codex's
    /// equivalent is wired in the runtime adapter. NULL = inherit
    /// the agent's own default. Column lives in `0001_init.sql`.
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub codex_speed: Option<CodexSpeed>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

// One position in a crew. Each slot references a Role template and
// carries its own in-crew identity (`slot_handle`). Two slots in the
// same crew can both reference the same Role, with different
// slot_handles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Slot {
    pub id: String,
    pub crew_id: String,
    pub role_id: String,
    pub slot_handle: String,
    pub position: i64,
    pub lead: bool,
    /// Per-slot engine choice. NULL = use the role's own `runtime`.
    /// A differing runtime resets engine config to registry defaults
    /// before the slot's model and effort overrides are applied.
    #[serde(default)]
    pub runtime_override: Option<String>,
    /// Optional model override applied after runtime resolution. NULL
    /// inherits the role template unless a differing runtime reset
    /// the model to that engine's default.
    #[serde(default)]
    pub model_override: Option<String>,
    /// Optional thinking-effort override applied after runtime
    /// resolution, with the same inheritance semantics as model.
    #[serde(default)]
    pub effort_override: Option<String>,
    #[serde(default)]
    pub codex_speed_override: Option<CodexSpeed>,
    pub added_at: Timestamp,
}

// Slot joined with its Role template. Returned by `slot_list` so
// the UI can render a crew's roster in one shot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlotWithRole {
    #[serde(flatten)]
    pub slot: Slot,
    pub role: Role,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MissionStatus {
    Running,
    Completed,
    Aborted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mission {
    pub id: String,
    pub crew_id: Option<String>,
    pub project_id: Option<String>,
    pub title: String,
    pub status: MissionStatus,
    pub goal_override: Option<String>,
    pub cwd: Option<String>,
    pub started_at: Timestamp,
    pub stopped_at: Option<Timestamp>,
    pub pinned_at: Option<Timestamp>,
    // `archived_at IS NOT NULL` is the read-only / hide-from-search
    // discriminator. Set by `mission_archive` alongside the status
    // flip; on its own column so the `status` enum stays focused on
    // lifecycle (running / completed / aborted) and so we can add an
    // "Archived" view later without touching the status grammar.
    pub archived_at: Option<Timestamp>,
    /// The direct agent chat this mission reports to and is grouped with
    /// (#748). Absent from older daemons, which read as unlinked.
    #[serde(default)]
    pub linked_chat: Option<LinkedChat>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedChat {
    pub session_id: String,
    pub title: String,
    pub archived: bool,
    /// Whether Runner types reports into the chat; false for `--no-report`.
    pub reports: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionStatus {
    Running,
    Stopped,
    Crashed,
}

pub use crate::Runtime;

// A PTY run. `mission_id` is None for "direct chat" sessions that
// the user opened from the Roles page without starting a mission.
// `slot_id` is set for mission sessions (it's the slot they
// instantiate) and None for direct chats. `role_id` always points
// at the role template — for mission sessions it's a denorm of
// `slots.role_id`. `cwd` is carried on the session row so direct
// sessions have a working directory even without a parent mission to
// inherit from.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub mission_id: Option<String>,
    pub role_id: String,
    pub slot_id: Option<String>,
    pub cwd: Option<String>,
    pub status: SessionStatus,
    pub pid: Option<i64>,
    pub started_at: Option<Timestamp>,
    pub stopped_at: Option<Timestamp>,
}
