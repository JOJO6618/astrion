//! Keep the existing whole-response editor consistent with ordered display and protocol items.
use serde_json::{Value, json};

/// Preserve block identities and untouched prefix/suffix across a whole-message edit.
/// A replacement crossing several blocks is inserted at its first affected block.
fn redistribute(parts: &[String], replacement: &str) -> Vec<String> {
    if parts.is_empty() {
        return Vec::new();
    }
    let old: Vec<char> = parts.concat().chars().collect();
    let new: Vec<char> = replacement.chars().collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let end = old.len() - suffix;
    let mut position = 0;
    let mut inserted = false;
    parts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            let start = position;
            position += part.chars().count();
            let mut text: String = old[start..position.min(prefix).max(start)].iter().collect();
            if !inserted && (position > prefix || index + 1 == parts.len()) {
                text.extend(new[prefix..new.len() - suffix].iter());
                inserted = true;
            }
            if position > end {
                text.extend(old[start.max(end)..position].iter());
            }
            text
        })
        .collect()
}

pub(super) fn synchronize(message: &mut Value, text: &str) {
    if message["role"] != "assistant" {
        return;
    }
    let response = message["message_id"]
        .as_str()
        .unwrap_or("edited")
        .to_owned();
    if let Some(blocks) = message["display_blocks"].as_array_mut() {
        let parts: Vec<_> = blocks
            .iter()
            .filter(|block| block["type"] == "text")
            .map(|block| block["content"].as_str().unwrap_or_default().to_owned())
            .collect();
        let mut updated = redistribute(&parts, text).into_iter();
        for block in blocks.iter_mut().filter(|block| block["type"] == "text") {
            block["content"] = json!(updated.next().unwrap_or_default());
        }
        if parts.is_empty() && !text.is_empty() {
            let order = blocks
                .iter()
                .filter_map(|block| block["order"].as_u64())
                .max()
                .map_or(0, |n| n + 1);
            blocks.push(json!({"id":format!("{response}:edited-text"),"type":"text","content":text,"order":order}));
        }
    }
    for location in ["responses_output_items"] {
        // Stored responses state lives in metadata; accept root state too for in-memory callers.
        if message.get(location).is_some() {
            sync_items(&mut message[location], text);
        }
        if message["metadata"].get(location).is_some() {
            sync_items(&mut message["metadata"][location], text);
        }
    }
}

fn sync_items(items: &mut Value, text: &str) {
    let Some(items) = items.as_array_mut() else {
        return;
    };
    let parts: Vec<String> = items
        .iter()
        .filter(|item| item["type"] == "message" && item["role"] == "assistant")
        .flat_map(|item| item["content"].as_array().into_iter().flatten())
        .filter(|part| part["type"] == "output_text")
        .map(|part| part["text"].as_str().unwrap_or_default().to_owned())
        .collect();
    let mut updated = redistribute(&parts, text).into_iter();
    for item in items
        .iter_mut()
        .filter(|item| item["type"] == "message" && item["role"] == "assistant")
    {
        if let Some(content) = item["content"].as_array_mut() {
            for part in content
                .iter_mut()
                .filter(|part| part["type"] == "output_text")
            {
                part["text"] = json!(updated.next().unwrap_or_default());
                part["annotations"] = json!([]);
            }
        }
    }
    if parts.is_empty() && !text.is_empty() {
        items.push(json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}));
    }
}

#[cfg(test)]
#[path = "../../../test/2026-12-08_交错思考/content_edit.rs"]
mod tests;
