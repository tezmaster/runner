// Per-scope memory entries (KIRO-03): corrections and context that carry
// forward into spawned missions.
//!
//! Two scopes: `global` (every standing crew's spawns) and one standing
//! crew. Reads always filter by scope, so crews never see each other's
//! memory. Spawn stamps both scopes into the mission goal (see
//! `ops::standing::spawn`); nothing else reads memory yet.

use rusqlite::Connection;
use ulid::Ulid as UlidGen;

use crate::{
    error::{Error, Result},
    model::{HarvestResult, MemoryEntry, Timestamp},
    repo, AppCore,
};

/// Memories above this size belong in a doc, not in a brief.
pub const MAX_MEMORY_BYTES: usize = 4096;

fn new_id() -> String {
    UlidGen::new().to_string()
}

fn now() -> Timestamp {
    chrono::Utc::now()
}

fn normalize_text(text: &str) -> Result<String> {
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        return Err(Error::msg("memory text must not be empty"));
    }
    if trimmed.len() > MAX_MEMORY_BYTES {
        return Err(Error::msg(format!(
            "memory text exceeds {MAX_MEMORY_BYTES} bytes"
        )));
    }
    Ok(trimmed)
}

fn check_scope(
    conn: &Connection,
    scope_kind: &str,
    scope_id: Option<&str>,
) -> Result<(String, Option<String>)> {
    match (scope_kind, scope_id) {
        ("global", None) => Ok(("global".to_string(), None)),
        ("global", Some(_)) => Err(Error::msg("global memory takes no crew")),
        ("standing", Some(id)) => {
            if repo::standing::get(conn, id)?.is_none() {
                return Err(Error::msg(format!("standing crew not found: {id}")));
            }
            Ok(("standing".to_string(), Some(id.to_string())))
        }
        ("standing", None) => Err(Error::msg("standing memory needs a crew")),
        (other, _) => Err(Error::msg(format!("unknown memory scope: {other}"))),
    }
}

pub fn add(
    conn: &Connection,
    scope_kind: &str,
    scope_id: Option<&str>,
    text: &str,
    source_mission_id: Option<&str>,
) -> Result<MemoryEntry> {
    let (scope_kind, scope_id) = check_scope(conn, scope_kind, scope_id)?;
    if let Some(mission_id) = source_mission_id {
        if repo::mission::get(conn, mission_id)?.is_none() {
            return Err(Error::msg(format!("mission not found: {mission_id}")));
        }
    }
    let id = new_id();
    let ts = now();
    repo::memory::insert(
        conn,
        &repo::memory::MemoryRow {
            id: id.clone(),
            scope_kind,
            scope_id,
            text: normalize_text(text)?,
            source_mission_id: source_mission_id.map(str::to_string),
            created_at: ts,
            updated_at: ts,
        },
    )?;
    repo::memory::get(conn, &id)?.ok_or_else(|| Error::msg(format!("memory entry missing: {id}")))
}

pub fn list(
    conn: &Connection,
    scope_kind: &str,
    scope_id: Option<&str>,
) -> Result<Vec<MemoryEntry>> {
    let (scope_kind, scope_id) = check_scope(conn, scope_kind, scope_id)?;
    Ok(repo::memory::list_for_scope(
        conn,
        &scope_kind,
        scope_id.as_deref(),
    )?)
}

pub fn forget(conn: &Connection, id: &str) -> Result<()> {
    if repo::memory::delete(conn, id)? == 0 {
        return Err(Error::msg(format!("memory entry not found: {id}")));
    }
    Ok(())
}

/// Replace an entry's text in place. Scope and provenance never change
/// (delete + re-add to move an entry).
pub fn update(conn: &Connection, id: &str, text: &str) -> Result<MemoryEntry> {
    let existing = repo::memory::get(conn, id)?
        .ok_or_else(|| Error::msg(format!("memory entry not found: {id}")))?;
    let row = repo::memory::MemoryRow {
        id: existing.id.clone(),
        scope_kind: existing.scope_kind,
        scope_id: existing.scope_id,
        text: normalize_text(text)?,
        source_mission_id: existing.source_mission_id,
        created_at: existing.created_at,
        updated_at: now(),
    };
    repo::memory::update(conn, &row)?;
    repo::memory::get(conn, id)?.ok_or_else(|| Error::msg(format!("memory entry missing: {id}")))
}

/// Harvest `LESSON?` lines from a mission's messages into a standing
/// crew's memory. Writing the line is the approval, so harvest writes
/// immediately — but exact-duplicate texts are skipped, making re-runs
/// idempotent. Returns what was added and how many were skipped.
pub fn harvest(state: &AppCore, mission_id: &str, standing_id: &str) -> Result<HarvestResult> {
    let (mission_dir, standing) = {
        let conn = state.db.get()?;
        let mission = repo::mission::get(&conn, mission_id)?
            .ok_or_else(|| Error::msg(format!("mission not found: {mission_id}")))?;
        let standing = repo::standing::get(&conn, standing_id)?
            .ok_or_else(|| Error::msg(format!("standing crew not found: {standing_id}")))?;
        let dir = runner_core::event_log::mission_dir(
            &state.app_data_dir,
            mission.crew_id.as_deref(),
            &mission.id,
        );
        (dir, standing)
    };
    let log = runner_core::event_log::EventLog::open(&mission_dir)?;
    let (entries, _) = log.read_from_lossy(0)?;
    let mut candidates = Vec::new();
    for entry in &entries {
        if entry.event.kind != runner_core::model::EventKind::Message {
            continue;
        }
        let text = entry
            .event
            .payload
            .get("text")
            .and_then(|t| t.as_str())
            .unwrap_or("");
        for line in text.lines() {
            if let Some(captured) = capture_lesson(line) {
                candidates.push(captured);
            }
        }
    }
    let conn = state.db.get()?;
    let existing = repo::memory::list_for_scope(&conn, "standing", Some(&standing.id))?;
    let mut added = Vec::new();
    let mut skipped = 0u64;
    let mut known: std::collections::HashSet<String> =
        existing.into_iter().map(|e| e.text).collect();
    for text in candidates {
        if known.contains(&text) {
            skipped += 1;
            continue;
        }
        let created = add(
            &conn,
            "standing",
            Some(&standing.id),
            &text,
            Some(mission_id),
        )?;
        known.insert(created.text.clone());
        added.push(created);
    }
    Ok(HarvestResult {
        added,
        skipped,
        mission_id: mission_id.to_string(),
        standing_id: standing.id,
    })
}

/// A `LESSON?` line per the crew convention (`LESSON?: what / avoid`).
/// Returns the text after the marker, or the whole line when the marker
/// appears mid-line. Case-sensitive and `?`-bearing on purpose: prose
/// about lessons in general must not get captured.
fn capture_lesson(line: &str) -> Option<String> {
    let trimmed = line.trim();
    for marker in ["LESSON?:", "LESSON:", "LESSON?"] {
        if let Some(rest) = trimmed.strip_prefix(marker) {
            let text = rest.trim().trim_start_matches([':', '-']).trim();
            if !text.is_empty() {
                return Some(text.to_string());
            }
            return None;
        }
    }
    if trimmed.contains("LESSON?") {
        return Some(trimmed.to_string());
    }
    None
}

/// Both scopes a standing crew's spawn inherits: (global, crew's own).
pub fn context_for(
    conn: &Connection,
    standing_id: &str,
) -> Result<(Vec<MemoryEntry>, Vec<MemoryEntry>)> {
    let global = repo::memory::list_for_scope(conn, "global", None)?;
    let crew = repo::memory::list_for_scope(conn, "standing", Some(standing_id))?;
    Ok((global, crew))
}

// AppCore wrappers.

pub fn memory_add(
    state: &AppCore,
    scope_kind: &str,
    scope_id: Option<String>,
    text: &str,
    source_mission_id: Option<String>,
) -> Result<MemoryEntry> {
    let conn = state.db.get()?;
    add(
        &conn,
        scope_kind,
        scope_id.as_deref(),
        text,
        source_mission_id.as_deref(),
    )
}

pub fn memory_list(
    state: &AppCore,
    scope_kind: &str,
    scope_id: Option<String>,
) -> Result<Vec<MemoryEntry>> {
    let conn = state.db.get()?;
    list(&conn, scope_kind, scope_id.as_deref())
}

pub fn memory_forget(state: &AppCore, id: &str) -> Result<()> {
    let conn = state.db.get()?;
    forget(&conn, id)
}

pub fn memory_update(state: &AppCore, id: &str, text: &str) -> Result<MemoryEntry> {
    let conn = state.db.get()?;
    update(&conn, id, text)
}

pub fn memory_harvest(
    state: &AppCore,
    mission_id: &str,
    standing_id: &str,
) -> Result<HarvestResult> {
    harvest(state, mission_id, standing_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CreateStandingInput;

    fn state() -> (tempfile::TempDir, AppCore) {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::test_support::test_core_in(dir.path().to_owned());
        (dir, core)
    }

    fn seed_standing(conn: &Connection, crew_name: &str, name: &str) -> String {
        let crew_id = crate::ops::crew::create(
            conn,
            crate::ops::crew::CreateCrewInput {
                name: crew_name.into(),
                system_prompt_addendum: None,
                default_budget_points: None,
            },
        )
        .unwrap()
        .id;
        crate::ops::standing::create(
            conn,
            CreateStandingInput {
                name: name.into(),
                crew: crew_id,
                specialty: None,
                goal_template: None,
                action_limits: vec![],
            },
        )
        .unwrap()
        .id
    }

    #[test]
    fn add_list_forget_round_trips() {
        let (_dir, core) = state();
        let conn = core.db.get().unwrap();
        let standing_id = seed_standing(&conn, "ops", "nightly");
        // Scopes reject mismatched shapes up front.
        assert!(add(&conn, "global", Some("x"), "t", None).is_err());
        assert!(add(&conn, "standing", None, "t", None).is_err());
        assert!(add(&conn, "team", None, "t", None).is_err());
        assert!(add(&conn, "standing", Some("nope"), "t", None).is_err());
        assert!(add(&conn, "global", None, "   ", None).is_err());
        assert!(add(
            &conn,
            "global",
            None,
            &"x".repeat(MAX_MEMORY_BYTES + 1),
            None
        )
        .is_err());
        assert!(add(&conn, "global", None, "t", Some("no-mission")).is_err());

        let g = add(&conn, "global", None, "use pnpm", None).unwrap();
        assert_eq!(g.scope_kind, "global");
        assert_eq!(g.scope_id, None);
        let c = add(
            &conn,
            "standing",
            Some(&standing_id),
            "check CI first",
            None,
        )
        .unwrap();
        assert_eq!(c.scope_id.as_deref(), Some(standing_id.as_str()));

        // Scopes are isolated on read.
        assert_eq!(list(&conn, "global", None).unwrap().len(), 1);
        assert_eq!(
            list(&conn, "standing", Some(&standing_id)).unwrap().len(),
            1
        );
        let other = {
            let standing = seed_standing(&conn, "ops2", "other");
            list(&conn, "standing", Some(&standing)).unwrap()
        };
        assert!(other.is_empty(), "crews never see each other's memory");

        forget(&conn, &g.id).unwrap();
        assert!(list(&conn, "global", None).unwrap().is_empty());
        assert!(forget(&conn, "nope").is_err());
    }

    #[test]
    fn source_mission_must_exist() {
        let (_dir, core) = state();
        let conn = core.db.get().unwrap();
        let standing_id = seed_standing(&conn, "ops", "nightly");
        // No missions exist in this fixture: any source is rejected.
        assert!(add(&conn, "standing", Some(&standing_id), "t", Some("01M")).is_err());
    }
    #[test]
    fn update_replaces_text_only() {
        let (_dir, core) = state();
        let conn = core.db.get().unwrap();
        let standing_id = seed_standing(&conn, "ops", "nightly");
        let created = add(&conn, "standing", Some(&standing_id), "old text", None).unwrap();
        let updated = update(&conn, &created.id, "new text").unwrap();
        assert_eq!(updated.id, created.id);
        assert_eq!(updated.text, "new text");
        assert_eq!(updated.scope_kind, "standing");
        assert_eq!(updated.source_mission_id, None);
        assert!(update(&conn, &created.id, "  ").is_err());
        assert!(update(&conn, "nope", "x").is_err());
    }

    #[test]
    fn harvest_collects_lesson_lines_idempotently() {
        let (_dir, core) = state();
        // Seed under one connection, then drop it: spawn and post each
        // need pool connections of their own.
        let (standing_id, mission_id) = {
            let standing_id = {
                let mut conn = core.db.get().unwrap();
                let crew_id = crate::ops::crew::create(
                    &conn,
                    crate::ops::crew::CreateCrewInput {
                        name: "ops".into(),
                        system_prompt_addendum: None,
                        default_budget_points: None,
                    },
                )
                .unwrap()
                .id;
                let role = crate::ops::role::create(
                    &conn,
                    crate::ops::role::CreateRoleInput {
                        handle: "lead".into(),
                        display_name: "lead".into(),
                        runtime: crate::model::Runtime::Trae,
                        command: "/bin/sh".into(),
                        args: vec![],
                        working_dir: None,
                        system_prompt: None,
                        env: std::collections::HashMap::new(),
                        model: None,
                        effort: None,
                        codex_speed: None,
                        permission_mode: crate::router::runtime::PermissionMode::Auto,
                    },
                )
                .unwrap();
                crate::ops::slot::create(&mut conn, &crew_id, &role.id, "lead", None, None)
                    .unwrap();
                let standing = crate::ops::standing::create(
                    &conn,
                    crate::model::CreateStandingInput {
                        name: "nightly".into(),
                        crew: crew_id,
                        specialty: None,
                        goal_template: None,
                        action_limits: vec![],
                    },
                )
                .unwrap();
                standing.id
            };
            let mission = crate::ops::standing::spawn(&core, &standing_id)
                .unwrap()
                .mission;
            crate::daemon::block_on(crate::ops::mission::mission_post_impl(
                &core,
                crate::ops::mission::PostMessageInput {
                    mission_id: mission.id.clone(),
                    from: None,
                    to: Default::default(),
                    text: "done\nLESSON?: check CI first / run the pipeline\nno lesson here, just prose".into(),
                },
            ))
            .unwrap();
            (standing_id, mission.id)
        };
        let first = harvest(&core, &mission_id, &standing_id).unwrap();
        assert_eq!(first.added.len(), 1);
        assert_eq!(first.skipped, 0);
        assert_eq!(first.added[0].text, "check CI first / run the pipeline");
        assert_eq!(
            first.added[0].source_mission_id.as_deref(),
            Some(mission_id.as_str())
        );
        let second = harvest(&core, &mission_id, &standing_id).unwrap();
        assert!(second.added.is_empty(), "re-harvest adds nothing");
        assert_eq!(second.skipped, 1);
    }
}
