use runner_cli::client::ToolResponse;
use serde_json::Value;

const MAX_TABLE_CELL_WIDTH: usize = 48;
const MAX_KEY_VALUE_WIDTH: usize = 96;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Generic,
    Status,
    ProjectList,
    Project,
    WorktreeCreate,
    WorktreeList,
    WorktreeRemove,
    RoleList,
    Role,
    RoleImport,
    CrewList,
    Crew,
    CrewShow,
    CrewImport,
    TemplateExport { to_file: bool },
    TemplateImportDryRun,
    MissionList,
    Mission,
    MissionShow,
    MissionLink,
    MissionReview,
    MissionUsageList,
    MissionBackfill,
    MissionFeed,
    MissionVerify,
    Standing,
    StandingList,
    StandingMemory,
    StandingMemoryList,
    StandingMemoryHarvest,
    StandingSchedule,
    StandingWatch,
    SessionList,
    SessionShow,
    SessionArchive,
    RoleChange(&'static str),
    Confirmation(&'static str),
}

pub fn print(response: &ToolResponse, json: bool, quiet: bool, view: View) {
    if let Some(lines) = machine_lines(response, json, quiet, view) {
        for line in lines {
            println!("{line}");
        }
        return;
    }
    if matches!(view, View::TemplateExport { to_file: false }) {
        if let Some(toml) = response.value.get("toml").and_then(Value::as_str) {
            print!("{toml}");
            return;
        }
    }
    for line in render_default(view, &response.value) {
        println!("{line}");
    }
}

fn machine_lines(
    response: &ToolResponse,
    json: bool,
    quiet: bool,
    view: View,
) -> Option<Vec<String>> {
    if json {
        Some(vec![response.raw_json.clone()])
    } else if quiet {
        Some(match view {
            View::RoleChange(_) => vec![response.value["handle"]
                .as_str()
                .unwrap_or_default()
                .to_owned()],
            View::WorktreeCreate | View::WorktreeRemove => vec![response.value["path"]
                .as_str()
                .unwrap_or_default()
                .to_owned()],
            View::WorktreeList => array(response.value.get("worktrees").unwrap_or(&Value::Null))
                .iter()
                .filter_map(|row| row.get("path").and_then(Value::as_str).map(str::to_owned))
                .collect(),
            View::TemplateExport { to_file: true } => vec![response.value["path"]
                .as_str()
                .unwrap_or_default()
                .to_owned()],
            View::TemplateExport { to_file: false } => vec![response.value["filename"]
                .as_str()
                .unwrap_or_default()
                .to_owned()],
            View::CrewImport => ids(response.value.get("crew").unwrap_or(&Value::Null)),
            View::RoleImport => ids(response.value.get("roles").unwrap_or(&Value::Null)),
            View::TemplateImportDryRun => {
                array(response.value.get("roles").unwrap_or(&Value::Null))
                    .iter()
                    .filter_map(|row| row.get("handle").and_then(Value::as_str).map(str::to_owned))
                    .collect()
            }
            _ => ids(&response.value),
        })
    } else {
        None
    }
}

fn ids(value: &Value) -> Vec<String> {
    match value {
        Value::Array(values) => values.iter().flat_map(ids).collect(),
        Value::Object(map) => {
            for key in ["id", "session_id", "mission_id", "slot_id"] {
                if let Some(id) = map.get(key).and_then(Value::as_str) {
                    return vec![id.to_owned()];
                }
            }
            if let Some(value) = map.get("mission") {
                return ids(value);
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn render_default(view: View, value: &Value) -> Vec<String> {
    match view {
        View::Generic => render_generic(value),
        View::Status => render_status(value),
        View::ProjectList => render_project_list(value),
        View::Project => render_project(value),
        View::WorktreeCreate => vec![text(value.get("path"))],
        View::WorktreeList => render_worktree_list(value),
        View::WorktreeRemove => vec![format!("Removed worktree {}", text(value.get("path")))],
        View::RoleList => render_role_list(value),
        View::Role => render_role(value),
        View::RoleImport => render_role_import(value),
        View::CrewList => render_crew_list(value),
        View::Crew => render_crew(value),
        View::CrewShow | View::CrewImport => render_crew_show(value),
        View::TemplateExport { to_file: true } => {
            vec![format!("Exported template to {}", text(value.get("path")))]
        }
        View::TemplateExport { to_file: false } => vec![text(value.get("toml"))],
        View::TemplateImportDryRun => render_template_import_dry_run(value),
        View::MissionList => render_mission_list(value),
        View::Mission => render_mission(value),
        View::MissionShow => render_mission_show(value),
        View::MissionLink => render_mission_link(value),
        View::MissionReview => render_mission_review(value),
        View::MissionUsageList => render_mission_usage_list(value),
        View::MissionBackfill => render_mission_backfill(value),
        View::MissionFeed => render_mission_feed(value),
        View::MissionVerify => render_mission_verify(value),
        View::Standing => render_standing(value),
        View::StandingList => render_standing_list(value),
        View::StandingMemory => render_standing_memory(value),
        View::StandingMemoryList => render_standing_memory_list(value),
        View::StandingMemoryHarvest => render_standing_harvest(value),
        View::StandingSchedule => render_standing_schedule(value),
        View::StandingWatch => render_standing_watch(value),
        View::SessionList => render_session_list(value),
        View::SessionShow => render_session_show(value),
        View::SessionArchive => render_session_archive(value),
        View::RoleChange(action) => vec![format!("{action} {}", cell(value.get("handle")))],
        View::Confirmation(action) => render_confirmation(action, value),
    }
}

fn render_project_list(value: &Value) -> Vec<String> {
    let rows = array(value)
        .iter()
        .map(|row| {
            vec![
                cell(row.get("name")),
                cell(row.get("id")),
                cell(row.get("cwd")),
            ]
        })
        .collect();
    table(&["NAME", "ID", "PATH"], rows)
}

fn render_project(value: &Value) -> Vec<String> {
    key_values(&[
        ("NAME", value.get("name")),
        ("ID", value.get("id")),
        ("PATH", value.get("cwd")),
    ])
}

fn render_worktree_list(value: &Value) -> Vec<String> {
    let rows = array(value.get("worktrees").unwrap_or(&Value::Null))
        .iter()
        .map(|row| {
            let branch = row
                .get("branch")
                .and_then(Value::as_str)
                .unwrap_or("(detached)");
            let managed = if row.get("managed").and_then(Value::as_bool).unwrap_or(false) {
                "managed"
            } else {
                "-"
            };
            let locked = row.get("locked").and_then(Value::as_bool).unwrap_or(false);
            let prunable = row
                .get("prunable")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let state = match (locked, prunable) {
                (true, true) => "locked, prunable",
                (true, false) => "locked",
                (false, true) => "prunable",
                (false, false) => "ok",
            };
            vec![
                branch.to_owned(),
                cell(row.get("kind")),
                managed.to_owned(),
                state.to_owned(),
                text(row.get("path")),
            ]
        })
        .collect();
    table(&["BRANCH", "KIND", "RUNNER", "STATE", "PATH"], rows)
}

fn render_role_list(value: &Value) -> Vec<String> {
    let rows = array(value)
        .iter()
        .map(|row| {
            vec![
                cell(row.get("handle")),
                cell(row.get("display_name")),
                cell(row.get("runtime")),
                cell(row.get("model")),
                cell(row.get("effort")),
                cell(row.get("id")),
            ]
        })
        .collect();
    table(
        &["HANDLE", "NAME", "RUNTIME", "MODEL", "EFFORT", "ID"],
        rows,
    )
}

fn render_role(value: &Value) -> Vec<String> {
    let speed = Value::String(match value.get("codex_speed").and_then(Value::as_str) {
        Some(speed) => speed.to_owned(),
        None => "inherit (Codex config)".to_owned(),
    });
    let mut fields = vec![
        ("HANDLE", value.get("handle")),
        ("NAME", value.get("display_name")),
        ("RUNTIME", value.get("runtime")),
        ("MODEL", value.get("model")),
        ("EFFORT", value.get("effort")),
    ];
    if value
        .get("runtime")
        .and_then(Value::as_str)
        .is_some_and(|key| {
            runner_daemon::runtimes::for_key(key)
                .capabilities()
                .codex_speed
        })
    {
        fields.push(("SPEED", Some(&speed)));
    }
    fields.push(("ID", value.get("id")));
    let mut lines = key_values(&fields);
    lines.push(String::new());
    lines.push("PROMPT".to_owned());
    match value.get("system_prompt").and_then(Value::as_str) {
        Some(prompt) if !prompt.is_empty() => lines.extend(prompt.lines().map(str::to_owned)),
        _ => lines.push("-".to_owned()),
    }
    lines
}

fn render_role_import(value: &Value) -> Vec<String> {
    value
        .get("roles")
        .and_then(Value::as_array)
        .and_then(|roles| roles.first())
        .map(render_role)
        .unwrap_or_default()
}

fn render_template_import_dry_run(value: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    let kind = value
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("template");
    if kind == "crew" {
        lines.extend(key_values(&[
            ("DRY RUN", Some(&Value::String("crew".into()))),
            ("CREW", value.get("crew_name")),
        ]));
    } else {
        lines.extend(key_values(&[(
            "DRY RUN",
            Some(&Value::String("role".into())),
        )]));
    }
    let role_rows = array(value.get("roles").unwrap_or(&Value::Null))
        .iter()
        .map(|row| {
            vec![
                cell(row.get("handle")),
                cell(row.get("display_name")),
                cell(row.get("runtime")),
                cell(row.get("model")),
                cell(row.get("effort")),
            ]
        })
        .collect::<Vec<_>>();
    if !role_rows.is_empty() {
        lines.push(String::new());
        lines.extend(table(
            &["ROLE HANDLE", "NAME", "RUNTIME", "MODEL", "EFFORT"],
            role_rows,
        ));
    }
    let slot_rows = array(value.get("slots").unwrap_or(&Value::Null))
        .iter()
        .map(|row| {
            vec![
                cell(row.get("slot_handle")),
                cell(row.get("role_handle")),
                cell(row.get("runtime")),
                cell(row.get("model_override")),
                cell(row.get("effort_override")),
            ]
        })
        .collect::<Vec<_>>();
    if !slot_rows.is_empty() {
        lines.push(String::new());
        lines.extend(table(
            &[
                "SLOT",
                "ROLE",
                "RUNTIME",
                "MODEL OVERRIDE",
                "EFFORT OVERRIDE",
            ],
            slot_rows,
        ));
    }
    lines
}

fn render_crew_list(value: &Value) -> Vec<String> {
    let rows = array(value)
        .iter()
        .map(|row| {
            let slots = row
                .get("members")
                .and_then(Value::as_array)
                .map(|members| {
                    members
                        .iter()
                        .map(|member| {
                            let handle = text(member.get("slot_handle"));
                            let runtime = text(member.get("runtime"));
                            format!("{handle} ({runtime})")
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|slots| !slots.is_empty())
                .unwrap_or_else(|| "-".to_owned());
            vec![cell(row.get("name")), cell(row.get("id")), slots]
        })
        .collect();
    table(&["NAME", "ID", "SLOTS"], rows)
}

fn render_crew(value: &Value) -> Vec<String> {
    key_values(&[("NAME", value.get("name")), ("ID", value.get("id"))])
}

fn render_crew_show(value: &Value) -> Vec<String> {
    let crew = value.get("crew").unwrap_or(&Value::Null);
    let mut lines = render_crew(crew);
    let roles_by_id: std::collections::HashMap<&str, &Value> = value
        .get("roles")
        .and_then(Value::as_array)
        .map(|roles| {
            roles
                .iter()
                .filter_map(|role| role.get("id").and_then(Value::as_str).map(|id| (id, role)))
                .collect()
        })
        .unwrap_or_default();
    let rows = value
        .get("slots")
        .and_then(Value::as_array)
        .map(|slots| {
            slots
                .iter()
                .map(|slot| {
                    let role = slot
                        .get("role")
                        .or_else(|| {
                            slot.get("role_id")
                                .and_then(Value::as_str)
                                .and_then(|id| roles_by_id.get(id).copied())
                        })
                        .unwrap_or(&Value::Null);
                    let runtime = effective_slot_value(slot, role, "runtime_override", "runtime");
                    let runtime_changed = slot
                        .get("runtime_override")
                        .and_then(Value::as_str)
                        .zip(role.get("runtime").and_then(Value::as_str))
                        .is_some_and(|(slot_runtime, role_runtime)| slot_runtime != role_runtime);
                    let model = if runtime_changed {
                        cell(slot.get("model_override"))
                    } else {
                        effective_slot_value(slot, role, "model_override", "model")
                    };
                    let effort = if runtime_changed {
                        cell(slot.get("effort_override"))
                    } else {
                        effective_slot_value(slot, role, "effort_override", "effort")
                    };
                    let speed = if runner_daemon::runtimes::for_key(&runtime)
                        .capabilities()
                        .codex_speed
                    {
                        match slot.get("codex_speed_override").and_then(Value::as_str) {
                            Some(speed) => format!("{speed} (slot)"),
                            None if !runtime_changed => {
                                match role.get("codex_speed").and_then(Value::as_str) {
                                    Some(speed) => format!("{speed} (role)"),
                                    None => "inherit (Codex config)".to_owned(),
                                }
                            }
                            None => "inherit (Codex config)".to_owned(),
                        }
                    } else {
                        "-".to_owned()
                    };
                    vec![
                        cell(slot.get("slot_handle")),
                        cell(role.get("handle")),
                        runtime,
                        model,
                        effort,
                        speed,
                    ]
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if !rows.is_empty() {
        lines.push(String::new());
        lines.extend(table(
            &["HANDLE", "ROLE", "RUNTIME", "MODEL", "EFFORT", "SPEED"],
            rows,
        ));
    }
    lines
}

fn effective_slot_value(slot: &Value, role: &Value, override_key: &str, role_key: &str) -> String {
    match slot.get(override_key) {
        Some(value) if !value.is_null() => cell(Some(value)),
        _ => cell(role.get(role_key)),
    }
}

fn render_mission_list(value: &Value) -> Vec<String> {
    let rows = array(value)
        .iter()
        .map(|row| {
            let statuses = row
                .get("session_statuses")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let running = statuses
                .iter()
                .filter(|entry| {
                    entry
                        .as_array()
                        .and_then(|pair| pair.get(1))
                        .and_then(|status| status.get("lifecycle"))
                        .and_then(Value::as_str)
                        == Some("running")
                })
                .count();
            let status = displayed_mission_status(row.get("status"), running, statuses.len());
            vec![
                cell(row.get("id")),
                cell(row.get("title")),
                cell(row.get("crew_name")),
                status,
                format!("{running}/{}", statuses.len()),
                cell(row.get("pending_ask_count")),
                cell(row.get("project_id")),
            ]
        })
        .collect();
    table(
        &["ID", "TITLE", "CREW", "STATUS", "LIVE", "ASKS", "PROJECT"],
        rows,
    )
}

fn mission_value(value: &Value) -> &Value {
    value.get("mission").unwrap_or(value)
}

fn render_mission(value: &Value) -> Vec<String> {
    let mission = mission_value(value);
    key_values(&[
        ("ID", mission.get("id")),
        ("TITLE", mission.get("title")),
        ("STATUS", mission.get("status")),
        (
            "CREW",
            mission.get("crew_name").or_else(|| mission.get("crew_id")),
        ),
        ("PROJECT", mission.get("project_id")),
        ("CWD", mission.get("cwd")),
        ("STARTED", mission.get("started_at")),
    ])
}

/// "Frontman (01S…), reports on": a mission's linked chat, or none.
fn linked_chat(mission: &Value) -> Value {
    let Some(chat) = mission.get("linked_chat").filter(|chat| !chat.is_null()) else {
        return Value::Null;
    };
    let archived = if chat.get("archived").and_then(Value::as_bool) == Some(true) {
        ", archived"
    } else {
        ""
    };
    let reports = if chat.get("reports").and_then(Value::as_bool) == Some(false) {
        "reports off"
    } else {
        "reports on"
    };
    Value::String(format!(
        "{} ({}{archived}), {reports}",
        text(chat.get("title")),
        text(chat.get("session_id")),
    ))
}

fn render_mission_backfill(value: &Value) -> Vec<String> {
    let count = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
    vec![
        format!("MEASURED  {}", count("measured")),
        format!("SKIPPED   {}", count("skipped")),
        "Measured against the week that is still open, from one reading taken now. A mission from an earlier week cannot be split: the allowance total at its end was never recorded. Skipped missions had nothing in this week or already had a measure.".to_owned(),
    ]
}

fn render_mission_usage_list(value: &Value) -> Vec<String> {
    let mut rows: Vec<&Value> = array(value).iter().collect();
    // The largest share of the allowance first; missions with no figure last, newest first.
    let high = |row: &Value| row.get("attributed_high").and_then(Value::as_f64);
    rows.sort_by(|a, b| match (high(b), high(a)) {
        (Some(y), Some(x)) => y.total_cmp(&x),
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (None, None) => cell(b.get("started_at")).cmp(&cell(a.get("started_at"))),
    });
    let points = |row: &Value| match (
        row.get("attributed_low").and_then(Value::as_f64),
        row.get("attributed_high").and_then(Value::as_f64),
    ) {
        (Some(low), Some(high)) if (high - low).abs() < 0.005 => format!("{high:.2}"),
        (Some(low), Some(high)) => format!("{low:.2} to {high:.2}"),
        _ => "not measured".to_owned(),
    };
    let rating = |row: &Value| match row.get("verdict").and_then(Value::as_str) {
        Some("up") => "up",
        Some("down") => "down",
        _ => "-",
    };
    let table_rows: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            vec![
                cell(row.get("title")),
                cell(row.get("runtime")),
                points(row),
                rating(row).to_owned(),
                cell(row.get("status")),
                cell(row.get("mission_id")),
            ]
        })
        .collect();
    let mut lines = table(
        &["MISSION", "RUNTIME", "POINTS", "RATING", "STATUS", "ID"],
        table_rows,
    );
    if !lines.is_empty() {
        lines.push(String::new());
        lines.push("Points of the weekly allowance, split by tokens: a range, since whether cached input counts against it is not known.".to_owned());
    }
    lines
}

fn render_mission_review(value: &Value) -> Vec<String> {
    let rating = match value.get("rating").filter(|rating| !rating.is_null()) {
        Some(rating) => {
            let note = rating.get("note").and_then(Value::as_str).unwrap_or("");
            let verdict = rating.get("verdict").and_then(Value::as_str).unwrap_or("?");
            if note.is_empty() {
                verdict.to_owned()
            } else {
                format!("{verdict}: {note}")
            }
        }
        None => "not rated".to_owned(),
    };
    let mut lines = vec![
        format!("MISSION  {}", cell(value.get("mission_id"))),
        format!("RATING   {rating}"),
    ];
    for budget in array(value.get("budget").unwrap_or(&Value::Null)) {
        let text = |key: &str| budget.get(key).and_then(Value::as_str).unwrap_or("?");
        let percent = |key: &str| {
            budget
                .get(key)
                .and_then(Value::as_f64)
                .map_or("?".to_owned(), |p| format!("{p:.0}%"))
        };
        let others = budget
            .get("other_sessions")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let shared = if others == 0 {
            "no other Runner session overlapped".to_owned()
        } else {
            format!("{others} other Runner session(s) overlapped")
        };
        let figure = match budget.get("state").and_then(Value::as_str) {
            Some("measured") => {
                let points = budget
                    .get("used_points")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                if points < 1.0 {
                    format!(
                        "under 1 point ({} to {})",
                        percent("first_percent"),
                        percent("latest_percent")
                    )
                } else {
                    format!(
                        "about {points:.0} points ({} to {})",
                        percent("first_percent"),
                        percent("latest_percent")
                    )
                }
            }
            Some("spanned_reset") => "no figure: the allowance reset during the mission".to_owned(),
            _ => "not measured yet (needs a second reading)".to_owned(),
        };
        let number = |key: &str| budget.get(key).and_then(Value::as_f64);
        let points = |value: f64| {
            if value >= 10.0 {
                format!("{value:.0}")
            } else {
                format!("{value:.1}")
            }
        };
        if let (Some(low), Some(high)) = (number("attributed_low"), number("attributed_high")) {
            let range = if (high - low).abs() < 0.05 {
                format!("about {}", points(high))
            } else {
                format!("about {} to {}", points(low), points(high))
            };
            let margin = number("rounding_margin")
                .map(|m| format!(" (plus or minus {})", points(m.max(0.05))))
                .unwrap_or_default();
            let total = number("window_points").map_or("?".to_owned(), |p| format!("{p:.0}"));
            let share = match (number("share_low"), number("share_high")) {
                (Some(a), Some(b)) => format!(
                    "; {:.1}% to {:.1}% of this machine's tokens in the window",
                    a * 100.0,
                    b * 100.0
                ),
                _ => String::new(),
            };
            lines.push(format!(
                "BUDGET   {} {}: {range} points{margin} of the {total}% used; split by tokens{share}; before/after readings: {figure}; as of {}",
                text("runtime"),
                text("window"),
                text("latest_read_at")
            ));
        } else {
            lines.push(format!(
                "BUDGET   {} {}: {figure}; {shared}; as of {}",
                text("runtime"),
                text("window"),
                text("latest_read_at")
            ));
        }
    }
    if !array(value.get("budget").unwrap_or(&Value::Null)).is_empty() {
        lines.push(
            "         Points are split by tokens from the runtime's logs on this machine, so parallel work is counted. The total is a whole percent. Use from another machine is not visible.".to_owned(),
        );
    }
    let slots = array(value.get("slots").unwrap_or(&Value::Null));
    if slots.is_empty() {
        lines.push("USAGE    not recorded".to_owned());
        return lines;
    }
    let count = |slot: &Value, key: &str| match slot.get(key).and_then(Value::as_i64) {
        Some(n) => n.to_string(),
        None => "-".to_owned(),
    };
    let rows = slots
        .iter()
        .map(|slot| {
            let reason = slot
                .get("not_recorded_reason")
                .and_then(Value::as_str)
                .map(|reason| format!("not recorded: {reason}"))
                .unwrap_or_default();
            vec![
                cell(slot.get("handle")),
                cell(slot.get("runtime")),
                count(slot, "input_tokens"),
                count(slot, "output_tokens"),
                count(slot, "cached_tokens"),
                count(slot, "reasoning_tokens"),
                count(slot, "steps"),
                reason,
            ]
        })
        .collect();
    lines.push(String::new());
    lines.extend(table(
        &[
            "SLOT",
            "RUNTIME",
            "INPUT",
            "OUTPUT",
            "CACHED",
            "REASONING",
            "STEPS",
            "NOTE",
        ],
        rows,
    ));
    lines.push(
        "Counts are per runtime and are not comparable across runtimes. '-' means not recorded, not zero."
            .to_owned(),
    );
    lines
}

fn render_mission_link(value: &Value) -> Vec<String> {
    let mission = mission_value(value);
    let linked = linked_chat(mission);
    key_values(&[
        ("ID", mission.get("id")),
        ("TITLE", mission.get("title")),
        ("LINKED TO", Some(&linked)),
    ])
}

fn render_mission_show(value: &Value) -> Vec<String> {
    let mission = mission_value(value);
    let crew = value.get("crew").unwrap_or(&Value::Null);
    let status = Value::String(displayed_mission_status(
        mission.get("status"),
        value
            .get("live_session_count")
            .and_then(Value::as_u64)
            .unwrap_or_default() as usize,
        value
            .get("sessions")
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
    ));
    let started_by = value
        .get("started_by")
        .filter(|starter| !starter.is_null())
        .map_or(Value::Null, |starter| {
            Value::String(format!(
                "{} ({})",
                text(starter.get("title")),
                text(starter.get("session_id"))
            ))
        });
    let linked = linked_chat(mission);
    // The state a report names, beside the lifecycle STATUS (#748).
    let state = value
        .get("phase")
        .and_then(Value::as_str)
        .map_or(Value::Null, |phase| {
            let restarted = value
                .get("interrupted_at")
                .and_then(Value::as_str)
                .filter(|_| phase == "interrupted")
                .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                .map(|at| format!(" (Runner restarted at {})", restart_time(at)))
                .unwrap_or_default();
            Value::String(format!("{}{restarted}", phase.replace('_', " ")))
        });
    let mut lines = key_values(&[
        ("ID", mission.get("id")),
        ("TITLE", mission.get("title")),
        ("STATUS", Some(&status)),
        ("STATE", Some(&state)),
        ("CREW", crew.get("name")),
        ("PROJECT", mission.get("project_id")),
        ("CWD", mission.get("cwd")),
        ("STARTED", mission.get("started_at")),
        ("STARTED BY", Some(&started_by)),
        ("LINKED TO", Some(&linked)),
    ]);

    let latest = value
        .get("latest_session_status_by_handle")
        .and_then(Value::as_object);
    let sessions = value
        .get("sessions")
        .and_then(Value::as_array)
        .map(|sessions| {
            sessions
                .iter()
                .map(|session| {
                    let handle = session.get("handle").and_then(Value::as_str).unwrap_or("");
                    let state = latest
                        .and_then(|latest| latest.get(handle))
                        .and_then(|status| status.get("state"));
                    vec![
                        cell(session.get("handle")),
                        cell(session.get("role_handle")),
                        cell(session.get("runtime")),
                        cell(session.get("status")),
                        cell(state),
                        cell(session.get("id")),
                    ]
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if !sessions.is_empty() {
        lines.push(String::new());
        lines.extend(table(
            &["HANDLE", "ROLE", "RUNTIME", "STATUS", "STATE", "SESSION ID"],
            sessions,
        ));
    }

    let asks = value
        .get("pending_asks")
        .and_then(Value::as_array)
        .map(|asks| {
            asks.iter()
                .map(|ask| {
                    vec![
                        cell(ask.get("question_id")),
                        cell(ask.get("asker")),
                        cell(ask.get("prompt")),
                        choices(ask.get("choices")),
                    ]
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if !asks.is_empty() {
        lines.push(String::new());
        lines.extend(table(&["QUESTION ID", "ASKER", "PROMPT", "CHOICES"], asks));
    }

    let warnings = value
        .get("recent_warnings")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    if !warnings.is_empty() {
        lines.push(String::new());
        lines.push("RECENT WARNINGS".to_owned());
        for warning in warnings {
            lines.push(format!(
                "{}  {}  {}",
                clock(warning.get("ts")),
                cell_width(warning.get("from"), 20),
                cell_width(warning.get("message"), 72),
            ));
        }
    }
    lines
}

/// `7:57 PM`, in the viewer's time zone.
fn restart_time(at: chrono::DateTime<chrono::FixedOffset>) -> String {
    at.with_timezone(&chrono::Local)
        .format("%-I:%M %p")
        .to_string()
}

fn displayed_mission_status(
    status: Option<&Value>,
    live_sessions: usize,
    total_sessions: usize,
) -> String {
    if status.and_then(Value::as_str) == Some("running") && live_sessions == 0 && total_sessions > 0
    {
        "stopped".into()
    } else {
        cell(status)
    }
}

fn render_schedule(value: &Value) -> String {
    let schedule = value.get("schedule").unwrap_or(&Value::Null);
    if schedule.is_null() {
        return "-".to_string();
    }
    let mut text = format!(
        "{} ({})",
        text(schedule.get("cron_expr")),
        text(schedule.get("timezone"))
    );
    if !schedule
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true)
    {
        text.push_str(" [held]");
    }
    text
}

fn render_watch(value: &Value) -> String {
    let watch = value.get("watch").unwrap_or(&Value::Null);
    if watch.is_null() {
        return "-".to_string();
    }
    let mut text = match watch.get("trigger").and_then(Value::as_str) {
        Some("match") => format!(
            "match {} ({})",
            text(watch.get("pattern")),
            text(watch.get("command"))
        ),
        _ => format!("exit != 0 ({})", text(watch.get("command"))),
    };
    if !watch
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true)
    {
        text.push_str(" [held]");
    }
    text
}

fn render_standing(value: &Value) -> Vec<String> {
    let limits = value
        .get("action_limits")
        .and_then(Value::as_array)
        .map(|limits| {
            limits
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|limits| !limits.is_empty())
        .unwrap_or_else(|| "-".to_string());
    let paused = value
        .get("paused")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    key_values(&[
        ("ID", value.get("id")),
        ("NAME", value.get("name")),
        ("SPECIALTY", value.get("specialty")),
        ("CREW", value.get("crew_id")),
        ("GOAL", value.get("goal_template")),
        ("LIMITS", Some(&Value::String(limits))),
        ("PAUSED", Some(&Value::String(paused.to_string()))),
        ("SCHEDULE", Some(&Value::String(render_schedule(value)))),
        ("WATCH", Some(&Value::String(render_watch(value)))),
        ("HISTORY", Some(&Value::String(render_history(value)))),
    ])
}

fn render_history(value: &Value) -> String {
    let runs = value
        .get("history")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if runs.is_empty() {
        return "-".to_string();
    }
    let last = &runs[0];
    format!(
        "{} run{} · last {} {}",
        runs.len(),
        if runs.len() == 1 { "" } else { "s" },
        text(last.get("trigger")),
        text(last.get("created_at")),
    )
}

fn render_standing_schedule(value: &Value) -> Vec<String> {
    let enabled = value
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    key_values(&[
        ("STANDING", value.get("standing_id")),
        ("CRON", value.get("cron_expr")),
        ("TIMEZONE", value.get("timezone")),
        (
            "STATE",
            Some(&Value::String(if enabled {
                "active".to_string()
            } else {
                "held".to_string()
            })),
        ),
    ])
}

fn render_standing_watch(value: &Value) -> Vec<String> {
    let enabled = value
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    key_values(&[
        ("STANDING", value.get("standing_id")),
        ("COMMAND", value.get("command")),
        ("CWD", value.get("cwd")),
        ("TRIGGER", value.get("trigger")),
        ("PATTERN", value.get("pattern")),
        (
            "STATE",
            Some(&Value::String(if enabled {
                "active".to_string()
            } else {
                "held".to_string()
            })),
        ),
    ])
}

fn render_standing_memory(value: &Value) -> Vec<String> {
    key_values(&[
        ("ID", value.get("id")),
        ("SCOPE", value.get("scope_kind")),
        ("TEXT", value.get("text")),
        ("SOURCE", value.get("source_mission_id")),
    ])
}

fn render_standing_memory_list(value: &Value) -> Vec<String> {
    let rows = array(value)
        .iter()
        .map(|row| {
            vec![
                cell(row.get("scope_kind")),
                cell(row.get("text")),
                cell(row.get("id")),
            ]
        })
        .collect();
    table(&["SCOPE", "TEXT", "ID"], rows)
}

fn render_standing_harvest(value: &Value) -> Vec<String> {
    let mut lines = vec![format!(
        "added      {}",
        value
            .get("added")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0)
    )];
    lines.push(format!(
        "skipped    {}",
        value.get("skipped").and_then(Value::as_u64).unwrap_or(0)
    ));
    for entry in value
        .get("added")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        lines.push(format!("+ {}", text(entry.get("text"))));
    }
    lines
}

fn render_standing_list(value: &Value) -> Vec<String> {
    let rows = array(value)
        .iter()
        .map(|row| {
            let limits = row
                .get("action_limits")
                .and_then(Value::as_array)
                .map(|limits| limits.len().to_string())
                .unwrap_or_default();
            let paused = row.get("paused").and_then(Value::as_bool).unwrap_or(false);
            vec![
                cell(row.get("name")),
                cell(row.get("specialty")),
                cell(row.get("crew_id")),
                limits,
                paused.to_string(),
                render_schedule(row),
                render_watch(row),
                cell(row.get("id")),
            ]
        })
        .collect();
    table(
        &[
            "NAME",
            "SPECIALTY",
            "CREW",
            "LIMITS",
            "PAUSED",
            "SCHEDULE",
            "WATCH",
            "ID",
        ],
        rows,
    )
}

fn render_mission_verify(value: &Value) -> Vec<String> {
    let mut lines = vec![
        format!(
            "checked      {}",
            value
                .get("checked")
                .and_then(Value::as_u64)
                .unwrap_or_default()
        ),
        format!(
            "unsigned     {}",
            value
                .get("unsigned")
                .and_then(Value::as_u64)
                .unwrap_or_default()
        ),
    ];
    match value.get("failure") {
        None | Some(Value::Null) => lines.push("chain intact".to_string()),
        Some(failure) => {
            lines.push("CHAIN BREAK".to_string());
            if let Some(line) = failure.get("event_line").and_then(Value::as_u64) {
                lines.push(format!("event line   {line}"));
            } else {
                lines.push("event line   missing (deleted or truncated)".to_string());
            }
            if let Some(line) = failure.get("chain_line").and_then(Value::as_u64) {
                lines.push(format!("chain line   {line}"));
            }
            if let Some(id) = failure.get("id").and_then(Value::as_str) {
                if !id.is_empty() {
                    lines.push(format!("event id     {id}"));
                }
            }
            lines.push(format!("expected     {}", text(failure.get("expected"))));
            lines.push(format!("found        {}", text(failure.get("found"))));
        }
    }
    lines
}

fn render_mission_feed(value: &Value) -> Vec<String> {
    let mut lines = feed_event_lines(value);
    let skipped = value
        .get("skipped")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    if skipped > 0 {
        lines.push(format!("skipped      {skipped}"));
    }
    lines.push(format!("next_offset  {}", cell(value.get("next_offset"))));
    lines
}

fn feed_event_lines(value: &Value) -> Vec<String> {
    let mut events = value
        .get("events")
        .and_then(Value::as_array)
        .map(|events| events.iter().collect::<Vec<_>>())
        .unwrap_or_default();
    events.sort_by(|left, right| {
        let left = left.get("event").unwrap_or(left);
        let right = right.get("event").unwrap_or(right);
        text(left.get("ts"))
            .cmp(&text(right.get("ts")))
            .then_with(|| text(left.get("id")).cmp(&text(right.get("id"))))
    });
    events
        .into_iter()
        .map(|entry| {
            let event = entry.get("event").unwrap_or(entry);
            let kind = event.get("type").or_else(|| event.get("kind"));
            format!(
                "{}  {} -> {}  {}  {}",
                clock(event.get("ts")),
                cell_width(event.get("from"), 20),
                event
                    .get("to")
                    .filter(|value| !value.is_null())
                    .map(|value| {
                        match serde_json::from_value::<runner_core::Recipients>(value.clone()) {
                            Ok(recipients) if !recipients.is_empty() => cell_width(
                                Some(&Value::String(recipients.as_slice().join(", "))),
                                20,
                            ),
                            Ok(_) => "all".to_owned(),
                            Err(_) => cell_width(Some(value), 20),
                        }
                    })
                    .unwrap_or_else(|| "all".to_owned()),
                cell_width(kind, 24),
                event_text(event),
            )
        })
        .collect()
}

pub fn write_feed_events(
    value: &Value,
    json: bool,
    quiet: bool,
    writer: &mut impl std::io::Write,
) -> std::io::Result<()> {
    let mut events = value
        .get("events")
        .and_then(Value::as_array)
        .map(|events| events.iter().collect::<Vec<_>>())
        .unwrap_or_default();
    events.sort_by(|left, right| {
        let left = left.get("event").unwrap_or(left);
        let right = right.get("event").unwrap_or(right);
        text(left.get("ts"))
            .cmp(&text(right.get("ts")))
            .then_with(|| text(left.get("id")).cmp(&text(right.get("id"))))
    });
    let human = feed_event_lines(value);
    for (index, entry) in events.into_iter().enumerate() {
        let event = entry.get("event").unwrap_or(entry);
        if json {
            // The line's own cursor lets a watcher killed by its host resume without a replay.
            let mut line = event.clone();
            if let (Some(object), Some(offset)) = (line.as_object_mut(), entry.get("next_offset")) {
                object.insert("next_offset".to_owned(), offset.clone());
            }
            writeln!(writer, "{}", serde_json::to_string(&line).unwrap())?;
        } else if quiet {
            writeln!(writer, "{}", text(event.get("id")))?;
        } else {
            writeln!(writer, "{}", human[index])?;
        }
        writer.flush()?;
    }
    Ok(())
}

fn event_text(event: &Value) -> String {
    let payload = event.get("payload").unwrap_or(&Value::Null);
    for key in ["text", "message", "prompt", "question", "choice", "note"] {
        if let Some(value) = payload.get(key) {
            return cell_width(Some(value), 72);
        }
    }
    cell_width(Some(payload), 72)
}

fn render_session_list(value: &Value) -> Vec<String> {
    let rows = array(value)
        .iter()
        .map(|row| {
            let title = row
                .get("title")
                .filter(|value| !value.is_null())
                .or_else(|| row.get("live_title").filter(|value| !value.is_null()))
                .or_else(|| row.get("display_name"));
            let role = row
                .get("handle")
                .filter(|value| !value.is_null())
                .or_else(|| row.get("role_id"));
            vec![
                cell(row.get("session_id")),
                cell(row.get("agent_runtime")),
                cell(role),
                cell(title),
                cell(row.get("status")),
                cell(row.get("activity")),
                cell(row.get("cwd")),
            ]
        })
        .collect();
    table(
        &[
            "ID", "RUNTIME", "ROLE", "TITLE", "STATUS", "ACTIVITY", "CWD",
        ],
        rows,
    )
}

fn render_session_show(value: &Value) -> Vec<String> {
    let status = value.get("agent_status").unwrap_or(&Value::Null);
    let observation = status.get("observation").unwrap_or(&Value::Null);
    let waits = observation
        .get("interactions")
        .and_then(Value::as_array)
        .map(|values| values.len().to_string())
        .unwrap_or_else(|| "0".into());
    let waits = Value::String(waits);
    let speed = Value::String(match value.get("agent_speed").and_then(Value::as_str) {
        Some(speed) => speed.to_owned(),
        None => "default (Codex config)".to_owned(),
    });
    let mut fields = vec![
        ("ID", value.get("session_id").or_else(|| value.get("id"))),
        ("MISSION", value.get("mission_id")),
        ("RUNTIME", value.get("agent_runtime")),
        ("ROLE", value.get("handle").or_else(|| value.get("role_id"))),
        ("COMMAND", value.get("agent_command")),
        ("MODEL", value.get("agent_model")),
        ("EFFORT", value.get("agent_effort")),
    ];
    if value
        .get("agent_runtime")
        .and_then(Value::as_str)
        .is_some_and(|key| {
            runner_daemon::runtimes::for_key(key)
                .capabilities()
                .codex_speed
        })
    {
        fields.push(("SPEED", Some(&speed)));
    }
    fields.extend([
        ("ROW STATUS", value.get("status")),
        ("LIFECYCLE", status.get("lifecycle")),
        ("ACTIVITY", observation.get("activity")),
        ("RAW ACTIVITY", value.get("activity")),
        ("SOURCE", observation.get("source")),
        ("OUTCOME", observation.get("outcome")),
        ("DETAIL", observation.get("detail")),
        ("WAITS", Some(&waits)),
        ("CWD", value.get("cwd")),
    ]);
    key_values(&fields)
}

fn render_confirmation(action: &str, value: &Value) -> Vec<String> {
    let ids = ids(value);
    if ids.is_empty() {
        vec![action.to_owned()]
    } else {
        vec![format!("{action} {}", ids.join(", "))]
    }
}

fn render_session_archive(value: &Value) -> Vec<String> {
    let ids = ids(value);
    if ids.is_empty() {
        return vec!["Archived session".to_owned()];
    }
    if let Some(archived_missions) = value
        .get("archived_mission_ids")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>())
        .filter(|items| !items.is_empty())
    {
        let noun = if archived_missions.len() == 1 {
            "linked mission"
        } else {
            "linked missions"
        };
        vec![format!(
            "Archived session {} and {} {noun} ({})",
            ids.join(", "),
            archived_missions.len(),
            archived_missions.join(", ")
        )]
    } else {
        vec![format!("Archived session {}", ids.join(", "))]
    }
}

fn render_generic(value: &Value) -> Vec<String> {
    match value {
        Value::Array(rows) => generic_table(rows),
        Value::Object(map) => {
            let pairs = map
                .iter()
                .map(|(key, value)| (key.as_str(), Some(value)))
                .collect::<Vec<_>>();
            key_values(&pairs)
        }
        Value::Null => Vec::new(),
        value => vec![cell(Some(value))],
    }
}

fn render_status(value: &Value) -> Vec<String> {
    let mut lines = key_values(&[
        ("CLI VERSION", value.get("cli_version")),
        ("APP VERSION", value.get("app_version")),
        ("SOCKET", value.get("socket")),
        ("SIDECAR", value.get("sidecar")),
        ("SIDECAR PRESENT", value.get("sidecar_present")),
        ("MODE", value.get("mode")),
    ]);
    if let Some(command) = value.get("command") {
        lines.push(String::new());
        lines.push("COMMAND".into());
        lines.push(format!(
            "{}  {}",
            cell_width(command.get("state"), 12),
            cell_width(
                command.get("path").or_else(|| command.get("shadowed_by")),
                MAX_KEY_VALUE_WIDTH,
            ),
        ));
        if let Some(shadowed_by) = command.get("shadowed_by") {
            lines.push(format!(
                "shadowed by  {}",
                cell_width(Some(shadowed_by), MAX_KEY_VALUE_WIDTH)
            ));
        }
    }
    if let Some(skills) = value.get("skills").and_then(Value::as_array) {
        lines.push(String::new());
        lines.push("SKILLS".into());
        lines.extend(skills.iter().map(|skill| {
            format!(
                "{}  {}",
                cell_width(skill.get("state"), 12),
                cell_width(skill.get("folder"), MAX_KEY_VALUE_WIDTH),
            )
        }));
    }
    lines
}

fn generic_table(rows: &[Value]) -> Vec<String> {
    let mut columns = Vec::new();
    for row in rows {
        if let Some(object) = row.as_object() {
            for key in object.keys() {
                if !columns.contains(key) {
                    columns.push(key.clone());
                }
            }
        }
    }
    if columns.is_empty() {
        return rows.iter().map(|row| cell(Some(row))).collect();
    }
    let values = rows
        .iter()
        .map(|row| {
            columns
                .iter()
                .map(|column| cell(row.get(column)))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let headers = columns.iter().map(String::as_str).collect::<Vec<_>>();
    table(&headers, values)
}

fn key_values(pairs: &[(&str, Option<&Value>)]) -> Vec<String> {
    let width = pairs.iter().map(|(key, _)| key.len()).max().unwrap_or(0);
    pairs
        .iter()
        .map(|(key, value)| {
            format!(
                "{key:width$}  {}",
                cell_width(*value, MAX_KEY_VALUE_WIDTH),
                width = width
            )
        })
        .collect()
}

fn table(headers: &[&str], rows: Vec<Vec<String>>) -> Vec<String> {
    if rows.is_empty() {
        return Vec::new();
    }
    let rows = rows
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|value| clean_and_truncate(&value, MAX_TABLE_CELL_WIDTH))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let widths = headers
        .iter()
        .enumerate()
        .map(|(index, header)| {
            rows.iter()
                .filter_map(|row| row.get(index))
                .map(|value| value.chars().count())
                .fold(header.chars().count(), usize::max)
                .min(MAX_TABLE_CELL_WIDTH)
        })
        .collect::<Vec<_>>();
    let mut lines = vec![table_line(
        &headers
            .iter()
            .map(|header| (*header).to_owned())
            .collect::<Vec<_>>(),
        &widths,
    )];
    lines.extend(rows.iter().map(|row| table_line(row, &widths)));
    lines
}

fn table_line(values: &[String], widths: &[usize]) -> String {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            if index + 1 == values.len() {
                value.clone()
            } else {
                format!("{value:width$}", width = widths[index])
            }
        })
        .collect::<Vec<_>>()
        .join("  ")
}

fn choices(value: Option<&Value>) -> String {
    match value {
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| text(Some(value)))
            .collect::<Vec<_>>()
            .join(", "),
        value => cell(value),
    }
}

fn clock(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .and_then(|value| value.get(11..19))
        .unwrap_or("--:--:--")
        .to_owned()
}

fn cell(value: Option<&Value>) -> String {
    cell_width(value, MAX_TABLE_CELL_WIDTH)
}

fn cell_width(value: Option<&Value>, width: usize) -> String {
    clean_and_truncate(&text(value), width)
}

fn text(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "-".to_owned(),
        Some(Value::Bool(value)) => value.to_string(),
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::String(value)) => value.clone(),
        Some(value) => serde_json::to_string(value).unwrap_or_else(|_| "?".to_owned()),
    }
}

fn clean_and_truncate(value: &str, width: usize) -> String {
    let clean = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = if clean.is_empty() { "-" } else { &clean };
    if clean.chars().count() <= width {
        return clean.to_owned();
    }
    let mut truncated = clean
        .chars()
        .take(width.saturating_sub(1))
        .collect::<String>();
    truncated.push('…');
    truncated
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Default)]
    struct FlushTrackingWriter {
        bytes: Vec<u8>,
        flushes: usize,
    }

    impl std::io::Write for FlushTrackingWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.flushes += 1;
            Ok(())
        }
    }

    #[test]
    fn quiet_ids_cover_nested_mission_lists_and_augmented_deletes() {
        assert_eq!(ids(&json!({"mission": {"id": "mission"}})), ["mission"]);
        assert_eq!(ids(&json!([{"id": "a"}, {"session_id": "b"}])), ["a", "b"]);
        assert_eq!(
            ids(&json!({"archived_session_ids": [], "id": "project"})),
            ["project"]
        );
    }

    #[test]
    fn machine_output_is_exact() {
        let response = ToolResponse {
            value: json!({"id": "01", "name": "Runner"}),
            raw_json: r#"{"id":"01","name":"Runner"}"#.into(),
        };
        assert_eq!(
            machine_lines(&response, true, false, View::Generic).unwrap(),
            [r#"{"id":"01","name":"Runner"}"#]
        );
        assert_eq!(
            machine_lines(&response, false, true, View::Generic).unwrap(),
            ["01"]
        );
        assert!(machine_lines(&response, false, false, View::Generic).is_none());
    }

    #[test]
    fn project_and_role_views_are_curated() {
        let project = json!({"id": "project-id", "name": "Runner", "cwd": "/repo", "nested": {"ignored": true}});
        assert_eq!(
            render_default(View::ProjectList, &json!([project.clone()])),
            ["NAME    ID          PATH", "Runner  project-id  /repo"]
        );
        assert_eq!(
            render_default(View::Project, &project),
            ["NAME  Runner", "ID    project-id", "PATH  /repo"]
        );

        let role = json!({
            "id": "role-id", "handle": "coder", "display_name": "Coder", "runtime": "codex",
            "model": null, "effort": "high", "system_prompt": "first line\nsecond line",
            "activity": {"nested": true}
        });
        assert_eq!(
            render_default(View::RoleList, &json!([role.clone()])),
            [
                "HANDLE  NAME   RUNTIME  MODEL  EFFORT  ID",
                "coder   Coder  codex    -      high    role-id",
            ]
        );
        assert_eq!(
            render_default(View::Role, &role),
            [
                "HANDLE   coder",
                "NAME     Coder",
                "RUNTIME  codex",
                "MODEL    -",
                "EFFORT   high",
                "SPEED    inherit (Codex config)",
                "ID       role-id",
                "",
                "PROMPT",
                "first line",
                "second line",
            ]
        );
    }

    #[test]
    fn crew_views_hide_conventions_and_render_slots() {
        let crew = json!({
            "id": "crew-id", "name": "Peer",
            "system_prompt_addendum": "multi\nline",
            "members": [
                {"slot_handle": "coder", "runtime": "codex", "lead": true},
                {"slot_handle": "reviewer", "runtime": "claude-code", "lead": false}
            ]
        });
        assert_eq!(
            render_default(View::CrewList, &json!([crew.clone()])),
            [
                "NAME  ID       SLOTS",
                "Peer  crew-id  coder (codex), reviewer (claude-code)",
            ]
        );
        assert_eq!(
            render_default(View::Crew, &crew),
            ["NAME  Peer", "ID    crew-id"]
        );
        let show = json!({
            "crew": crew,
            "slots": [{
                "slot_handle": "coder", "lead": true, "runtime_override": null,
                "model_override": "gpt", "effort_override": null,
                "role": {"handle": "coder", "runtime": "codex", "model": null, "effort": "high"}
            }]
        });
        assert_eq!(
            render_default(View::CrewShow, &show),
            [
                "NAME  Peer",
                "ID    crew-id",
                "",
                "HANDLE  ROLE   RUNTIME  MODEL  EFFORT  SPEED",
                "coder   coder  codex    gpt    high    inherit (Codex config)",
            ]
        );
    }

    #[test]
    fn speed_readback_distinguishes_role_slot_and_session_choices() {
        let role = json!({"handle": "coder", "display_name": "Coder", "runtime": "codex", "codex_speed": "fast"});
        assert!(render_role(&role).contains(&"SPEED    fast".to_owned()));

        let show = json!({
            "crew": {"name": "Peer"},
            "slots": [
                {"slot_handle": "a", "role": role, "codex_speed_override": null},
                {"slot_handle": "b", "runtime_override": "codex", "codex_speed_override": "standard", "role": {"handle": "peer", "runtime": "claude-code"}},
                {"slot_handle": "c", "runtime_override": "codex", "codex_speed_override": null, "role": {"handle": "peer", "runtime": "claude-code", "codex_speed": "fast"}}
            ]
        });
        let lines = render_crew_show(&show).join("\n");
        assert!(lines.contains("fast (role)"));
        assert!(lines.contains("standard (slot)"));
        assert!(lines.contains("inherit (Codex config)"));

        let session = json!({"session_id": "s1", "agent_runtime": "codex", "agent_speed": "fast", "role_id": "role"});
        assert!(render_session_show(&session).contains(&"SPEED         fast".to_owned()));
        let inherited = json!({"id": "s2", "mission_id": "mission", "agent_runtime": "codex", "agent_speed": null, "role_id": "role"});
        assert!(render_session_show(&inherited)
            .iter()
            .any(|line| line.contains("default (Codex config)")));
        let response = ToolResponse {
            value: session.clone(),
            raw_json: serde_json::to_string(&session).unwrap(),
        };
        assert_eq!(
            machine_lines(&response, true, false, View::Generic).unwrap(),
            [serde_json::to_string(&session).unwrap()]
        );
    }

    #[test]
    fn mission_views_render_live_counts_sessions_asks_and_warnings() {
        let summary = json!({
            "id": "mission-id", "title": "CLI", "crew_name": "Peer", "status": "running",
            "project_id": null, "pending_ask_count": 1,
            "session_statuses": [
                ["s1", {"lifecycle": "running"}], ["s2", {"lifecycle": "stopped"}]
            ]
        });
        assert_eq!(
            render_default(View::MissionList, &json!([summary])),
            [
                "ID          TITLE  CREW  STATUS   LIVE  ASKS  PROJECT",
                "mission-id  CLI    Peer  running  1/2   1     -",
            ]
        );
        let show = json!({
            "mission": {"id": "mission-id", "title": "CLI", "status": "running", "crew_id": "crew-id", "project_id": null, "cwd": "/repo", "started_at": "2026-09-18T10:20:30Z",
                "linked_chat": {"session_id": "chat-id", "title": "Frontman", "archived": true, "reports": false}},
            "started_by": {"session_id": "chat-id", "title": "Frontman"},
            "phase": "needs_you",
            "crew": {"name": "Peer"},
            "live_session_count": 1,
            "sessions": [{"id": "session-id", "handle": "coder", "role_handle": "implementer", "lead": true, "runtime": "codex", "status": "running"}],
            "latest_session_status_by_handle": {"coder": {"state": "busy"}},
            "pending_asks": [{"question_id": "question-id", "asker": "coder", "prompt": "Ship\nnow?", "choices": ["yes", "no"]}],
            "recent_warnings": [{"ts": "2026-09-18T10:21:31Z", "from": "router", "message": "retry\nlater", "payload": {"nested": true}}]
        });
        assert_eq!(
            render_default(View::MissionShow, &show),
            [
                "ID          mission-id",
                "TITLE       CLI",
                "STATUS      running",
                "STATE       needs you",
                "CREW        Peer",
                "PROJECT     -",
                "CWD         /repo",
                "STARTED     2026-09-18T10:20:30Z",
                "STARTED BY  Frontman (chat-id)",
                "LINKED TO   Frontman (chat-id, archived), reports off",
                "",
                "HANDLE  ROLE         RUNTIME  STATUS   STATE  SESSION ID",
                "coder   implementer  codex    running  busy   session-id",
                "",
                "QUESTION ID  ASKER  PROMPT     CHOICES",
                "question-id  coder  Ship now?  yes, no",
                "",
                "RECENT WARNINGS",
                "10:21:31  router  retry later",
            ]
        );

        let interrupted = json!({
            "mission": {"id": "mission-id", "title": "CLI", "status": "running"},
            "phase": "interrupted",
            "interrupted_at": "2026-11-05T07:50:17.123456Z",
            "live_session_count": 1,
            "sessions": [{"id": "session-id", "handle": "coder", "role_handle": "implementer", "runtime": "codex", "status": "running"}],
            "latest_session_status_by_handle": {"coder": {"state": "interrupted"}}
        });
        let lines = render_default(View::MissionShow, &interrupted);
        assert_eq!(
            lines[3],
            format!(
                "STATE       interrupted (Runner restarted at {})",
                restart_time("2026-11-05T07:50:17.123456Z".parse().unwrap())
            )
        );
        assert!(restart_time("2026-11-05T19:57:00+00:00".parse().unwrap()).ends_with('M'));
        assert_eq!(
            lines[12],
            "coder   implementer  codex    running  interrupted  session-id"
        );
    }

    #[test]
    fn mission_list_and_show_distinguish_empty_and_stopped_sessions() {
        let cases: [(&str, &[&str], &str); 6] = [
            ("running", &[], "running"),
            ("running", &["stopped"], "stopped"),
            ("running", &["error"], "stopped"),
            ("running", &["running", "stopped"], "running"),
            ("completed", &[], "completed"),
            ("aborted", &[], "aborted"),
        ];
        for (status, lifecycles, expected) in cases {
            let session_statuses: Vec<_> = lifecycles
                .iter()
                .map(|lifecycle| json!(["session", {"lifecycle": lifecycle}]))
                .collect();
            let sessions: Vec<_> = lifecycles
                .iter()
                .map(|lifecycle| json!({"id": "session", "status": lifecycle}))
                .collect();
            let summary = json!({
                "id": "mission", "title": "CLI", "crew_name": null,
                "status": status, "session_statuses": session_statuses
            });
            let list = render_default(View::MissionList, &json!([summary]));
            assert_eq!(list[1].split_whitespace().nth(3), Some(expected));

            let show = json!({
                "mission": {"id": "mission", "status": status}, "crew": null,
                "live_session_count": lifecycles.iter().filter(|&&state| state == "running").count(),
                "sessions": sessions
            });
            assert!(render_default(View::MissionShow, &show)
                .iter()
                .any(|line| line
                    .strip_prefix("STATUS")
                    .is_some_and(|value| value.trim() == expected)));
        }
    }

    #[test]
    fn stopped_mission_and_command_status_are_rendered_for_humans() {
        let show = json!({
            "mission": {"id": "mission-id", "title": "CLI", "status": "running", "crew_id": "crew-id", "project_id": null, "cwd": "/repo", "started_at": "2026-09-18T10:20:30Z"},
            "crew": {"name": "Peer"},
            "live_session_count": 0,
            "sessions": [{"id": "session", "handle": "coder", "status": "stopped"}],
            "pending_asks": [],
            "recent_warnings": []
        });
        assert!(render_default(View::MissionShow, &show)
            .iter()
            .any(|line| line == "STATUS      stopped"));

        let status = json!({
            "cli_version": "0.10.0",
            "app_version": "0.10.0",
            "socket": "/tmp/runner.sock",
            "sidecar": "/Applications/Runner.app/Contents/MacOS/runner",
            "sidecar_present": true,
            "mode": "ipc",
            "command": {
                "state": "shadowed",
                "path": "/Applications/Runner.app/Contents/MacOS/runner",
                "shadowed_by": "/opt/homebrew/bin/runner"
            }
        });
        assert_eq!(
            render_default(View::Status, &status),
            [
                "CLI VERSION      0.10.0",
                "APP VERSION      0.10.0",
                "SOCKET           /tmp/runner.sock",
                "SIDECAR          /Applications/Runner.app/Contents/MacOS/runner",
                "SIDECAR PRESENT  true",
                "MODE             ipc",
                "",
                "COMMAND",
                "shadowed  /Applications/Runner.app/Contents/MacOS/runner",
                "shadowed by  /opt/homebrew/bin/runner",
            ]
        );
    }

    #[test]
    fn mutation_and_fallback_views_are_pinned() {
        let mission = json!({
            "mission": {
                "id": "mission-id", "title": "CLI", "status": "running", "crew_id": "crew-id",
                "crew_name": "Peer",
                "project_id": null, "cwd": "/repo", "started_at": "2026-09-18T10:20:30Z"
            },
            "goal": "multi\nline"
        });
        assert_eq!(
            render_default(View::Mission, &mission),
            [
                "ID       mission-id",
                "TITLE    CLI",
                "STATUS   running",
                "CREW     Peer",
                "PROJECT  -",
                "CWD      /repo",
                "STARTED  2026-09-18T10:20:30Z",
            ]
        );
        assert_eq!(
            render_default(
                View::Confirmation("Deleted project"),
                &json!({"id": "project-id", "nested": {"ignored": true}}),
            ),
            ["Deleted project project-id"]
        );
        assert_eq!(
            render_default(View::Generic, &json!({"nested": {"a": "one\ntwo"}})),
            [r#"nested  {"a":"one\ntwo"}"#]
        );
    }

    #[test]
    fn a_noted_answer_previews_its_choice_in_the_feed() {
        let feed = json!({
            "events": [
                {"event": {"id": "1", "ts": "2026-09-18T10:20:30Z", "kind": "signal", "from": "human", "to": null, "type": "human_response", "payload": {"question_id": "q", "choice": "yes", "note": "Only on Friday"}}}
            ],
            "skipped": [], "next_offset": 42
        });
        assert_eq!(
            render_default(View::MissionFeed, &feed),
            [
                "10:20:30  human -> all  human_response  yes",
                "next_offset  42",
            ]
        );
    }

    #[test]
    fn feed_and_session_views_are_one_line_per_row() {
        let feed = json!({
            "events": [
                {"event": {"id": "2", "ts": "2026-09-18T10:20:31Z", "kind": "signal", "from": "coder", "to": null, "type": "ask_lead", "payload": {"question": "Ship\nnow?"}}},
                {"event": {"id": "1", "ts": "2026-09-18T10:20:30Z", "kind": "message", "from": "human", "to": "coder", "payload": {"text": "go\nnow"}}}
            ],
            "skipped": [], "next_offset": 42
        });
        assert_eq!(
            render_default(View::MissionFeed, &feed),
            [
                "10:20:30  human -> coder  message  go now",
                "10:20:31  coder -> all  ask_lead  Ship now?",
                "next_offset  42",
            ]
        );
        let sessions = json!([{
            "session_id": "session-id", "agent_runtime": "codex", "handle": "coder",
            "title": null, "live_title": "Fix\nCLI", "display_name": "Coder", "status": "running", "activity": "working", "cwd": "/repo",
            "nested": {"ignored": true}
        }]);
        assert_eq!(
            render_default(View::SessionList, &sessions),
            [
                "ID          RUNTIME  ROLE   TITLE    STATUS   ACTIVITY  CWD",
                "session-id  codex    coder  Fix CLI  running  working   /repo",
            ]
        );
    }

    #[test]
    fn mission_feed_text_names_single_multiple_and_broadcast_recipients() {
        for (targets, label) in [
            (json!("coder"), "coder"),
            (json!(["coder", "reviewer"]), "coder, reviewer"),
            (json!(null), "all"),
            (json!([]), "all"),
        ] {
            let feed = json!({
                "events": [{"event": {"id": "1", "ts": "2026-09-18T10:20:30Z", "kind": "message", "from": "human", "to": targets, "payload": {"text": "check"}}}],
                "next_offset": 42
            });
            let line = format!("10:20:30  human -> {label}  message  check");
            assert_eq!(
                render_default(View::MissionFeed, &feed),
                [line.clone(), "next_offset  42".into()]
            );
            let mut output = Vec::new();
            write_feed_events(&feed, false, false, &mut output).unwrap();
            assert_eq!(String::from_utf8(output).unwrap(), format!("{line}\n"));
        }
    }

    #[test]
    fn follow_json_lines_carry_their_own_resume_offset() {
        let feed = json!({
            "events": [
                {"next_offset": 20, "event": {"id": "2", "ts": "2026-09-18T10:20:31Z", "kind": "signal", "from": "coder", "type": "ask_lead", "payload": {}}},
                {"next_offset": 10, "event": {"id": "1", "ts": "2026-09-18T10:20:30Z", "kind": "message", "from": "human", "payload": {"text": "go"}}}
            ],
            "next_offset": 20
        });
        let mut writer = FlushTrackingWriter::default();
        write_feed_events(&feed, true, false, &mut writer).unwrap();
        assert_eq!(writer.flushes, 2);
        let lines = String::from_utf8(writer.bytes).unwrap();
        let parsed = lines
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0]["id"], "1");
        assert_eq!(parsed[0]["next_offset"], 10);
        assert_eq!(parsed[1]["id"], "2");
        assert_eq!(parsed[1]["next_offset"], 20);
    }

    #[test]
    fn every_table_collapses_whitespace_truncates_and_prints_null_as_dash() {
        let long = "x".repeat(60);
        let rendered = table(
            &["A", "B", "C"],
            vec![vec!["one\ntwo".into(), long, "-".into()]],
        );
        assert_eq!(rendered[1].lines().count(), 1);
        assert!(rendered[1].contains("one two"));
        assert!(rendered[1].contains('…'));
        assert!(rendered[1].ends_with('-'));
    }

    #[test]
    fn session_archive_confirmation_lists_archived_linked_missions_when_present() {
        assert_eq!(
            render_default(View::SessionArchive, &json!({"session_id": "01S"})),
            vec!["Archived session 01S"]
        );
        assert_eq!(
            render_default(
                View::SessionArchive,
                &json!({"session_id": "01S", "archived_mission_ids": []})
            ),
            vec!["Archived session 01S"]
        );
        assert_eq!(
            render_default(
                View::SessionArchive,
                &json!({"session_id": "01S", "archived_mission_ids": ["01M1"]})
            ),
            vec!["Archived session 01S and 1 linked mission (01M1)"]
        );
        assert_eq!(
            render_default(
                View::SessionArchive,
                &json!({"session_id": "01S", "archived_mission_ids": ["01M1", "01M2"]})
            ),
            vec!["Archived session 01S and 2 linked missions (01M1, 01M2)"]
        );
        assert_eq!(
            render_default(
                View::Confirmation("Deleted project"),
                &json!({
                    "id": "project-fixture",
                    "archived_mission_ids": ["mission-fixture"],
                    "archived_session_ids": ["session-fixture"]
                })
            ),
            vec!["Deleted project project-fixture"]
        );
    }
}

#[cfg(test)]
mod role_change_tests {
    use super::*;
    #[test]
    fn quiet_role_change_prints_the_handle_without_changing_session_ids() {
        let value = serde_json::json!({"mission_id":"mission", "session_id":"session", "handle":"worker-2"});
        let response = ToolResponse {
            raw_json: value.to_string(),
            value,
        };
        assert_eq!(
            machine_lines(&response, false, true, View::RoleChange("Added role")).unwrap(),
            vec!["worker-2"]
        );
        assert_eq!(
            render_default(View::RoleChange("Added role"), &response.value),
            vec!["Added role worker-2"]
        );
        assert_eq!(
            machine_lines(&response, false, true, View::SessionShow).unwrap(),
            vec!["session"]
        );
    }

    #[test]
    fn worktree_views_print_path_table_and_removal() {
        let created = serde_json::json!({
            "path": "/repo/.worktrees/feat-x",
            "branch": "feat/x",
            "main_checkout": "/repo",
            "created": true,
        });
        assert_eq!(
            render_default(View::WorktreeCreate, &created),
            vec!["/repo/.worktrees/feat-x"]
        );
        assert_eq!(
            machine_lines(
                &ToolResponse {
                    raw_json: created.to_string(),
                    value: created.clone()
                },
                false,
                true,
                View::WorktreeCreate
            )
            .unwrap(),
            vec!["/repo/.worktrees/feat-x"]
        );

        let listed = serde_json::json!({
            "main_checkout": "/repo",
            "worktrees": [
                {
                    "path": "/repo",
                    "branch": "main",
                    "commit": "abc1234",
                    "kind": "main",
                    "locked": false,
                    "prunable": false,
                    "managed": false
                },
                {
                    "path": "/repo/.worktrees/feat-x",
                    "branch": "feat/x",
                    "commit": "abc1234",
                    "kind": "linked",
                    "locked": false,
                    "prunable": false,
                    "managed": true
                },
                {
                    "path": "/outside/wt",
                    "branch": null,
                    "commit": "abc1234",
                    "kind": "linked",
                    "locked": true,
                    "prunable": true,
                    "managed": false
                }
            ]
        });
        assert_eq!(
            render_default(View::WorktreeList, &listed),
            vec![
                "BRANCH      KIND    RUNNER   STATE             PATH",
                "main        main    -        ok                /repo",
                "feat/x      linked  managed  ok                /repo/.worktrees/feat-x",
                "(detached)  linked  -        locked, prunable  /outside/wt",
            ]
        );

        let removed = serde_json::json!({
            "path": "/repo/.worktrees/feat-x",
            "branch": "feat/x"
        });
        assert_eq!(
            render_default(View::WorktreeRemove, &removed),
            vec!["Removed worktree /repo/.worktrees/feat-x"]
        );
    }
}
