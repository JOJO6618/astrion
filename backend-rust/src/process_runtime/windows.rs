//! WSL sandbox plans use the dedicated user-installed distribution only.

use std::{io, os::windows::process::CommandExt, path::{Path, PathBuf}, process::{Command, Stdio}, time::{Duration, Instant}};

use serde_json::{Value, json};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use super::{FileMount, policy::{SandboxAccess, denied}, windows_plan};

const FILE_MOUNTS: &str = include_str!("windows_attachment_mounts.py");

const NO_INTEROP: &str = r#"if [ -e /proc/sys/fs/binfmt_misc/WSLInterop ] && ! /bin/grep -qx disabled /proc/sys/fs/binfmt_misc/WSLInterop 2>/dev/null; then if [ -x /mnt/c/Windows/System32/cmd.exe ] && timeout 3 /mnt/c/Windows/System32/cmd.exe /c exit >/dev/null 2>&1; then exit 1; fi; fi; exit 0"#;

pub(crate) fn system_program(file: &str) -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("SystemRoot")?);
    if !root.is_absolute() { return None; }
    [root.join("System32").join(file), root.join("Sysnative").join(file)].into_iter().find(|path| path.is_file())
}

pub(crate) fn distro() -> io::Result<String> {
    windows_plan::distro_name(std::env::var("HOST_SANDBOX_WSL_DISTRO").ok().as_deref())
}

pub(super) fn helper_installed() -> bool {
    system_program("wsl.exe").is_some() && distro().is_ok()
}

fn probe(wsl: &Path, distro: &str, argv: &[&str]) -> bool {
    let mut command = Command::new(wsl);
    command.args(["-d", distro, "-e"]).args(argv);
    probe_command(command)
}

fn probe_command(mut command: Command) -> bool {
    let mut child = match command.env("WSL_UTF8", "1").creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    {
        Ok(child) => child,
        Err(_) => return false,
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

pub(crate) fn host_usable() -> bool {
    let Some(wsl) = system_program("wsl.exe") else { return false; };
    let mut command = Command::new(wsl);
    command.args(["-l", "-q"]);
    probe_command(command)
}

pub(crate) fn virtual_machine_platform_ready() -> bool {
    let Some(sc) = system_program("sc.exe") else { return false; };
    let mut command = Command::new(sc);
    command.args(["query", "vmcompute"]);
    probe_command(command)
}

pub(super) fn command(
    workspace: &Path, cwd: &Path, access: SandboxAccess, script: &str, reads: Vec<String>, writes: Vec<String>,
    fixed_write_root: Option<&Path>, attachments: &[FileMount], declared_paths: &[String],
    masks: &[(PathBuf, bool)],
) -> io::Result<Command> {
    command_argv(workspace,cwd,access,&["/bin/bash","--noprofile","--norc","-c",script],reads,writes,fixed_write_root,attachments,declared_paths,masks)
}

fn command_argv(
    workspace: &Path, cwd: &Path, access: SandboxAccess, argv: &[&str], reads: Vec<String>, writes: Vec<String>,
    fixed_write_root: Option<&Path>, attachments: &[FileMount], declared_paths: &[String],
    masks: &[(PathBuf, bool)],
) -> io::Result<Command> {
    let wsl = system_program("wsl.exe").ok_or_else(|| denied("WSL is not installed"))?;
    let distro = distro()?;
    if !probe(&wsl, &distro, &["/bin/sh", "-c", NO_INTEROP]) {
        return Err(denied("The dedicated WSL sandbox is unavailable or Windows interop is still enabled"));
    }
    let map = |path: &Path| windows_plan::wsl_path(path.to_str().ok_or_else(|| denied("WSL path must be UTF-8"))?);
    let map_list = |list: Vec<String>| list.iter().map(|path| windows_plan::wsl_path(path)).collect::<io::Result<Vec<_>>>();
    let fixed_write_root = fixed_write_root.map(map).transpose()?;
    let reads = map_list(reads)?;
    let writes = map_list(writes)?;
    let workspace = map(workspace)?;
    let mapped_paths = declared_paths.iter().map(|path| map(&cwd.join(path))).collect::<io::Result<Vec<_>>>()?;
    windows_plan::verify_declared_writes(&workspace, access, &reads, &writes, fixed_write_root.as_deref(), &mapped_paths)?;
    let masks = masks.iter().map(|(root, dir)| Ok((map(root)?, *dir))).collect::<io::Result<Vec<_>>>()?;
    let args = windows_plan::sandbox_argv(&distro, &workspace, &map(cwd)?, access, argv,
        &reads, &writes, fixed_write_root.as_deref(), &masks);
    let mut command = Command::new(wsl);
    if attachments.is_empty() {
        command.args(args);
    } else {
        let files = attachments.iter().map(|attachment| map(&attachment.path)).collect::<io::Result<Vec<_>>>()?;
        let option = if access.write { "--bind-fd" } else { "--ro-bind-fd" };
        command.args(["-d", &distro, "-e", "/usr/bin/python3", "-I", "-c", FILE_MOUNTS, option])
            .arg(files.len().to_string()).args(files).args(&args[4..]);
    }
    command.env("WSL_UTF8", "1").current_dir(cwd).creation_flags(CREATE_NO_WINDOW);
    Ok(command)
}

pub(super) fn direct(cwd: &Path, script: Option<&str>) -> io::Result<Command> {
    let cmd = system_program("cmd.exe").ok_or_else(|| denied("Windows command interpreter is unavailable"))?;
    let mut command = Command::new(cmd);
    command.current_dir(cwd).creation_flags(CREATE_NO_WINDOW);
    if let Some(script) = script {
        command.args(["/D", "/S", "/C"]).raw_arg(format!("\"{script}\""));
    } else {
        command.args(["/D", "/Q", "/V:OFF", "/K"]).raw_arg(format!("echo {}", super::process::CMD_READY));
    }
    Ok(command)
}

pub(crate) fn sandbox_status() -> Value {
    let distro = distro().unwrap_or_else(|_| "astrion-sandbox".into());
    let (state, detail) = match system_program("wsl.exe") {
        None => ("wsl_missing", "Windows Subsystem for Linux is unavailable."),
        Some(_) if !host_usable() => ("wsl_missing", "The Windows Subsystem for Linux features are not ready."),
        Some(_) if !virtual_machine_platform_ready() => ("vm_platform_missing", "The Windows Virtual Machine Platform feature is not ready."),
        Some(wsl) if !probe(&wsl, &distro, &["/bin/true"]) => ("distro_missing", "The dedicated WSL sandbox distribution is not ready."),
        Some(wsl) if !probe(&wsl, &distro, &["/usr/bin/bwrap", "--version"]) => ("bwrap_missing", "The WSL sandbox distribution needs bubblewrap."),
        Some(wsl) if !probe(&wsl, &distro, &["/bin/sh", "-c", NO_INTEROP]) => ("unsupported", "Windows interop must be disabled in the sandbox distribution."),
        Some(_) => ("ready", ""),
    };
    json!({"applicable":true,"platform":"win32","state":state,"detail":detail,"distro_name":distro,
        "setup_running":false,"can_install":false})
}
