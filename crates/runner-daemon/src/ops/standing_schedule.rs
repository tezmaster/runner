// Standing-crew schedules (KIRO-02): heartbeat triggers that spawn missions.
//!
//! One schedule per standing crew at most. A scheduler thread (started in
//! daemon boot, outside tests) ticks every minute and fires due schedules:
//! the current wall-clock minute in the schedule's timezone matches the
//! cron expression, no fire is recorded for that minute, the crew is not
//! paused, and the previously spawned mission is not still active.
//!
//! Failure policy inside a tick is skip-and-warn: one bad schedule (bad
//! cron, unknown timezone, spawn error) never blocks the others. A spawn
//! failure leaves `last_fire_at` untouched so the next tick retries the
//! still-due minute.

use chrono::{DateTime, Utc};
use rusqlite::Connection;
use ulid::Ulid as UlidGen;

use runner_core::schedule::{minute_start, parse_cron, parse_zone, wall_minute};

use crate::{
    error::{Error, Result},
    model::{StandingSchedule, Timestamp},
    ops::standing,
    repo, AppCore,
};

fn new_id() -> String {
    UlidGen::new().to_string()
}

fn utc_now() -> Timestamp {
    Utc::now()
}

fn validate(cron_expr: &str, timezone: &str) -> Result<()> {
    parse_cron(cron_expr).map_err(Error::msg)?;
    parse_zone(timezone).map_err(Error::msg)?;
    Ok(())
}

/// Create or replace the standing crew's schedule. Rejects unknown crews,
/// bad cron expressions, and unknown timezones up front; the tick loop
/// re-validates defensively and skips what does not parse.
pub fn set(
    conn: &Connection,
    standing_id: &str,
    cron_expr: &str,
    timezone: &str,
    enabled: bool,
) -> Result<StandingSchedule> {
    if repo::standing::get(conn, standing_id)?.is_none() {
        return Err(Error::msg(format!(
            "standing crew not found: {standing_id}"
        )));
    }
    validate(cron_expr, timezone)?;
    let ts = utc_now();
    match repo::standing_schedule::get_by_standing(conn, standing_id)? {
        Some(existing) => {
            let row = repo::standing_schedule::StandingScheduleRow {
                cron_expr: cron_expr.to_string(),
                timezone: timezone.to_string(),
                enabled,
                updated_at: ts,
                ..repo::standing_schedule::StandingScheduleRow::from(&existing)
            };
            repo::standing_schedule::update(conn, &row)?;
            get(conn, standing_id)
        }
        None => {
            let id = new_id();
            repo::standing_schedule::insert(
                conn,
                &repo::standing_schedule::StandingScheduleRow {
                    id: id.clone(),
                    standing_id: standing_id.to_string(),
                    cron_expr: cron_expr.to_string(),
                    timezone: timezone.to_string(),
                    enabled,
                    last_fire_at: None,
                    last_spawn_mission_id: None,
                    created_at: ts,
                    updated_at: ts,
                },
            )?;
            get_by_id(conn, &id)
        }
    }
    .and_then(|schedule| {
        schedule.ok_or_else(|| Error::msg(format!("standing schedule missing: {standing_id}")))
    })
}

fn get(conn: &Connection, standing_id: &str) -> Result<Option<StandingSchedule>> {
    Ok(repo::standing_schedule::get_by_standing(conn, standing_id)?)
}

fn get_by_id(conn: &Connection, id: &str) -> Result<Option<StandingSchedule>> {
    let schedules = repo::standing_schedule::list(conn)?;
    Ok(schedules.into_iter().find(|s| s.id == id))
}

pub fn remove(conn: &Connection, standing_id: &str) -> Result<()> {
    if repo::standing::get(conn, standing_id)?.is_none() {
        return Err(Error::msg(format!(
            "standing crew not found: {standing_id}"
        )));
    }
    repo::standing_schedule::delete_by_standing(conn, standing_id)?;
    Ok(())
}

/// One scheduler pass at `now`. Returns the missions spawned. See the
/// module docs for skip-and-warn semantics.
pub fn tick_once(state: &AppCore, now: DateTime<Utc>) -> Result<Vec<TickFired>> {
    let schedules = {
        let conn = state.db.get()?;
        repo::standing_schedule::list_enabled(&conn)?
    };
    let mut fired = Vec::new();
    for schedule in schedules {
        match maybe_fire(state, &schedule, now) {
            Ok(Some(mission_id)) => fired.push(TickFired {
                standing_id: schedule.standing_id.clone(),
                mission_id,
            }),
            Ok(None) => {}
            Err(error) => {
                log::warn!(
                    "standing schedule {} skipped: {error}",
                    schedule.standing_id
                );
            }
        }
    }
    Ok(fired)
}

pub struct TickFired {
    pub standing_id: String,
    pub mission_id: String,
}

fn maybe_fire(
    state: &AppCore,
    schedule: &StandingSchedule,
    now: DateTime<Utc>,
) -> Result<Option<String>> {
    // spawn_if_idle does its own standing fetch + paused check + guard,
    // each on a released connection (holding one across spawn deadlocks
    // single-connection test pools). This function only decides *whether*
    // this minute is due.
    let zone = parse_zone(&schedule.timezone).map_err(Error::msg)?;
    let cron = parse_cron(&schedule.cron_expr).map_err(Error::msg)?;
    let wall = wall_minute(now, zone);
    if !cron.matches_minute(&wall) {
        return Ok(None);
    }
    let Some(slot) = minute_start(now, zone) else {
        // Ambiguous wall time (DST transition): skip, do not guess.
        return Ok(None);
    };
    if schedule.last_fire_at.is_some_and(|last| last >= slot) {
        return Ok(None);
    }
    // One shared guard for schedules and watches: hold while the previous
    // run is active (which also holds every later minute, since
    // last_fire_at stays behind on a hold).
    let Some(out) = standing::spawn_if_idle(
        state,
        &schedule.standing_id,
        schedule.last_spawn_mission_id.as_deref(),
        None,
    )?
    else {
        return Ok(None);
    };
    {
        let conn = state.db.get()?;
        let row = repo::standing_schedule::StandingScheduleRow::from(&StandingSchedule {
            last_fire_at: Some(slot),
            last_spawn_mission_id: Some(out.mission.id.clone()),
            updated_at: utc_now(),
            ..schedule.clone()
        });
        repo::standing_schedule::update(&conn, &row)?;
        repo::standing_history::record_fire(
            &conn,
            &schedule.standing_id,
            "schedule",
            &schedule.cron_expr,
            Some(&out.mission.id),
            now,
        )?;
    }
    Ok(Some(out.mission.id))
}

/// Background heartbeat. Started from daemon boot outside tests; ticks
/// every minute with the first tick a full interval after boot (no
/// start-up burst — catch-up is at most the single due minute anyway).
/// Each tick evaluates cron schedules and then command watches; both
/// share the spawn guard, so at most one trigger starts a mission for
/// the same crew per tick.
pub fn start(core: AppCore) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
        let now = Utc::now();
        match tick_once(&core, now) {
            Ok(fired) => {
                for fire in fired {
                    log::info!(
                        "standing schedule fired: {} -> mission {}",
                        fire.standing_id,
                        fire.mission_id
                    );
                }
            }
            Err(error) => log::warn!("standing scheduler tick failed: {error}"),
        }
        match crate::ops::standing_watch::tick_watches(&core, now) {
            Ok(fired) => {
                for fire in fired {
                    log::info!(
                        "standing watch fired: {} -> mission {}",
                        fire.standing_id,
                        fire.mission_id
                    );
                }
            }
            Err(error) => log::warn!("standing watch tick failed: {error}"),
        }
    });
}

// AppCore wrappers (mirroring standing_*).

pub fn standing_schedule_set(
    state: &AppCore,
    standing_id: &str,
    cron_expr: &str,
    timezone: &str,
    enabled: bool,
) -> Result<StandingSchedule> {
    let conn = state.db.get()?;
    set(&conn, standing_id, cron_expr, timezone, enabled)
}

pub fn standing_schedule_get(
    state: &AppCore,
    standing_id: &str,
) -> Result<Option<StandingSchedule>> {
    let conn = state.db.get()?;
    get(&conn, standing_id)
}

pub fn standing_schedule_list(state: &AppCore) -> Result<Vec<StandingSchedule>> {
    let conn = state.db.get()?;
    Ok(repo::standing_schedule::list(&conn)?)
}

pub fn standing_unschedule(state: &AppCore, standing_id: &str) -> Result<()> {
    let conn = state.db.get()?;
    remove(&conn, standing_id)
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

    fn seed_standing(conn: &mut Connection, crew_name: &str, name: &str) -> (String, String) {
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
        // Missions refuse to start slot-less.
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
        crate::ops::slot::create(conn, &crew_id, &role.id, "lead", None, None).unwrap();
        let standing = crate::ops::standing::create(
            conn,
            CreateStandingInput {
                name: name.into(),
                crew: crew_id.clone(),
                specialty: None,
                goal_template: Some("check".into()),
                action_limits: vec![],
            },
        )
        .unwrap();
        (crew_id, standing.id)
    }

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        DateTime::<Utc>::from_naive_utc_and_offset(
            chrono::NaiveDate::from_ymd_opt(y, mo, d)
                .unwrap()
                .and_hms_opt(h, mi, 0)
                .unwrap(),
            Utc,
        )
    }

    #[test]
    fn set_validates_and_upserts() {
        let (_dir, core) = state();
        let mut conn = core.db.get().unwrap();
        let (_, standing_id) = seed_standing(&mut conn, "ops", "nightly");
        // Unknown standing, bad cron, bad timezone all fail closed.
        assert!(set(&conn, "nope", "* * * * *", "UTC", true).is_err());
        assert!(set(&conn, &standing_id, "not a cron", "UTC", true).is_err());
        assert!(set(&conn, &standing_id, "* * * * *", "Mars/Olympus", true).is_err());
        let first = set(&conn, &standing_id, "*/15 * * * *", "UTC", true).unwrap();
        assert_eq!(first.cron_expr, "*/15 * * * *");
        assert!(first.enabled);
        // Second set replaces in place (same row, new expression).
        let second = set(&conn, &standing_id, "0 9 * * MON", "local", false).unwrap();
        assert_eq!(second.id, first.id);
        assert_eq!(second.cron_expr, "0 9 * * MON");
        assert!(!second.enabled);
        assert_eq!(repo::standing_schedule::list(&conn).unwrap().len(), 1);
    }

    #[test]
    fn remove_unschedules() {
        let (_dir, core) = state();
        let mut conn = core.db.get().unwrap();
        let (_, standing_id) = seed_standing(&mut conn, "ops", "nightly");
        set(&conn, &standing_id, "* * * * *", "UTC", true).unwrap();
        assert!(get(&conn, &standing_id).unwrap().is_some());
        remove(&conn, &standing_id).unwrap();
        assert!(get(&conn, &standing_id).unwrap().is_none());
        assert!(remove(&conn, "nope").is_err());
    }

    #[test]
    fn tick_fires_due_schedule_once_per_minute() {
        let (_dir, core) = state();
        let (_, standing_id) = {
            let mut conn = core.db.get().unwrap();
            seed_standing(&mut conn, "ops", "nightly")
        };
        {
            let conn = core.db.get().unwrap();
            set(&conn, &standing_id, "* * * * *", "UTC", true).unwrap();
        }
        let now = utc(2026, 11, 28, 3, 7);
        let fired = tick_once(&core, now).unwrap();
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].standing_id, standing_id);
        // Same minute: no double fire.
        assert!(tick_once(&core, now).unwrap().is_empty());
        // Recorded the slot and the spawned mission.
        let conn = core.db.get().unwrap();
        let sched = get(&conn, &standing_id).unwrap().unwrap();
        assert!(sched.last_fire_at.is_some());
        assert_eq!(
            sched.last_spawn_mission_id.as_deref(),
            Some(fired[0].mission_id.as_str())
        );
        // Spawned mission carries the goal template.
        let mission = repo::mission::get(&conn, &fired[0].mission_id)
            .unwrap()
            .unwrap();
        assert!(mission
            .goal_override
            .as_deref()
            .unwrap_or("")
            .contains("check"));
    }

    #[test]
    fn tick_skips_non_matching_minute_paused_crew_and_disabled_schedule() {
        let (_dir, core) = state();
        let (_, standing_id) = {
            let mut conn = core.db.get().unwrap();
            seed_standing(&mut conn, "ops", "nightly")
        };
        let now = utc(2026, 11, 28, 3, 7);
        // Feb 30th never matches any minute.
        {
            let conn = core.db.get().unwrap();
            set(&conn, &standing_id, "0 0 30 2 *", "UTC", true).unwrap();
        }
        assert!(tick_once(&core, now).unwrap().is_empty());
        // Paused standing never fires even on a matching minute.
        {
            let conn = core.db.get().unwrap();
            crate::ops::standing::update(
                &conn,
                &standing_id,
                crate::model::UpdateStandingInput {
                    paused: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
            set(&conn, &standing_id, "* * * * *", "UTC", true).unwrap();
        }
        assert!(tick_once(&core, now).unwrap().is_empty());
        // Disabled schedule never fires.
        {
            let conn = core.db.get().unwrap();
            crate::ops::standing::update(
                &conn,
                &standing_id,
                crate::model::UpdateStandingInput {
                    paused: Some(false),
                    ..Default::default()
                },
            )
            .unwrap();
            set(&conn, &standing_id, "* * * * *", "UTC", false).unwrap();
        }
        assert!(tick_once(&core, now).unwrap().is_empty());
    }

    #[test]
    fn tick_records_firing_history() {
        let (_dir, core) = state();
        let (_, standing_id) = {
            let mut conn = core.db.get().unwrap();
            seed_standing(&mut conn, "ops", "nightly")
        };
        {
            let conn = core.db.get().unwrap();
            set(&conn, &standing_id, "*/7 * * * *", "UTC", true).unwrap();
        }
        let fired = tick_once(&core, utc(2026, 11, 28, 3, 7)).unwrap();
        assert_eq!(fired.len(), 1);
        let history =
            crate::ops::standing_history::trigger_history(&core, &standing_id, 10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].trigger, "schedule");
        assert_eq!(history[0].detail, "*/7 * * * *");
        assert_eq!(
            history[0].mission_id.as_deref(),
            Some(fired[0].mission_id.as_str())
        );
        // A held tick (same minute, no spawn) records nothing new.
        assert!(tick_once(&core, utc(2026, 11, 28, 3, 7))
            .unwrap()
            .is_empty());
        let history =
            crate::ops::standing_history::trigger_history(&core, &standing_id, 10).unwrap();
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn tick_holds_while_previous_mission_active_and_refires_after_delete() {
        let (_dir, core) = state();
        let (_, standing_id) = {
            let mut conn = core.db.get().unwrap();
            seed_standing(&mut conn, "ops", "nightly")
        };
        {
            let conn = core.db.get().unwrap();
            set(&conn, &standing_id, "* * * * *", "UTC", true).unwrap();
        }
        let first = utc(2026, 11, 28, 3, 7);
        let fired = tick_once(&core, first).unwrap();
        assert_eq!(fired.len(), 1, "first tick spawns");
        // A later minute with the previous mission still recorded: hold.
        let later = first + chrono::Duration::minutes(2);
        // Instant test sessions exit at once, so the fresh mission reads
        // Ended. Empty its sessions: with no members left, the phase
        // derivation reads Working — a genuinely still-open mission.
        {
            let conn = core.db.get().unwrap();
            conn.execute(
                "DELETE FROM sessions WHERE mission_id = ?1",
                rusqlite::params![fired[0].mission_id],
            )
            .unwrap();
        }
        let held = tick_once(&core, later).unwrap();
        assert!(held.is_empty(), "active previous run holds the tick");
        // Delete the mission itself: the guard goes vacuous — refire.
        {
            let conn = core.db.get().unwrap();
            conn.execute(
                "DELETE FROM missions WHERE id = ?1",
                rusqlite::params![fired[0].mission_id],
            )
            .unwrap();
        }
        let refired = tick_once(&core, later + chrono::Duration::minutes(2)).unwrap();
        assert_eq!(refired.len(), 1, "deleted mission releases the guard");
    }
}
