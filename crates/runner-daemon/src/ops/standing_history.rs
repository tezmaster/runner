// Standing-crew trigger firing history (KIRO-02 slice 3): read side.
// Writes happen in the schedule/watch tick paths via
// `repo::standing_history::record_fire`; this module is the AppCore
// wrapper behind the `standing_trigger_history` API call.

use crate::{error::Result, model::StandingTriggerFire, repo, AppCore};

/// Rows `standing show` attaches per crew.
pub const SHOW_LIMIT: i64 = 10;

pub fn trigger_history(
    state: &AppCore,
    standing_id: &str,
    limit: i64,
) -> Result<Vec<StandingTriggerFire>> {
    let conn = state.db.get()?;
    if repo::standing::get(&conn, standing_id)?.is_none() {
        return Err(crate::error::Error::msg(format!(
            "standing crew not found: {standing_id}"
        )));
    }
    Ok(repo::standing_history::list_recent(
        &conn,
        standing_id,
        limit,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CreateStandingInput;
    use chrono::Utc;

    fn state() -> (tempfile::TempDir, AppCore) {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::test_support::test_core_in(dir.path().to_owned());
        (dir, core)
    }

    fn seed_standing(conn: &mut rusqlite::Connection, crew_name: &str, name: &str) -> String {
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
    fn record_and_list_roundtrip_newest_first() {
        let (_dir, core) = state();
        let standing_id = {
            let mut conn = core.db.get().unwrap();
            seed_standing(&mut conn, "ops", "nightly")
        };
        let base = Utc::now();
        {
            let conn = core.db.get().unwrap();
            for (i, (trigger, detail)) in [
                ("schedule", "* * * * *"),
                ("watch", "exit 3"),
                ("watch", "echo ok"),
            ]
            .iter()
            .enumerate()
            {
                // No mission link here (FK-checked): the tick tests below
                // attest real mission ids.
                repo::standing_history::record_fire(
                    &conn,
                    &standing_id,
                    trigger,
                    detail,
                    None,
                    base + chrono::Duration::seconds(i as i64),
                )
                .unwrap();
            }
        }
        let fires = trigger_history(&core, &standing_id, 10).unwrap();
        assert_eq!(fires.len(), 3);
        assert_eq!(fires[0].detail, "echo ok");
        assert_eq!(fires[0].trigger, "watch");
        assert!(fires[0].mission_id.is_none());
        assert_eq!(fires[2].detail, "* * * * *");
        // Unknown crews read empty; the read wrapper refuses them loudly.
        assert!(
            repo::standing_history::list_recent(&core.db.get().unwrap(), "nope", 10)
                .unwrap()
                .is_empty()
        );
        assert!(trigger_history(&core, "nope", 10).is_err());
    }

    #[test]
    fn prune_keeps_newest_fifty_and_limit_clamps() {
        let (_dir, core) = state();
        let standing_id = {
            let mut conn = core.db.get().unwrap();
            seed_standing(&mut conn, "ops", "nightly")
        };
        let base = Utc::now();
        {
            let conn = core.db.get().unwrap();
            for i in 0..55 {
                repo::standing_history::record_fire(
                    &conn,
                    &standing_id,
                    "schedule",
                    &format!("{i} * * * *"),
                    None,
                    base + chrono::Duration::seconds(i),
                )
                .unwrap();
            }
        }
        let fires = trigger_history(&core, &standing_id, 1000).unwrap();
        assert_eq!(fires.len(), 50, "pruned to the cap");
        assert_eq!(fires[0].detail, "54 * * * *", "newest survives");
        assert_eq!(fires[49].detail, "5 * * * *", "oldest five pruned");
        assert_eq!(trigger_history(&core, &standing_id, 0).unwrap().len(), 1);
    }
}
