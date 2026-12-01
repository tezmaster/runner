use super::*;
use serde_json::json;

/// Resolve a standing crew by ID or exact name.
async fn resolve_standing(client: &impl Caller, target: &str) -> Result<String, CliError> {
    let crews: Vec<Value> = list(client, "standing_list", json!({})).await?;
    if let Some(row) = crews.iter().find(|row| field(row, "id") == Some(target)) {
        return Ok(field(row, "id").unwrap().to_owned());
    }
    let mut named = crews
        .iter()
        .filter(|row| field(row, "name") == Some(target));
    match (named.next(), named.next()) {
        (Some(row), None) => Ok(field(row, "id").unwrap().to_owned()),
        (None, _) => Err(CliError::usage(format!(
            "standing crew not found: {target}"
        ))),
        _ => Err(CliError::usage(format!(
            "ambiguous standing crew name: {target}"
        ))),
    }
}

pub(super) async fn run_standing(
    client: &impl Caller,
    command: &StandingCommand,
) -> Result<ToolResponse, CliError> {
    match command {
        StandingCommand::List => {
            let crews = call(client, "standing_list", json!({})).await?;
            let schedules = call(client, "standing_schedule_list", json!({})).await?;
            let watches = call(client, "standing_watch_list", json!({})).await?;
            let by_standing = |items: Value| {
                items
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|s| {
                        s.get("standing_id")
                            .and_then(Value::as_str)
                            .map(|id| (id.to_owned(), s.clone()))
                    })
                    .collect::<std::collections::HashMap<String, Value>>()
            };
            let by_schedule = by_standing(schedules.value);
            let by_watch = by_standing(watches.value);
            let mut crews = crews.value;
            if let Some(rows) = crews.as_array_mut() {
                for row in rows {
                    let id = row
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    row["schedule"] = by_schedule.get(&id).cloned().unwrap_or(Value::Null);
                    row["watch"] = by_watch.get(&id).cloned().unwrap_or(Value::Null);
                }
            }
            response(crews)
        }
        StandingCommand::Show { standing } => {
            let id = resolve_standing(client, standing).await?;
            let crew = call(client, "standing_get", json!({ "id": id })).await?;
            let schedule = call(
                client,
                "standing_schedule_get",
                json!({ "standing_id": crew.value["id"] }),
            )
            .await?;
            let watch = call(
                client,
                "standing_watch_get",
                json!({ "standing_id": crew.value["id"] }),
            )
            .await?;
            let history = call(
                client,
                "standing_trigger_history",
                json!({ "standing_id": crew.value["id"], "limit": 10 }),
            )
            .await?;
            let mut value = crew.value;
            value["schedule"] = schedule.value;
            value["watch"] = watch.value;
            value["history"] = history.value;
            response(value)
        }
        StandingCommand::Create {
            name,
            crew,
            specialty,
            goal,
            goal_file,
            limits,
        } => {
            let goal_template = read_text(goal.as_deref(), goal_file.as_deref(), "goal template")?;
            call(
                client,
                "standing_create",
                json!({
                    "name": name,
                    "crew": crew,
                    "specialty": specialty,
                    "goal_template": goal_template,
                    "action_limits": limits,
                }),
            )
            .await
        }
        StandingCommand::Update {
            standing,
            name,
            crew,
            specialty,
            goal,
            goal_file,
            limits,
            pause,
            unpause,
        } => {
            let id = resolve_standing(client, standing).await?;
            let goal_template = read_text(goal.as_deref(), goal_file.as_deref(), "goal template")?
                .map(|text| json!(text));
            let paused = match (pause, unpause) {
                (true, false) => Some(json!(true)),
                (false, true) => Some(json!(false)),
                _ => None,
            };
            let mut input = serde_json::Map::new();
            if let Some(name) = name {
                input.insert("name".into(), json!(name));
            }
            if let Some(crew) = crew {
                input.insert("crew".into(), json!(crew));
            }
            if let Some(specialty) = specialty {
                input.insert("specialty".into(), json!(specialty));
            }
            if let Some(goal_template) = goal_template {
                input.insert("goal_template".into(), goal_template);
            }
            if let Some(limits) = limits {
                input.insert("action_limits".into(), json!(limits));
            }
            if let Some(paused) = paused {
                input.insert("paused".into(), paused);
            }
            call(
                client,
                "standing_update",
                json!({ "id": id, "input": input }),
            )
            .await
        }
        StandingCommand::Delete { standing } => {
            let id = resolve_standing(client, standing).await?;
            call(client, "standing_delete", json!({ "id": id })).await
        }
        StandingCommand::Spawn { standing } => {
            let id = resolve_standing(client, standing).await?;
            call(client, "standing_spawn", json!({ "id": id })).await
        }
        StandingCommand::Schedule {
            standing,
            cron,
            timezone,
            hold,
        } => {
            let id = resolve_standing(client, standing).await?;
            call(
                client,
                "standing_schedule_set",
                json!({
                    "standing_id": id,
                    "cron_expr": cron,
                    "timezone": timezone,
                    "enabled": !hold,
                }),
            )
            .await
        }
        StandingCommand::Unschedule { standing } => {
            let id = resolve_standing(client, standing).await?;
            call(client, "standing_unschedule", json!({ "standing_id": id })).await
        }
        StandingCommand::Watch {
            standing,
            command,
            cwd,
            trigger,
            pattern,
            hold,
        } => {
            let id = resolve_standing(client, standing).await?;
            call(
                client,
                "standing_watch_set",
                json!({
                    "standing_id": id,
                    "command": command,
                    "cwd": cwd,
                    "trigger": trigger,
                    "pattern": pattern,
                    "enabled": !hold,
                }),
            )
            .await
        }
        StandingCommand::Unwatch { standing } => {
            let id = resolve_standing(client, standing).await?;
            call(client, "standing_unwatch", json!({ "standing_id": id })).await
        }
        StandingCommand::Memory {
            global,
            crew,
            command,
        } => {
            // Forget addresses entries by globally-unique ID and needs no
            // scope; the rest resolve one below.
            if let StandingMemoryCommand::Forget { id } = command {
                return call(client, "standing_memory_forget", json!({ "id": id })).await;
            }
            if let StandingMemoryCommand::Update { id, text } = command {
                return call(
                    client,
                    "standing_memory_update",
                    json!({ "id": id, "text": text }),
                )
                .await;
            }
            if let StandingMemoryCommand::Harvest { mission, crew } = command {
                let standing_id = resolve_standing(client, crew).await?;
                return call(
                    client,
                    "standing_memory_harvest",
                    json!({ "mission_id": mission, "standing_id": standing_id }),
                )
                .await;
            }
            let (scope_kind, scope_id) = match (global, crew) {
                (true, _) => ("global", None),
                (false, Some(target)) => {
                    let id = resolve_standing(client, target).await?;
                    ("standing", Some(id))
                }
                (false, None) => {
                    return Err(CliError::usage(
                        "standing memory needs --crew <id|name> or --global",
                    ))
                }
            };
            match command {
                StandingMemoryCommand::List => {
                    let mut entries = call(
                        client,
                        "standing_memory_list",
                        json!({ "scope_kind": "global", "scope_id": null }),
                    )
                    .await?
                    .value;
                    if scope_kind == "standing" {
                        let crew_entries = call(
                            client,
                            "standing_memory_list",
                            json!({ "scope_kind": "standing", "scope_id": scope_id }),
                        )
                        .await?
                        .value;
                        let mut merged = entries.as_array().cloned().unwrap_or_default();
                        merged.extend(crew_entries.as_array().cloned().unwrap_or_default());
                        entries = Value::Array(merged);
                    }
                    response(entries)
                }
                StandingMemoryCommand::Add { text, from_mission } => {
                    call(
                        client,
                        "standing_memory_add",
                        json!({
                            "scope_kind": scope_kind,
                            "scope_id": scope_id,
                            "text": text,
                            "source_mission_id": from_mission,
                        }),
                    )
                    .await
                }
                // Forget and Update return above: IDs are globally unique.
                StandingMemoryCommand::Forget { .. }
                | StandingMemoryCommand::Update { .. }
                | StandingMemoryCommand::Harvest { .. } => {
                    unreachable!("handled above")
                }
            }
        }
        StandingCommand::Export { standing, output } => {
            let id = resolve_standing(client, standing).await?;
            let exported = call(client, "standing_export", json!({ "id": id })).await?;
            if let Some(path) = output {
                let toml = exported.value.as_str().ok_or_else(|| CliError {
                    code: 1,
                    message: "standing_export returned no toml payload".into(),
                })?;
                let written = write_file_atomic(path, toml)?;
                response(json!({ "path": written }))
            } else {
                response(json!({ "toml": exported.value }))
            }
        }
        StandingCommand::Import { file } => {
            let toml = read_template_file(file)?;
            call(client, "standing_import", json!({ "toml": toml })).await
        }
    }
}
