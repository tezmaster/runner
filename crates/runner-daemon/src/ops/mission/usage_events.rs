//! Metered usage events per slot (CR-025, task-a).
//!
//! Schema and emission for three NDJSON-log signals — `slot_started`,
//! `slot_stopped`, `usage_reported` — plus one explicit manual-adjustment
//! constructor. The constructors in this module ARE the cross-task
//! contract: task-b attributes per-slot costs against the same payload
//! keys, and the future CR-024 feed lifts them unchanged.
//!
//! Events live in the mission NDJSON log (never SQLite, never the feed
//! projection — unknown signals are ignored by its default `_ => {}`
//! arm by construction, so no `feed.rs` change is owed).
//!
//! CR-024 field mapping (for the later consumer; no delivery/signing code
//! here): `mission_id` envelope → mission, `from` → slot handle,
//! `occurred_at` payload → event timestamp, `input/output/cached/
//! reasoning_tokens` → usage quantities, `source` → provenance
//! (`token_history:<runtime>` or `manual`).
//!
//! Licence (borrow-list rule): permissive code only. This module references
//! the existing `TokenHistory` readers through `TokenScan`/`TokenSums`;
//! no vendored code, no new dependencies.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use chrono::{DateTime, Utc};
use runner_core::{event_log, EventDraft, EventLog, SignalType};

use crate::runtimes::{TokenScan, TokenSums};

/// A slot's agent run began. `from` is the slot handle.
pub const SIGNAL_SLOT_STARTED: &str = "slot_started";
/// A slot's agent run ended (session exit). `from` is the slot handle.
pub const SIGNAL_SLOT_STOPPED: &str = "slot_stopped";
/// Metered tokens attributed to one slot. `from` is the slot handle.
pub const SIGNAL_USAGE_REPORTED: &str = "usage_reported";

/// Provenance for automatic readings: the runtime whose token history
/// the quantities were read from.
pub fn token_history_source(runtime: &str) -> String {
    format!("token_history:{runtime}")
}

/// Provenance when no runtime is known (e.g. the session row is gone).
/// Still parses as a token-history source; never `manual`.
pub const UNKNOWN_RUNTIME_SOURCE: &str = "token_history:unknown";

/// Provenance for hand-entered corrections. Always paired with
/// `manual: true` and a `note`.
pub const MANUAL_SOURCE: &str = "manual";

fn payload(
    handle: &str,
    occurred_at: DateTime<Utc>,
    sums: &TokenSums,
    source: &str,
    manual: bool,
    note: Option<&str>,
) -> serde_json::Value {
    let mut payload = serde_json::json!({
        "handle": handle,
        "occurred_at": occurred_at.to_rfc3339(),
        "input_tokens": sums.input,
        "output_tokens": sums.output,
        "cached_tokens": sums.cached,
        "reasoning_tokens": sums.reasoning,
        "source": source,
        "manual": manual,
    });
    // `note` is manual-only: automatic events never carry the key.
    if let Some(note) = note {
        payload["note"] = serde_json::Value::String(note.to_owned());
    }
    payload
}

fn lifecycle_source(runtime: Option<&str>) -> String {
    runtime
        .map(token_history_source)
        .unwrap_or_else(|| UNKNOWN_RUNTIME_SOURCE.to_owned())
}

/// Draft for `slot_started`: appended on session spawn for a mission
/// handle. Token fields are zero — the marker records that the run
/// began; quantities flow through later `usage_reported` events.
pub fn slot_started_draft(
    crew_id: Option<&str>,
    mission_id: &str,
    handle: &str,
    runtime: Option<&str>,
    occurred_at: DateTime<Utc>,
) -> EventDraft {
    EventDraft::signal(
        crew_id,
        mission_id,
        handle,
        SignalType::new(SIGNAL_SLOT_STARTED),
        payload(
            handle,
            occurred_at,
            &TokenSums::default(),
            &lifecycle_source(runtime),
            false,
            None,
        ),
    )
}

/// Draft for `slot_stopped`: appended on session exit for a mission
/// handle. Token fields are zero for the same reason as `slot_started`.
pub fn slot_stopped_draft(
    crew_id: Option<&str>,
    mission_id: &str,
    handle: &str,
    runtime: Option<&str>,
    occurred_at: DateTime<Utc>,
) -> EventDraft {
    EventDraft::signal(
        crew_id,
        mission_id,
        handle,
        SignalType::new(SIGNAL_SLOT_STOPPED),
        payload(
            handle,
            occurred_at,
            &TokenSums::default(),
            &lifecycle_source(runtime),
            false,
            None,
        ),
    )
}

/// Draft for `usage_reported`: metered tokens for one slot read from a
/// runtime's token history. Field names mirror `SlotUsage`/`TokenSums`
/// so CR-024 can lift them unchanged.
pub fn usage_reported_draft(
    crew_id: Option<&str>,
    mission_id: &str,
    handle: &str,
    sums: &TokenSums,
    runtime: &str,
    occurred_at: DateTime<Utc>,
) -> EventDraft {
    EventDraft::signal(
        crew_id,
        mission_id,
        handle,
        SignalType::new(SIGNAL_USAGE_REPORTED),
        payload(
            handle,
            occurred_at,
            sums,
            &token_history_source(runtime),
            false,
            None,
        ),
    )
}

/// Draft for a hand-entered correction. Forces `manual: true`,
/// `source: "manual"`, and a `note`. There is no protocol/CLI surface
/// for this — it exists so a future one has a constructor to call.
pub fn manual_adjustment_draft(
    crew_id: Option<&str>,
    mission_id: &str,
    handle: &str,
    sums: &TokenSums,
    note: &str,
    occurred_at: DateTime<Utc>,
) -> EventDraft {
    EventDraft::signal(
        crew_id,
        mission_id,
        handle,
        SignalType::new(SIGNAL_USAGE_REPORTED),
        payload(handle, occurred_at, sums, MANUAL_SOURCE, true, Some(note)),
    )
}

fn is_nonzero(sums: &TokenSums) -> bool {
    sums.input != 0 || sums.output != 0 || sums.cached != 0 || sums.reasoning != 0
}

/// Budget-sampler hook: append one `usage_reported` event per slot
/// handle holding nonzero tokens in `scan` for this mission.
///
/// `own` is the mission's session keys for `runtime` (resolved by the
/// caller); the session-key → slot-handle map comes from the sessions
/// table, since `mission_session_keys` returns keys only. Best-effort:
/// failures are logged and never fail the reading. Called from
/// `sample_with`'s stored-scan block.
pub fn emit_usage_reported(
    conn: &rusqlite::Connection,
    app_data_dir: &Path,
    mission_id: &str,
    runtime: &str,
    scan: &TokenScan,
    own: &HashSet<String>,
    now: DateTime<Utc>,
) {
    let rows = match crate::repo::session::list_for_mission(conn, mission_id) {
        Ok(rows) => rows,
        Err(error) => {
            log::warn!(
                "usage_reported: session rows for mission {mission_id} unavailable: {error}"
            );
            return;
        }
    };
    let key_to_handle: HashMap<&str, &str> = rows
        .iter()
        .filter_map(|row| {
            row.agent_session_key
                .as_deref()
                .map(|key| (key, row.handle.as_str()))
        })
        .collect();
    let mut per_handle: BTreeMap<&str, TokenSums> = BTreeMap::new();
    for key in own {
        let (Some(sums), Some(handle)) =
            (scan.by_session.get(key), key_to_handle.get(key.as_str()))
        else {
            continue;
        };
        if !is_nonzero(sums) {
            continue;
        }
        per_handle.entry(handle).or_default().add(sums);
    }
    if per_handle.is_empty() {
        return;
    }
    let crew_id = match crate::repo::mission::get(conn, mission_id) {
        Ok(Some(mission)) => mission.crew_id,
        Ok(None) => {
            log::warn!("usage_reported: mission {mission_id} not found");
            return;
        }
        Err(error) => {
            log::warn!("usage_reported: mission {mission_id} lookup failed: {error}");
            return;
        }
    };
    let dir = event_log::mission_dir(app_data_dir, crew_id.as_deref(), mission_id);
    let log = match EventLog::open(&dir) {
        Ok(log) => log,
        Err(error) => {
            log::warn!("usage_reported: open event log for mission {mission_id} failed: {error}");
            return;
        }
    };
    for (handle, sums) in &per_handle {
        let draft =
            usage_reported_draft(crew_id.as_deref(), mission_id, handle, sums, runtime, now);
        if let Err(error) = log.append(draft) {
            log::warn!("usage_reported: append for slot {handle} failed: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> DateTime<Utc> {
        "2026-11-20T10:00:00Z".parse::<DateTime<Utc>>().unwrap()
    }

    fn sums() -> TokenSums {
        TokenSums {
            input: 100,
            output: 50,
            cached: 20,
            reasoning: 10,
        }
    }

    fn scratch_log() -> (tempfile::TempDir, EventLog) {
        let dir = tempfile::tempdir().unwrap();
        let log = EventLog::open(dir.path()).unwrap();
        (dir, log)
    }

    #[test]
    fn schema_shape_all_contract_fields_present() {
        for draft in [
            slot_started_draft(None, "m1", "coder", Some("muse"), at()),
            slot_stopped_draft(Some("crew1"), "m1", "coder", Some("muse"), at()),
            usage_reported_draft(Some("crew1"), "m1", "coder", &sums(), "muse", at()),
        ] {
            assert_eq!(draft.from, "coder");
            assert_eq!(draft.mission_id, "m1");
            let signal = draft.signal_type.as_ref().unwrap().as_str();
            assert!(
                [
                    SIGNAL_SLOT_STARTED,
                    SIGNAL_SLOT_STOPPED,
                    SIGNAL_USAGE_REPORTED
                ]
                .contains(&signal),
                "unexpected signal {signal}"
            );
            for key in [
                "handle",
                "occurred_at",
                "input_tokens",
                "output_tokens",
                "cached_tokens",
                "reasoning_tokens",
                "source",
                "manual",
            ] {
                assert!(
                    draft.payload.get(key).is_some(),
                    "signal {signal} missing payload key {key}"
                );
            }
            assert_eq!(draft.payload["handle"], "coder");
            assert_eq!(draft.payload["occurred_at"], at().to_rfc3339());
            // Automatic events are never manual and never carry a note.
            assert_eq!(draft.payload["manual"], false);
            assert!(draft.payload.get("note").is_none());
        }
        let usage = usage_reported_draft(Some("crew1"), "m1", "coder", &sums(), "muse", at());
        assert_eq!(
            usage.signal_type.as_ref().unwrap().as_str(),
            SIGNAL_USAGE_REPORTED
        );
        assert_eq!(usage.payload["source"], "token_history:muse");
        assert_eq!(usage.payload["input_tokens"], 100);
        assert_eq!(usage.payload["output_tokens"], 50);
        assert_eq!(usage.payload["cached_tokens"], 20);
        assert_eq!(usage.payload["reasoning_tokens"], 10);
        // Lifecycle markers carry zero token fields; quantities flow
        // through usage_reported.
        let started = slot_started_draft(None, "m1", "coder", Some("muse"), at());
        assert_eq!(started.payload["input_tokens"], 0);
        assert_eq!(started.payload["source"], "token_history:muse");
        // Unknown runtime stays a token-history source, never manual.
        let unknown = slot_stopped_draft(None, "m1", "coder", None, at());
        assert_eq!(unknown.payload["source"], UNKNOWN_RUNTIME_SOURCE);
        assert_eq!(unknown.payload["manual"], false);
    }

    #[test]
    fn manual_adjustment_forces_manual_true_with_note() {
        let draft =
            manual_adjustment_draft(None, "m1", "coder", &sums(), "refund double-count", at());
        assert_eq!(
            draft.signal_type.as_ref().unwrap().as_str(),
            SIGNAL_USAGE_REPORTED
        );
        assert_eq!(draft.payload["manual"], true);
        assert_eq!(draft.payload["source"], MANUAL_SOURCE);
        assert_eq!(draft.payload["note"], "refund double-count");
        assert_eq!(draft.payload["handle"], "coder");
    }

    #[test]
    fn start_stop_usage_ordering_with_monotonic_ids() {
        let (_dir, log) = scratch_log();
        let at = at();
        for draft in [
            slot_started_draft(None, "m1", "coder", Some("muse"), at),
            slot_stopped_draft(None, "m1", "coder", Some("muse"), at),
            usage_reported_draft(None, "m1", "coder", &sums(), "muse", at),
        ] {
            log.append(draft).unwrap();
        }
        let entries = log.read_from(0).unwrap();
        assert_eq!(entries.len(), 3);
        let signals: Vec<&str> = entries
            .iter()
            .map(|entry| entry.event.signal_type.as_ref().unwrap().as_str())
            .collect();
        assert_eq!(
            signals,
            [
                SIGNAL_SLOT_STARTED,
                SIGNAL_SLOT_STOPPED,
                SIGNAL_USAGE_REPORTED
            ]
        );
        let mut ids = entries.iter().map(|entry| entry.event.id.as_str());
        let mut prev = ids.next().unwrap();
        for id in ids {
            assert!(id > prev, "event ids not monotonic: {prev} then {id}");
            prev = id;
        }
        for entry in &entries {
            assert_eq!(entry.event.from, "coder");
            assert_eq!(entry.event.mission_id, "m1");
        }
    }
}
