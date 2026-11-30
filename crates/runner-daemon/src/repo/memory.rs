// `memory_entries` table — corrections and context that carry forward (KIRO-03).

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_rusqlite::{from_row, to_params_named_with_fields};

use crate::model::{MemoryEntry, Timestamp};

use super::{de_err, insert_sql, select_list, ser_err};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryRow {
    pub id: String,
    pub scope_kind: String,
    pub scope_id: Option<String>,
    pub text: String,
    pub source_mission_id: Option<String>,
    #[serde(with = "crate::repo::serde::rfc3339")]
    pub created_at: Timestamp,
    #[serde(with = "crate::repo::serde::rfc3339")]
    pub updated_at: Timestamp,
}

pub const COLUMNS: &[&str] = &[
    "id",
    "scope_kind",
    "scope_id",
    "text",
    "source_mission_id",
    "created_at",
    "updated_at",
];

impl From<MemoryRow> for MemoryEntry {
    fn from(r: MemoryRow) -> Self {
        MemoryEntry {
            id: r.id,
            scope_kind: r.scope_kind,
            scope_id: r.scope_id,
            text: r.text,
            source_mission_id: r.source_mission_id,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

impl From<&MemoryEntry> for MemoryRow {
    fn from(e: &MemoryEntry) -> Self {
        MemoryRow {
            id: e.id.clone(),
            scope_kind: e.scope_kind.clone(),
            scope_id: e.scope_id.clone(),
            text: e.text.clone(),
            source_mission_id: e.source_mission_id.clone(),
            created_at: e.created_at,
            updated_at: e.updated_at,
        }
    }
}

pub fn insert(conn: &Connection, row: &MemoryRow) -> rusqlite::Result<()> {
    conn.execute(
        &insert_sql("memory_entries", COLUMNS),
        to_params_named_with_fields(row, COLUMNS)
            .map_err(ser_err)?
            .to_slice()
            .as_slice(),
    )?;
    Ok(())
}

/// All entries for one scope, oldest first. Global scope: pass ("global", None).
pub fn list_for_scope(
    conn: &Connection,
    scope_kind: &str,
    scope_id: Option<&str>,
) -> rusqlite::Result<Vec<MemoryEntry>> {
    let sql = format!(
        "SELECT {} FROM memory_entries WHERE scope_kind = ?1 AND {} ORDER BY created_at ASC, id ASC",
        select_list(COLUMNS),
        match scope_id {
            Some(_) => "scope_id = ?2",
            None => "scope_id IS NULL",
        }
    );
    let mut stmt = conn.prepare(&sql)?;
    // Collect inside each arm: the two query_map calls have different
    // parameter types, so the iterators do not unify across the match.
    let rows: Vec<MemoryRow> = match scope_id {
        Some(id) => stmt
            .query_map(rusqlite::params![scope_kind, id], |row| {
                from_row::<MemoryRow>(row).map_err(de_err)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?,
        None => stmt
            .query_map(rusqlite::params![scope_kind], |row| {
                from_row::<MemoryRow>(row).map_err(de_err)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?,
    };
    Ok(rows.into_iter().map(MemoryEntry::from).collect())
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<MemoryEntry>> {
    let sql = format!(
        "SELECT {} FROM memory_entries WHERE id = ?1",
        select_list(COLUMNS)
    );
    conn.query_row(&sql, rusqlite::params![id], |row| {
        from_row::<MemoryRow>(row).map_err(de_err)
    })
    .optional()
    .map(|opt| opt.map(MemoryEntry::from))
}

pub fn update(conn: &Connection, row: &MemoryRow) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE memory_entries
            SET text = :text,
                updated_at = :updated_at
          WHERE id = :id",
        to_params_named_with_fields(row, &["text", "updated_at", "id"])
            .map_err(ser_err)?
            .to_slice()
            .as_slice(),
    )
}

pub fn delete(conn: &Connection, id: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM memory_entries WHERE id = ?1",
        rusqlite::params![id],
    )
}
