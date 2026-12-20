//! One local, single-client channel per Electron instance. The ordinary relay
//! owns the server. Windows must confirm elevation of this exact helper image.
use super::{inventory, json, Value};
use sha2::{Digest, Sha256};
use std::mem::size_of_val;
use std::{
    collections::HashSet,
    env,
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::*,
        Security::{EqualSid, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER},
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
        System::{JobObjects::*, Pipes::*, Threading::*},
        UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
    },
};

mod request;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn handle(h: &impl AsRawHandle) -> HANDLE {
    HANDLE(h.as_raw_handle())
}
fn owned(h: HANDLE) -> Result<OwnedHandle> {
    if h.is_invalid() {
        return Err(io::Error::last_os_error().into());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(h.0) })
}
fn address(id: &str) -> Result<String> {
    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("invalid_channel".into());
    }
    Ok(format!(r"\\.\pipe\astrion-cu-{id}"))
}
fn token_user(process: HANDLE) -> Result<Box<[usize; 64]>> {
    let mut buf = Box::new([0usize; 64]);
    let mut size = 0;
    let mut token = HANDLE::default();
    unsafe {
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        let token = owned(token)?;
        GetTokenInformation(
            handle(&token),
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            size_of_val(&*buf) as u32,
            &mut size,
        )?;
    }
    Ok(buf)
}
fn peer(pid: u32, expected: &Path) -> Result<OwnedHandle> {
    use windows::core::PWSTR;
    let p = owned(unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_ACCESS_RIGHTS(0x100000),
            false,
            pid,
        )?
    })?;
    let mut buf = [0u16; 32768];
    let mut length = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            handle(&p),
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut length,
        )?;
        let mine = token_user(GetCurrentProcess())?;
        let theirs = token_user(handle(&p))?;
        EqualSid(
            (*mine.as_ptr().cast::<TOKEN_USER>()).User.Sid,
            (*theirs.as_ptr().cast::<TOKEN_USER>()).User.Sid,
        )?;
    }
    let image = PathBuf::from(String::from_utf16(&buf[..length as usize])?);
    if image.canonicalize()? != expected.canonicalize()? {
        return Err("untrusted_peer".into());
    }
    Ok(p)
}
fn watch(process: OwnedHandle) {
    std::thread::spawn(move || unsafe {
        WaitForSingleObject(handle(&process), INFINITE);
        std::process::exit(0);
    });
}
fn job() -> Result<OwnedHandle> {
    unsafe {
        let job = owned(CreateJobObjectW(None, PCWSTR::null())?)?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            handle(&job),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of_val(&limits) as u32,
        )?;
        AssignProcessToJobObject(handle(&job), GetCurrentProcess())?;
        Ok(job)
    }
}

fn parent_of(pid: u32) -> Result<u32> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let snap = owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?)?;
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        Process32FirstW(handle(&snap), &mut entry)?;
        while entry.th32ProcessID != pid {
            Process32NextW(handle(&snap), &mut entry)?;
        }
        Ok(entry.th32ParentProcessID)
    }
}
fn shell_peer(exe: &Path, relay: u32) -> Result<OwnedHandle> {
    let shell = exe
        .parent()
        .and_then(Path::parent)
        .ok_or("invalid_installation")?
        .join("astrion-desktop.exe");
    peer(parent_of(relay)?, &shell)
}
fn relay(id: &str) -> Result<()> {
    let exe = env::current_exe()?;
    let pid = std::process::id();
    watch(shell_peer(&exe, pid)?);
    let name = HSTRING::from(address(id)?);
    let pipe = File::from(owned(unsafe {
        CreateNamedPipeW(
            &name,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            65536,
            65536,
            0,
            None,
        )
    })?);
    let file = HSTRING::from(exe.as_os_str());
    let args = HSTRING::from(format!("computer-use-worker {pid} {id}"));
    let cwd = HSTRING::from(exe.parent().ok_or("invalid_installation")?.as_os_str());
    let mut launch = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        lpDirectory: PCWSTR(cwd.as_ptr()),
        ..Default::default()
    };
    unsafe {
        if let Err(error) = ShellExecuteExW(&mut launch) {
            let code = if error.code() == ERROR_CANCELLED.to_hresult() {
                "uac_cancelled"
            } else {
                "elevation_failed"
            };
            println!("{}", json!({"error":code}));
            return Ok(());
        }
        let process = owned(launch.hProcess)?;
        let child = GetProcessId(handle(&process));
        if child == 0 {
            return Err("missing_worker".into());
        }
        watch(process);
        if let Err(e) = ConnectNamedPipe(handle(&pipe), None) {
            if e.code() != ERROR_PIPE_CONNECTED.to_hresult() {
                return Err(e.into());
            }
        }
        let mut client = 0;
        GetNamedPipeClientProcessId(handle(&pipe), &mut client)?;
        if client != child {
            return Err("untrusted_client".into());
        }
    }
    // The controller serializes calls. Alternate I/O so that a blocking read
    // never prevents a write on the same synchronous Windows pipe handle.
    let mut reader = BufReader::new(pipe);
    let mut stdout = io::stdout().lock();
    let mut stdin = io::stdin().lock();
    let mut line = String::new();
    let mut reply = true;
    loop {
        if reply {
            line.clear();
            if reader
                .by_ref()
                .take(38 * 1024 * 1024)
                .read_line(&mut line)?
                == 0
                || !line.ends_with('\n')
            {
                return Ok(());
            }
            stdout.write_all(line.as_bytes())?;
            stdout.flush()?;
        }
        line.clear();
        if stdin.by_ref().take(1024 * 1024).read_line(&mut line)? == 0 || !line.ends_with('\n') {
            return Ok(());
        }
        reply = serde_json::from_str::<Value>(&line)?["method"] != "notifications/initialized";
        reader.get_mut().write_all(line.as_bytes())?;
    }
}

fn pinned(path: &Path, expected: Option<&str>) -> Result<File> {
    let expected = expected.ok_or("missing_driver_digest")?;
    let mut file = OpenOptions::new().read(true).share_mode(1).open(path)?;
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    if format!("{:x}", hash.finalize()) != expected {
        return Err("driver_changed".into());
    }
    Ok(file)
}
fn worker(parent: u32, id: &str) -> Result<()> {
    if !matches!(
        inventory::integrity_rid(unsafe { GetCurrentProcess() }),
        Some(0x3000..=0x3fff)
    ) {
        return Err("elevation_required".into());
    }
    let exe = env::current_exe()?;
    let relay = peer(parent, &exe)?;
    let shell = shell_peer(&exe, parent)?;
    // SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS: the server cannot impersonate us.
    let mut pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(0x00100000)
        .open(address(id)?)?;
    let mut server = 0;
    unsafe {
        GetNamedPipeServerProcessId(handle(&pipe), &mut server)?;
    }
    if parent != server {
        return Err("untrusted_server".into());
    }
    // Stop if either owner exits, including an abnormal shell shutdown.
    watch(relay);
    watch(shell);
    let _job = job()?;
    let dir = exe
        .parent()
        .ok_or("invalid_installation")?
        .join("computer-use");
    let driver = dir.join("cua-driver.exe");
    let _driver = pinned(&driver, option_env!("ASTRION_ADMIN_DRIVER_SHA256"))?;
    let _uia = pinned(
        &dir.join("cua-driver-uia.exe"),
        option_env!("ASTRION_ADMIN_UIA_SHA256"),
    )?;
    let mut command = Command::new(driver);
    command
        .args(["mcp", "--direct", "--embedded", "--no-overlay"])
        .current_dir(&dir)
        .creation_flags(CREATE_NO_WINDOW.0)
        .env_clear()
        .env("CUA_TELEMETRY", "0")
        .env("CUA_DRIVER_RS_TELEMETRY_ENABLED", "false")
        .env("DO_NOT_TRACK", "1")
        .env("CUA_DRIVER_EMBEDDED", "1")
        .env("ASTRION_INPUT_TMP", env::temp_dir());
    for key in [
        "SystemRoot",
        "WINDIR",
        "SystemDrive",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "ProgramFiles",
        "ProgramData",
    ] {
        if let Some(v) = env::var_os(key) {
            command.env(key, v);
        }
    }
    command.env(
        "PATH",
        PathBuf::from(env::var_os("SystemRoot").ok_or("missing_windows")?).join("System32"),
    );
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().ok_or("missing_driver")?;
    let mut output = BufReader::new(child.stdout.take().ok_or("missing_driver")?);
    let mut reader = BufReader::new(pipe.try_clone()?);
    writeln!(
        pipe,
        "{}",
        json!({"ready":true,"worker":std::process::id(),"driver":child.id()})
    )?;
    let own = HashSet::from([parent, parent_of(parent)?, std::process::id(), child.id()]);
    let mut line = String::new();
    loop {
        line.clear();
        if reader.by_ref().take(1024 * 1024).read_line(&mut line)? == 0 {
            break;
        }
        if !line.ends_with('\n') {
            return Err("invalid_frame".into());
        }
        let mut row: Value = serde_json::from_str(&line)?;
        if let Err(code) = request::validate(&mut row, &own) {
            writeln!(pipe, "{}", json!({"error":code}))?;
            continue;
        }
        writeln!(input, "{row}")?;
        if row["method"] == "notifications/initialized" {
            continue;
        }
        loop {
            line.clear();
            if output
                .by_ref()
                .take(38 * 1024 * 1024)
                .read_line(&mut line)?
                == 0
                || !line.ends_with('\n')
            {
                return Err("driver_disconnected".into());
            }
            let response: Value = serde_json::from_str(&line)?;
            if response["id"] == row["id"] {
                pipe.write_all(line.as_bytes())?;
                break;
            }
            if !response["id"].is_null() {
                return Err("driver_out_of_sync".into());
            }
        }
    }
    Ok(())
}

pub(crate) fn run(args: &[String]) -> super::Result<()> {
    let result = match args {
        [op, id] if op == "computer-use-elevate" => relay(id),
        [op, pid, id] if op == "computer-use-worker" => {
            worker(pid.parse().map_err(|_| "invalid_peer")?, id)
        }
        _ => return Err("invalid_elevation_request".into()),
    };
    result.map_err(|_| "elevation_unavailable".into())
}
