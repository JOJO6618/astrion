//! Attach scoped local media to the model after the complete tool result batch.
use std::{borrow::Cow, collections::HashSet, path::Path};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::{
    legacy::media::{BlobStore, legacy_mime},
    runtime::guidance::media::store_tool_media,
};

pub(crate) const IMAGE: &str = "view_image";
pub(crate) const VIDEO: &str = "view_video";
pub(crate) const READ: &str = "read_mediafile";

pub(crate) fn definition(name: &str) -> Value {
    let description = match name {
        IMAGE => "将本地图片附加到模型上下文。支持 PNG、JPEG、GIF、WebP、BMP。",
        VIDEO => "将本地视频附加到模型上下文。支持 MP4、MOV、MKV、AVI、WebM。",
        _ => "读取工作区图片或视频，并附加到模型上下文。",
    };
    json!({"type":"function","function":{"name":name,"description":description,
        "parameters":{"type":"object","properties":{"path":{"type":"string"},"intent":{"type":"string"}},
            "required":["path"]}}})
}

pub(crate) fn execute(
    data: &Path,
    workspace: &Path,
    execution: &Path,
    aliases: &Value,
    name: &str,
    path: &str,
    images: bool,
    videos: bool,
) -> Value {
    execute_with_store(name, path, images, videos, |kind, mime| {
        store_tool_media(data, workspace, execution, aliases, path, kind, mime)
    })
}

/// Reuse the same media projection with an already scoped, read-only capability.
pub(crate) fn execute_with_reader(
    data: &Path, reader: &crate::tools::read_file::ReadFile,
    name: &str, path: &str, images: bool, videos: bool,
) -> Value {
    execute_with_store(name, path, images, videos, |kind, mime| {
        let bytes = reader.read_bytes(path)?;
        let limit = if kind == "image" { 10 * 1024 * 1024 } else { 50 * 1024 * 1024 };
        if bytes.is_empty() || bytes.len() > limit { return Err("媒体为空或超出大小限制。".into()); }
        crate::runtime::guidance::media::store_verified_media(data, &bytes, mime, kind, Some(path))
    })
}

fn execute_with_store(
    name: &str, path: &str, images: bool, videos: bool,
    store: impl FnOnce(&str, &str) -> Result<Value, String>,
) -> Value {
    let allowed = |kind| match name {
        IMAGE => kind == "image" && images,
        VIDEO => kind == "video" && videos,
        READ => (kind == "image" && images) || (kind == "video" && videos),
        _ => false,
    };
    let kind = legacy_mime(path)
        .filter(|(_, mime)| *mime != "image/avif")
        .or_else(|| {
            match Path::new(path)
                .extension()?
                .to_str()?
                .to_ascii_lowercase()
                .as_str()
            {
                "mkv" => Some(("video", "video/x-matroska")),
                "avi" => Some(("video", "video/x-msvideo")),
                _ => None,
            }
        });
    let Some((kind, mime)) = kind.filter(|(kind, _)| allowed(*kind)) else {
        return json!({"success":false,"error":"文件格式不受支持，或当前模型无法读取该类媒体。"});
    };
    match store(kind, mime) {
        Ok(reference) => {
            json!({"success":true,"path":path,"size":reference["size"],"media_ref":reference,"message":"媒体已附加。"})
        }
        Err(error) => json!({"success":false,"error":error}),
    }
}

pub(crate) fn annotate(message: &mut Value, result: &Value) {
    if result["media_ref"].is_object() {
        message["media_refs"] = json!([result["media_ref"]]);
    } else if result["media_refs"].is_array()
        && (result["tool_alias"].as_str().is_some_and(|name| name.starts_with("mcp__"))
            || result["media_refs"][0]["video_timestamp"].is_number())
    {
        message["media_refs"] = result["media_refs"].clone();
    } else {
        return;
    }
    message["metadata"]["media_refs"] = message["media_refs"].clone();
}

#[cfg(test)]
pub(crate) fn model_messages<'a>(
    messages: &'a [Value],
    data: &Path,
    images: bool,
    videos: bool,
) -> Cow<'a, [Value]> {
    project(messages, data, images, videos, false)
}

pub(crate) fn project<'a>(
    messages: &'a [Value], data: &Path, images: bool, videos: bool, local_video: bool,
) -> Cow<'a, [Value]> {
    if !images && !videos {
        return Cow::Borrowed(messages);
    }
    let calls: HashSet<_> = messages
        .iter()
        .filter(|row| row["role"] == "assistant")
        .flat_map(|row| row["tool_calls"].as_array().into_iter().flatten())
        .filter(|call| {
            crate::runtime::tool_loading::target_name(call).as_deref().is_some_and(|name| {
                matches!(name, IMAGE | VIDEO | READ | "browser_take_screenshot" | "computer_use") || name.starts_with("mcp__")
            })
        })
        .filter_map(|call| call["id"].as_str())
        .collect();
    if calls.is_empty() || !messages.iter().any(|row| row["role"] == "tool" && row["media_refs"].is_array()) {
        return Cow::Borrowed(messages);
    }
    let Some(store) = BlobStore::open(data) else {
        return Cow::Borrowed(messages);
    };
    let mut projected = Vec::with_capacity(messages.len());
    // Media payloads are built only in the outbound copy. A long conversation
    // may keep many video pages, so reserve the byte budget for the newest first.
    let mut pages = if local_video { super::video::replay_pages(messages, &store) } else { Default::default() };
    for (index, message) in messages.iter().enumerate() {
        if message["role"] == "tool" && message["tool_call_id"]
            .as_str()
            .is_some_and(|id| calls.contains(id))
        {
            if message["media_refs"][0]["video_timestamp"].is_number() {
                let mut row = message.clone();
                if let Some(parts) = pages.remove(&index) {
                    row["_video_parts"] = Value::Array(parts);
                } else {
                    row["content"] = json!("此视频页的音画未随本轮发送。如需分析，请按原时间段重新读取。");
                }
                projected.push(row);
                continue;
            }
            let mut parts = Vec::new();
            for reference in message["media_refs"].as_array().into_iter().flatten() {
                let Some(mime) = reference["mime_type"].as_str() else { continue; };
                let key = match reference["kind"].as_str() {
                    Some("image") if images && mime.starts_with("image/") => "image_url",
                    Some("video") if videos && mime.starts_with("video/") => "video_url",
                    _ => continue,
                };
                if let Some(bytes) = store.read(reference) {
                    parts.push(json!({"type":key, (key):{"url":format!("data:{mime};base64,{}", STANDARD.encode(bytes))}}));
                }
            }
            if !parts.is_empty() {
                let mut row = message.clone();
                row["_tool_media"] = Value::Array(parts);
                projected.push(row);
                continue;
            }
        }
        projected.push(message.clone());
    }
    Cow::Owned(projected)
}

/// Only request the target browser's generated PNG through its scoped media reader.
pub(crate) fn is_screenshot(path: &str) -> bool {
    path.replace('\\', "/").strip_prefix(".astrion/browser_screenshots/")
        .and_then(|name| name.strip_suffix(".png"))
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub(crate) fn store_screenshot(data: &Path, image: Option<Value>, path: &str) -> Result<Value, String> {
    let image = image.ok_or("无法读取截图。")?;
    let payload = image["image_url"]["url"].as_str()
        .and_then(|url| url.strip_prefix("data:image/png;base64,"))
        .ok_or("无法识别截图格式。")?;
    let bytes = STANDARD.decode(payload).map_err(|_| "截图数据损坏。")?;
    crate::runtime::guidance::media::store_verified_media(data, &bytes, "image/png", "image", Some(path))
}
