use super::command::{Git, GitResult, canonicalize, git_path};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

pub(crate) fn is_unchanged_directory(path: &Path) -> bool {
    canonicalize(path).is_ok_and(|actual| actual == path) && path.is_dir()
}

pub(crate) fn validated_gitdir(root: &Path, path: &Path) -> GitResult<Option<PathBuf>> {
    if !path.starts_with(root) || !is_unchanged_directory(path) {
        return Err("仓库路径已变化，请刷新仓库列表。".into());
    }
    let marker = path.join(".git");
    let marker_kind = match fs::symlink_metadata(&marker) {
        Ok(metadata) => metadata.file_type(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let gitdir = if marker_kind.is_dir() {
        canonicalize(&marker)?
    } else if marker_kind.is_file() {
        let raw = read_pointer(&marker)?;
        let destination = raw
            .strip_prefix(b"gitdir: ")
            .ok_or("无效的 Git 工作树记录。")?;
        canonicalize(&path.join(git_path(destination)?))?
    } else {
        return Ok(None);
    };
    let common = match fs::symlink_metadata(gitdir.join("commondir")) {
        Ok(_) => canonicalize(&gitdir.join(git_path(&read_pointer(&gitdir.join("commondir"))?)?))?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => gitdir.clone(),
        Err(error) => return Err(error.into()),
    };
    if !gitdir.starts_with(root) || !common.starts_with(root) {
        // Linked worktrees can have their primary metadata outside the workspace.
        // Recognize that layout only when the per-worktree gitdir points back here.
        if !marker_kind.is_file() || gitdir.parent() != Some(common.join("worktrees").as_path()) {
            return Err("Git 元数据超出已注册工作区范围。".into());
        }
        let backlink = git_path(&read_pointer(&gitdir.join("gitdir"))?)?;
        if canonicalize(&gitdir.join(backlink))? != marker {
            return Err("Git 工作树记录与当前目录不匹配。".into());
        }
    }
    let actual = Git::new(path).read(["rev-parse", "--show-toplevel"])?;
    if canonicalize(&git_path(trim_newlines(&actual))?)? != path {
        return Err("仓库路径已变化，请刷新仓库列表。".into());
    }
    Ok(Some(gitdir))
}

fn read_pointer(path: &Path) -> GitResult<Vec<u8>> {
    const MAX_POINTER: u64 = 8192;
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > MAX_POINTER {
        return Err("无效的 Git 工作树记录。".into());
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_POINTER + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_POINTER || bytes.contains(&0) {
        return Err("无效的 Git 工作树记录。".into());
    }
    bytes.truncate(trim_newlines(&bytes).len());
    Ok(bytes)
}

fn trim_newlines(mut bytes: &[u8]) -> &[u8] {
    while bytes
        .last()
        .is_some_and(|byte| matches!(byte, b'\r' | b'\n'))
    {
        bytes = &bytes[..bytes.len() - 1];
    }
    bytes
}
