//! Bounded reads of explicitly requested media from a shared project.
use super::read_file::ReadFile;
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Seek, SeekFrom},
    path::{Component, Path},
};

// The JSON payload is base64-encoded twice on its way through the 1 MiB reply.
pub(crate) const CHUNK: usize = 480 * 1024;

pub(crate) fn format(path: &str, operation: &str) -> Option<(&'static str, &'static str, usize)> {
    let path = Path::new(path);
    if path
        .components()
        .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match (operation, ext.as_str()) {
        ("view_image", ext) => Some((
            "image",
            match ext {
                "png" => "image/png",
                "jpeg" | "jpg" => "image/jpeg",
                "gif" => "image/gif",
                "webp" => "image/webp",
                "bmp" => "image/bmp",
                _ => return None,
            },
            10 * 1024 * 1024,
        )),
        ("view_video", ext) => Some((
            "video",
            match ext {
                "mp4" => "video/mp4",
                "mov" => "video/quicktime",
                "webm" => "video/webm",
                "mkv" => "video/x-matroska",
                "avi" => "video/x-msvideo",
                _ => return None,
            },
            50 * 1024 * 1024,
        )),
        _ => None,
    }
}

pub(crate) fn chunk(root: &Path, data: &Path, args: &Value) -> io::Result<Value> {
    let path = args["arguments"]["path"].as_str().unwrap_or_default();
    let (_, _, limit) = format(path, args["operation"].as_str().unwrap_or_default())
        .ok_or_else(|| io::Error::other("Unsupported project media path"))?;
    let offset = args["offset"]
        .as_u64()
        .ok_or_else(|| io::Error::other("Missing media offset"))?;
    let mut file = ReadFile::open_registered(root, data)?.open_registered_file(path)?;
    let size = file.metadata()?.len();
    if size > limit as u64 || offset >= size || offset % CHUNK as u64 != 0 {
        return Err(io::Error::other("Invalid project media size or offset"));
    }
    let count = CHUNK.min((size - offset) as usize);
    let mut bytes = Vec::with_capacity(count);
    let mut hash = None;
    if offset == 0 {
        // Hash the same handle as the first chunk. The controller verifies the assembled file.
        file.take(size + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != size {
            return Err(io::Error::other("Project media changed"));
        }
        hash = Some(STANDARD.encode(digest(&SHA256, &bytes)));
        bytes.truncate(count);
    } else {
        file.seek(SeekFrom::Start(offset))?;
        bytes.resize(count, 0);
        file.read_exact(&mut bytes)?;
    }
    Ok(
        json!({"success":true,"size":size,"offset":offset,"sha256":hash,"bytes":STANDARD.encode(bytes)}),
    )
}
