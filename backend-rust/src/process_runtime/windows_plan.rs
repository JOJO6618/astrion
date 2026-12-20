use std::io;
#[cfg(any(windows, test))]
use std::path::Path;

use super::policy::{Network, SandboxAccess, denied};

pub(super) fn distro_name(value: Option<&str>) -> io::Result<String> {
    let name = value.map(str::trim).filter(|value| !value.is_empty()).unwrap_or("astrion-sandbox");
    if name.len() > 100 || name.starts_with('-')
        || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(denied("Invalid dedicated WSL sandbox distribution name"));
    }
    Ok(name.to_owned())
}

pub(crate) fn wsl_path(raw: &str) -> io::Result<String> {
    let raw = raw.strip_prefix(r"\\?\").unwrap_or(raw);
    let bytes = raw.as_bytes();
    if bytes.len() < 4 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/') || raw.chars().any(char::is_control)
    {
        return Err(denied("WSL sandbox requires a local, non-root drive path"));
    }
    let tail = raw[3..].replace('\\', "/");
    if tail.trim_matches('/').is_empty() || tail.split('/').any(|part| matches!(part, "." | "..")) {
        return Err(denied("WSL sandbox path must be canonical"));
    }
    Ok(format!("/mnt/{}/{}", char::from(bytes[0].to_ascii_lowercase()), tail.trim_end_matches('/')))
}

pub(super) fn sandbox_args(
    distro: &str, workspace: &str, cwd: &str, access: SandboxAccess, script: &str,
    reads: &[String], writes: &[String], fixed_write_root: Option<&str>,
) -> Vec<String> {
    let argv = ["/bin/bash","--noprofile","--norc","-c",script];
    sandbox_argv(distro,workspace,cwd,access,&argv,reads,writes,fixed_write_root,&[])
}

pub(super) fn sandbox_argv(
    distro: &str, workspace: &str, cwd: &str, access: SandboxAccess, argv: &[&str],
    reads: &[String], writes: &[String], fixed_write_root: Option<&str>,
    masks: &[(String, bool)],
) -> Vec<String> {
    let mut args = ["-d", distro, "-e", "/usr/bin/bwrap", "--die-with-parent", "--new-session", "--unshare-all"]
        .map(str::to_owned).to_vec();
    if access.network == Network::Full { args.push("--share-net".into()); }
    let mounts = sandbox_mounts(workspace, access, reads, writes, fixed_write_root);
    for nested in [false, true] {
        if nested {
            for (target, directory) in masks {
                if *directory {
                    args.extend(["--perms", "0711", "--tmpfs", target.as_str()].map(str::to_owned));
                } else {
                    args.extend(["--ro-bind", "/dev/null", target.as_str()].map(str::to_owned));
                }
            }
        }
        for &(path, writable) in &mounts {
            if masks.iter().any(|(target, _)| Path::new(&path.to_lowercase()).starts_with(target.to_lowercase())) != nested { continue; }
            args.extend([if writable { "--bind" } else { "--ro-bind" }, path, path].map(str::to_owned));
        }
    }
    for (target, directory) in masks {
        if *directory { args.extend(["--remount-ro", target.as_str()].map(str::to_owned)); }
    }
    args.extend([
        "--chdir", cwd, "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--tmpfs", "/var/tmp",
        "--dir", "/root", "--clearenv", "--setenv", "PATH", "/usr/bin:/bin:/usr/sbin:/sbin",
        "--setenv", "HOME", "/root", "--remount-ro", "/", "--cap-drop", "ALL",
        "--",
    ].map(str::to_owned));
    args.extend(argv.iter().map(|arg|(*arg).to_owned()));
    args
}

fn sandbox_mounts<'a>(workspace: &'a str, access: SandboxAccess, reads: &'a [String],
    writes: &'a [String], fixed_write_root: Option<&'a str>,
) -> Vec<(&'a str, bool)> {
    let mut mounts: Vec<_> = ["/bin", "/sbin", "/usr", "/lib", "/etc"].into_iter()
        .map(|path| (path, false)).collect();
    mounts.extend(reads.iter().map(|path| (path.as_str(), false)));
    mounts.push((workspace, access.write && fixed_write_root.is_none_or(|root| root == workspace)));
    if access.write {
        if let Some(root) = fixed_write_root {
            if root != workspace { mounts.push((root, true)); }
        } else {
            mounts.extend(writes.iter().map(|path| (path.as_str(), true)));
        }
    }
    mounts
}

#[cfg(any(windows, test))]
pub(super) fn verify_declared_writes(workspace: &str, access: SandboxAccess, reads: &[String], writes: &[String],
    fixed_write_root: Option<&str>, declared: &[String],
) -> io::Result<()> {
    if declared.is_empty() { return Ok(()); }
    let mounts = sandbox_mounts(workspace, access, reads, writes, fixed_write_root);
    for path in declared {
        // bwrap applies binds in argv order, so the last covering bind wins.
        let mount = mounts.iter().rev().find(|(target, _)| Path::new(path).starts_with(target));
        if !mount.is_some_and(|(_, writable)| *writable) {
            return Err(denied("A modified_files path is on a read-only WSL sandbox mount"));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../test/2026-11-26_Rust运行资源/windows_plan.rs"]
mod tests;
