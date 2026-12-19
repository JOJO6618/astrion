use super::{Fields, Value, has_text, lines, omit, take_text};

pub(super) fn extract(fields: &mut Fields) -> Option<String> {
    if !has_text(fields, "content") {
        return None;
    }
    // The generated summary copies the whole page. Only drop the citation
    // objects when the citation key is also available outside the array.
    if has_text(fields, "citation_id") {
        fields.shift_remove("citations");
    }
    omit(fields, &["summary", "char_count"]);
    take_text(fields, "content")
}

pub(super) fn search(fields: &mut Fields) -> Option<String> {
    let results = fields.get("results")?.as_array()?;
    let mut entries = Vec::new();
    for row in results {
        let title = row["title"].as_str()?;
        let url = row["url"].as_str()?;
        let id = row["citation_id"].as_str().filter(|s| !s.is_empty())?;
        let date = row["published_date"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|date| format!(" ({date})"))
            .unwrap_or_default();
        let content = row["content"].as_str()?;
        entries.push(format!("[{id}] {title}{date}\n{url}\n{content}"));
    }
    omit(fields, &["summary", "citations", "results", "query"]);
    if entries.is_empty() {
        return Some("[no results]".into());
    }
    Some(entries.join("\n\n"))
}

pub(super) fn definitions(fields: &mut Fields) -> Option<String> {
    // The full definitions are the model's reference for subsequent calls.
    // Format the array as a unit so even unfamiliar fields and wrappers survive.
    let tools = fields.get("tools")?.as_array()?;
    let definitions = serde_json::to_string_pretty(tools).ok()?;
    fields.shift_remove("tools");
    // Status lists are labels, separate from the JSON definition block.
    for key in ["loaded_now", "already_loaded", "unavailable"] {
        if let Some(names) = fields.get(key).and_then(Value::as_array)
            && let Some(names) = names.iter().map(Value::as_str).collect::<Option<Vec<_>>>()
        {
            if names.is_empty() {
                fields.shift_remove(key);
            } else {
                fields.insert(key.into(), Value::String(names.join(", ")));
            }
        }
    }
    Some(format!("\n```json\n{definitions}\n```"))
}

pub(super) fn browser(fields: &mut Fields) -> Option<String> {
    omit(fields, &["op", "media_ref", "media_refs", "image_base64"]);
    if fields
        .get("notes")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty)
    {
        fields.shift_remove("notes");
    }
    let snapshot = fields.get_mut("snapshot")?.as_object_mut()?;
    let body = take_text(snapshot, "text")?;
    if snapshot.get("truncated").is_some_and(|v| v == false) {
        snapshot.shift_remove("truncated");
    }
    Some(body)
}

pub(super) fn mcp(fields: &mut Fields) -> Option<String> {
    if !fields.get("content").is_some_and(Value::is_array) {
        return None;
    }
    let Value::Array(blocks) = fields.shift_remove("content")? else {
        return None;
    };
    let mut parts = Vec::new();
    for mut block in blocks {
        match block["type"].as_str() {
            Some("text") if block["text"].is_string() => {
                let object = block.as_object_mut()?;
                let text = take_text(object, "text")?;
                object.shift_remove("type");
                if !object.is_empty() {
                    parts.push(format!("{block:#}"));
                }
                parts.push(text);
            }
            Some("image" | "audio") => {
                block.as_object_mut()?.shift_remove("data");
                parts.push(format!("{block:#}"));
            }
            _ => parts.push(format!("{block:#}")),
        }
    }
    if let Some(value) = fields
        .shift_remove("structured_content")
        .filter(|v| !v.is_null())
    {
        let duplicate = parts
            .iter()
            .any(|part| serde_json::from_str::<Value>(part).is_ok_and(|parsed| parsed == value));
        if !duplicate {
            parts.push(format!("{value:#}"));
        }
    }
    // raw_result is another copy of the MCP response. Keep extension fields.
    if let Some(raw) = fields.get_mut("raw_result").and_then(Value::as_object_mut) {
        omit(raw, &["content", "structuredContent", "isError"]);
        if raw.is_empty() {
            fields.shift_remove("raw_result");
        }
    }
    omit(
        fields,
        &[
            "media_refs",
            "tool_alias",
            "transport",
            "preview",
            "is_error",
        ],
    );
    if parts.iter().any(|p| !p.is_empty()) {
        fields.shift_remove("message");
    }
    Some(parts.join("\n"))
}

pub(super) fn todo(fields: &mut Fields) -> Option<String> {
    let key = if fields.contains_key("todo_list") {
        "todo_list"
    } else {
        "data"
    };
    let todo = fields.get_mut(key)?.as_object_mut()?;
    let mut tasks = Vec::new();
    for task in todo.get("tasks")?.as_array()? {
        let status = match task["status"].as_str()? {
            "done" => "x",
            "pending" => " ",
            other => other,
        };
        tasks.push(format!(
            "{} [{status}] {}",
            task["index"].as_u64()?,
            task["title"].as_str()?
        ));
    }
    todo.shift_remove("tasks");
    if todo.get("forced_finish").is_some_and(|v| v == false) {
        todo.shift_remove("forced_finish");
    }
    let mut result = lines(std::mem::take(todo)).collect::<Vec<_>>();
    fields.shift_remove(key);
    result.extend(tasks);
    Some(result.join("\n"))
}

/// Only the positive lookup marker and UI timestamps are redundant. Keep
/// negative lookups, round ID, pending state, scope and the full final reply.
pub(super) fn agents(fields: &mut Fields) {
    fn compact(row: &mut Fields) {
        if row.get("status").is_some_and(Value::is_string) {
            omit(row, &["created_at", "updated_at"]);
            if row.get("found").is_some_and(|v| v == true) {
                row.shift_remove("found");
            }
        }
    }
    compact(fields);
    for record in fields
        .get_mut("results")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if let Some(row) = record.as_object_mut() {
            compact(row);
        }
    }
}

pub(super) fn remote_workspaces(fields: &mut Fields) -> Option<String> {
    let devices = fields.get("devices")?.as_array()?;
    let mut rows = Vec::new();
    for device in devices {
        let mut device = device.as_object()?.clone();
        let Value::Array(workspaces) = device.shift_remove("workspaces")? else {
            return None;
        };
        rows.push(format!(
            "{}  workspaces={}",
            super::lines_for_record(device),
            workspaces.len()
        ));
        for workspace in workspaces {
            let Value::Object(workspace) = workspace else {
                return None;
            };
            rows.push(format!("  - {}", super::lines_for_record(workspace)));
        }
    }
    fields.shift_remove("devices");
    Some(if rows.is_empty() {
        "devices: 0".into()
    } else {
        rows.join("\n")
    })
}
