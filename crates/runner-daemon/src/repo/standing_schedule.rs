// `standing_schedules` table — one heartbeat per standing crew (KIRO-02).

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_rusqlite::{from_row, to_params_named_with_fields};

use crate::model::{StandingSchedule, Timestamp};

use super::{de_err, insert_sql, select_list, ser_err};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StandingScheduleRow {
    pub id: String,
    pub standing_id: String,
    pub cron_expr: String,
    pub timezone: String,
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
    "cron_expr",
    "timezone",
    "enabled",
    "last_fire_at",
    "last_spawn_mission_id",
    "created_at",
    "updated_at",
];

const UPDATE_FIELDS: &[&str] = &[
    "cron_expr",
    "timezone",
    "enabled",
    "last_fire_at",
    "last_spawn_mission_id",
    "updated_at",
    "id",
];

impl From<StandingScheduleRow> for StandingSchedule {
    fn from(r: StandingScheduleRow) -> Self {
        StandingSchedule {
            id: r.id,
            standing_id: r.standing_id,
            cron_expr: r.cron_expr,
            timezone: r.timezone,
            enabled: r.enabled,
            last_fire_at: r.last_fire_at,
            last_spawn_mission_id: r.last_spawn_mission_id,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

impl From<&StandingSchedule> for StandingScheduleRow {
    fn from(s: &StandingSchedule) -> Self {
        StandingScheduleRow {
            id: s.id.clone(),
            standing_id: s.standing_id.clone(),
            cron_expr: s.cron_expr.clone(),
            timezone: s.timezone.clone(),
            enabled: s.enabled,
            last_fire_at: s.last_fire_at,
            last_spawn_mission_id: s.last_spawn_mission_id.clone(),
            created_at: s.created_at,
            updated_at: s.updated_at,
        }
    }
}

pub fn insert(conn: &Connection, row: &StandingScheduleRow) -> rusqlite::Result<()> {
    conn.execute(
        &insert_sql("standing_schedules", COLUMNS),
        to_params_named_with_fields(row, COLUMNS)
            .map_err(ser_err)?
            .to_slice()
            .as_slice(),
    )?;
    Ok(())
}

pub fn update(conn: &Connection, row: &StandingScheduleRow) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE standing_schedules
            SET cron_expr = :cron_expr,
                timezone = :timezone,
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

fn select(conn: &Connection, where_clause: &str) -> rusqlite::Result<Vec<StandingSchedule>> {
    let sql = format!(
        "SELECT {} FROM standing_schedules {where_clause}",
        select_list(COLUMNS)
    );
    conn.prepare(&sql)?
        .query_map([], |row| {
            from_row::<StandingScheduleRow>(row).map_err(de_err)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map(|rows| rows.into_iter().map(StandingSchedule::from).collect())
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<StandingSchedule>> {
    select(conn, "ORDER BY created_at ASC, id ASC")
}

pub fn list_enabled(conn: &Connection) -> rusqlite::Result<Vec<StandingSchedule>> {
    select(conn, "WHERE enabled != 0 ORDER BY created_at ASC, id ASC")
}

pub fn get_by_standing(
    conn: &Connection,
    standing_id: &str,
) -> rusqlite::Result<Option<StandingSchedule>> {
    let sql = format!(
        "SELECT {} FROM standing_schedules WHERE standing_id = ?1",
        select_list(COLUMNS)
    );
    conn.query_row(&sql, rusqlite::params![standing_id], |row| {
        from_row::<StandingScheduleRow>(row).map_err(de_err)
    })
    .optional()
    .map(|opt| opt.map(StandingSchedule::from))
}

pub fn delete_by_standing(conn: &Connection, standing_id: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM standing_schedules WHERE standing_id = ?1",
        rusqlite::params![standing_id],
    )
}
