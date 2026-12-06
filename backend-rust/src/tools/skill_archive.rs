//! File operations shared by Host and standalone Runner skill libraries.
use super::read_file::ReadFile;
use crate::knowledge::storage::{ensure_dir, open_canonical_dir, publish, read_bytes};
use cap_fs_ext::DirExt;
use cap_std::fs::Dir;
use serde_json::Value;
use std::{
    fs,
    io::{self, ErrorKind},
    path::Path,
};
use uuid::Uuid;

const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_FILES: usize = 4096;
const MAX_DEPTH: usize = 24;

pub(crate) fn archive(
    root: &Path,
    data: &Path,
    source: &str,
    library: &Path,
) -> io::Result<String> {
    let reader = ReadFile::open_registered(root, data)?;
    let relative = reader
        .checked_relative_path(source)
        .map_err(io::Error::other)?;
    let check = |name: &str| {
        reader
            .checked_relative_path(&relative.join(name).to_string_lossy())
            .map(|_| ())
            .map_err(io::Error::other)
    };
    let names = relative
        .iter()
        .map(|name| {
            name.to_str()
                .ok_or_else(|| invalid("技能目录必须使用 UTF-8 路径。"))
        })
        .collect::<io::Result<Vec<_>>>()?;
    let (id, parent) = names
        .split_last()
        .ok_or_else(|| invalid("缺少技能目录。"))?;
    if !crate::knowledge::valid_skill_id(id) {
        return Err(invalid("技能目录名不符合规则。"));
    }
    let root = open_canonical_dir(root)?;
    let parent = if parent.is_empty() {
        root
    } else {
        parent
            .iter()
            .try_fold(root, |dir, name| dir.open_dir_nofollow(name))?
    };
    let source = parent.open_dir_nofollow(id)?;
    let markdown = String::from_utf8(read_bytes(&source, "SKILL.md", 1024 * 1024)?)
        .map_err(io::Error::other)?;
    let mut lines = markdown.trim_start_matches('\u{feff}').lines();
    let meta = if lines.next().is_some_and(|line| line.trim() == "---") {
        let header = lines
            .take_while(|line| line.trim() != "---")
            .collect::<Vec<_>>()
            .join("\n");
        serde_yaml_ng::from_str::<Value>(&header).ok()
    } else {
        None
    };
    if !meta.is_some_and(|fields| {
        ["name", "description"].into_iter().all(|name| {
            fields
                .get(name)
                .and_then(Value::as_str)
                .is_some_and(|text| !text.trim().is_empty())
        })
    }) {
        return Err(invalid("SKILL.md 必须包含 name 和 description。"));
    }
    let source_before = inspect_tree(&source, &check)?;
    fs::create_dir_all(library)?;
    let private = open_canonical_dir(library)?;
    require_absent(&private, id)?;
    // Windows directory handles opened by cap-std deny rename and removal.
    drop(source);
    match parent.rename(id, &private, id) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::CrossesDevices => {
            let source = parent.open_dir_nofollow(id)?;
            if inspect_tree(&source, &check)? != source_before {
                return Err(io::Error::other("归档前技能目录发生变化，请重试。"));
            }
            copy_atomic(&source, &private, id, &check)?;
            // A source modified during a cross-volume copy remains available for recovery.
            let source_now = inspect_tree(&source, &check)?;
            let archived = inspect_tree(&private.open_dir_nofollow(id)?, &check)?;
            if source_now != source_before
                || archived != source_before
                || inspect_tree(&parent.open_dir_nofollow(id)?, &check)? != source_before
            {
                return Err(io::Error::other(
                    "复制期间技能目录发生变化，已保留原目录和归档副本。",
                ));
            }
            drop(source);
            parent.remove_dir_all(id)?;
        }
        Err(error) => return Err(error),
    }
    Ok((*id).into())
}

fn validate_component(name: &str) -> io::Result<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.ends_with(['.', ' '])
        || name.contains(['\\', ':', '\0', '<', '>', '"', '|', '?', '*'])
        || reserved_windows_name(name)
    {
        return Err(invalid("技能文件名不符合规则。"));
    }
    Ok(())
}

fn reserved_windows_name(part: &str) -> bool {
    let name = part
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    matches!(
        name.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        name.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, message)
}

fn require_absent(parent: &Dir, name: &str) -> io::Result<()> {
    match parent.symlink_metadata(name) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
        Ok(_) => Err(io::Error::new(
            ErrorKind::AlreadyExists,
            "该技能目录已存在。",
        )),
    }
}

pub(crate) fn inspect_tree(
    source: &Dir,
    check: &impl Fn(&str) -> io::Result<()>,
) -> io::Result<Vec<(String, String)>> {
    let mut snapshot = Vec::new();
    visit(
        source,
        None,
        "",
        0,
        &mut Budget::default(),
        &mut snapshot,
        check,
    )?;
    snapshot.sort_unstable();
    Ok(snapshot)
}

pub(crate) fn copy_atomic(
    source: &Dir,
    target: &Dir,
    id: &str,
    check: &impl Fn(&str) -> io::Result<()>,
) -> io::Result<()> {
    require_absent(target, id)?;
    let staging = format!(".astrion-skill-{}", Uuid::new_v4().simple());
    target.create_dir(&staging)?;
    let result = (|| -> io::Result<()> {
        let folder = target.open_dir_nofollow(&staging)?;
        let mut snapshot = Vec::new();
        visit(
            source,
            Some(&folder),
            "",
            0,
            &mut Budget::default(),
            &mut snapshot,
            check,
        )?;
        drop(folder);
        require_absent(target, id)?;
        target.rename(&staging, target, id)
    })();
    if result.is_err() {
        let _ = target.remove_dir_all(&staging);
    }
    result
}

#[derive(Default)]
struct Budget {
    count: usize,
    bytes: u64,
}

fn visit(
    source: &Dir,
    destination: Option<&Dir>,
    prefix: &str,
    depth: usize,
    budget: &mut Budget,
    snapshot: &mut Vec<(String, String)>,
    check: &impl Fn(&str) -> io::Result<()>,
) -> io::Result<()> {
    if depth > MAX_DEPTH {
        return Err(invalid("技能目录层级过深。"));
    }
    for entry in source.entries()? {
        let entry = entry?;
        let filename = entry.file_name();
        let name = filename
            .to_str()
            .ok_or_else(|| invalid("技能文件名必须使用 UTF-8。"))?;
        validate_component(name)?;
        budget.count += 1;
        if budget.count > MAX_FILES {
            return Err(invalid("技能目录文件过多。"));
        }
        let relative = format!("{prefix}{name}");
        check(&relative)?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            let next = source.open_dir_nofollow(name)?;
            let output = destination
                .map(|parent| ensure_dir(parent, name))
                .transpose()?;
            snapshot.push((relative.clone(), String::new()));
            visit(
                &next,
                output.as_ref(),
                &format!("{relative}/"),
                depth + 1,
                budget,
                snapshot,
                check,
            )?;
        } else if kind.is_file() {
            let bytes = read_bytes(source, name, MAX_BYTES - budget.bytes)?;
            budget.bytes += bytes.len() as u64;
            snapshot.push((
                relative,
                base64::Engine::encode(
                    &base64::engine::general_purpose::STANDARD,
                    ring::digest::digest(&ring::digest::SHA256, &bytes),
                ),
            ));
            if let Some(output) = destination {
                publish(output, name, &bytes, false)?;
            }
        } else {
            return Err(invalid("技能目录仅支持普通文件和目录。"));
        }
    }
    Ok(())
}
