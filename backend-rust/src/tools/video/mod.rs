//! Client-side media inspection. Only scoped handles and verified remote copies enter here.
mod decode;
mod request;

use super::read_file::ReadFile;
pub(crate) use request::definition;
use serde_json::{Value, json};
use std::{
    fs::File,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::Semaphore;

static SLOTS: Semaphore = Semaphore::const_new(2);
const PAGE_BYTES: usize = 20 * 1024 * 1024;
struct Info {
    duration: f64,
    width: u32,
    height: u32,
    fps: Option<f64>,
    has_audio: bool,
}

pub(crate) fn is_video(path: &str) -> bool {
    matches!(
        Path::new(path)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "mp4" | "m4v" | "webm" | "mov" | "mkv" | "avi"
    )
}

pub(crate) async fn local(
    data: PathBuf,
    workspace: PathBuf,
    execution: PathBuf,
    aliases: &Value,
    path: &str,
    args: &Value,
) -> Value {
    let (root, source) = match aliases.get(path).and_then(Value::as_str) {
        Some(alias)
            if alias.starts_with(".astrion/conversation_assets/")
                && !alias.contains('\\')
                && !alias.split('/').any(|p| p == "..") =>
        {
            (workspace, alias)
        }
        Some(_) => return failure("媒体路径映射无效。"),
        None if Path::new(path).parent() == Some(Path::new(".astrion/user_upload")) => {
            (workspace, path)
        }
        None if Path::new(path).starts_with(&workspace)
            && !Path::new(path).starts_with(&execution) =>
        {
            (workspace, path)
        }
        None => (execution, path),
    };
    if !is_video(path) {
        return failure("不支持的视频文件类型。");
    }
    let source = source.to_owned();
    let storage = data.clone();
    let opened = tokio::task::spawn_blocking(move || {
        ReadFile::open(&root, &storage)?.open_registered_file(&source)
    })
    .await;
    match opened {
        Ok(Ok(file)) => inspect(&data, file, args, None)
            .await
            .unwrap_or_else(failure),
        _ => failure("无法打开视频，请检查路径和文件读取权限。"),
    }
}

pub(crate) async fn remote(data: &Path, bytes: Vec<u8>, args: &Value) -> Result<Value, String> {
    let (file, identity) = private_copy(bytes).await?;
    inspect(data, file, args, Some(identity)).await
}

// Only callers with an already authorized media payload may use this copy.
async fn private_copy(bytes: Vec<u8>) -> Result<(File, String), String> {
    let (file, identity) =
        tokio::task::spawn_blocking(move || -> std::io::Result<(File, String)> {
            use std::io::Write;
            let path = std::env::temp_dir().join(format!("astrion-video-{}", uuid::Uuid::new_v4()));
            let mut options = std::fs::OpenOptions::new();
            options.create_new(true).read(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.custom_flags(
                    windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE,
                );
            }
            let mut file = options.open(&path)?;
            #[cfg(unix)]
            std::fs::remove_file(path)?;
            file.write_all(&bytes)?;
            Ok((file, crate::conversation_transfer::sha256(&bytes)))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| "无法准备远程视频副本。")?;
    Ok((file, identity))
}

pub(crate) enum CoverSource {
    Handle(File),
    Media(Vec<u8>),
}

pub(crate) async fn cover(source: CoverSource) -> Result<Value, String> {
    let _permit = SLOTS.acquire().await.map_err(|e| e.to_string())?;
    tokio::time::timeout(Duration::from_secs(15), extract_cover(source))
        .await
        .map_err(|_| "视频封面提取超时。".to_owned())?
}

async fn extract_cover(source: CoverSource) -> Result<Value, String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut file = match source {
        CoverSource::Handle(file) => file,
        CoverSource::Media(bytes) => private_copy(bytes).await?.0,
    };
    let info = decode::probe(&mut file).await?;
    let scale = (512.0 / f64::from(info.width.max(info.height))).min(1.0);
    let side = |n| ((f64::from(n) * scale).round() as u32).max(1);
    let size = (side(info.width), side(info.height));
    let mut poster = None;
    for time in [(info.duration * 0.1).min(0.5), (info.duration * 0.35).min(3.0), 0.0] {
        let Ok(png) = decode::frame(&mut file, time, size, 2 * 1024 * 1024).await else { continue };
        let Ok(image) = image::load_from_memory_with_format(&png, image::ImageFormat::Png) else { continue };
        let dark = image.thumbnail(16, 16).to_luma8().pixels().all(|p| p[0] < 20);
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 82)
            .encode_image(&image).map_err(|e| e.to_string())?;
        poster = Some(jpeg);
        if !dark { break; }
    }
    let bytes = poster.ok_or("无法提取视频画面")?;
    Ok(json!({"seconds": info.duration, "jpeg": STANDARD.encode(bytes)}))
}

fn failure(error: impl AsRef<str>) -> Value {
    json!({"success":false,"error":error.as_ref()})
}

async fn inspect(
    data: &Path,
    mut file: File,
    args: &Value,
    source_id: Option<String>,
) -> Result<Value, String> {
    let _slot = SLOTS.acquire().await.map_err(|_| "视频处理已停止。")?;
    tokio::time::timeout(
        Duration::from_secs(60),
        read_page(data, &mut file, args, source_id),
    )
    .await
    .map_err(|_| "视频处理超时，请缩短读取范围或降低分辨率。".to_string())?
}

async fn read_page(
    data: &Path,
    file: &mut File,
    args: &Value,
    source_id: Option<String>,
) -> Result<Value, String> {
    let meta = file.metadata().map_err(|_| "读取视频属性失败。")?;
    if !meta.is_file() || meta.len() == 0 {
        return Err("视频为空或不是普通文件。".into());
    }
    let info = decode::probe(file).await?;
    let identity = source_id.unwrap_or_else(|| {
        format!(
            "{}:{:?}:{:?}",
            meta.len(),
            meta.modified().ok(),
            info.duration
        )
    });
    let req = request::Request::parse(args, &info, &identity)?;
    let mut result = json!({"success":true,"duration_seconds":info.duration,"width":info.width,
        "height":info.height,"source_fps":info.fps,"has_audio":info.has_audio});
    if !req.audio && !req.frames {
        return Ok(result);
    }
    if req.audio && !info.has_audio && !req.frames {
        return Err("视频没有音轨。".into());
    }
    let (begin, end, count) = req.window(info.has_audio)?;
    let mut page = Vec::new();
    let mut remaining = PAGE_BYTES;
    let first = ((begin - req.start) * req.fps - 1e-8).ceil().max(0.);
    for i in 0..count {
        let time = req.start + (first + i as f64) / req.fps;
        // At higher sampling rates the last requested instant can be after the last decoded frame.
        let seek = info
            .fps
            .map_or(time, |fps| time.min((info.duration - 1. / fps).max(0.)));
        let bytes = decode::frame(file, seek, req.size, remaining).await?;
        remaining -= bytes.len();
        page.push(("image", "image/png", time, bytes));
    }
    let has_audio = req.audio && info.has_audio;
    if has_audio {
        let wav = decode::audio(file, begin, end).await?;
        page.push(("audio", "audio/wav", begin, wav));
    }
    let data = data.to_owned();
    let refs = tokio::task::spawn_blocking(move || {
        crate::runtime::guidance::media::store_video_page(&data, page)
    })
    .await
    .map_err(|e| e.to_string())??;
    result["window_seconds"] = json!([req.start, req.end]);
    result["page_seconds"] = json!([begin, end]);
    result["frame_count"] = json!(count);
    result["audio_status"] = json!(if !req.audio {
        "not_requested"
    } else if has_audio {
        "present"
    } else {
        "absent"
    });
    result["next_cursor"] = if end < req.end {
        json!(format!("{}.{}", req.key, req.page + 1))
    } else {
        Value::Null
    };
    result["media_refs"] = Value::Array(refs);
    Ok(result)
}

/// Preserve all blocks of a page or report that the page is unavailable.
pub(super) fn replay_pages(
    messages: &[Value],
    store: &crate::legacy::media::BlobStore,
) -> std::collections::HashMap<usize, Vec<Value>> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut pages = std::collections::HashMap::new();
    let mut remaining = 48 * 1024 * 1024;
    let ids: std::collections::HashSet<_> = messages
        .iter()
        .filter(|m| m["role"] == "assistant")
        .flat_map(|m| m["tool_calls"].as_array().into_iter().flatten())
        .filter(|call| {
            matches!(
                crate::runtime::tool_loading::target_name(call).as_deref(),
                Some(super::media::VIDEO | super::media::READ)
            )
        })
        .filter_map(|c| c["id"].as_str())
        .collect();
    'page: for (index, row) in messages.iter().enumerate().rev() {
        if row["role"] != "tool"
            || !row["tool_call_id"]
                .as_str()
                .is_some_and(|id| ids.contains(id))
            || !row["media_refs"][0]["video_timestamp"].is_number()
        {
            continue;
        }
        let mut blocks = Vec::new();
        for item in row["media_refs"].as_array().into_iter().flatten() {
            let Some(start) = item["video_timestamp"].as_f64() else {
                continue 'page;
            };
            let Some(bytes) = store.read(item) else {
                continue 'page;
            };
            if bytes.len() > remaining {
                break 'page;
            }
            remaining -= bytes.len();
            let (text, block) = match item["mime_type"].as_str() {
                Some("image/png") => (
                    format!("Frame at {start:.9} seconds."),
                    json!({"type":"input_image","image_url":format!("data:image/png;base64,{}",STANDARD.encode(bytes))}),
                ),
                Some("audio/wav") => (
                    format!(
                        "Audio [{start:.3}s, {:.3}s]",
                        item["video_end"].as_f64().unwrap_or(start)
                    ),
                    json!({"type":"input_audio","audio_url":format!("data:audio/wav;base64,{}",STANDARD.encode(bytes))}),
                ),
                _ => continue 'page,
            };
            blocks.push(json!({"type":"input_text","text":text}));
            blocks.push(block);
        }
        pages.insert(index, blocks);
    }
    pages
}

#[cfg(test)]
#[path = "../../../../test/2026-12-21_Agent视频理解/video.rs"]
mod tests;
