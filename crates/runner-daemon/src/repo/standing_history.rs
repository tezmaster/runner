// `standing_trigger_history` table — one row per schedule/watch fire
// (KIRO-02 slice 3). Append-only; pruned to the newest rows per crew.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_rusqlite::{from_row, to_params_named_with_fields};

use crate::model::{StandingTriggerFire, Timestamp};

use super::{de_err, insert_sql, select_list, ser_err};

/// Rows kept per standing crew; older fires are deleted on insert.
pub const KEEP_PER_STANDING: i64 = 50;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StandingTriggerHistoryRow {
    pub id: String,
    pub standing_id: String,
    pub trigger: String,
    pub detail: String,
    pub mission_id: Option<String>,
    #[serde(with = "crate::repo::serde::rfc3339")]
    pub created_at: Timestamp,
}

pub const COLUMNS: &[&str] = &[
    "id",
    "standing_id",
    "trigger",
    "detail",
    "mission_id",
    "created_at",
];

impl From<StandingTriggerHistoryRow> for StandingTriggerFire {
    fn from(r: StandingTriggerHistoryRow) -> Self {
        StandingTriggerFire {
            id: r.id,
            standing_id: r.standing_id,
            trigger: r.trigger,
            detail: r.detail,
            mission_id: r.mission_id,
            created_at: r.created_at,
        }
    }
}

/// Record one firing and prune older rows beyond the per-crew cap.
/// Returns the inserted row's id.
pub fn record_fire(
    conn: &Connection,
    standing_id: &str,
    trigger: &str,
    detail: &str,
    mission_id: Option<&str>,
    created_at: Timestamp,
) -> rusqlite::Result<String> {
    let id = ulid::Ulid::new().to_string();
    let row = StandingTriggerHistoryRow {
        id: id.clone(),
        standing_id: standing_id.to_string(),
        trigger: trigger.to_string(),
        detail: detail.to_string(),
        mission_id: mission_id.map(str::to_string),
        created_at,
    };
    conn.execute(
        &insert_sql("standing_trigger_history", COLUMNS),
        to_params_named_with_fields(&row, COLUMNS)
            .map_err(ser_err)?
            .to_slice()
            .as_slice(),
    )?;
    conn.execute(
        "DELETE FROM standing_trigger_history
          WHERE standing_id = ?1
            AND id NOT IN (
                SELECT id FROM standing_trigger_history
                 WHERE standing_id = ?1
                 ORDER BY created_at DESC, id DESC
                 LIMIT ?2
            )",
        rusqlite::params![standing_id, KEEP_PER_STANDING],
    )?;
    Ok(id)
}

/// Newest fires first, capped at `limit`.
pub fn list_recent(
    conn: &Connection,
    standing_id: &str,
    limit: i64,
) -> rusqlite::Result<Vec<StandingTriggerFire>> {
    let limit = limit.clamp(1, KEEP_PER_STANDING);
    let sql = format!(
        "SELECT {} FROM standing_trigger_history WHERE standing_id = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2",
        select_list(COLUMNS)
    );
    conn.prepare(&sql)?
        .query_map(rusqlite::params![standing_id, limit], |row| {
            from_row::<StandingTriggerHistoryRow>(row).map_err(de_err)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map(|rows| rows.into_iter().map(StandingTriggerFire::from).collect())
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<StandingTriggerFire>> {
    let sql = format!(
        "SELECT {} FROM standing_trigger_history WHERE id = ?1",
        select_list(COLUMNS)
    );
    conn.query_row(&sql, rusqlite::params![id], |row| {
        from_row::<StandingTriggerHistoryRow>(row).map_err(de_err)
    })
    .optional()
    .map(|opt| opt.map(StandingTriggerFire::from))
}
