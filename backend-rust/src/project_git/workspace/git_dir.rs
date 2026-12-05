use super::super::GitResult;
#[cfg(windows)]
use super::canonicalize;
#[cfg(windows)]
use std::io::Read;
use std::path::{Path, PathBuf};

#[cfg(not(windows))]
pub(super) fn mapped_git_dir(_workspace: &Path, _execution: &Path) -> GitResult<Option<PathBuf>> {
    Ok(None)
}

#[cfg(windows)]
pub(super) fn mapped_git_dir(workspace: &Path, execution: &Path) -> GitResult<Option<PathBuf>> {
    let managed = workspace.join(".astrion/worktrees");
    if execution.parent() != Some(managed.as_path()) {
        return Ok(None);
    }
    let gitfile = execution.join(".git");
    let pointer = read_git_pointer(&gitfile)?;
    let raw = pointer
        .strip_prefix("gitdir: ")
        .ok_or("工作树 Git 目录记录无效。")?;
    let Some(admin) = wsl_path(raw) else {
        return Ok(None);
    };
    let expected_parent = workspace.join(".git/worktrees");
    if admin.parent() != Some(expected_parent.as_path())
        || canonicalize(&admin)? != admin
        || !admin.is_dir()
    {
        return Err("工作树 Git 管理目录已失效。".into());
    }
    let backlink = read_git_pointer(&admin.join("gitdir"))?;
    if wsl_path(&backlink).as_deref() != Some(gitfile.as_path()) {
        return Err("Git 工作树记录与当前目录不匹配。".into());
    }
    if canonicalize(&admin.join(read_git_pointer(&admin.join("commondir"))?))?
        != workspace.join(".git")
    {
        return Err("目标工作树不属于当前仓库。".into());
    }
    Ok(Some(admin))
}

#[cfg(windows)]
fn read_git_pointer(path: &Path) -> GitResult<String> {
    use std::fs::{self, File};
    const POINTER_LIMIT: u64 = 8192;
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > POINTER_LIMIT {
        return Err("工作树 Git 目录记录无效。".into());
    }
    let mut text = String::new();
    File::open(path)?
        .take(POINTER_LIMIT + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > POINTER_LIMIT || text.contains('\0') {
        return Err("工作树 Git 目录记录无效。".into());
    }
    Ok(text.trim().to_owned())
}

#[cfg(windows)]
fn wsl_path(raw: &str) -> Option<PathBuf> {
    let rest = raw.strip_prefix("/mnt/")?;
    let (drive, path) = rest.split_once('/').unwrap_or((rest, ""));
    (drive.len() == 1 && drive.as_bytes()[0].is_ascii_alphabetic())
        .then(|| PathBuf::from(format!("{}:/{}", drive.to_ascii_uppercase(), path)))
}
