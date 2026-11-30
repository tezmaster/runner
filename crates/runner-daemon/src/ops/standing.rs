// Standing crews (KIRO-01): durable owners for recurring work.
//
// A standing crew points at a regular crew row for its roster template and
// carries the goal template plus declared action limits every spawned
// mission inherits. Spawning is manual (`standing_spawn`); scheduled and
// event-driven spawning attach here in KIRO-02. Per-crew memory attaches in
// KIRO-03; mechanical action-limit enforcement is a later KIRO-01 slice —
// limits are stored, surfaced, and stamped into spawned mission goals.

use chrono::Utc;
use rusqlite::Connection;
use ulid::Ulid as UlidGen;

use crate::{
    error::{Error, Result},
    model::{CreateStandingInput, MemoryEntry, StandingCrew, Timestamp, UpdateStandingInput},
    repo, AppCore,
};

/// Render both memory scopes as one goal-prefix block. Empty scopes are
/// skipped; both empty yields an empty block (no stamp).
fn memory_block(global: &[MemoryEntry], crew: &[MemoryEntry]) -> String {
    let mut out = String::new();
    if !crew.is_empty() {
        out.push_str("[standing memory]\n");
        for entry in crew {
            out.push_str("- ");
            out.push_str(&entry.text);
            out.push('\n');
        }
    }
    if !global.is_empty() {
        out.push_str("[global memory]\n");
        for entry in global {
            out.push_str("- ");
            out.push_str(&entry.text);
            out.push('\n');
        }
    }
    out
}
use runner_core::protocol::mission::{StartMissionInput, StartMissionOutput};

fn new_id() -> String {
    UlidGen::new().to_string()
}

fn now() -> Timestamp {
    Utc::now()
}

/// Trim a text-with-default-NULL field. `None`, all-whitespace, or the empty
/// string all collapse to `None`, like crew addenda (#54).
fn normalize_text(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn normalize_limits(raw: Vec<String>) -> Vec<String> {
    raw.into_iter()
        .map(|limit| limit.trim().to_string())
        .filter(|limit| !limit.is_empty())
        .collect()
}

/// Roster template by ID or exact name (exports carry names, which survive
/// across machines; IDs do not).
fn resolve_crew(conn: &Connection, crew: &str) -> Result<String> {
    if repo::crew::get(conn, crew)?.is_some() {
        return Ok(crew.to_string());
    }
    let mut matches = repo::crew::list_with_role_count(conn)?
        .into_iter()
        .map(|(crew, _)| crew)
        .filter(|row| row.name == crew)
        .map(|row| row.id);
    matches
        .next()
        .ok_or_else(|| Error::msg(format!("crew not found: {crew}")))
}

fn get(conn: &Connection, id: &str) -> Result<StandingCrew> {
    repo::standing::get(conn, id)?
        .ok_or_else(|| Error::msg(format!("standing crew not found: {id}")))
}

pub fn create(conn: &Connection, input: CreateStandingInput) -> Result<StandingCrew> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(Error::msg("standing crew name must not be empty"));
    }
    let crew_id = resolve_crew(conn, input.crew.trim())?;
    let id = new_id();
    let ts = now();
    repo::standing::insert(
        conn,
        &repo::standing::StandingRow {
            id: id.clone(),
            name: name.to_string(),
            specialty: normalize_text(input.specialty),
            crew_id,
            goal_template: normalize_text(input.goal_template),
            action_limits: serde_json::to_string(&normalize_limits(input.action_limits))
                .unwrap_or_else(|_| "[]".to_string()),
            paused: false,
            created_at: ts,
            updated_at: ts,
        },
    )?;
    get(conn, &id)
}

pub fn update(conn: &Connection, id: &str, input: UpdateStandingInput) -> Result<StandingCrew> {
    let existing = get(conn, id)?;
    let name = match input.name.as_ref() {
        Some(n) => {
            let trimmed = n.trim();
            if trimmed.is_empty() {
                return Err(Error::msg("standing crew name must not be empty"));
            }
            trimmed.to_string()
        }
        None => existing.name,
    };
    let crew_id = match input.crew.as_ref() {
        Some(crew) => resolve_crew(conn, crew.trim())?,
        None => existing.crew_id,
    };
    let specialty = match input.specialty {
        Some(inner) => normalize_text(inner),
        None => existing.specialty,
    };
    let goal_template = match input.goal_template {
        Some(inner) => normalize_text(inner),
        None => existing.goal_template,
    };
    repo::standing::update(
        conn,
        &repo::standing::StandingRow {
            id: id.to_string(),
            name,
            specialty,
            crew_id,
            goal_template,
            action_limits: serde_json::to_string(
                &input
                    .action_limits
                    .map(normalize_limits)
                    .unwrap_or(existing.action_limits),
            )
            .unwrap_or_else(|_| "[]".to_string()),
            paused: input.paused.unwrap_or(existing.paused),
            created_at: existing.created_at,
            updated_at: now(),
        },
    )?;
    get(conn, id)
}

pub fn delete(conn: &Connection, id: &str) -> Result<()> {
    if repo::standing::delete(conn, id)? == 0 {
        return Err(Error::msg(format!("standing crew not found: {id}")));
    }
    Ok(())
}

/// Spawn unless the named previous mission is still active. Returns `None`
/// (no error) when held: paused crew, or a previous run that has not
/// settled/ended. A deleted previous mission vacates the guard; an
/// unreadable one holds until the next tick rather than risk piling up
/// missions on a guess. Schedulers call this; direct `spawn` below is the
/// unforgiving version the CLI uses.
pub fn spawn_if_idle(
    state: &AppCore,
    standing_id: &str,
    last_spawn_mission_id: Option<&str>,
    context: Option<String>,
) -> Result<Option<StartMissionOutput>> {
    let standing = {
        let conn = state.db.get()?;
        get(&conn, standing_id)?
    };
    if standing.paused {
        return Ok(None);
    }
    if let Some(mission_id) = last_spawn_mission_id {
        let exists = {
            let conn = state.db.get()?;
            repo::mission::get(&conn, mission_id)?.is_some()
        };
        if exists {
            match crate::ops::mission::feed::mission_status(state, mission_id) {
                Ok(status) => {
                    if !matches!(
                        status.phase,
                        Some(runner_core::protocol::MissionPhase::Settled)
                            | Some(runner_core::protocol::MissionPhase::Ended)
                    ) {
                        return Ok(None);
                    }
                }
                Err(error) => {
                    log::warn!(
                        "standing {} holds: cannot read mission {mission_id}: {error}",
                        standing.name
                    );
                    return Ok(None);
                }
            }
        }
    }
    Ok(Some(spawn_with_context(state, &standing.id, context)?))
}

/// Spawn one mission from a standing crew: the roster template plus the goal
/// template, with declared limits and both memory scopes stamped onto the
/// goal so the brief carries them. Refuses paused crews. Schedules call
/// this (KIRO-02); the CLI calls it directly too.
pub fn spawn(state: &AppCore, id: &str) -> Result<StartMissionOutput> {
    spawn_with_context(state, id, None)
}

/// Like [`spawn`], but prepends one free-text block — the watch output
/// that triggered this mission — ahead of the memory stamp. The trigger
/// context leads because it is why this mission exists.
pub fn spawn_with_context(
    state: &AppCore,
    id: &str,
    context: Option<String>,
) -> Result<StartMissionOutput> {
    let (standing, memory_block) = {
        let conn = state.db.get()?;
        let standing = get(&conn, id)?;
        let (global, crew) = crate::ops::standing_memory::context_for(&conn, &standing.id)?;
        (standing, memory_block(&global, &crew))
    };
    if standing.paused {
        return Err(Error::msg(format!(
            "standing crew is paused: {}",
            standing.name
        )));
    }
    let context = context
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty());
    let goal_override = match (
        standing.goal_template,
        standing.action_limits.is_empty(),
        memory_block.is_empty(),
        context.is_some(),
    ) {
        (None, true, true, false) => None,
        (goal, _, _, _) => {
            let mut goal = goal.unwrap_or_default();
            if !standing.action_limits.is_empty() {
                goal = format!(
                    "[standing:{} limits: {}]\n{goal}",
                    standing.name,
                    standing.action_limits.join(",")
                );
            }
            if !memory_block.is_empty() {
                goal = format!("{memory_block}\n{goal}");
            }
            if let Some(context) = context {
                goal = format!("{context}\n{goal}");
            }
            Some(goal)
        }
    };
    let title = format!("{} {}", standing.name, Utc::now().format("%Y-%m-%d"));
    crate::daemon::block_on(crate::ops::mission::mission_start_impl(
        state,
        StartMissionInput {
            crew_id: Some(standing.crew_id),
            project_id: None,
            title,
            goal_override,
            cwd: None,
            worktree: None,
            started_by_session_id: None,
            no_report: false,
        },
    ))
}

// Export/import: a single TOML file (like `.kirobot` in Kiro Crew) that
// moves a standing crew definition between machines. The roster template
// travels by crew NAME — IDs do not survive across databases.

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct StandingFile {
    standing: StandingFileBody,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct StandingFileBody {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    specialty: Option<String>,
    /// Roster template by name (portable across machines).
    crew: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    goal_template: Option<String>,
    #[serde(default)]
    action_limits: Vec<String>,
    #[serde(default)]
    paused: bool,
}

pub fn export_toml(state: &AppCore, id: &str) -> Result<String> {
    let (standing, crew_name) = {
        let conn = state.db.get()?;
        let standing = get(&conn, id)?;
        let crew = repo::crew::get(&conn, &standing.crew_id)?
            .ok_or_else(|| Error::msg(format!("roster crew missing: {}", standing.crew_id)))?;
        (standing, crew.name)
    };
    let file = StandingFile {
        standing: StandingFileBody {
            name: standing.name,
            specialty: standing.specialty,
            crew: crew_name,
            goal_template: standing.goal_template,
            action_limits: standing.action_limits,
            paused: standing.paused,
        },
    };
    toml::to_string(&file).map_err(|e| Error::msg(format!("standing export failed: {e}")))
}

pub fn import_toml(conn: &Connection, toml_text: &str) -> Result<StandingCrew> {
    let file: StandingFile = toml::from_str(toml_text)
        .map_err(|e| Error::msg(format!("standing import failed: {e}")))?;
    let body = file.standing;
    if body.name.trim().is_empty() {
        return Err(Error::msg("standing import needs a name"));
    }
    let created = create(
        conn,
        CreateStandingInput {
            name: body.name,
            crew: body.crew,
            specialty: body.specialty,
            goal_template: body.goal_template,
            action_limits: body.action_limits,
        },
    )?;
    // Export round-trips `paused`; create always starts unpaused.
    if body.paused {
        return update(
            conn,
            &created.id,
            UpdateStandingInput {
                paused: Some(true),
                ..Default::default()
            },
        );
    }
    Ok(created)
}

// AppCore wrappers (mirroring crew_*): connection handling in one place.

pub fn standing_create(state: &AppCore, input: CreateStandingInput) -> Result<StandingCrew> {
    let conn = state.db.get()?;
    create(&conn, input)
}

pub fn standing_get(state: &AppCore, id: &str) -> Result<StandingCrew> {
    let conn = state.db.get()?;
    get(&conn, id)
}

pub fn standing_list(state: &AppCore) -> Result<Vec<StandingCrew>> {
    let conn = state.db.get()?;
    Ok(repo::standing::list(&conn)?)
}

pub fn standing_update(
    state: &AppCore,
    id: &str,
    input: UpdateStandingInput,
) -> Result<StandingCrew> {
    let conn = state.db.get()?;
    update(&conn, id, input)
}

pub fn standing_delete(state: &AppCore, id: &str) -> Result<()> {
    let conn = state.db.get()?;
    delete(&conn, id)
}

pub fn standing_export(state: &AppCore, id: &str) -> Result<String> {
    export_toml(state, id)
}

pub fn standing_import(state: &AppCore, toml_text: String) -> Result<StandingCrew> {
    let conn = state.db.get()?;
    import_toml(&conn, &toml_text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::crew::CreateCrewInput;

    fn state() -> (tempfile::TempDir, AppCore) {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::test_support::test_core_in(dir.path().to_owned());
        (dir, core)
    }

    fn seed_crew(conn: &Connection, name: &str) -> String {
        crate::ops::crew::create(
            conn,
            CreateCrewInput {
                name: name.to_string(),
                system_prompt_addendum: None,
                default_budget_points: None,
            },
        )
        .unwrap()
        .id
    }

    /// Crews start slot-less and missions refuse to start without slots, so
    /// give the roster one inert slot (mirrors ops::mission::tests).
    fn seed_slot(conn: &mut Connection, crew_id: &str) {
        let role = crate::ops::role::create(
            conn,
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
        crate::ops::slot::create(conn, crew_id, &role.id, "lead", None, None).unwrap();
    }

    fn create_input(crew: &str) -> CreateStandingInput {
        CreateStandingInput {
            name: "pipeline-health".into(),
            crew: crew.to_string(),
            specialty: Some("CI pipeline health".into()),
            goal_template: Some("Check the pipeline".into()),
            action_limits: vec!["comment".into(), "label".into()],
        }
    }

    #[test]
    fn crud_round_trips() {
        let (_dir, core) = state();
        let conn = core.db.get().unwrap();
        let crew_id = seed_crew(&conn, "ops");
        let created = create(&conn, create_input(&crew_id)).unwrap();
        assert_eq!(created.name, "pipeline-health");
        assert_eq!(created.crew_id, crew_id);
        assert_eq!(created.action_limits, vec!["comment", "label"]);
        assert!(!created.paused);

        // Resolve by crew name as well as id.
        let by_name = create(
            &conn,
            CreateStandingInput {
                name: "triage".into(),
                crew: "ops".into(),
                specialty: None,
                goal_template: None,
                action_limits: vec![],
            },
        )
        .unwrap();
        assert_eq!(by_name.crew_id, crew_id);

        let listed = repo::standing::list(&conn).unwrap();
        assert_eq!(listed.len(), 2);

        let updated = update(
            &conn,
            &created.id,
            UpdateStandingInput {
                paused: Some(true),
                action_limits: Some(vec!["comment".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(updated.paused);
        assert_eq!(updated.action_limits, vec!["comment"]);

        delete(&conn, &by_name.id).unwrap();
        assert!(repo::standing::list(&conn)
            .unwrap()
            .iter()
            .all(|s| s.id != by_name.id));
    }

    #[test]
    fn create_rejects_bad_input() {
        let (_dir, core) = state();
        let conn = core.db.get().unwrap();
        let crew_id = seed_crew(&conn, "ops");
        // Empty name.
        assert!(create(
            &conn,
            CreateStandingInput {
                name: "  ".into(),
                ..create_input(&crew_id)
            }
        )
        .is_err());
        // Unknown crew.
        assert!(create(&conn, create_input("no-such-crew")).is_err());
        // Duplicate name.
        create(&conn, create_input(&crew_id)).unwrap();
        assert!(create(&conn, create_input(&crew_id)).is_err());
        // Unknown standing id on update/delete.
        assert!(update(&conn, "nope", UpdateStandingInput::default()).is_err());
        assert!(delete(&conn, "nope").is_err());
    }

    #[test]
    fn spawn_creates_mission_with_goal_and_limits() {
        let (_dir, core) = state();
        let crew_id = {
            let mut conn = core.db.get().unwrap();
            let crew_id = seed_crew(&conn, "ops");
            seed_slot(&mut conn, &crew_id);
            crew_id
        };
        let standing = {
            let conn = core.db.get().unwrap();
            create(&conn, create_input(&crew_id)).unwrap()
        };
        let out = spawn(&core, &standing.id).unwrap();
        assert_eq!(out.mission.crew_id.as_deref(), Some(crew_id.as_str()));
        assert!(out.goal.contains("Check the pipeline"));
        assert!(out
            .goal
            .contains("[standing:pipeline-health limits: comment,label]"));
        assert!(out.mission.title.starts_with("pipeline-health "));
    }

    #[test]
    fn spawn_refuses_paused() {
        let (_dir, core) = state();
        let standing = {
            let conn = core.db.get().unwrap();
            let crew_id = seed_crew(&conn, "ops");
            let created = create(&conn, create_input(&crew_id)).unwrap();
            update(
                &conn,
                &created.id,
                UpdateStandingInput {
                    paused: Some(true),
                    ..Default::default()
                },
            )
            .unwrap()
        };
        assert!(spawn(&core, &standing.id).is_err());
    }

    #[test]
    fn export_import_round_trips() {
        let (_dir, core) = state();
        let standing = {
            let conn = core.db.get().unwrap();
            let crew_id = seed_crew(&conn, "ops");
            let mut created = create(&conn, create_input(&crew_id)).unwrap();
            created = update(
                &conn,
                &created.id,
                UpdateStandingInput {
                    paused: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
            created
        };
        let toml_text = export_toml(&core, &standing.id).unwrap();
        assert!(toml_text.contains("pipeline-health"));
        assert!(
            toml_text.contains("crew = \"ops\""),
            "exports crew by name:\n{toml_text}"
        );
        delete(&core.db.get().unwrap(), &standing.id).unwrap();
        let conn = core.db.get().unwrap();
        let imported = import_toml(&conn, &toml_text).unwrap();
        assert_eq!(imported.name, standing.name);
        assert_eq!(imported.specialty, standing.specialty);
        assert_eq!(imported.crew_id, standing.crew_id);
        assert_eq!(imported.goal_template, standing.goal_template);
        assert_eq!(imported.action_limits, standing.action_limits);
        assert!(imported.paused, "paused round-trips");
        // Unknown roster crew fails loudly, not silently.
        assert!(import_toml(
            &conn,
            &toml_text.replace("crew = \"ops\"", "crew = \"gone\"")
        )
        .is_err());
    }
    #[test]
    fn spawn_stamps_both_memory_scopes_and_isolates_crews() {
        let (_dir, core) = state();
        let (standing_id, other_id) = {
            let mut conn = core.db.get().unwrap();
            // Role handles are globally unique: one shared role feeds slots
            // in both crews (roles are global templates by design).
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
            let crew_id = seed_crew(&conn, "ops");
            crate::ops::slot::create(&mut conn, &crew_id, &role.id, "lead", None, None).unwrap();
            let standing = create(&conn, create_input(&crew_id)).unwrap();
            let other_crew = seed_crew(&conn, "ops2");
            crate::ops::slot::create(&mut conn, &other_crew, &role.id, "lead", None, None).unwrap();
            let other = create(
                &conn,
                CreateStandingInput {
                    name: "other".into(),
                    crew: other_crew,
                    specialty: None,
                    goal_template: None,
                    action_limits: vec![],
                },
            )
            .unwrap();
            crate::ops::standing_memory::add(&conn, "global", None, "use pnpm", None).unwrap();
            crate::ops::standing_memory::add(
                &conn,
                "standing",
                Some(&standing.id),
                "check CI first",
                None,
            )
            .unwrap();
            crate::ops::standing_memory::add(&conn, "standing", Some(&other.id), "not yours", None)
                .unwrap();
            (standing.id, other.id)
        };
        let out = spawn(&core, &standing_id).unwrap();
        assert!(out.goal.contains("check CI first"), "crew memory stamped");
        assert!(out.goal.contains("use pnpm"), "global memory stamped");
        assert!(
            !out.goal.contains("not yours"),
            "other crew memory isolated"
        );
        // The other crew sees only global + its own.
        let out = spawn(&core, &other_id).unwrap();
        assert!(out.goal.contains("not yours"));
        assert!(out.goal.contains("use pnpm"));
        assert!(!out.goal.contains("check CI first"));
    }
}
