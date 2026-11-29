//! Branch and metadata mutations over the authoritative Chat message tree.
//!
//! The tree math lives in `legacy::tree`; this module only adds the service
//! contract around it: stable operation receipts, revision conflicts, network
//! notices, conversation settings and crash recovery.

use serde_json::{Map, Value, json};

use super::{
    ChatError,
    store::{ChatPaths, accumulated_usage},
};
use crate::{
    conversation_db::chat_delta::Messages,
    legacy::{LegacyChatTurn, LegacyDocument},
};

pub(super) const MAX_OPERATION_ID: usize = 128;

pub(super) enum Selection<'a> {
    Send {
        parent_id: Option<&'a str>,
        message: Value,
    },
    Regenerate {
        turn_id: &'a str,
    },
    EditAndSend {
        message_id: &'a str,
        content: &'a str,
    },
}

impl<'a> Selection<'a> {
    fn into_legacy(self) -> LegacyChatTurn<'a> {
        match self {
            Self::Send { parent_id, message } => LegacyChatTurn::Send { parent_id, message },
            Self::Regenerate { turn_id } => LegacyChatTurn::Regenerate { turn_id },
            Self::EditAndSend {
                message_id,
                content,
            } => LegacyChatTurn::EditAndSend {
                message_id,
                content,
            },
        }
    }
}

pub(super) fn operation_id_str(value: Option<&str>) -> Result<String, ChatError> {
    let value = value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ChatError::bad_request("A stable operation ID is required"))?;
    if value.chars().count() > MAX_OPERATION_ID {
        return Err(ChatError::bad_request("Operation ID is too long"));
    }
    Ok(value.to_owned())
}

pub(super) fn operation_id(value: Option<&Value>) -> Result<String, ChatError> {
    operation_id_str(value.and_then(Value::as_str))
}

enum MessageChange<'a> {
    Append,
    Replace(&'a str),
    Unchanged,
}

fn prior_receipt(
    raw: &Value,
    operation: &str,
    fingerprint: &str,
) -> Result<Option<Value>, ChatError> {
    let Some(previous) = raw["metadata"]["chat"]["commands"].get(operation) else {
        return Ok(None);
    };
    if previous["fingerprint"].as_str() != Some(fingerprint) {
        return Err(ChatError::conflict(
            "Operation ID reused for a different Chat command",
        ));
    }
    Ok(Some(previous["result"].clone()))
}

fn receipt(raw: &mut Value, operation: &str, fingerprint: String, value: Value) -> Value {
    let receipt = json!({"revision":raw["metadata"]["chat"]["revision"],"value":value});
    raw["metadata"]["chat"]["commands"][operation] = json!({
        "fingerprint":fingerprint, "result":receipt,
    });
    receipt
}

/// Commit the tree operation and original Python-compatible receipt together.
fn command(
    paths: &ChatPaths,
    id: &str,
    operation: &str,
    payload: &Value,
    initial: Option<Value>,
    expected_revision: Option<u64>,
    change: MessageChange<'_>,
    apply: impl FnOnce(&mut LegacyDocument) -> Result<Value, ChatError>,
) -> Result<Value, ChatError> {
    let create = initial.is_some();
    let raw = match initial {
        Some(raw) => raw,
        None => paths.read_raw(id)?,
    };
    let fingerprint = fingerprint(payload);
    if let Some(receipt) = prior_receipt(&raw, operation, &fingerprint)? {
        return Ok(receipt);
    }
    let before_count = message_rows(&raw)?.len();
    let mut document = LegacyDocument::from_value(raw)?;
    document.check_chat_revision(expected_revision)?;
    let value = apply(&mut document)?;
    let mut raw = document.into_raw();
    let receipt = receipt(&mut raw, operation, fingerprint, value);
    if create {
        paths.create(id, raw)?;
    } else {
        commit_change(paths, id, &raw, before_count, change)?;
    }
    Ok(receipt)
}

fn message_rows(raw: &Value) -> Result<&[Value], ChatError> {
    raw["messages"]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| ChatError::storage("Invalid Chat message rows"))
}

fn commit_change(
    paths: &ChatPaths,
    id: &str,
    raw: &Value,
    count: usize,
    change: MessageChange<'_>,
) -> Result<(), ChatError> {
    let rows = message_rows(raw)?;
    let invalid = || ChatError::storage("Invalid Chat message delta");
    let delta = match change {
        MessageChange::Append => Messages::Append(rows.get(count..).ok_or_else(invalid)?),
        MessageChange::Replace(message) if count == rows.len() => {
            let seq = rows
                .iter()
                .position(|row| row["message_id"] == message)
                .ok_or_else(invalid)?;
            Messages::Replace {
                seq,
                body: &rows[seq],
            }
        }
        MessageChange::Unchanged if count == rows.len() => Messages::Unchanged,
        _ => return Err(invalid()),
    };
    paths.commit_delta(id, count, raw, delta)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn begin(
    paths: &ChatPaths,
    id: &str,
    operation_id: &str,
    selection: Selection<'_>,
    initial: Option<Value>,
    revision: Option<u64>,
    presentation_id: Option<&str>,
    configured: &Value,
    updated_at: f64,
    user_initiated: bool,
) -> Result<Value, ChatError> {
    // Python's payload always carries these five keys (with null for unused
    // selectors). Fingerprints are compared byte-for-byte on canonical JSON, so
    // field names and nulls here are part of the durable compatibility contract.
    let input = selection.message();
    let refs = input
        .as_ref()
        .and_then(|message| message["media_refs"].as_array());
    let images = refs.is_some_and(|refs| refs.iter().any(|entry| entry["kind"] == "image"));
    let videos = refs.is_some_and(|refs| refs.iter().any(|entry| entry["kind"] == "video"));
    let payload = json!({
        "action": "begin",
        "parent_id": selection.parent_id(),
        "message": input,
        "regenerate_turn_id": selection.regenerate_turn_id(),
        "edit_message_id": selection.edit_message_id(),
    });
    command(
        paths,
        id,
        operation_id,
        &payload,
        initial,
        revision,
        MessageChange::Append,
        |document| {
            super::handoff::before_send(document.raw(), operation_id)?;
            let previous_leaf = document.raw()["metadata"]["chat"]["latest_leaf_id"].clone();
            let empty = document.raw()["messages"]
                .as_array()
                .is_none_or(Vec::is_empty);
            let mut raw = apply_configured(document.raw().clone(), configured)?;
            if images {
                raw["metadata"]["has_images"] = json!(true);
            }
            if videos {
                raw["metadata"]["has_videos"] = json!(true);
            }
            if empty && let Some(presentation) = presentation_id.filter(|value| !value.is_empty()) {
                raw["metadata"]["chat"]["handoff_presentation_id"] = json!(presentation);
            }
            let notice = if user_initiated && !empty {
                crate::conversation_idle::notice(&raw["metadata"], updated_at)
            } else {
                None
            };
            *document = LegacyDocument::from_value(raw)?;
            let turn_id = document.begin_chat_turn_with_notice(selection.into_legacy(), updated_at, notice)?;
            super::handoff::after_send(document, &previous_leaf)?;
            let raw = document.raw();
            let turn = raw["metadata"]["chat"]["turns"]
                .as_array()
                .and_then(|turns| turns.iter().find(|turn| turn["id"] == turn_id))
                .cloned()
                .ok_or_else(|| ChatError::storage("Chat begin receipt is incomplete"))?;
            Ok(turn)
        },
    )
}

/// Applies conversation-local settings before a turn begins. Validation happens
/// in the route before this helper runs.
fn apply_configured(mut raw: Value, configured: &Value) -> Result<Value, ChatError> {
    if let Some(settings) = configured.as_object()
        && !settings.is_empty()
    {
        let metadata = raw["metadata"]
            .as_object_mut()
            .ok_or_else(|| ChatError::bad_request("Chat metadata must be an object"))?;
        for (key, value) in settings {
            metadata.insert(key.clone(), value.clone());
        }
        if let Some(thinking) = settings.get("thinking_mode").and_then(Value::as_bool) {
            metadata.insert(
                "run_mode".into(),
                json!(if thinking { "thinking" } else { "fast" }),
            );
        }
    }
    Ok(raw)
}

impl Selection<'_> {
    fn parent_id(&self) -> Option<&str> {
        match self {
            Self::Send { parent_id, .. } => *parent_id,
            Self::Regenerate { .. } | Self::EditAndSend { .. } => None,
        }
    }

    fn message(&self) -> Option<Value> {
        match self {
            Self::Send { message, .. } => Some(message.clone()),
            Self::Regenerate { .. } => None,
            Self::EditAndSend { content, .. } => Some(json!({
                "role": "user",
                "content": content,
                "media_refs": [],
                "metadata": {"visibility":"chat","starts_work":true},
            })),
        }
    }

    fn regenerate_turn_id(&self) -> Option<&str> {
        match self {
            Self::Regenerate { turn_id } => Some(turn_id),
            Self::Send { .. } | Self::EditAndSend { .. } => None,
        }
    }

    fn edit_message_id(&self) -> Option<&str> {
        match self {
            Self::EditAndSend { message_id, .. } => Some(message_id),
            Self::Send { .. } | Self::Regenerate { .. } => None,
        }
    }
}

pub(super) fn append(
    paths: &ChatPaths,
    id: &str,
    turn_id: &str,
    message: Value,
    updated_at: f64,
    usage: Option<&Value>,
) -> Result<Option<Value>, ChatError> {
    let (message_id, payload) = append_payload(turn_id, &message)?;
    let mut committed_statistics = None;
    command(
        paths,
        id,
        &message_id,
        &payload,
        None,
        None,
        MessageChange::Append,
        |document| {
            let statistics = usage.and_then(|usage| {
                accumulated_usage(&document.raw()["token_statistics"], usage, true)
            });
            document.append_chat_messages(turn_id, vec![message], updated_at, statistics.as_ref())?;
            if statistics.is_some() {
                committed_statistics = Some(document.raw()["token_statistics"].clone());
            }
            Ok(json!({"message_id":message_id}))
        },
    )?;
    Ok(committed_statistics)
}

fn append_payload(turn_id: &str, message: &Value) -> Result<(String, Value), ChatError> {
    let message_id = message["message_id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| ChatError::bad_request("Persisted messages require a stable ID"))?
        .to_owned();
    // The message ID is Python's retry key, and timestamps are added by the
    // writer so they must not participate in the operation fingerprint.
    let mut stable_message = message.clone();
    if let Some(object) = stable_message.as_object_mut() {
        object.shift_remove("timestamp");
    }
    let payload = json!({
        "action":"append",
        "turn":turn_id,
        "message":stable_message,
    });
    Ok((message_id, payload))
}

pub(super) fn append_batch(
    paths: &ChatPaths,
    id: &str,
    turn_id: &str,
    messages: Vec<Value>,
    updated_at: f64,
    after: impl FnOnce(&mut Value),
) -> Result<(), ChatError> {
    let mut document = paths.read_document(id)?;
    let count = message_rows(document.raw())?.len();
    let revision = document.chat_revision()?;
    let mut receipts = Vec::new();
    let mut appended = Vec::new();
    for message in messages {
        let (operation, payload) = append_payload(turn_id, &message)?;
        let fingerprint = fingerprint(&payload);
        if prior_receipt(document.raw(), &operation, &fingerprint)?.is_some() {
            continue;
        }
        receipts.push((operation, fingerprint));
        appended.push(message);
    }
    document.append_chat_messages(turn_id, appended, updated_at, None)?;
    let mut raw = document.into_raw();
    for (index, (operation, fingerprint)) in receipts.into_iter().enumerate() {
        let revision = revision
            .checked_add(index as u64 + 1)
            .ok_or_else(|| ChatError::storage("Chat revision overflow"))?;
        raw["metadata"]["chat"]["commands"][&operation] = json!({
            "fingerprint":fingerprint,
            "result":{"revision":revision,"value":{"message_id":operation}},
        });
    }
    after(&mut raw);
    commit_change(paths, id, &raw, count, MessageChange::Append)
}

pub(super) fn finish(
    paths: &ChatPaths,
    id: &str,
    turn_id: &str,
    status: &str,
    updated_at: f64,
) -> Result<Value, ChatError> {
    let operation = format!("finish:{turn_id}:{status}");
    let payload = json!({"action":"finish","turn":turn_id,"status":status});
    command(
        paths,
        id,
        &operation,
        &payload,
        None,
        None,
        MessageChange::Unchanged,
        |document| {
            document.finish_chat_turn(turn_id, status, updated_at)?;
            super::handoff::after_finish(document, turn_id, status == "complete")?;
            Ok(Value::Null)
        },
    )
}

pub(super) fn edit(
    paths: &ChatPaths,
    id: &str,
    operation_id: &str,
    message_id: &str,
    content: &str,
    revision: Option<u64>,
    updated_at: f64,
) -> Result<Value, ChatError> {
    let payload = json!({"action":"edit","message_id":message_id,"content":content});
    command(
        paths,
        id,
        operation_id,
        &payload,
        None,
        revision,
        MessageChange::Replace(message_id),
        |document| {
            document.edit_chat_message(message_id, content, updated_at)?;
            super::handoff::after_edit(document)?;
            Ok(json!({"message_id": message_id}))
        },
    )
}

pub(super) fn recover(
    paths: &ChatPaths,
    id: &str,
    turn_id: &str,
    status: &str,
    updated_at: f64,
) -> Result<Value, ChatError> {
    recover_with_partial(paths, id, turn_id, status, updated_at, None, false)
}

pub(super) fn recover_with_partial(
    paths: &ChatPaths,
    id: &str,
    turn_id: &str,
    status: &str,
    updated_at: f64,
    partial: Option<Value>,
    observed_finish: bool,
) -> Result<Value, ChatError> {
    // Python's recovery mutates the document directly instead of writing a
    // command receipt; keep the same on-disk shape and rely on turn state for
    // idempotence.
    let mut document = paths.read_document(id)?;
    let before_count = message_rows(document.raw())?.len();
    let Some(turn) = document.raw()["metadata"]["chat"]["turns"]
        .as_array()
        .and_then(|turns| turns.iter().find(|turn| turn["id"] == turn_id))
        .cloned()
    else {
        return Ok(json!({"turn_id": turn_id, "status": status, "recovered": false}));
    };
    if turn["status"] != "running" {
        return Ok(json!({"turn_id": turn_id, "status": turn["status"], "recovered": false}));
    }
    {
        let tip = turn["tip_id"]
            .as_str()
            .or_else(|| turn["parent_id"].as_str())
            .ok_or_else(|| ChatError::storage("Chat turn has no path root"))?;
        let path = document.chat_path(Some(tip))?;
        let tool_tail = path.iter().rposition(|message| message["role"] != "tool");
        if let Some(index) = tool_tail
            && path[index]["role"] == "assistant"
            && path[index]["metadata"]["chat"]["turn_id"] == turn_id
        {
            let mut missing = crate::legacy::interrupted_chat_tool_results(&path[index], &path[index + 1..]);
            for message in &mut missing {
                message["message_id"] = json!(format!("msg_{}", uuid::Uuid::new_v4().simple()));
            }
            document.append_chat_messages(turn_id, missing, updated_at, None)?;
        }
        // While tools run, the latest display can still contain the already
        // persisted assistant. Do not append it again when cancelling tools.
        if let Some(message) = partial
            && !path.iter().any(|node| node["message_id"] == message["message_id"])
        {
            document.append_chat_messages(turn_id, vec![message], updated_at, None)?;
        }
        document.close_chat_turn(turn_id, status, updated_at, observed_finish)?;
        super::handoff::after_finish(&mut document, turn_id, false)?;
    }
    let raw = document.into_raw();
    let revision = raw["metadata"]["chat"]["revision"].clone();
    commit_change(paths, id, &raw, before_count, MessageChange::Append)?;
    Ok(json!({
        "turn_id": turn_id,
        "status": status,
        "recovered": true,
        "revision": revision,
    }))
}

pub(super) fn set_network(
    paths: &ChatPaths,
    id: &str,
    operation_id: &str,
    enabled: bool,
    updated_at: f64,
) -> Result<Value, ChatError> {
    let payload = json!({"action":"network","enabled":enabled});
    let fingerprint = fingerprint(&payload);
    paths.update_header(id, |raw, _| {
        if let Some(previous) = prior_receipt(raw, operation_id, &fingerprint)? {
            return Ok(previous);
        }
        let metadata = raw["metadata"].as_object_mut().expect("validated metadata");
        if metadata["network_enabled"].as_bool() != Some(enabled) {
            let revision = metadata["network_revision"].as_u64().unwrap_or(0) + 1;
            metadata.insert("network_enabled".into(), json!(enabled));
            metadata.insert("network_revision".into(), json!(revision));
            metadata["pending_network_notices"]
                .as_array_mut()
                .ok_or_else(|| ChatError::storage("Invalid Chat network notice queue"))?
                .push(json!({"revision":revision,"enabled":enabled}));
            let chat_revision = metadata["chat"]["revision"].as_u64().unwrap_or(0) + 1;
            metadata["chat"]["revision"] = json!(chat_revision);
            raw["updated_at"] = json!(crate::chat_mode::store::timestamp(updated_at)?);
        }
        let value = json!({"enabled":raw["metadata"]["network_enabled"],
            "revision":raw["metadata"]["network_revision"]});
        Ok(receipt(raw, operation_id, fingerprint, value))
    })
}

/// Turns pending network notices into hidden user messages in the current turn.
pub(super) fn consume_network_notices(
    paths: &ChatPaths,
    id: &str,
    turn_id: &str,
    updated_at: f64,
) -> Result<bool, ChatError> {
    let (raw, _) = paths.read_header(id)?;
    let notices = raw["metadata"]["pending_network_notices"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if notices.is_empty() {
        return Ok(false);
    }
    let messages: Vec<_> = notices
        .iter()
        .map(|notice| {
            let revision = notice["revision"].as_u64().unwrap_or_default();
            let enabled = notice["enabled"].as_bool().unwrap_or(true);
            json!({
                "message_id": format!("msg_net_{revision}"),
                "role": "user",
                "content": format!(
                    "[Chat 联网设置更新] 联网已{}。请按当前联网状态继续。",
                    if enabled { "开启" } else { "关闭" }
                ),
                "metadata": {
                    "visibility": "hidden",
                    "hidden": true,
                    "starts_work": false,
                    "message_source": "network",
                    "network_revision": revision,
                },
            })
        })
        .collect();
    append_batch(paths, id, turn_id, messages, updated_at, |raw| {
        raw["metadata"]["pending_network_notices"] = json!([]);
    })?;
    Ok(true)
}

pub(super) fn configure(
    paths: &ChatPaths,
    id: &str,
    settings: &Map<String, Value>,
    updated_at: f64,
) -> Result<Value, ChatError> {
    paths.update_header(id, |raw, _| {
        if raw["metadata"]["chat"]["active_turn_id"].as_str().is_some() {
            return Err(ChatError::conflict(
                "Model settings can change after the current generation",
            ));
        }
        let metadata = raw["metadata"]
            .as_object_mut()
            .ok_or_else(|| ChatError::bad_request("Chat metadata must be an object"))?;
        for (key, value) in settings {
            metadata.insert(key.clone(), value.clone());
        }
        if let Some(thinking) = settings.get("thinking_mode").and_then(Value::as_bool) {
            metadata.insert(
                "run_mode".into(),
                json!(if thinking { "thinking" } else { "fast" }),
            );
        }
        raw["updated_at"] = json!(crate::chat_mode::store::timestamp(updated_at)?);
        Ok(json!(settings))
    })
}

pub(super) fn compress_limit(
    paths: &ChatPaths,
    id: &str,
    tokens: Option<u64>,
    source: &str,
    updated_at: f64,
) -> Result<Value, ChatError> {
    paths.update_header(id, |raw, _| {
        let metadata = raw["metadata"]
            .as_object_mut()
            .ok_or_else(|| ChatError::bad_request("Chat metadata must be an object"))?;
        metadata.insert("compress_limit_tokens".into(), json!(tokens));
        metadata.insert("compress_limit_source".into(), json!(source));
        raw["updated_at"] = json!(crate::chat_mode::store::timestamp(updated_at)?);
        Ok(json!({"compress_limit_tokens":tokens,"compress_limit_source":source}))
    })
}

pub(super) fn register_presentation(
    paths: &ChatPaths,
    id: &str,
    presentation_id: Option<&str>,
    release: bool,
) -> Result<Value, ChatError> {
    if release {
        return Ok(json!({"success": true}));
    }
    let Some(presentation_id) = presentation_id.filter(|value| !value.is_empty()) else {
        return Err(ChatError::bad_request("Missing presentation identity"));
    };
    if presentation_id.chars().count() > 200 {
        return Err(ChatError::bad_request("Invalid presentation identity"));
    }
    let (_, count) = paths.read_header(id)?;
    if count == 0 {
        paths.update_header(id, |raw, _| {
            raw["metadata"]["chat"]["handoff_presentation_id"] = json!(presentation_id);
            Ok(())
        })?;
    }
    Ok(json!({"success": true}))
}

pub(super) fn active_turn(raw: &Value) -> Option<&str> {
    raw["metadata"]["chat"]["active_turn_id"]
        .as_str()
        .filter(|id| !id.is_empty())
}

fn fingerprint(payload: &Value) -> String {
    let mut canonical = String::new();
    write_canonical(payload, &mut canonical);
    let digest = ring::digest::digest(&ring::digest::SHA256, canonical.as_bytes());
    digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn write_canonical(value: &Value, output: &mut String) {
    match value {
        Value::Null => output.push_str("null"),
        Value::Bool(value) => output.push_str(if *value { "true" } else { "false" }),
        Value::Number(value) => output.push_str(&value.to_string()),
        Value::String(value) => output.push_str(&serde_json::to_string(value).expect("string")),
        Value::Array(values) => {
            output.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_canonical(value, output);
            }
            output.push(']');
        }
        Value::Object(values) => {
            let mut keys: Vec<&String> = values.keys().collect();
            keys.sort();
            output.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                output.push_str(&serde_json::to_string(key).expect("key"));
                output.push(':');
                write_canonical(&values[key], output);
            }
            output.push('}');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fingerprint;
    use serde_json::json;

    #[test]
    fn canonical_fingerprint_ignores_object_order() {
        assert_eq!(
            fingerprint(&json!({"b":1,"a":[true,{"y":2,"x":1}]})),
            fingerprint(&json!({"a":[true,{"x":1,"y":2}],"b":1}))
        );
        assert_ne!(fingerprint(&json!({"a":1})), fingerprint(&json!({"a":2})));
    }
}

#[cfg(test)]
#[path = "../../../test/2026-11-27_Chat增量存储/delta.rs"]
mod delta_tests;
