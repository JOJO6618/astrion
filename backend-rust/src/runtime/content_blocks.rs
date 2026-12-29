//! Current-attempt display projection, independent of the bounded event ring.
use serde_json::{Value, json};

pub(super) fn apply(blocks: &mut Vec<Value>, kind: &str, data: &Value, index: u64, timestamp: f64) {
    if matches!(kind, "api_request_start" | "stream_reset") {
        blocks.clear();
        return;
    }
    let block_kind = if kind.starts_with("thinking_") {
        "thinking"
    } else if kind.starts_with("text_") {
        "text"
    } else {
        return;
    };
    if kind.ends_with("_start") {
        if data["block_id"]
            .as_str()
            .is_some_and(|id| blocks.iter().any(|block| block["block_id"] == id))
        {
            return;
        }
        blocks.push(json!({
            "type":block_kind,"block_id":data["block_id"],"block_order":data["block_order"],
            "generation":data["thinking_generation"],"response_message_id":data["response_message_id"],
            "start_idx":index,"timestamp":timestamp,"content":"","streaming":data["streaming"] != false,
        }));
        if data["native_summary"] == true {
            blocks.last_mut().expect("just inserted")["native_summary"] = json!(true);
        }
        if let Some(origin) = data["file_origin"].as_str() {
            blocks.last_mut().expect("just inserted")["file_origin"] = json!(origin);
        }
        blocks.sort_by_key(|block| {
            block["block_order"]
                .as_u64()
                .unwrap_or_else(|| block["start_idx"].as_u64().unwrap_or_default())
        });
        return;
    }
    let target = if let Some(id) = data["block_id"].as_str() {
        blocks.iter_mut().find(|block| block["block_id"] == id)
    } else {
        blocks
            .iter_mut()
            .rev()
            .find(|block| block["type"] == block_kind)
    };
    let Some(block) = target else {
        return;
    };
    match kind {
        "thinking_chunk" | "text_chunk" => {
            if let Some(Value::String(content)) = block.get_mut("content") {
                content.push_str(data["content"].as_str().unwrap_or_default());
            }
        }
        "thinking_end" | "text_end" => {
            if let Some(content) = data["full_content"].as_str() {
                block["content"] = json!(content);
            }
            block["streaming"] = json!(false);
        }
        "thinking_summary" => {
            if data["generation"] == block["generation"]
                && data["revision"].as_u64().unwrap_or_default()
                    > block["summary"]["revision"].as_u64().unwrap_or_default()
            {
                block["summary"] = data.clone();
            }
        }
        _ => (),
    }
}

/// Only complete Responses sections have paragraph boundaries. Ordinary
/// reasoning and text deltas must still concatenate byte for byte.
pub(super) fn aggregate<'a>(parts: impl Iterator<Item = (&'a str, bool)>) -> String {
    let mut result = String::new();
    for (text, native) in parts {
        if native && !text.is_empty() && !result.is_empty() {
            result.push_str("\n\n");
        }
        result.push_str(text);
    }
    result
}

pub(super) fn partial(blocks: &[Value], model: &Value, status: &str) -> Option<Value> {
    let response = blocks
        .iter()
        .find_map(|block| block["response_message_id"].as_str())?;
    let blocks: Vec<_> = blocks
        .iter()
        .filter(|block| {
            block["response_message_id"] == response
                && block["content"]
                    .as_str()
                    .is_some_and(|text| !text.trim().is_empty())
        })
        .collect();
    if blocks.is_empty() {
        return None;
    }
    let content = |kind: &str| {
        aggregate(blocks.iter().filter(|block| block["type"] == kind).filter_map(|block| {
            Some((block["content"].as_str()?, block["native_summary"] == true))
        }))
    };
    Some(json!({
        "message_id":response,"role":"assistant","content":content("text"),"reasoning_content":content("thinking"),
        "display_blocks":blocks.iter().map(|block| json!({"id":block["block_id"],"type":block["type"],
            "content":block["content"],"order":block["block_order"],"file_origin":block["file_origin"]})).collect::<Vec<_>>(),
        "metadata":{"interrupted":true,"stopped":status == "stopped","model_key":model},
    }))
}

#[cfg(test)]
#[path = "../../../test/2026-12-08_交错思考/blocks.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../test/2026-12-28_MobileReadingPosition/native_sections.rs"]
mod native_sections;
