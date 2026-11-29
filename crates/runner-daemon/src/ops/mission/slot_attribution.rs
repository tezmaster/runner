//! Per-slot attribution of metered usage (CR-025, task-b).
//!
//! A runtime's own logs say what each agent session used: a `TokenScan` holds
//! totals per session key plus one row per model call. This module attributes
//! those calls to the mission slot that caused them — a coder/reviewer loop's
//! cost lands on the slot whose session made the call, never lumped on the
//! mission — and reconciles the call-derived mission total against the usage
//! source. The mission total is always the sum of its handles, never a
//! separately computed number.
//!
//! The per-handle sums are shaped to fill the `usage_reported` payload's token
//! keys (`input_tokens`, `output_tokens`, `cached_tokens`, `reasoning_tokens`)
//! when the CR-024 feed later consumes them. Task-a owns the event schema and
//! emission, so this module emits nothing and adds no feed signals here.
//!
//! Session key to handle: the map is built from the `sessions` table
//! (`agent_session_key` + `slot_id`). A handle that is removed and re-added
//! takes a fresh handle, so within one run a session key belongs to exactly
//! one slot and a slot id to exactly one handle — the map stays unambiguous.
//! If that rule ever breaks (a key reused across slots), calls would attribute
//! to the wrong handle silently; that would be a growth ask, not something to
//! absorb here.

use std::collections::BTreeMap;

use rusqlite::Connection;

use crate::error::Result;
use crate::runtimes::{CallRecord, TokenScan, TokenSums};

/// How far the call-derived mission total may drift from the usage source, per
/// token field. The totals read and the call rows read are two reads of an
/// append-only log, so a call landing between them appears on one side only —
/// the tolerance absorbs a handful of such late-arriving rows, and a bigger
/// gap fails loudly instead of passing silently.
pub const RECONCILE_TOLERANCE_TOKENS: i64 = 5_000;

/// One slot's attributed usage: its sessions' calls summed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlotAttribution {
    pub handle: String,
    pub tokens: TokenSums,
    pub calls: u64,
}

/// A whole scan attributed: per-handle parts plus the reconciled mission total.
#[derive(Debug, Clone, Default)]
pub struct ScanAttribution {
    /// One entry per handle that received at least one call, sorted by handle.
    pub slots: Vec<SlotAttribution>,
    /// The sum of the handles, never a separately computed number.
    pub total: TokenSums,
    /// The usage source's total over the mission's keys (`by_session`).
    pub source_total: TokenSums,
    /// Calls whose session key is not one of the mission's: skipped, counted.
    pub unkeyed_calls: u64,
    /// Whether `total` matches `source_total` within the stated tolerance.
    pub reconciled: bool,
}

/// Session key to slot for a mission's sessions on one runtime. Sessions
/// without a key or without a slot are left out: there is nothing to attribute
/// their calls to. Read-only: no schema change, no writes.
pub fn slot_key_map(
    conn: &Connection,
    mission_id: &str,
    runtime: &str,
) -> Result<BTreeMap<String, String>> {
    let mut stmt = conn.prepare(
        "SELECT agent_session_key, slot_id FROM sessions
         WHERE mission_id = ?1 AND agent_runtime = ?2
           AND agent_session_key IS NOT NULL AND slot_id IS NOT NULL",
    )?;
    let rows = stmt.query_map(rusqlite::params![mission_id, runtime], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut map = BTreeMap::new();
    for row in rows {
        let (key, slot) = row?;
        map.insert(key, slot);
    }
    Ok(map)
}

/// Sum calls per handle. A call whose session key is not in the map belongs to
/// no slot of this mission: it is skipped and counted, never lumped in.
fn attribute_calls(
    calls: &[CallRecord],
    key_to_handle: &BTreeMap<String, String>,
) -> (BTreeMap<String, (TokenSums, u64)>, u64) {
    let mut per_handle: BTreeMap<String, (TokenSums, u64)> = BTreeMap::new();
    let mut unkeyed = 0;
    for call in calls {
        match key_to_handle.get(&call.session_key) {
            Some(handle) => {
                let entry = per_handle.entry(handle.clone()).or_default();
                entry.0.add(&call.tokens);
                entry.1 += 1;
            }
            None => unkeyed += 1,
        }
    }
    (per_handle, unkeyed)
}

/// Whether two totals agree within `RECONCILE_TOLERANCE_TOKENS` on every field.
pub fn within_tolerance(attributed: &TokenSums, source: &TokenSums) -> bool {
    for (a, s) in [
        (attributed.input, source.input),
        (attributed.output, source.output),
        (attributed.cached, source.cached),
        (attributed.reasoning, source.reasoning),
    ] {
        if (a - s).abs() > RECONCILE_TOLERANCE_TOKENS {
            return false;
        }
    }
    true
}

/// Attribute one runtime's scan: `scan.calls` summed per handle, the mission
/// total as the sum of the handles, reconciled against `scan.by_session` over
/// the mission's keys.
pub fn attribute_scan(
    scan: &TokenScan,
    key_to_handle: &BTreeMap<String, String>,
) -> ScanAttribution {
    let (per_handle, unkeyed_calls) = attribute_calls(&scan.calls, key_to_handle);
    let mut slots = Vec::with_capacity(per_handle.len());
    let mut total = TokenSums::default();
    for (handle, (tokens, calls)) in &per_handle {
        total.add(tokens);
        slots.push(SlotAttribution {
            handle: handle.clone(),
            tokens: *tokens,
            calls: *calls,
        });
    }
    let mut source_total = TokenSums::default();
    for (key, sums) in &scan.by_session {
        if key_to_handle.contains_key(key) {
            source_total.add(sums);
        }
    }
    let reconciled = within_tolerance(&total, &source_total);
    ScanAttribution {
        slots,
        total,
        source_total,
        unkeyed_calls,
        reconciled,
    }
}

/// Attribute one runtime of one mission straight from the database: build the
/// key map from the sessions table, then attribute the scan against it.
pub fn attribute_mission_runtime(
    conn: &Connection,
    mission_id: &str,
    runtime: &str,
    scan: &TokenScan,
) -> Result<ScanAttribution> {
    let key_to_handle = slot_key_map(conn, mission_id, runtime)?;
    Ok(attribute_scan(scan, &key_to_handle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SessionStatus;
    use crate::ops::mission::{start, MissionStart};
    use crate::ops::project::ProjectScope;
    use crate::test_support::{insert_session_row, test_core_in, test_session_row};

    struct Fixture {
        _dir: tempfile::TempDir,
        core: crate::AppCore,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let core = test_core_in(dir.path().to_path_buf());
        Fixture { _dir: dir, core }
    }

    impl Fixture {
        fn mission(&self) -> String {
            start(
                &mut self.core.db.get().unwrap(),
                &self.core.app_data_dir,
                MissionStart {
                    crew_id: None,
                    scope: ProjectScope::Root,
                    title: "Attribution".into(),
                    goal_override: None,
                    cwd: Some("/tmp".into()),
                    worktree: None,
                    started_by_session_id: None,
                    no_report: false,
                },
            )
            .unwrap()
            .mission
            .id
        }

        /// A mission session with its own key and its own slot. The shared
        /// helper pins one slot id for every session, so the slot is set
        /// per session here — otherwise every call lands in one slot.
        fn slotted_session(
            &self,
            id: &str,
            mission: &str,
            runtime: &str,
            key: &str,
            slot: &str,
        ) {
            let mut row = test_session_row(id, SessionStatus::Running);
            row.agent_runtime = Some(runtime.into());
            row.mission_id = Some(mission.to_owned());
            row.slot_id = Some(slot.into());
            row.agent_session_key = Some(key.into());
            insert_session_row(&self.core.db.get().unwrap(), &row).unwrap();
        }
    }

    fn sums(input: i64, output: i64, cached: i64, reasoning: i64) -> TokenSums {
        TokenSums {
            input,
            output,
            cached,
            reasoning,
        }
    }

    fn call(id: &str, key: &str, at_us: i64, tokens: TokenSums) -> CallRecord {
        CallRecord {
            usage_id: id.to_owned(),
            session_key: key.to_owned(),
            at_us,
            tokens,
        }
    }

    #[test]
    fn loop_cost_splits_by_slot_not_lumped_on_mission() {
        let f = fixture();
        let m = f.mission();
        f.slotted_session("s-coder", &m, "muse", "key-coder", "coder");
        f.slotted_session("s-reviewer", &m, "muse", "key-reviewer", "reviewer");
        // Interleaved coder/reviewer loop, all four token fields exercised.
        let scan = TokenScan {
            by_session: BTreeMap::from([
                ("key-coder".to_owned(), sums(650, 130, 200, 40)),
                ("key-reviewer".to_owned(), sums(450, 70, 100, 10)),
            ]),
            calls: vec![
                call("u1", "key-coder", 1, sums(400, 100, 200, 40)),
                call("u2", "key-reviewer", 2, sums(300, 50, 100, 10)),
                call("u3", "key-coder", 3, sums(250, 30, 0, 0)),
                call("u4", "key-reviewer", 4, sums(150, 20, 0, 0)),
            ],
        };
        let conn = f.core.db.get().unwrap();
        let out = attribute_mission_runtime(&conn, &m, "muse", &scan).unwrap();
        assert_eq!(out.unkeyed_calls, 0);
        assert_eq!(out.slots.len(), 2, "one entry per handle: {out:?}");
        let coder = out.slots.iter().find(|s| s.handle == "coder").unwrap();
        let reviewer = out.slots.iter().find(|s| s.handle == "reviewer").unwrap();
        assert_eq!(coder.tokens, sums(650, 130, 200, 40));
        assert_eq!(coder.calls, 2);
        assert_eq!(reviewer.tokens, sums(450, 70, 100, 10));
        assert_eq!(reviewer.calls, 2);
        // The mission total is the sum of the handles, component by component.
        let mut parts = TokenSums::default();
        parts.add(&coder.tokens);
        parts.add(&reviewer.tokens);
        assert_eq!(out.total, parts);
        assert_eq!(out.total, sums(1100, 200, 300, 50));
        // Split, not lumped: neither handle owns the whole mission total.
        assert!(coder.tokens != out.total && reviewer.tokens != out.total);
        assert!(out.reconciled, "same scan both sides: {out:?}");
    }

    #[test]
    fn attributed_totals_reconcile_within_the_stated_tolerance() {
        // A late-arriving log line (1_200 input tokens) lands in the totals
        // read but not yet in the call rows: inside the 5_000-token tolerance.
        let attributed = sums(1_000, 200, 100, 10);
        let source = sums(2_200, 250, 120, 12);
        assert!(
            within_tolerance(&attributed, &source),
            "a handful of late rows must still reconcile"
        );
        // A real gap fails loudly instead of passing silently.
        let far = sums(60_000, 200, 100, 10);
        assert!(
            !within_tolerance(&attributed, &far),
            "a 59_000-token gap is beyond the stated 5_000 tolerance"
        );
        // End to end: the attributed total reconciles against the usage
        // source read over the same keys.
        let f = fixture();
        let m = f.mission();
        f.slotted_session("s-coder", &m, "muse", "key-coder", "coder");
        let scan = TokenScan {
            by_session: BTreeMap::from([
                ("key-coder".to_owned(), sums(2_200, 250, 120, 12)),
                // Another mission's session: not our keys, not our total.
                ("key-other".to_owned(), sums(99_999, 99, 99, 99)),
            ]),
            calls: vec![call("u1", "key-coder", 1, attributed)],
        };
        let conn = f.core.db.get().unwrap();
        let out = attribute_mission_runtime(&conn, &m, "muse", &scan).unwrap();
        assert_eq!(out.source_total, source, "only the mission's keys count");
        assert!(out.reconciled, "{out:?}");
    }

    #[test]
    fn calls_with_unknown_session_keys_are_skipped_and_counted() {
        let f = fixture();
        let m = f.mission();
        f.slotted_session("s-coder", &m, "muse", "key-coder", "coder");
        let scan = TokenScan {
            by_session: BTreeMap::from([("key-coder".to_owned(), sums(100, 10, 0, 0))]),
            calls: vec![
                call("u1", "key-coder", 1, sums(100, 10, 0, 0)),
                call("u9", "key-gone", 2, sums(50_000, 5_000, 0, 0)),
            ],
        };
        let conn = f.core.db.get().unwrap();
        let out = attribute_mission_runtime(&conn, &m, "muse", &scan).unwrap();
        assert_eq!(out.unkeyed_calls, 1);
        assert_eq!(out.total, sums(100, 10, 0, 0), "the unknown call is not lumped in");
        assert_eq!(out.slots.len(), 1);
    }

    #[test]
    fn sessions_without_a_key_or_slot_are_left_out_of_the_map() {
        let f = fixture();
        let m = f.mission();
        f.slotted_session("s-coder", &m, "muse", "key-coder", "coder");
        let mut bare = test_session_row("s-bare", SessionStatus::Running);
        bare.agent_runtime = Some("muse".into());
        bare.mission_id = Some(m.clone());
        insert_session_row(&f.core.db.get().unwrap(), &bare).unwrap();
        let map = {
            let conn = f.core.db.get().unwrap();
            slot_key_map(&conn, &m, "muse").unwrap()
        };
        assert_eq!(
            map,
            BTreeMap::from([("key-coder".to_owned(), "coder".to_owned())]),
            "the keyless, slotless session contributes no mapping"
        );
        // Other runtimes and other missions never leak into the map.
        f.slotted_session("s-codex", &m, "codex", "key-codex", "coder");
        let other = f.mission();
        f.slotted_session("s-other", &other, "muse", "key-other", "coder");
        let map = {
            let conn = f.core.db.get().unwrap();
            slot_key_map(&conn, &m, "muse").unwrap()
        };
        assert_eq!(map.len(), 1, "scoped to one mission and runtime: {map:?}");
    }
}
