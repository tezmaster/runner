// `standing_watches` table — poll a command, spawn on change (KIRO-02 slice 2).

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_rusqlite::{from_row, to_params_named_with_fields};

use crate::model::{StandingWatch, Timestamp};

use super::{de_err, insert_sql, select_list, ser_err};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StandingWatchRow {
    pub id: String,
    pub standing_id: String,
    pub command: String,
    pub cwd: Option<String>,
    pub trigger: String,
    pub pattern: Option<String>,
    pub enabled: bool,
    #[serde(with = "crate::repo::serde::rfc3339_opt")]
    pub last_fire_at: Option<Timestamp>,
    pub last_spawn_mission_id: Option<String>,
    #[serde(with = "crate::repo::serde::rfc3339")]
    pub created_at: Timestamp,
    #[serde(with = "crate::repo::serde::rfc3339")]
    pub updated_at: Timestamp,
}

pub const COLUMNS: &[&str] = &[
    "id",
    "standing_id",
    "command",
    "cwd",
    "trigger",
    "pattern",
    "enabled",
    "last_fire_at",
    "last_spawn_mission_id",
    "created_at",
    "updated_at",
];

const UPDATE_FIELDS: &[&str] = &[
    "command",
    "cwd",
    "trigger",
    "pattern",
    "enabled",
    "last_fire_at",
    "last_spawn_mission_id",
    "updated_at",
    "id",
];

impl From<StandingWatchRow> for StandingWatch {
    fn from(r: StandingWatchRow) -> Self {
        StandingWatch {
            id: r.id,
            standing_id: r.standing_id,
            command: r.command,
            cwd: r.cwd,
            trigger: r.trigger,
            pattern: r.pattern,
            enabled: r.enabled,
            last_fire_at: r.last_fire_at,
            last_spawn_mission_id: r.last_spawn_mission_id,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

impl From<&StandingWatch> for StandingWatchRow {
    fn from(w: &StandingWatch) -> Self {
        StandingWatchRow {
            id: w.id.clone(),
            standing_id: w.standing_id.clone(),
            command: w.command.clone(),
            cwd: w.cwd.clone(),
            trigger: w.trigger.clone(),
            pattern: w.pattern.clone(),
            enabled: w.enabled,
            last_fire_at: w.last_fire_at,
            last_spawn_mission_id: w.last_spawn_mission_id.clone(),
            created_at: w.created_at,
            updated_at: w.updated_at,
        }
    }
}

pub fn insert(conn: &Connection, row: &StandingWatchRow) -> rusqlite::Result<()> {
    conn.execute(
        &insert_sql("standing_watches", COLUMNS),
        to_params_named_with_fields(row, COLUMNS)
            .map_err(ser_err)?
            .to_slice()
            .as_slice(),
    )?;
    Ok(())
}

pub fn update(conn: &Connection, row: &StandingWatchRow) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE standing_watches
            SET command = :command,
                cwd = :cwd,
                trigger = :trigger,
                pattern = :pattern,
                enabled = :enabled,
                last_fire_at = :last_fire_at,
                last_spawn_mission_id = :last_spawn_mission_id,
                updated_at = :updated_at
          WHERE id = :id",
        to_params_named_with_fields(row, UPDATE_FIELDS)
            .map_err(ser_err)?
            .to_slice()
            .as_slice(),
    )
}

fn select(conn: &Connection, where_clause: &str) -> rusqlite::Result<Vec<StandingWatch>> {
    let sql = format!(
        "SELECT {} FROM standing_watches {where_clause}",
        select_list(COLUMNS)
    );
    conn.prepare(&sql)?
        .query_map([], |row| from_row::<StandingWatchRow>(row).map_err(de_err))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map(|rows| rows.into_iter().map(StandingWatch::from).collect())
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<StandingWatch>> {
    select(conn, "ORDER BY created_at ASC, id ASC")
}

pub fn list_enabled(conn: &Connection) -> rusqlite::Result<Vec<StandingWatch>> {
    select(conn, "WHERE enabled != 0 ORDER BY created_at ASC, id ASC")
}

pub fn get_by_standing(
    conn: &Connection,
    standing_id: &str,
) -> rusqlite::Result<Option<StandingWatch>> {
    let sql = format!(
        "SELECT {} FROM standing_watches WHERE standing_id = ?1",
        select_list(COLUMNS)
    );
    conn.query_row(&sql, rusqlite::params![standing_id], |row| {
        from_row::<StandingWatchRow>(row).map_err(de_err)
    })
    .optional()
    .map(|opt| opt.map(StandingWatch::from))
}

pub fn delete_by_standing(conn: &Connection, standing_id: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM standing_watches WHERE standing_id = ?1",
        rusqlite::params![standing_id],
    )
}
