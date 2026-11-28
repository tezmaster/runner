// What every Codex session on this machine has used since a time, read
// from Codex's own rollout logs: `token_count` events in
// `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` carry `last_token_usage`
// deltas per completed turn, so summing them gives per-session totals.
// Sessions started outside Runner are included, which is what lets a
// mission's share be measured against everything that drew on the
// allowance.
//
// Two caveats, both documented where it matters. Coverage is partial:
// older rollouts (and some current ones) carry no `token_count` events,
// and those sessions simply contribute nothing. And the token mapping is a
// best reading of the observed fields — `input_tokens` already includes
// cached reads (observed: `total_tokens == input_tokens + output_tokens`),
// `cache_write_input_tokens` is zero everywhere observed and is counted as
// separate input, cached is the cache-hit part, reasoning is
// `reasoning_output_tokens`.
//
// Token counts and times only: no prompt or reply text is read into memory
// beyond the line being scanned.

use super::super::{CallRecord, TokenScan, TokenSums};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

fn sessions_root() -> Option<PathBuf> {
    // Pinned to the default location, as the other readers do.
    runner_core::app_paths::home_dir().map(|home| home.join(".codex").join("sessions"))
}

pub(crate) fn read_since(
    since: DateTime<Utc>,
    keys: &HashSet<String>,
) -> Result<TokenScan, String> {
    let root = sessions_root().ok_or("no home directory")?;
    read_tokens(&root, since, keys)
}

/// A rollout file stem ends with the session key
/// (`rollout-<timestamp>-<key>`); the key is whatever follows the timestamp.
/// Observed keys are UUID-like but not strict (the first group is sometimes
/// 7 hex chars), so anything hex-and-dash after a `YYYY-MM-DDTHH-MM-SS`
/// timestamp is accepted.
fn session_key(stem: &str) -> Option<String> {
    let rest = stem.strip_prefix("rollout-")?;
    let parts: Vec<&str> = rest.split('-').collect();
    if parts.len() < 6 || !parts[2].contains('T') {
        return None;
    }
    let key = parts[5..].join("-");
    (!key.is_empty() && key.chars().all(|c| c.is_ascii_hexdigit() || c == '-')).then_some(key)
}

/// Every rollout file under a `YYYY/MM/DD` shard, paired with its session
/// key. Files whose names carry no UUID are skipped: without a key their
/// totals could never be attributed to a mission.
fn log_files(root: &Path) -> Vec<(String, PathBuf)> {
    fn subdirs(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                    .map(|entry| entry.path())
                    .collect()
            })
            .unwrap_or_default()
    }
    let mut out = Vec::new();
    for year in subdirs(root) {
        for month in subdirs(&year) {
            for day in subdirs(&month) {
                let Ok(files) = std::fs::read_dir(&day) else {
                    continue;
                };
                for file in files.flatten() {
                    let path = file.path();
                    let is_rollout = file.file_type().is_ok_and(|kind| kind.is_file())
                        && path.extension().is_some_and(|ext| ext == "jsonl");
                    if !is_rollout {
                        continue;
                    }
                    if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
                        && let Some(key) = session_key(stem)
                    {
                        out.push((key, path));
                    }
                }
            }
        }
    }
    out
}

fn count(value: &Value, name: &str) -> i64 {
    value.get(name).and_then(Value::as_i64).unwrap_or(0).max(0)
}

fn parse_at_us(timestamp: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(timestamp)
        .ok()
        .map(|fixed| fixed.timestamp_micros())
}

pub(crate) fn read_tokens(
    root: &Path,
    since: DateTime<Utc>,
    keys: &HashSet<String>,
) -> Result<TokenScan, String> {
    if !root.is_dir() {
        return Err(format!("{} is not a directory", root.display()));
    }
    let since_us = since.timestamp_micros();
    let since_time: std::time::SystemTime = since.into();
    let mut by_session: BTreeMap<String, TokenSums> = BTreeMap::new();
    let mut calls: Vec<CallRecord> = Vec::new();
    // Usage ids already recorded: guards against the same turn counted
    // twice when a session spans overlapping rollout files.
    let mut seen: HashSet<String> = HashSet::new();
    for (key, path) in log_files(root) {
        let fresh = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| modified >= since_time);
        if !fresh {
            continue;
        }
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if !line.contains("token_count") {
                continue;
            }
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if value.get("type").and_then(Value::as_str) != Some("event_msg") {
                continue;
            }
            if value.pointer("/payload/type").and_then(Value::as_str) != Some("token_count") {
                continue;
            }
            let Some(last) = value.pointer("/payload/info/last_token_usage") else {
                continue;
            };
            let Some(at_us) = value
                .get("timestamp")
                .and_then(Value::as_str)
                .and_then(parse_at_us)
                .filter(|at| *at >= since_us)
            else {
                continue;
            };
            let ordinal = value.get("ordinal").and_then(Value::as_i64).unwrap_or(0);
            let usage_id = format!("{key}@{at_us}@{ordinal}");
            if !seen.insert(usage_id.clone()) {
                continue;
            }
            let tokens = TokenSums {
                input: count(last, "input_tokens") + count(last, "cache_write_input_tokens"),
                output: count(last, "output_tokens"),
                cached: count(last, "cached_input_tokens"),
                reasoning: count(last, "reasoning_output_tokens"),
            };
            by_session.entry(key.clone()).or_default().add(&tokens);
            if keys.contains(&key) {
                calls.push(CallRecord {
                    usage_id,
                    session_key: key.clone(),
                    at_us,
                    tokens,
                });
            }
        }
    }
    calls.sort_by(|a, b| (a.at_us, &a.usage_id).cmp(&(b.at_us, &b.usage_id)));
    Ok(TokenScan { by_session, calls })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn token_event(ordinal: i64, ts: &str, last: &str) -> String {
        format!(
            r#"{{"timestamp":"{ts}","ordinal":{ordinal},"type":"event_msg","payload":{{"type":"token_count","info":{{"last_token_usage":{last},"total_token_usage":{last}}}}}}}"#
        )
    }

    fn last(input: i64, cached: i64, write: i64, output: i64, reasoning: i64) -> String {
        format!(
            r#"{{"input_tokens":{input},"cached_input_tokens":{cached},"cache_write_input_tokens":{write},"output_tokens":{output},"reasoning_output_tokens":{reasoning},"total_tokens":{}}}"#,
            input + write + output
        )
    }

    fn write(root: &Path, shard: &str, name: &str, lines: &[String]) {
        let dir = root.join(shard);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(name), lines.join("\n") + "\n").unwrap();
    }

    fn at(rfc: &str) -> DateTime<Utc> {
        rfc.parse().unwrap()
    }

    const KEY_A: &str = "01a1fae6-6fc8-7123-93f3-0591392b23e1";
    const KEY_B: &str = "02b2fbf7-7bd9-8234-a4a4-1602403c34f2";

    #[test]
    fn deltas_sum_per_session_with_key_from_filename() {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "2026/11/13",
            &format!("rollout-2026-11-13T19-59-00-{KEY_A}.jsonl"),
            &[
                token_event(
                    21,
                    "2026-11-13T19:59:19.765Z",
                    &last(37221, 3840, 0, 281, 87),
                ),
                token_event(
                    30,
                    "2026-11-13T19:59:25.079Z",
                    &last(37564, 36608, 0, 167, 38),
                ),
            ],
        );
        write(
            root.path(),
            "2026/11/13",
            &format!("rollout-2026-11-13T20-01-00-{KEY_B}.jsonl"),
            &[token_event(
                5,
                "2026-11-13T20:01:00.000Z",
                &last(100, 10, 0, 5, 0),
            )],
        );
        // No token events and no UUID: both contribute nothing.
        write(
            root.path(),
            "2026/11/13",
            &format!("rollout-2026-11-13T20-02-00-{KEY_B}.jsonl"),
            &[r#"{"timestamp":"2026-11-13T20:02:00.000Z","ordinal":1,"type":"response_item","payload":{"type":"message"}}"#.to_owned()],
        );
        write(
            root.path(),
            "2026/11/13",
            "notes.jsonl",
            &[token_event(
                1,
                "2026-11-13T20:03:00.000Z",
                &last(5000, 0, 0, 5000, 0),
            )],
        );
        let scan = read_tokens(
            root.path(),
            at("2026-11-09T00:00:00Z"),
            &HashSet::from([KEY_A.to_owned()]),
        )
        .unwrap();
        assert_eq!(
            scan.by_session[KEY_A],
            TokenSums {
                input: 74785,
                output: 448,
                cached: 40448,
                reasoning: 125
            }
        );
        assert_eq!(
            scan.by_session[KEY_B],
            TokenSums {
                input: 100,
                output: 5,
                cached: 10,
                reasoning: 0
            }
        );
        assert_eq!(scan.by_session.len(), 2);
        assert_eq!(scan.calls.len(), 2);
        assert!(scan.calls.iter().all(|call| call.session_key == KEY_A));
    }

    #[test]
    fn old_events_unrelated_lines_and_repeated_ids_are_ignored() {
        let root = tempfile::tempdir().unwrap();
        let event = |ordinal: i64, ts: &str| token_event(ordinal, ts, &last(10, 1, 0, 2, 0));
        write(
            root.path(),
            "2026/11/08",
            &format!("rollout-2026-11-08T10-00-00-{KEY_A}.jsonl"),
            &[
                event(1, "2026-11-08T10:00:00.000Z"),
                event(1, "2026-11-09T00:00:01.000Z"),
                event(1, "2026-11-09T00:00:01.000Z"),
                r#"{"timestamp":"2026-11-09T00:00:02.000Z","ordinal":2,"type":"event_msg","payload":{"type":"other"}}"#.to_owned(),
                "not json at all".to_owned(),
            ],
        );
        let scan = read_tokens(
            root.path(),
            at("2026-11-09T00:00:00Z"),
            &HashSet::from([KEY_A.to_owned()]),
        )
        .unwrap();
        assert_eq!(
            scan.by_session[KEY_A],
            TokenSums {
                input: 10,
                output: 2,
                cached: 1,
                reasoning: 0
            }
        );
        assert_eq!(scan.calls.len(), 1);
    }
}
