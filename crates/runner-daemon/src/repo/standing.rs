// `standing_crews` table — durable owners for recurring work (KIRO-01).

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_rusqlite::{from_row, to_params_named_with_fields};

use crate::model::{StandingCrew, Timestamp};

use super::{de_err, insert_sql, select_list, ser_err};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StandingRow {
    pub id: String,
    pub name: String,
    pub specialty: Option<String>,
    pub crew_id: String,
    pub goal_template: Option<String>,
    /// JSON array of strings; parsed on the way out, never queried.
    pub action_limits: String,
    pub paused: bool,
    #[serde(with = "crate::repo::serde::rfc3339")]
    pub created_at: Timestamp,
    #[serde(with = "crate::repo::serde::rfc3339")]
    pub updated_at: Timestamp,
}

pub const COLUMNS: &[&str] = &[
    "id",
    "name",
    "specialty",
    "crew_id",
    "goal_template",
    "action_limits",
    "paused",
    "created_at",
    "updated_at",
];

const UPDATE_FIELDS: &[&str] = &[
    "name",
    "specialty",
    "crew_id",
    "goal_template",
    "action_limits",
    "paused",
    "updated_at",
    "id",
];

fn limits_from_json(raw: &str) -> Vec<String> {
    serde_json::from_str(raw).unwrap_or_default()
}

fn limits_to_json(limits: &[String]) -> String {
    serde_json::to_string(limits).unwrap_or_else(|_| "[]".to_string())
}

impl From<StandingRow> for StandingCrew {
    fn from(r: StandingRow) -> Self {
        StandingCrew {
            id: r.id,
            name: r.name,
            specialty: r.specialty,
            crew_id: r.crew_id,
            goal_template: r.goal_template,
            action_limits: limits_from_json(&r.action_limits),
            paused: r.paused,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

impl From<&StandingCrew> for StandingRow {
    fn from(c: &StandingCrew) -> Self {
        StandingRow {
            id: c.id.clone(),
            name: c.name.clone(),
            specialty: c.specialty.clone(),
            crew_id: c.crew_id.clone(),
            goal_template: c.goal_template.clone(),
            action_limits: limits_to_json(&c.action_limits),
            paused: c.paused,
            created_at: c.created_at,
            updated_at: c.updated_at,
        }
    }
}

pub fn insert(conn: &Connection, row: &StandingRow) -> rusqlite::Result<()> {
    conn.execute(
        &insert_sql("standing_crews", COLUMNS),
        to_params_named_with_fields(row, COLUMNS)
            .map_err(ser_err)?
            .to_slice()
            .as_slice(),
    )?;
    Ok(())
}

/// Full-row update of every writable column (the ops layer resolves
/// leave-untouched semantics against the existing row before calling).
pub fn update(conn: &Connection, row: &StandingRow) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE standing_crews
            SET name = :name,
                specialty = :specialty,
                crew_id = :crew_id,
                goal_template = :goal_template,
                action_limits = :action_limits,
                paused = :paused,
                updated_at = :updated_at
          WHERE id = :id",
        to_params_named_with_fields(row, UPDATE_FIELDS)
            .map_err(ser_err)?
            .to_slice()
            .as_slice(),
    )
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<StandingCrew>> {
    let sql = format!(
        "SELECT {} FROM standing_crews WHERE id = ?1",
        select_list(COLUMNS)
    );
    conn.query_row(&sql, rusqlite::params![id], |row| {
        from_row::<StandingRow>(row).map_err(de_err)
    })
    .optional()
    .map(|opt| opt.map(StandingCrew::from))
}

pub fn get_by_name(conn: &Connection, name: &str) -> rusqlite::Result<Option<StandingCrew>> {
    let sql = format!(
        "SELECT {} FROM standing_crews WHERE name = ?1",
        select_list(COLUMNS)
    );
    conn.query_row(&sql, rusqlite::params![name], |row| {
        from_row::<StandingRow>(row).map_err(de_err)
    })
    .optional()
    .map(|opt| opt.map(StandingCrew::from))
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<StandingCrew>> {
    let sql = format!(
        "SELECT {} FROM standing_crews ORDER BY created_at ASC, id ASC",
        select_list(COLUMNS)
    );
    conn.prepare(&sql)?
        .query_map([], |row| from_row::<StandingRow>(row).map_err(de_err))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map(|rows| rows.into_iter().map(StandingCrew::from).collect())
}

pub fn delete(conn: &Connection, id: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM standing_crews WHERE id = ?1",
        rusqlite::params![id],
    )
}
