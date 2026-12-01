// Standing-crew watches (KIRO-02 slice 2): poll a command, spawn on change.
//
// Evaluated by the same 60-second scheduler thread as cron schedules
// (see `start` in `standing_schedule`). Each tick runs every enabled
// watch's command through the system shell with combined output capped
// and a kill-on-timeout guard, then fires when the run is "interesting":
// a nonzero exit, or — with `trigger = "match"` — output matching the
// stored regex. Timeouts, spawn failures, and unreadable missions never
// fire; they skip with a warning, same fail-safe posture as the cron
// ticks. A fire spawns via the shared pile-up guard and appends the
// command output to the new mission's goal.

use std::process::{Command, Stdio};
use std::time::Duration;

use chrono::Utc;
use rusqlite::Connection;
use ulid::Ulid as UlidGen;

use crate::{
    error::{Error, Result},
    model::{StandingWatch, Timestamp},
    repo, AppCore,
};

/// How long a watch command may run before it is killed and skipped.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// Combined stdout+stderr kept per run; the rest is cut with a marker.
pub const MAX_OUTPUT_BYTES: usize = 64 * 1024;

fn new_id() -> String {
    UlidGen::new().to_string()
}

fn now() -> Timestamp {
    Utc::now()
}

pub const TRIGGER_NONZERO: &str = "nonzero";
pub const TRIGGER_MATCH: &str = "match";

fn normalize_command(command: &str) -> Result<String> {
    let trimmed = command.trim().to_string();
    if trimmed.is_empty() {
        return Err(Error::msg("watch command must not be empty"));
    }
    Ok(trimmed)
}

fn normalize_trigger(trigger: &str, pattern: Option<&str>) -> Result<(String, Option<String>)> {
    match trigger {
        TRIGGER_NONZERO => {
            if pattern.is_some() {
                return Err(Error::msg("a nonzero watch takes no pattern"));
            }
            Ok((TRIGGER_NONZERO.to_string(), None))
        }
        TRIGGER_MATCH => {
            let pattern = pattern
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .ok_or_else(|| Error::msg("a match watch needs a pattern"))?;
            regex::Regex::new(pattern)
                .map_err(|error| Error::msg(format!("bad watch pattern: {error}")))?;
            Ok((TRIGGER_MATCH.to_string(), Some(pattern.to_string())))
        }
        other => Err(Error::msg(format!(
            "unknown watch trigger {other:?}: want \"nonzero\" or \"match\""
        ))),
    }
}

pub fn set(
    conn: &Connection,
    standing_id: &str,
    command: &str,
    cwd: Option<&str>,
    trigger: &str,
    pattern: Option<&str>,
    enabled: bool,
) -> Result<StandingWatch> {
    if repo::standing::get(conn, standing_id)?.is_none() {
        return Err(Error::msg(format!(
            "standing crew not found: {standing_id}"
        )));
    }
    let command = normalize_command(command)?;
    let (trigger, pattern) = normalize_trigger(trigger, pattern)?;
    let cwd = cwd
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_string);
    if let Some(dir) = cwd.as_deref() {
        if !std::path::Path::new(dir).is_dir() {
            return Err(Error::msg(format!("watch cwd is not a directory: {dir}")));
        }
    }
    let ts = now();
    match repo::standing_watch::get_by_standing(conn, standing_id)? {
        Some(existing) => {
            let row = repo::standing_watch::StandingWatchRow {
                command,
                cwd,
                trigger,
                pattern,
                enabled,
                updated_at: ts,
                ..repo::standing_watch::StandingWatchRow::from(&existing)
            };
            repo::standing_watch::update(conn, &row)?;
            repo::standing_watch::get_by_standing(conn, standing_id)?
                .ok_or_else(|| Error::msg(format!("standing watch missing: {standing_id}")))
        }
        None => {
            let id = new_id();
            repo::standing_watch::insert(
                conn,
                &repo::standing_watch::StandingWatchRow {
                    id: id.clone(),
                    standing_id: standing_id.to_string(),
                    command,
                    cwd,
                    trigger,
                    pattern,
                    enabled,
                    last_fire_at: None,
                    last_spawn_mission_id: None,
                    created_at: ts,
                    updated_at: ts,
                },
            )?;
            repo::standing_watch::get_by_standing(conn, standing_id)?
                .ok_or_else(|| Error::msg(format!("standing watch missing: {standing_id}")))
        }
    }
}

pub fn get(conn: &Connection, standing_id: &str) -> Result<Option<StandingWatch>> {
    Ok(repo::standing_watch::get_by_standing(conn, standing_id)?)
}

pub fn remove(conn: &Connection, standing_id: &str) -> Result<()> {
    if repo::standing::get(conn, standing_id)?.is_none() {
        return Err(Error::msg(format!(
            "standing crew not found: {standing_id}"
        )));
    }
    repo::standing_watch::delete_by_standing(conn, standing_id)?;
    Ok(())
}

/// One finished check run.
pub struct CheckRun {
    /// None when the process never produced an exit: killed on timeout,
    /// died by signal, or failed to spawn (see `timed_out` / `spawn_error`).
    pub exit_code: Option<i32>,
    pub output: String,
    pub timed_out: bool,
    pub spawn_error: Option<String>,
}

/// Run `command` through the system shell with combined output capped.
/// Never blocks longer than `timeout`: on expiry the child is killed,
/// reaped, and the run reports `timed_out`.
///
/// A drainer thread consumes both pipes while the main thread polls, so
/// a chatty command cannot deadlock on a full pipe buffer — the timeout
/// stays reachable no matter how much the child writes.
pub fn run_check(command: &str, cwd: Option<&str>, timeout: Duration) -> CheckRun {
    use std::io::Read as _;

    let mut cmd = shell_command(command);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(error) => {
            return CheckRun {
                exit_code: None,
                output: String::new(),
                timed_out: false,
                spawn_error: Some(error.to_string()),
            }
        }
    };
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let mut err = Vec::new();
        if let Some(mut pipe) = out_pipe.take() {
            let _ = pipe.read_to_end(&mut out);
        }
        if let Some(mut pipe) = err_pipe.take() {
            let _ = pipe.read_to_end(&mut err);
        }
        let _ = sender.send((out, err));
    });
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_status)) => {
                let (out, err) = receiver.recv().unwrap_or_default();
                return finish_run(_status.code(), out, err, false, None);
            }
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                // Best effort: the drainer saw EOF when the kill landed;
                // take whatever it captured without blocking.
                let (out, err) = receiver
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap_or_default();
                return finish_run(None, out, err, true, None);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(error) => {
                return CheckRun {
                    exit_code: None,
                    output: String::new(),
                    timed_out: false,
                    spawn_error: Some(error.to_string()),
                }
            }
        }
    }
}

fn finish_run(
    exit_code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    timed_out: bool,
    spawn_error: Option<String>,
) -> CheckRun {
    let mut combined = stdout;
    combined.extend_from_slice(&stderr);
    let truncated = combined.len() > MAX_OUTPUT_BYTES;
    combined.truncate(MAX_OUTPUT_BYTES);
    let mut text = String::from_utf8_lossy(&combined).into_owned();
    if truncated {
        text.push_str("\n...[output truncated]");
    }
    CheckRun {
        exit_code,
        output: text,
        timed_out,
        spawn_error,
    }
}

#[cfg(not(windows))]
fn shell_command(command: &str) -> Command {
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(command);
    cmd
}

#[cfg(windows)]
fn shell_command(command: &str) -> Command {
    let mut cmd = Command::new("cmd");
    cmd.arg("/C").arg(command);
    cmd
}

/// A finished check is interesting when the trigger says so. Timeouts and
/// spawn failures are never interesting — see the module docs.
fn is_interesting(watch: &StandingWatch, run: &CheckRun) -> bool {
    if run.timed_out || run.spawn_error.is_some() {
        return false;
    }
    match watch.trigger.as_str() {
        TRIGGER_MATCH => {
            let Some(pattern) = watch.pattern.as_deref() else {
                return false;
            };
            match regex::Regex::new(pattern) {
                // Shell output virtually always ends with a newline; match
                // against the trimmed tail so an end-anchored pattern like
                // `nominal$` fires on `echo all-systems-nominal`.
                Ok(re) => re.is_match(run.output.trim_end()),
                Err(_) => false,
            }
        }
        _ => run.exit_code != Some(0),
    }
}

pub struct WatchFired {
    pub standing_id: String,
    pub mission_id: String,
}

/// Evaluate every enabled watch once. A watch whose crew is paused, whose
/// command run is uninteresting, or whose previous mission is still active
/// is skipped (warned where the skip signals a problem, silent otherwise).
pub fn tick_watches(state: &AppCore, now: chrono::DateTime<Utc>) -> Result<Vec<WatchFired>> {
    let watches = {
        let conn = state.db.get()?;
        repo::standing_watch::list_enabled(&conn)?
    };
    let mut fired = Vec::new();
    for watch in watches {
        match maybe_fire_watch(state, &watch, now) {
            Ok(Some(mission_id)) => fired.push(WatchFired {
                standing_id: watch.standing_id.clone(),
                mission_id,
            }),
            Ok(None) => {}
            Err(error) => {
                log::warn!("standing watch {} skipped: {error}", watch.standing_id);
            }
        }
    }
    Ok(fired)
}

fn maybe_fire_watch(
    state: &AppCore,
    watch: &StandingWatch,
    now: chrono::DateTime<Utc>,
) -> Result<Option<String>> {
    let run = run_check(&watch.command, watch.cwd.as_deref(), CHECK_TIMEOUT);
    if let Some(error) = &run.spawn_error {
        log::warn!(
            "standing watch {}: command failed to start: {error}",
            watch.standing_id
        );
        return Ok(None);
    }
    if run.timed_out {
        log::warn!(
            "standing watch {}: command timed out, skipping",
            watch.standing_id
        );
        return Ok(None);
    }
    if !is_interesting(watch, &run) {
        return Ok(None);
    }
    let context = format!(
        "[watch: {} exited {}]\n{}",
        watch.command,
        run.exit_code
            .map_or_else(|| "signal".to_string(), |code| code.to_string()),
        run.output
    );
    let Some(out) = crate::ops::standing::spawn_if_idle(
        state,
        &watch.standing_id,
        watch.last_spawn_mission_id.as_deref(),
        Some(context),
    )?
    else {
        return Ok(None);
    };
    {
        let conn = state.db.get()?;
        let row = repo::standing_watch::StandingWatchRow::from(&StandingWatch {
            last_fire_at: Some(now),
            last_spawn_mission_id: Some(out.mission.id.clone()),
            updated_at: now,
            ..watch.clone()
        });
        repo::standing_watch::update(&conn, &row)?;
        repo::standing_history::record_fire(
            &conn,
            &watch.standing_id,
            "watch",
            &watch.command,
            Some(&out.mission.id),
            now,
        )?;
    }
    Ok(Some(out.mission.id))
}

// AppCore wrappers (mirroring standing_schedule_*).

pub fn standing_watch_set(
    state: &AppCore,
    standing_id: &str,
    command: &str,
    cwd: Option<String>,
    trigger: &str,
    pattern: Option<String>,
    enabled: bool,
) -> Result<StandingWatch> {
    let conn = state.db.get()?;
    set(
        &conn,
        standing_id,
        command,
        cwd.as_deref(),
        trigger,
        pattern.as_deref(),
        enabled,
    )
}

pub fn standing_watch_get(state: &AppCore, standing_id: &str) -> Result<Option<StandingWatch>> {
    let conn = state.db.get()?;
    Ok(repo::standing_watch::get_by_standing(&conn, standing_id)?)
}

pub fn standing_watch_list(state: &AppCore) -> Result<Vec<StandingWatch>> {
    let conn = state.db.get()?;
    Ok(repo::standing_watch::list(&conn)?)
}

pub fn standing_unwatch(state: &AppCore, standing_id: &str) -> Result<()> {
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

    fn seed_standing(conn: &mut Connection, crew_name: &str, name: &str) -> String {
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
    fn set_validates_everything() {
        let (_dir, core) = state();
        let mut conn = core.db.get().unwrap();
        let standing_id = seed_standing(&mut conn, "ops", "nightly");
        assert!(set(&conn, "nope", "true", None, "nonzero", None, true).is_err());
        assert!(set(&conn, &standing_id, "  ", None, "nonzero", None, true).is_err());
        assert!(set(&conn, &standing_id, "true", None, "sometimes", None, true).is_err());
        assert!(set(&conn, &standing_id, "true", None, "match", None, true).is_err());
        assert!(set(&conn, &standing_id, "true", None, "match", Some("("), true).is_err());
        assert!(set(
            &conn,
            &standing_id,
            "true",
            None,
            "nonzero",
            Some("x"),
            true
        )
        .is_err());
        assert!(set(
            &conn,
            &standing_id,
            "true",
            Some("/no/such/dir"),
            "nonzero",
            None,
            true
        )
        .is_err());
        let watch = set(&conn, &standing_id, "true", None, "match", Some("ok"), true).unwrap();
        assert_eq!(watch.trigger, "match");
        assert!(watch.enabled);
        // Second set replaces in place.
        let again = set(&conn, &standing_id, "false", None, "nonzero", None, false).unwrap();
        assert_eq!(again.id, watch.id);
        assert!(!again.enabled);
        assert!(remove(&conn, &standing_id).is_ok());
        assert!(get(&conn, &standing_id).unwrap().is_none());
        assert!(remove(&conn, "nope").is_err());
    }

    #[test]
    fn run_check_captures_output_and_status() {
        let run = run_check("echo hello-watch", None, Duration::from_secs(10));
        assert!(!run.timed_out);
        assert!(run.spawn_error.is_none());
        assert_eq!(run.exit_code, Some(0));
        assert!(run.output.contains("hello-watch"), "got: {:?}", run.output);
    }

    #[test]
    fn run_check_reports_spawn_failures() {
        let run = run_check("true", Some("/no/such/dir"), Duration::from_secs(10));
        assert!(run.spawn_error.is_some());
        assert!(!run.timed_out);
    }

    #[test]
    fn run_check_kills_on_timeout() {
        #[cfg(windows)]
        let slow = "timeout /t 5 /nobreak > NUL";
        #[cfg(not(windows))]
        let slow = "sleep 5";
        let run = run_check(slow, None, Duration::from_secs(1));
        assert!(run.timed_out, "slow command must time out");
        assert_eq!(run.exit_code, None);
    }

    #[test]
    fn tick_fires_on_nonzero_and_stays_quiet_on_zero() {
        let (_dir, core) = state();
        let standing_id = {
            let mut conn = core.db.get().unwrap();
            seed_standing(&mut conn, "ops", "nightly")
        };
        {
            let conn = core.db.get().unwrap();
            set(&conn, &standing_id, "exit 3", None, "nonzero", None, true).unwrap();
        }
        let fired = tick_watches(&core, Utc::now()).unwrap();
        assert_eq!(fired.len(), 1);
        // The new mission carries the trigger output in its goal.
        std::thread::sleep(std::time::Duration::from_secs(35));
        // Scope the connection: the in-memory test pool holds exactly one,
        // so it must be back before the next `get` below.
        {
            let conn = core.db.get().unwrap();
            let mission = repo::mission::get(&conn, &fired[0].mission_id)
                .unwrap()
                .unwrap();
            assert!(mission
                .goal_override
                .as_deref()
                .unwrap_or("")
                .contains("[watch:"));
        }
        // A zero exit is uninteresting: no second mission.
        {
            let conn = core.db.get().unwrap();
            set(&conn, &standing_id, "exit 0", None, "nonzero", None, true).unwrap();
        }
        // Delete the spawned mission so the guard vacates, then tick: the
        // zero-exit check must still not fire.
        {
            let conn = core.db.get().unwrap();
            conn.execute(
                "DELETE FROM missions WHERE id = ?1",
                rusqlite::params![fired[0].mission_id],
            )
            .unwrap();
        }
        assert!(tick_watches(&core, Utc::now()).unwrap().is_empty());
    }

    #[test]
    fn tick_matches_output_for_match_triggers() {
        let (_dir, core) = state();
        let standing_id = {
            let mut conn = core.db.get().unwrap();
            seed_standing(&mut conn, "ops", "nightly")
        };
        {
            let conn = core.db.get().unwrap();
            set(
                &conn,
                &standing_id,
                "echo all-systems-nominal",
                None,
                "match",
                Some("nominal$"),
                true,
            )
            .unwrap();
        }
        let fired = tick_watches(&core, Utc::now()).unwrap();
        assert_eq!(fired.len(), 1, "matching output fires");
        {
            let conn = core.db.get().unwrap();
            conn.execute(
                "DELETE FROM missions WHERE id = ?1",
                rusqlite::params![fired[0].mission_id],
            )
            .unwrap();
            set(
                &conn,
                &standing_id,
                "echo all-systems-nominal",
                None,
                "match",
                Some("^broken"),
                true,
            )
            .unwrap();
        }
        assert!(
            tick_watches(&core, Utc::now()).unwrap().is_empty(),
            "non-matching output stays quiet"
        );
    }

    #[test]
    fn tick_records_watch_firing_history() {
        let (_dir, core) = state();
        let standing_id = {
            let mut conn = core.db.get().unwrap();
            seed_standing(&mut conn, "ops", "nightly")
        };
        {
            let conn = core.db.get().unwrap();
            set(&conn, &standing_id, "exit 3", None, "nonzero", None, true).unwrap();
        }
        let fired = tick_watches(&core, Utc::now()).unwrap();
        assert_eq!(fired.len(), 1);
        let history =
            crate::ops::standing_history::trigger_history(&core, &standing_id, 10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].trigger, "watch");
        assert_eq!(history[0].detail, "exit 3");
        assert_eq!(
            history[0].mission_id.as_deref(),
            Some(fired[0].mission_id.as_str())
        );
    }

    #[test]
    fn tick_holds_while_previous_mission_active() {
        let (_dir, core) = state();
        let standing_id = {
            let mut conn = core.db.get().unwrap();
            seed_standing(&mut conn, "ops", "nightly")
        };
        {
            let conn = core.db.get().unwrap();
            set(&conn, &standing_id, "exit 3", None, "nonzero", None, true).unwrap();
        }
        let fired = tick_watches(&core, Utc::now()).unwrap();
        assert_eq!(fired.len(), 1);
        // Empty the mission's sessions so it reads Working (fresh test
        // sessions exit instantly and would read Ended).
        {
            let conn = core.db.get().unwrap();
            conn.execute(
                "DELETE FROM sessions WHERE mission_id = ?1",
                rusqlite::params![fired[0].mission_id],
            )
            .unwrap();
        }
        assert!(
            tick_watches(&core, Utc::now()).unwrap().is_empty(),
            "active run holds the tick"
        );
        {
            let conn = core.db.get().unwrap();
            conn.execute(
                "DELETE FROM missions WHERE id = ?1",
                rusqlite::params![fired[0].mission_id],
            )
            .unwrap();
        }
        let refired = tick_watches(&core, Utc::now()).unwrap();
        assert_eq!(refired.len(), 1, "deleted mission releases the guard");
    }
}
