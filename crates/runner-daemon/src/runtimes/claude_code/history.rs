// What every Claude Code session on this machine has used since a time,
// read from Claude's own transcripts: one `usage` record per assistant
// message in `~/.claude/projects/<slug>/<session-id>.jsonl`. Sessions
// started outside Runner are included, which is what lets a mission's share
// be measured against everything that drew on the allowance. Sidechain
// (subagent) lines sit inline in the parent's file and count toward it.
//
// Token counts and times only: no prompt or reply text is read into memory
// beyond the line being scanned.
//
// Mapping to `TokenSums`: Claude reports input split three ways, so input is
// the full count (`input_tokens` + `cache_creation_input_tokens` +
// `cache_read_input_tokens`) — `total_basis` counts cached input in full —
// cached is the cache-hit part (`cache_read_input_tokens`), and reasoning is
// the thinking part of output (`output_tokens_details.thinking_tokens`),
// informational only. Session key is the transcript file stem, which equals
// the record `sessionId`; lines whose `sessionId` disagrees are skipped.

use super::super::{CallRecord, TokenScan, TokenSums};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

fn sessions_root() -> Option<PathBuf> {
    // Pinned to the default location, as the Muse reader does (follow-up:
    // read CLAUDE_CONFIG_DIR from the spawn env).
    runner_core::app_paths::home_dir().map(|home| home.join(".claude").join("projects"))
}

pub(crate) fn read_since(
    since: DateTime<Utc>,
    keys: &HashSet<String>,
) -> Result<TokenScan, String> {
    let root = sessions_root().ok_or("no home directory")?;
    read_tokens(&root, since, keys)
}

/// Every `<session-id>.jsonl` directly under each project folder, paired
/// with its file stem as session key.
fn log_files(root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(projects) = std::fs::read_dir(root) else {
        return out;
    };
    for project in projects
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
    {
        let Ok(files) = std::fs::read_dir(project.path()) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            let is_transcript = file.file_type().is_ok_and(|kind| kind.is_file())
                && path.extension().is_some_and(|ext| ext == "jsonl");
            if !is_transcript {
                continue;
            }
            if let Some(key) = path.file_stem().and_then(|stem| stem.to_str()) {
                out.push((key.to_owned(), path));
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
            if !line.contains("\"assistant\"") || !line.contains("\"usage\"") {
                continue;
            }
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if value.get("type").and_then(Value::as_str) != Some("assistant") {
                continue;
            }
            if let Some(session_id) = value.get("sessionId").and_then(Value::as_str)
                && session_id != key
            {
                continue;
            }
            let Some(usage) = value.pointer("/message/usage") else {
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
            let tokens = TokenSums {
                input: count(usage, "input_tokens")
                    + count(usage, "cache_creation_input_tokens")
                    + count(usage, "cache_read_input_tokens"),
                output: count(usage, "output_tokens"),
                cached: count(usage, "cache_read_input_tokens"),
                reasoning: usage
                    .pointer("/output_tokens_details/thinking_tokens")
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
                    .max(0),
            };
            by_session.entry(key.clone()).or_default().add(&tokens);
            if keys.contains(&key) {
                let usage_id = value
                    .get("uuid")
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("{key}@{at_us}"), str::to_owned);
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

    fn assistant(uuid: &str, session: &str, ts: &str, usage: &str) -> String {
        format!(
            r#"{{"type":"assistant","uuid":"{uuid}","sessionId":"{session}","timestamp":"{ts}","message":{{"role":"assistant","usage":{usage}}}}}"#
        )
    }

    fn usage(input: i64, creation: i64, read: i64, output: i64, thinking: i64) -> String {
        format!(
            r#"{{"input_tokens":{input},"cache_creation_input_tokens":{creation},"cache_read_input_tokens":{read},"output_tokens":{output},"output_tokens_details":{{"thinking_tokens":{thinking}}}}}"#
        )
    }

    fn write(root: &Path, project: &str, session: &str, lines: &[String]) {
        let dir = root.join(project);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(format!("{session}.jsonl")),
            lines.join("\n") + "\n",
        )
        .unwrap();
    }

    fn at(rfc: &str) -> DateTime<Utc> {
        rfc.parse().unwrap()
    }

    #[test]
    fn sums_per_session_with_full_input_and_thinking_as_reasoning() {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "proj",
            "aaa",
            &[
                assistant(
                    "u1",
                    "aaa",
                    "2026-11-12T10:00:00.000Z",
                    &usage(2, 100, 60, 10, 5),
                ),
                assistant(
                    "u2",
                    "aaa",
                    "2026-11-12T10:00:01.000Z",
                    &usage(3, 0, 0, 7, 0),
                ),
            ],
        );
        write(
            root.path(),
            "other",
            "bbb",
            &[assistant(
                "u3",
                "bbb",
                "2026-11-12T10:00:02.000Z",
                &usage(10, 0, 4, 20, 0),
            )],
        );
        let sums = read_tokens(root.path(), at("2026-11-09T00:00:00Z"), &HashSet::new())
            .unwrap()
            .by_session;
        assert_eq!(
            sums["aaa"],
            TokenSums {
                input: 165,
                output: 17,
                cached: 60,
                reasoning: 5
            }
        );
        assert_eq!(
            sums["bbb"],
            TokenSums {
                input: 14,
                output: 20,
                cached: 4,
                reasoning: 0
            }
        );
        assert_eq!(sums.len(), 2);
    }

    #[test]
    fn calls_before_the_start_and_unrelated_lines_are_ignored() {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "proj",
            "ccc",
            &[
                assistant("old", "ccc", "2026-11-08T23:59:59.000Z", &usage(999, 999, 999, 999, 0)),
                assistant("new", "ccc", "2026-11-09T00:00:01.000Z", &usage(4, 1, 2, 3, 0)),
                r#"{"type":"user","sessionId":"ccc","timestamp":"2026-11-09T00:00:02.000Z","message":{"role":"user","content":"hi"}}"#.to_owned(),
                r#"{"type":"assistant","uuid":"nou","sessionId":"ccc","timestamp":"2026-11-09T00:00:03.000Z","message":{"role":"assistant"}}"#.to_owned(),
                r#"{"type":"assistant","uuid":"other","sessionId":"ddd","timestamp":"2026-11-09T00:00:04.000Z","message":{"role":"assistant","usage":{"input_tokens":5000}}}"#.to_owned(),
                "not json at all".to_owned(),
            ],
        );
        let scan = read_tokens(
            root.path(),
            at("2026-11-09T00:00:00Z"),
            &HashSet::from(["ccc".to_owned()]),
        )
        .unwrap();
        assert_eq!(
            scan.by_session["ccc"],
            TokenSums {
                input: 7,
                output: 3,
                cached: 2,
                reasoning: 0
            }
        );
        assert_eq!(scan.calls.len(), 1);
        assert_eq!(scan.calls[0].usage_id, "new");
    }
}
