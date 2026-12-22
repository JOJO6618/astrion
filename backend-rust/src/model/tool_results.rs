//! Model-only projection. Keep the original result available to the UI, citations,
//! checkpoints, media resolution, read-before-edit checks and approval evidence.
use crate::runtime::tool_loading::target_name;
use serde_json::{Map, Value};
use std::{borrow::Cow, collections::HashMap};

mod files;
mod sources;

type Fields = Map<String, Value>;

/// Chat replay and child agents omit the name on the result. Resolve by ID,
/// including indirect calls, without changing the assistant's original call.
pub(crate) fn projected(messages: &[Value]) -> impl Iterator<Item = Cow<'_, Value>> {
    let mut calls = HashMap::new();
    messages.iter().map(move |row| {
        if row["role"] == "assistant" {
            calls.clear();
            for call in row["tool_calls"].as_array().into_iter().flatten() {
                if let (Some(id), Some(name)) = (call["id"].as_str(), target_name(call)) {
                    calls.insert(id, name);
                }
            }
        }
        if row["role"] != "tool" {
            return Cow::Borrowed(row);
        }
        let target = row["tool_call_id"].as_str().and_then(|id| calls.remove(id));
        let name = target.as_deref().or_else(|| row["name"].as_str());
        let text = name.and_then(|name| format_result(name, row["content"].as_str()?));
        let media = row.get("_tool_media").and_then(Value::as_array);
        if text.is_none() && media.is_none() {
            return Cow::Borrowed(row);
        }
        // Avoid cloning the potentially large raw result just to overwrite it.
        let mut fields: Fields = row
            .as_object()
            .expect("tool row")
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "content" | "metadata" | "media_refs" | "_tool_media"))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        let text = text.unwrap_or_else(|| row["content"].as_str().unwrap_or_default().to_owned());
        let content = if let Some(parts) = media.filter(|parts| !parts.is_empty()) {
            let mut blocks = vec![serde_json::json!({"type":"text", "text":text})];
            blocks.extend_from_slice(parts);
            Value::Array(blocks)
        } else { Value::String(text) };
        fields.insert("content".into(), content);
        let result = Value::Object(fields);
        Cow::Owned(result)
    })
}

pub(crate) fn for_request(messages: &[Value]) -> Cow<'_, [Value]> {
    if !messages.iter().any(|row| row["role"] == "tool") {
        return Cow::Borrowed(messages);
    }
    Cow::Owned(projected(messages).map(Cow::into_owned).collect())
}

fn format_result(name: &str, raw: &str) -> Option<String> {
    // Older conversations already contain plain text. Never parse inner strings
    // as envelopes (in particular, JSON printed by a process is user data).
    if !raw.trim_start().starts_with('{') {
        return None;
    }
    let mut fields: Fields = serde_json::from_str(raw).ok()?;
    let mut parts = Vec::new();
    if let Some(success) = fields.get("success").and_then(Value::as_bool) {
        fields.shift_remove("success");
        parts.push(if success { "OK" } else { "ERROR" }.to_owned());
    } else if !matches!(
        name,
        "search_chat_memory"
            | "read_chat_memory"
            | "search_chat_history"
            | "read_chat_history"
            | "git_review_changes"
            | "git_review_diff"
            | "git_review_read"
    ) {
        return None;
    }
    let body = match name {
        "read_file" | "read_skill" | "recall_project_memory" => files::read(&mut fields),
        "write_file" | "edit_file" => files::write(&mut fields),
        "run_command" | "terminal_input" | "terminal_snapshot" => process(&mut fields),
        "sleep" if fields.get("result").is_some_and(Value::is_object) => {
            let Value::Object(mut result) = fields.shift_remove("result")? else {
                return None;
            };
            let output = process(&mut result);
            fields.shift_remove("mode");
            if result.get("command_id") == fields.get("command_id") {
                result.shift_remove("command_id");
            }
            result.shift_remove("success");
            parts.extend(lines(result));
            output
        }
        "web_search" => sources::search(&mut fields),
        "extract_webpage" => sources::extract(&mut fields),
        "search_skills" | "search_project_memory" if has_text(&fields, "content") => {
            omit(&mut fields, &["results", "summary", "count", "keywords"]);
            take_text(&mut fields, "content")
        }
        "conversation_review" | "read_chat_memory" => take_text(&mut fields, "content"),
        "load_tools" => sources::definitions(&mut fields),
        "ask_user" => {
            if fields.get("status") == fields.get("answer_status") {
                fields.shift_remove("answer_status");
            }
            if fields.get("message") == fields.get("answer_text") {
                fields.shift_remove("answer_text");
            }
            take_text(&mut fields, "message")
        }
        "view_image" | "view_video" | "read_mediafile" => {
            omit(&mut fields, &["media_ref", "media_refs"]);
            None
        }
        "todo_create" | "todo_update_task" => sources::todo(&mut fields),
        "get_sub_agent_status" | "create_sub_agent" => {
            sources::agents(&mut fields);
            None
        }
        "list_remote_workspaces" => sources::remote_workspaces(&mut fields),
        "git_review_read" | "git_review_diff" => files::git_lines(&mut fields),
        _ if name.starts_with("browser_") => sources::browser(&mut fields),
        _ if name.starts_with("mcp__") => sources::mcp(&mut fields),
        _ => None,
    };
    // Carry new fields by default. In particular, never hide warnings on a
    // successful operation, partial failures, permission changes or remote IDs.
    parts.extend(lines(fields));
    if let Some(text) = body {
        parts.push(text);
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("\n"))
}

fn process(fields: &mut Fields) -> Option<String> {
    if !fields.get("output").is_some_and(Value::is_string) {
        return None;
    }
    omit(
        fields,
        &[
            "command",
            "output_wait",
            "last_event_time",
            "lines_returned",
        ],
    );
    if fields.get("status").is_some_and(|v| v == "completed") {
        omit(fields, &["timeout", "status"]);
    }
    for key in ["truncated", "echo_loop_detected", "run_in_background"] {
        if fields.get(key).is_some_and(|v| v == false) {
            fields.shift_remove(key);
        }
    }
    if let Some(archive) = fields
        .get_mut("edit_archive")
        .and_then(Value::as_object_mut)
    {
        omit(archive, &["sha256", "size"]);
        for file in archive
            .get_mut("files")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(file) = file.as_object_mut() {
                file.shift_remove("lines");
            }
        }
    }
    take_text(fields, "output").map(|s| {
        if s.is_empty() {
            "[no_output]".into()
        } else {
            s
        }
    })
}

fn omit(fields: &mut Fields, keys: &[&str]) {
    for key in keys {
        fields.shift_remove(*key);
    }
}

fn has_text(fields: &Fields, key: &str) -> bool {
    fields
        .get(key)
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
}

fn take_text(fields: &mut Fields, key: &str) -> Option<String> {
    if !fields.get(key)?.is_string() {
        return None;
    }
    match fields.shift_remove(key)? {
        Value::String(s) => Some(s),
        _ => None,
    }
}

/// Render small receipts and unknown extension fields without JSON string escaping.
/// Keep nested structured data intact where its exact shape is significant.
fn lines(fields: Fields) -> impl Iterator<Item = String> {
    fields.into_iter().filter_map(|(key, value)| match value {
        Value::Null if !matches!(key.as_str(), "value" | "updated_value" | "old_value") => None,
        Value::String(s)
            if s.is_empty()
                && matches!(key.as_str(), "summary" | "message" | "answer" | "error") =>
        {
            None
        }
        Value::String(s) if matches!(key.as_str(), "message" | "summary") => Some(s),
        Value::String(s) => Some(format!("{key}: {s}")),
        Value::Object(row)
            if matches!(
                key.as_str(),
                "data"
                    | "plan"
                    | "state"
                    | "settings"
                    | "progress"
                    | "snapshot"
                    | "remote_source"
                    | "tab"
                    | "last_task"
                    | "filters"
            ) =>
        {
            Some(format!("{key}: {}", lines_for_record(row)))
        }
        Value::Array(items) if !items.is_empty() && items.iter().all(Value::is_object) => {
            let mut text = format!("{key} ({})", items.len());
            for item in items {
                if let Value::Object(row) = item {
                    text.push_str("\n- ");
                    text.push_str(&lines_for_record(row));
                }
            }
            Some(text)
        }
        other => Some(format!("{key}: {other:#}")),
    })
}

fn lines_for_record(fields: Fields) -> String {
    fields
        .into_iter()
        .filter_map(|(key, value)| match value {
            Value::Null => None,
            Value::String(s) if s.is_empty() => None,
            Value::String(s) => Some(format!("{key}={s}")),
            other => Some(format!("{key}={other:#}")),
        })
        .collect::<Vec<_>>()
        .join("  ")
}

#[cfg(test)]
#[path = "../../../test/2026-12-20_工具结果精简/projection.rs"]
mod tests;
