use std::{collections::BTreeSet, path::Path};

use serde_json::{Value, json};
use crate::{conversation_db::Database, legacy::{LegacyDocument, LegacyKind}, workspace_catalog::RegisteredWorkspace};
use super::state::{self, Cursor, Input, State};

/// Only visible human communication participates in the Dream content cursor.
/// Tool activity, viewing a thread and runtime headers leave this projection unchanged.
pub(crate) fn dialogue(raw: Value) -> Result<Vec<Value>, String> {
    let document = LegacyDocument::from_value(raw).map_err(|e| e.to_string())?;
    let messages = if document.kind() == LegacyKind::Chat && !document.raw()["metadata"]["chat"].is_null() {
        document.chat_path(None).map_err(|e| e.to_string())?
    } else { document.raw()["messages"].as_array().cloned().unwrap_or_default() };
    let mut rows = Vec::new();
    for message in messages {
        let meta = &message["metadata"];
        let role = message["role"].as_str().unwrap_or_default();
        let source = meta["message_source"].as_str().filter(|s|!s.is_empty()).or_else(||meta["source"].as_str()).unwrap_or_default();
        let guidance = source == "guidance" && meta["runtime_guidance_original"].is_string();
        let human_source = matches!(source,"user"|"presend"|"user_input"|"human"|"manual"|"quick_entry");
        if !matches!(role, "user" | "assistant") || !guidance && (
            meta["hidden"] == true || meta["is_auto_generated"] == true || meta["runtime_injected"] == true
            || matches!(meta["visibility"].as_str(), Some("hidden" | "compact"))
            || !human_source && (!source.is_empty() || meta["starts_work"] == false)
        ) { continue; }
        let text = if guidance {
            meta["runtime_guidance_original"].as_str().unwrap_or_default().to_owned()
        } else { content_text(&message["content"]) };
        if text.trim().is_empty() { continue; }
        rows.push(json!({"role":role,"content":text,
            "id":message.get("message_id").or_else(|| message.get("id")),
            "timestamp":message.get("timestamp").or_else(|| message.get("created_at"))}));
    }
    Ok(rows)
}

pub(crate) fn content_text(value: &Value) -> String {
    if let Some(text) = value.as_str() { return text.to_owned(); }
    value.as_array().into_iter().flatten()
        .filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n")
}

fn timestamp(row: &Value) -> Option<f64> { parse_timestamp(&row["timestamp"]) }

fn parse_timestamp(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str().and_then(|s| {
        time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
            .ok().map(|t| t.unix_timestamp() as f64).or_else(|| {
                // Python's legacy naive timestamps represented the host's local time.
                s.replace(' ',"T").parse::<jiff::civil::DateTime>().ok()?
                    .to_zoned(jiff::tz::TimeZone::system()).ok().map(|time|time.timestamp().as_second() as f64)
            })
    }))
}

fn day(seconds: f64) -> Option<String> {
    jiff::Timestamp::from_second(seconds as i64).ok()
        .map(|t| t.to_zoned(jiff::tz::TimeZone::system()).date().to_string())
}

#[cfg(test)]
pub(super) fn collect(data:&Path,batch_dir:&Path,workspaces:&[RegisteredWorkspace],state:&State)->Result<Vec<Input>,String> {
    scan(data,batch_dir,workspaces,state).map(|(inputs,_)|inputs)
}

pub(super) fn scan(
    data: &Path, batch_dir: &Path, workspaces: &[RegisteredWorkspace], state: &State,
) -> Result<(Vec<Input>, Vec<String>), String> {
    let mut errors=Vec::new();
    let sources = workspaces.iter().map(|ws| (ws.id.clone(), ws.label.clone(), data.join("conversations").join(&ws.id)))
        .chain(std::iter::once(("chat".into(), "Chat".into(), data.join("chat/conversations"))));
    let mut inputs = Vec::new();
    let since = state.settings.enabled_at - state.settings.initial_lookback_days as f64 * 86_400.0;
    for (source, label, directory) in sources {
        if state.settings.excluded_sources.contains(&source) || !directory.join(crate::conversation_db::FILENAME).is_file() { continue; }
        let (database,rows)=match Database::open_read_only(&directory).and_then(|database|database.rows().map(|rows|(database,rows))) {
            Ok(value)=>value,Err(error)=>{errors.push(format!("{label}: {error}"));continue;}
        };
        for row in rows {
            let Some(id) = row["id"].as_str() else { continue };
            let raw=match database.read(id) {
                Ok(Some(raw))=>raw,Ok(None)=>continue,Err(error)=>{errors.push(format!("{source}/{id}: {error}"));continue;}
            };
            if raw["metadata"]["asta"] == true { continue; }
            // Old imports without message times use the saved content timestamp.
            let updated = parse_timestamp(&raw["updated_at"])
                .or_else(|| parse_timestamp(&raw["created_at"]));
            let messages=match dialogue(raw) {
                Ok(messages)=>messages,Err(error)=>{errors.push(format!("{source}/{id}: {error}"));continue;}
            };
            let key = format!("{source}/{id}");
            let hashes: Vec<_> = messages.iter().map(state::hash).collect();
            let previous = state.cursors.get(&key);
            if previous.is_some_and(|cursor| cursor.hashes == hashes) { continue; }
            let prefix = previous.map_or(0, |cursor| cursor.hashes.iter().zip(&hashes).take_while(|(a,b)| a == b).count());
            // Append-only threads retain their exact boundary. Edits/branch switches
            // intentionally export the whole current branch as newly relevant.
            let start = match previous {
                Some(cursor) if prefix == cursor.hashes.len() && hashes.len() >= prefix => prefix,
                Some(_) => 0,
                None => messages.iter().position(|message| timestamp(message).or(updated).is_some_and(|t| t >= since)).unwrap_or(messages.len()),
            };
            if start == messages.len() { continue; }
            let title = row["title"].as_str().unwrap_or("Untitled");
            let path = batch_dir.join(format!("input-{}.md", inputs.len() + 1));
            let mut text = format!("来源：{label}\n工作区：{source}\n标题：{title}\n对话 ID：{id}\n本次范围：第 {} 条至第 {} 条交流，内容改写时全文新增\n\n", start + 1, messages.len());
            let mut days = BTreeSet::new();
            let mut chars = 0;
            for (index, message) in messages.iter().enumerate() {
                if index == start { text.push_str("【本次新增，从下一条开始】\n"); }
                let body = message["content"].as_str().unwrap_or_default();
                text.push_str(&format!("<!-- message={} time={} -->\n{}：{}\n\n", message["id"], message["timestamp"], message["role"].as_str().unwrap_or_default(), body));
                if index >= start {
                    chars += body.chars().count();
                    if let Some(date) = timestamp(message).or(updated).and_then(day) { days.insert(date); }
                }
            }
            state::save_text(&path, &text)?;
            inputs.push(Input { source: source.clone(), conversation: id.into(), title: title.into(),
                path: path.to_string_lossy().into_owned(), start, chars, cursor: Cursor { hashes }, days });
        }
    }
    Ok((inputs,errors))
}
