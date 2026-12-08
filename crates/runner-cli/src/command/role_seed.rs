//! Bundled crew-role seeds (PORT-08).
//!
//! The briefs under `src/seed/roles/` are the runner-crew role briefs
//! (source of truth: runner-crew repo `roles/`), vendored so
//! `runner role seed-defaults` works offline. Creation goes through
//! the existing `role_create` path, so daemon-side validation
//! (including the system_prompt size cap) still applies.

use std::collections::HashSet;

use super::*;

pub(super) struct SeededRole {
    pub(super) handle: &'static str,
    pub(super) display_name: &'static str,
    pub(super) brief: &'static str,
}

macro_rules! crew_brief {
    ($handle:literal, $name:literal, $file:literal) => {
        SeededRole {
            handle: $handle,
            display_name: $name,
            brief: include_str!(concat!("../seed/roles/", $file)),
        }
    };
}

/// Golden list (alphabetical). Additions/removals are deliberate
/// diffs; content edits to the briefs need no test changes.
pub(super) const CREW_BRIEFS: &[SeededRole] = &[
    crew_brief!("architect", "Architect", "architect.md"),
    crew_brief!("breaker", "Breaker", "breaker.md"),
    crew_brief!("coder-a", "Coder A", "coder-a.md"),
    crew_brief!("coder-b", "Coder B", "coder-b.md"),
    crew_brief!("copy-chief", "Copy chief", "copy-chief.md"),
    crew_brief!("design-critic", "Design critic", "design-critic.md"),
    crew_brief!("designer", "Designer", "designer.md"),
    crew_brief!("driller", "Driller", "driller.md"),
    crew_brief!("marketer", "Marketer", "marketer.md"),
    crew_brief!("po", "PO", "po.md"),
    crew_brief!("reviewer", "Reviewer", "reviewer.md"),
    crew_brief!("shaper", "Shaper", "shaper.md"),
    crew_brief!("tester", "Tester", "tester.md"),
    crew_brief!("verifier", "Verifier", "verifier.md"),
];

/// Create every missing brief role with the given runtime.
/// Existing handles are left untouched (never overwritten).
pub(super) async fn run_seed_defaults(
    client: &impl Caller,
    runtime: &str,
) -> Result<ToolResponse, CliError> {
    let command = runtime_command(runtime)?.to_string();
    let existing = list(client, "role_list", json!({})).await?;
    let have: HashSet<&str> = existing.iter().filter_map(|r| field(r, "handle")).collect();
    let mut created = Vec::new();
    let mut skipped = Vec::new();
    for b in CREW_BRIEFS {
        if have.contains(b.handle) {
            skipped.push(b.handle);
            continue;
        }
        call(
            client,
            "role_create",
            json!({
                "handle": b.handle,
                "display_name": b.display_name,
                "runtime": runtime,
                "command": command,
                "system_prompt": b.brief,
            }),
        )
        .await?;
        created.push(b.handle);
    }
    response(json!({ "created": created, "skipped": skipped }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use runner_core::MAX_SYSTEM_PROMPT_BYTES;

    #[test]
    fn briefs_fit_system_prompt_cap() {
        for b in CREW_BRIEFS {
            assert!(!b.brief.trim().is_empty(), "empty brief {}", b.handle);
            assert!(
                b.brief.len() <= MAX_SYSTEM_PROMPT_BYTES,
                "oversize brief {} ({} bytes)",
                b.handle,
                b.brief.len()
            );
            assert!(!b.display_name.trim().is_empty(), "empty name {}", b.handle);
        }
    }

    #[test]
    fn golden_handle_list() {
        let got: Vec<&str> = CREW_BRIEFS.iter().map(|b| b.handle).collect();
        assert_eq!(
            got,
            vec![
                "architect",
                "breaker",
                "coder-a",
                "coder-b",
                "copy-chief",
                "design-critic",
                "designer",
                "driller",
                "marketer",
                "po",
                "reviewer",
                "shaper",
                "tester",
                "verifier",
            ]
        );
    }
}
