//! Keep binary MCP content out of durable JSON and Web snapshots.
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use serde_json::{Value, json};
use std::path::Path;

fn decode(item: &Value) -> Option<(Vec<u8>, &'static str)> {
    if item["type"] != "image" {
        return None;
    }
    let data = item["data"].as_str()?;
    let bytes = STANDARD
        .decode(data)
        .or_else(|_| STANDARD_NO_PAD.decode(data))
        .ok()?;
    // Only serve raster images. Never trust a plugin-supplied content type or file path.
    let mime = match image::guess_format(&bytes).ok()? {
        image::ImageFormat::Png => "image/png",
        image::ImageFormat::Jpeg => "image/jpeg",
        image::ImageFormat::WebP => "image/webp",
        image::ImageFormat::Gif => "image/gif",
        image::ImageFormat::Bmp => "image/bmp",
        _ => return None,
    };
    Some((bytes, mime))
}

/// Replace a batch only after every image has been safely stored. Failed imports
/// keep their original inline content for the existing model replay path.
pub(crate) fn store(data: &Path, result: &mut Value) -> Result<(), String> {
    if let Some(raw) = result
        .get_mut("raw_result")
        .and_then(|r| r.get_mut("content"))
    {
        super::runtime::discard_image_bytes(raw);
    }
    let mut refs = Vec::new();
    for item in result["content"].as_array().into_iter().flatten() {
        if item["type"] != "image" {
            continue;
        }
        let (bytes, mime) = decode(item).ok_or("Unsupported MCP image")?;
        refs.push(crate::runtime::guidance::media::store_verified_media(
            data, &bytes, mime, "image", None,
        )?);
    }
    if !refs.is_empty() {
        result["media_refs"] = Value::Array(refs);
        super::runtime::discard_image_bytes(&mut result["content"]);
    }
    Ok(())
}

fn inline_result(message: &Value) -> Option<Value> {
    if message["role"] != "tool" {
        return None;
    }
    let text = message["content"].as_str()?;
    if !text.contains("\"tool_alias\"") || !text.contains("\"image\"") || !text.contains("\"data\"")
    {
        return None;
    }
    let result: Value = serde_json::from_str(text).ok()?;
    result["tool_alias"]
        .as_str()?
        .starts_with("mcp__")
        .then_some(result)
}

/// Project legacy images without touching the source message, database or media index.
pub(crate) fn project(message: &mut Value, conversation: &str, seq: usize) {
    let Some(mut result) = inline_result(message) else {
        return;
    };
    let Some(call) = message["tool_call_id"].as_str() else {
        return;
    };
    let indices: Vec<_> = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, item)| (item["type"] == "image" && item["data"].is_string()).then_some(i))
        .collect();
    if indices.is_empty() {
        return;
    }
    super::runtime::discard_image_bytes(&mut result["content"]);
    if let Some(raw) = result
        .get_mut("raw_result")
        .and_then(|r| r.get_mut("content"))
    {
        super::runtime::discard_image_bytes(raw);
    }
    result["legacy_images"] =
        json!({"conversation":conversation,"seq":seq,"call":call,"indices":indices});
    message["content"] = Value::String(result.to_string());
}

pub(crate) fn inline_image(
    message: &Value,
    call: &str,
    index: usize,
) -> Option<(Vec<u8>, &'static str)> {
    if message["tool_call_id"] != call {
        return None;
    }
    decode(&inline_result(message)?["content"][index])
}
