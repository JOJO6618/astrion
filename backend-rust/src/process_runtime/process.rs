use std::{
    collections::VecDeque,
    io,
    process::Command,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use tokio::sync::watch;
use uuid::Uuid;

const COMMAND_BUFFER: usize = 50_000;
const TERMINAL_BUFFER: usize = 100_000;
pub(crate) type Settlement = Box<dyn FnOnce() -> io::Result<Option<serde_json::Value>> + Send>;

pub(super) const CMD_READY: &str = "__ASTRION_TERMINAL_READY__";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Running,
    Completed,
    Failed,
    Timeout,
    Cancelled,
}

impl Status {
    pub(super) fn text(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Timeout => "timeout",
            Self::Cancelled => "cancelled",
        }
    }
}

pub(super) struct Process {
    shared: Arc<Shared>,
    cmd_input: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    revision: watch::Sender<u64>,
    settlement: Mutex<Option<Settlement>>,
}

pub(super) struct State {
    pub(super) status: Status,
    pub(super) return_code: Option<i32>,
    pub(super) message: Option<String>,
    pub(super) versioning_error: Option<String>,
    pub(super) edit_archive: Option<serde_json::Value>,
    pub(super) created_at: f64,
    pub(super) updated_at: f64,
    pub(super) finished_at: Option<f64>,
    pub(super) last_output_at: Option<f64>,
    pub(super) last_command: String,
    pub(super) command_count: u64,
    pub(super) output: Output,
    cancelled: bool,
    input: VecDeque<u8>,
    marker: Option<Vec<u8>>,
    marker_tail: Vec<u8>,
    stderr_filter: StderrFilter,
}

/// Windows 的 wsl.exe 客户端每次启动都会把「localhost 代理未镜像」提示写到 stderr。
/// 它描述的是宿主代理设置，不属于用户命令的输出，只对 wsl.exe 客户端进程做行级过滤。
pub(super) struct StderrFilter {
    enabled: bool,
    pending: Vec<u8>,
}

const WSL_NOTICE_PREFIX: &[u8] = b"wsl:";
const WSL_NOTICE_LIMIT: usize = 4096;

impl StderrFilter {
    fn new(enabled: bool) -> Self {
        Self { enabled, pending: Vec::new() }
    }

    fn feed(&mut self, chunk: &[u8], output: &mut Output) {
        if !self.enabled {
            output.push(chunk);
            return;
        }
        if chunk.is_empty() { return; }
        self.pending.extend_from_slice(chunk);
        while let Some(index) = self.pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=index).collect();
            if !is_wsl_notice(&line) { output.push(&line); }
        }
        // 只有「可能是 WSL 提示」的开头才暂存，其余内容立刻透传，不拖住流式输出。
        if !self.pending.is_empty()
            && (!could_be_wsl_notice(&self.pending) || self.pending.len() > WSL_NOTICE_LIMIT)
        {
            let pending = std::mem::take(&mut self.pending);
            output.push(&pending);
        }
    }

    fn finish(&mut self, output: &mut Output) {
        if self.pending.is_empty() { return; }
        let pending = std::mem::take(&mut self.pending);
        if !is_wsl_notice(&pending) { output.push(&pending); }
    }
}

/// 只识别 wsl.exe 客户端自身的代理提示：`wsl: ... localhost ... 代理/proxy`。
fn is_wsl_notice(line: &[u8]) -> bool {
    let text = String::from_utf8_lossy(line);
    let text = text.trim();
    if !text.starts_with("wsl:") { return false; }
    let lower = text.to_ascii_lowercase();
    lower.contains("localhost") && (lower.contains("proxy") || text.contains("代理"))
}

fn could_be_wsl_notice(pending: &[u8]) -> bool {
    pending.starts_with(WSL_NOTICE_PREFIX) || WSL_NOTICE_PREFIX.starts_with(pending)
}

pub(super) struct Output {
    bytes: VecDeque<u8>,
    end: u64,
    limit: usize,
}

impl Output {
    fn push(&mut self, bytes: &[u8]) {
        self.end += bytes.len() as u64;
        let excess = (self.bytes.len() + bytes.len()).saturating_sub(self.limit);
        let evict = excess.min(self.bytes.len());
        self.bytes.drain(..evict);
        self.bytes.extend(bytes[excess - evict..].iter().copied());
    }

    pub(super) fn len(&self) -> usize { self.bytes.len() }

    fn start(&self) -> u64 { self.end - self.bytes.len() as u64 }

    pub(super) fn truncated(&self) -> bool { self.start() > 0 }

    pub(super) fn text(&self, cursor: u64) -> String {
        let first = cursor.saturating_sub(self.start()).min(self.bytes.len() as u64) as usize;
        let bytes: Vec<_> = self.bytes.iter().skip(first).copied().collect();
        // Truncation may cut the first codepoint in half.
        let start = if first == 0 && self.truncated() {
            bytes.iter().take_while(|byte| **byte & 0xc0 == 0x80).count()
        } else { 0 };
        String::from_utf8_lossy(&bytes[start..]).into_owned()
    }
}

impl Process {
    pub(super) fn spawn(command: Command, timeout: Option<Duration>, cmd_input: bool, settlement: Option<Settlement>) -> io::Result<Arc<Self>> {
        let now = now();
        let (revision, _) = watch::channel(0);
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                status: Status::Running, return_code: None, message: None, versioning_error: None, edit_archive: None, created_at: now, updated_at: now,
                finished_at: None, last_output_at: None, last_command: String::new(), command_count: 0,
                output: Output { bytes: VecDeque::new(), end: 0, limit: if timeout.is_some() { COMMAND_BUFFER } else { TERMINAL_BUFFER } },
                cancelled: false, input: VecDeque::new(),
                marker: timeout.is_none().then(|| if cmd_input { CMD_READY.as_bytes().to_vec() }
                    else { b"\x1eASTRION_TERMINAL_READY\x1f".to_vec() }),
                marker_tail: Vec::new(),
                stderr_filter: StderrFilter::new(is_wsl_client(&command)),
            }),
            wake: Condvar::new(), revision, settlement: Mutex::new(settlement),
        });
        if let Err(error) = platform::spawn(command, timeout, shared.clone(), timeout.is_none()) {
            return Err(match shared.settle() {
                Ok(_) => error,
                Err(settlement_error) => io::Error::new(error.kind(), format!("{error}. Could not archive command changes: {settlement_error}")),
            });
        }
        let process = Arc::new(Self { shared, cmd_input });
        if timeout.is_none() { process.require_terminal_ready()?; }
        Ok(process)
    }

    fn require_terminal_ready(&self) -> io::Result<()> {
        let (state, wait) = self.shared.wake.wait_timeout_while(self.state(), Duration::from_secs(2), |state| {
            state.status == Status::Running && state.marker.is_some()
        }).unwrap_or_else(|error| error.into_inner());
        if !wait.timed_out() && state.status == Status::Running && state.marker.is_none() {
            Ok(())
        } else {
            Err(io::Error::other(format!("Trusted terminal did not start: {}", state.output.text(0).trim())))
        }
    }

    pub(super) fn state(&self) -> MutexGuard<'_, State> { self.shared.state() }

    pub(super) fn cancel(&self) {
        self.state().cancelled = true;
        self.shared.wake.notify_all();
    }

    pub(super) fn wait_blocking(&self) {
        let _state = self.shared.wake.wait_while(self.state(), |state| state.status == Status::Running)
            .unwrap_or_else(|error| error.into_inner());
    }

    pub(super) async fn wait(&self) {
        self.until(|state| state.status != Status::Running).await;
    }

    pub(super) fn input(&self, text: &str) -> io::Result<u64> {
        let mut state = self.state();
        if state.status != Status::Running || state.cancelled {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "Terminal is closed"));
        }
        if !state.input.is_empty() {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "A terminal input is already queued"));
        }
        let cursor = state.output.end;
        state.last_command = text.to_owned();
        state.command_count += 1;
        state.updated_at = now();
        // A delimiter is only a UI completion hint. Shell authorization comes from
        // Seatbelt and the fixed conversation/process ownership, independent of output.
        let packet = if state.marker.is_some() {
            if self.cmd_input { format!("{text}\r\n") } else { format!("{text}\n") }
        } else {
            let id = Uuid::new_v4().simple().to_string();
            if self.cmd_input {
                let marker = format!("__ASTRION_{id}__");
                let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
                let input = format!("{text}\r\necho {marker}\r\n");
                state.marker = Some(marker.into_bytes());
                input
            } else {
                state.marker = Some(format!("\x1e{id}\x1f").into_bytes());
                let quoted = text.replace('\'', "'\\''");
                format!("builtin eval '{quoted}'; builtin printf '\\036%s\\037' '{id}'\n")
            }
        };
        let echo = format!("{text}\n");
        state.output.push(echo.as_bytes());
        state.last_output_at = Some(state.updated_at);
        state.input.extend(packet.bytes());
        self.shared.changed();
        Ok(cursor + echo.len() as u64)
    }

    pub(super) async fn wait_input(&self) {
        self.until(|state| state.marker.is_none() || state.status != Status::Running).await;
    }

    async fn until(&self, done: impl Fn(&State) -> bool) {
        let mut updates = self.shared.revision.subscribe();
        while !done(&self.state()) {
            if updates.changed().await.is_err() { break; }
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.cancel();
        self.wait_blocking();
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(|error| error.into_inner()) }

    fn changed(&self) {
        self.revision.send_modify(|revision| *revision = revision.wrapping_add(1));
        self.wake.notify_all();
    }

    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    fn finish(&self, finish: io::Result<Status>, code: io::Result<i32>, out: &[u8], err: &[u8], confirmed: bool) {
        let (status, message) = match (&finish, &code) {
            (_, Err(error)) | (Err(error), _) => (Status::Failed, Some(format!("Process supervision failed: {error}"))),
            (Ok(Status::Completed), Ok(0)) => (Status::Completed, None),
            (Ok(Status::Completed), Ok(code)) => (Status::Failed, Some(format!("Command exited with return code {code}"))),
            (Ok(Status::Timeout), _) => (Status::Timeout, Some("Command timed out".into())),
            (Ok(Status::Cancelled), _) => (Status::Cancelled, Some("Command cancelled".into())),
            (Ok(status), _) => (*status, None),
        };
        // Unconfirmed exits leave the durable pre-execution capture pending.
        let (edit_archive, versioning_error) = if confirmed {
            match self.settle() {
                Ok(archive) => (archive, None),
                Err(error) => (None, Some(error.to_string())),
            }
        } else {
            (None, self.take_settlement().map(|_| "Command archive is pending because process termination could not be confirmed".into()))
        };
        let mut state = self.state();
        if !(out.is_empty() && err.is_empty()) { state.read_output(out, err); }
        let unfinished = std::mem::take(&mut state.marker_tail);
        state.output.push(&unfinished);
        state.marker = None;
        state.flush_stderr();
        state.input.clear();
        state.status = status;
        state.message = message;
        state.versioning_error = versioning_error;
        state.edit_archive = edit_archive;
        state.return_code = code.ok();
        state.updated_at = now();
        state.finished_at = Some(state.updated_at);
        self.changed();
    }

    fn take_settlement(&self) -> Option<Settlement> {
        self.settlement.lock().unwrap_or_else(|error| error.into_inner()).take()
    }

    fn settle(&self) -> io::Result<Option<serde_json::Value>> {
        if let Some(settlement) = self.take_settlement() {
            return std::panic::catch_unwind(std::panic::AssertUnwindSafe(settlement))
                .unwrap_or_else(|_| Err(io::Error::other("Command archive settlement interrupted")));
        }
        Ok(None)
    }
}

impl State {
    pub(super) fn interactive(&self) -> bool { self.marker.is_some() && self.status == Status::Running }

    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    fn read_output(&mut self, stdout: &[u8], stderr: &[u8]) {
        if !stdout.is_empty() {
            if let Some(marker) = &self.marker {
                self.marker_tail.extend_from_slice(stdout);
                if let Some(first) = self.marker_tail.windows(marker.len()).position(|window| window == marker) {
                    self.output.push(&self.marker_tail[..first]);
                    self.output.push(&self.marker_tail[first + marker.len()..]);
                    self.marker_tail.clear();
                    self.marker = None;
                } else {
                    let matching = (1..marker.len()).rev().find(|&len| self.marker_tail.ends_with(&marker[..len])).unwrap_or(0);
                    let available = self.marker_tail.len() - matching;
                    self.output.push(&self.marker_tail[..available]);
                    self.marker_tail.drain(..available);
                }
            } else {
                self.output.push(stdout);
            }
        }
        self.stderr_filter.feed(stderr, &mut self.output);
        self.updated_at = now();
        self.last_output_at = Some(self.updated_at);
    }

    fn flush_stderr(&mut self) {
        self.stderr_filter.finish(&mut self.output);
    }
}

/// WSL 沙箱命令一律经 wsl.exe 客户端启动，只有它需要过滤宿主代理提示。
fn is_wsl_client(command: &Command) -> bool {
    let program = command.get_program().to_string_lossy().to_ascii_lowercase();
    program.rsplit(['\\', '/']).next() == Some("wsl.exe")
}

pub(super) fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod platform {
    use super::*;
    pub(super) fn spawn(_: Command, _: Option<Duration>, _: Arc<Shared>, _: bool) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Trusted Host process sandbox is unavailable"))
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod platform {
    use super::*;
    use std::{
        io::{Read, Write}, os::{fd::{AsRawFd, FromRawFd, OwnedFd}, unix::{net::UnixStream, process::{CommandExt, ExitStatusExt}}},
        process::{Child, Stdio},
    };

    #[cfg(target_os = "linux")]
    use astrion_linux_sandbox::linux::client::{CLEANUP_RECEIPT, CLEANUP_RECEIPT_FD};

    const POLL: Duration = Duration::from_millis(15);

    pub(super) fn spawn(command: Command, timeout: Option<Duration>, shared: Arc<Shared>, input: bool) -> io::Result<()> {
        let (ready, wait) = std::sync::mpsc::sync_channel(0);
        std::thread::Builder::new().name("astrion-host-process".into()).spawn(move || {
            let mut child = match start(command, input, &shared) {
                Ok(child) => child,
                Err(error) => { let _ = ready.send(Err(error)); return; }
            };
            if ready.send(Ok(())).is_err() {
                let code = child.reap();
                let confirmed = code.is_ok() && child.confirmed();
                shared.finish(Ok(Status::Cancelled), code, &[], &[], confirmed);
                return;
            }
            let launched = Instant::now();
            let mut stdout = child.process.stdout.take();
            let mut stderr = child.process.stderr.take();
            let mut stdin = child.process.stdin.take();
            let mut out = Vec::with_capacity(8192);
            let mut err = Vec::with_capacity(8192);
            let finish = loop {
                out.clear();
                err.clear();
                read(&mut stdout, &mut out);
                read(&mut stderr, &mut err);
                let mut state = shared.state();
                if !(out.is_empty() && err.is_empty()) {
                    state.read_output(&out, &err);
                    shared.changed();
                }
                if state.cancelled { break Ok(Status::Cancelled); }
                if timeout.is_some_and(|timeout| launched.elapsed() >= timeout) { break Ok(Status::Timeout); }
                match child.exited() {
                    Ok(true) => break Ok(Status::Completed),
                    Ok(false) => (),
                    Err(error) => break Err(error),
                }
                if let Some(pipe) = &mut stdin && !state.input.is_empty() {
                    match pipe.write(state.input.as_slices().0) {
                        Ok(count) => { state.input.drain(..count); }
                        Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => (),
                        Err(error) => break Err(error),
                    }
                }
                let _state = shared.wake.wait_timeout(state, POLL).unwrap_or_else(|error| error.into_inner());
            };
            #[cfg(target_os = "linux")]
            if child.receipt.is_some() && !matches!(finish, Ok(Status::Completed)) {
                child.stop_delegated(|| {
                    out.clear();
                    err.clear();
                    read(&mut stdout, &mut out);
                    read(&mut stderr, &mut err);
                    if !(out.is_empty() && err.is_empty()) {
                        shared.state().read_output(&out, &err);
                        shared.changed();
                    }
                });
            }
            let code = child.reap();
            let confirmed = code.is_ok() && child.confirmed();
            drop(stdin);
            // All remaining reads are non-blocking. Escaped descriptors cannot
            // hold the worker, HTTP cancellation, or backend shutdown open.
            out.clear();
            err.clear();
            read(&mut stdout, &mut out);
            read(&mut stderr, &mut err);
            drop((stdout, stderr));
            shared.finish(finish, code, &out, &err, confirmed);
        })?;
        wait.recv().map_err(io::Error::other)?
    }

    fn read<R: Read>(pipe: &mut Option<R>, output: &mut Vec<u8>) {
        let mut block = [0; 8192];
        // Check cancellation between bounded drain batches even for a busy pipe.
        for _ in 0..16 {
            let Some(reader) = pipe.as_mut() else { return; };
            match reader.read(&mut block) {
                Ok(0) => { *pipe = None; return; }
                Ok(count) => output.extend_from_slice(&block[..count]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => (),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return,
                Err(_) => { *pipe = None; return; }
            }
        }
    }

    fn start(plan: Command, input: bool, _shared: &Shared) -> io::Result<OwnedChild> {
        let (watch, control) = UnixStream::pair()?;
        // Reserve an owned descriptor before spawning. It stays close-on-exec in
        // the backend and is inherited deliberately only by the fixed guard script.
        let watch = duplicate_guard_fd(&watch)?;
        let descriptor = watch.as_raw_fd();
        #[cfg(target_os = "linux")]
        let receipt = if crate::process_runtime::linux::is_helper(plan.get_program())
            && _shared.settlement.lock().unwrap_or_else(|error| error.into_inner()).is_some()
        {
            let (receiver, sender) = UnixStream::pair()?;
            receiver.set_nonblocking(true)?;
            Some((receiver, duplicate_guard_fd(&sender)?))
        } else {
            None
        };
        #[cfg(target_os = "linux")]
        let receipt_fd = receipt.as_ref().map(|(_, sender)| sender.as_raw_fd());
        #[cfg(not(target_os = "linux"))]
        let receipt_fd: Option<i32> = None;
        let close_receipt = receipt_fd.map(|fd| format!("exec {fd}>&-; ")).unwrap_or_default();
        let watcher = format!(concat!(
            "({close_receipt}IFS= builtin read -r closed <&{fd}; builtin kill -KILL -- -\"$$\") </dev/null >/dev/null 2>&1 &\n",
            "exec {fd}<&-\n",
            "exec \"$@\"\n",
        ), fd=descriptor, close_receipt=close_receipt);
        let mut command = Command::new("/bin/bash");
        // This fixed supervisor handles only backend liveness. The supplied
        // command remains an opaque argv element of the OS sandbox invocation.
        command.args(["--noprofile", "--norc", "-c", &watcher, "astrion-process-guard"])
            .arg(plan.get_program()).args(plan.get_args()).env_clear();
        for (key, value) in plan.get_envs() {
            if let Some(value) = value { command.env(key, value); }
        }
        #[cfg(target_os = "linux")]
        if let Some(fd) = receipt_fd { command.env(CLEANUP_RECEIPT_FD, fd.to_string()); }
        command.current_dir(plan.get_current_dir().ok_or_else(|| io::Error::other("Missing process cwd"))?)
            .stdin(if input { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
        // SAFETY: setsid and fcntl are async-signal-safe. The parent holds both
        // descriptors across spawn, and only the child descriptor flags change.
        unsafe {
            command.pre_exec(move || {
                if libc::setsid() == -1 || libc::fcntl(descriptor, libc::F_SETFD, 0) == -1
                    || receipt_fd.is_some_and(|fd| libc::fcntl(fd, libc::F_SETFD, 0) == -1)
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = OwnedChild {
            process: command.spawn()?, reaped: false, control,
            #[cfg(target_os = "linux")]
            receipt: receipt.map(|(receiver, _sender)| receiver),
        };
        drop(watch);
        for fd in [child.process.stdin.as_ref().map(AsRawFd::as_raw_fd), child.process.stdout.as_ref().map(AsRawFd::as_raw_fd), child.process.stderr.as_ref().map(AsRawFd::as_raw_fd)].into_iter().flatten() {
            // SAFETY: each fd is held by child for the duration of the calls.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            if flags == -1 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } == -1 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(child)
    }

    fn duplicate_guard_fd(stream: &UnixStream) -> io::Result<OwnedFd> {
        let fd = unsafe { libc::fcntl(stream.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 10) };
        if fd == -1 { return Err(io::Error::last_os_error()); }
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    struct OwnedChild {
        process: Child,
        reaped: bool,
        control: UnixStream,
        #[cfg(target_os = "linux")]
        receipt: Option<UnixStream>,
    }

    impl OwnedChild {
        fn confirmed(&mut self) -> bool {
            #[cfg(target_os = "linux")]
            if let Some(receipt) = &mut self.receipt {
                let mut byte = [0];
                return receipt.read_exact(&mut byte).is_ok() && byte == [CLEANUP_RECEIPT];
            }
            true
        }

        #[cfg(target_os = "linux")]
        fn stop_delegated(&self, mut drain: impl FnMut()) {
            // Signal our unreaped client and wait for its broker stop receipt.
            if unsafe { libc::kill(self.process.id() as i32, libc::SIGTERM) } == -1 { return; }
            let deadline = Instant::now() + Duration::from_secs(12);
            while Instant::now() < deadline && matches!(self.exited(), Ok(false)) {
                drain();
                std::thread::sleep(POLL);
            }
        }

        fn exited(&self) -> io::Result<bool> {
            let mut status = std::mem::MaybeUninit::<libc::siginfo_t>::zeroed();
            // SAFETY: waitid only observes our child. WNOWAIT retains the PID
            // until we kill its process group, preventing PID reuse during cleanup.
            let result = unsafe { libc::waitid(libc::P_PID, self.process.id() as libc::id_t, status.as_mut_ptr(), libc::WEXITED | libc::WNOHANG | libc::WNOWAIT) };
            if result == 0 {
                Ok(unsafe { status.assume_init().si_pid() } != 0)
            } else {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted { Ok(false) } else { Err(error) }
            }
        }

        fn reap(&mut self) -> io::Result<i32> {
            let pid = self.process.id() as libc::pid_t;
            // SAFETY: only this thread waits/reaps the process and its PID is
            // retained here. A successful setsid made pid its isolated group ID.
            let sent = unsafe { libc::kill(-pid, libc::SIGKILL) };
            let termination = if sent == -1 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() == Some(libc::ESRCH) { Ok(()) } else {
                    let _ = self.process.kill();
                    Err(error)
                }
            } else { Ok(()) };
            let result = self.process.wait();
            self.reaped = true;
            let _ = self.control.shutdown(std::net::Shutdown::Both);
            termination?;
            let status = result?;
            Ok(status.code().or_else(|| status.signal().map(|signal| -signal)).unwrap_or(-1))
        }
    }

    impl Drop for OwnedChild {
        fn drop(&mut self) {
            if !self.reaped { let _ = self.reap(); }
        }
    }
}

#[cfg(windows)]
#[path = "process_windows.rs"]
mod platform;

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn settles_real_processes_after_success_failure_timeout_and_cancellation() {
        use std::sync::{atomic::{AtomicUsize, Ordering}, mpsc};

        for (script, status) in [
            ("exit 0", Status::Completed),
            ("exit 3", Status::Failed),
            ("exec /bin/sleep 5", Status::Timeout),
            ("exec /bin/sleep 5", Status::Cancelled),
        ] {
            let timeout = if status == Status::Timeout { Duration::from_millis(80) } else { Duration::from_secs(3) };
            let mut command = Command::new("/bin/bash");
            command.args(["-c", script]).current_dir(".");
            let (entered, wait) = mpsc::sync_channel(1);
            let (release, finish) = mpsc::sync_channel(1);
            let visits = Arc::new(AtomicUsize::new(0));
            let count = visits.clone();
            let process = Process::spawn(command, Some(timeout), false, Some(Box::new(move || {
                count.fetch_add(1, Ordering::Relaxed);
                entered.send(()).map_err(io::Error::other)?;
                finish.recv_timeout(Duration::from_secs(5)).map(|()| None).map_err(io::Error::other)
            }))).unwrap();
            if status == Status::Cancelled { process.cancel(); }
            wait.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|error| {
                let state = process.state();
                panic!("{status:?}: settlement did not start ({error}) / {:?} / {:?}", state.status, state.message);
            });
            assert_eq!(process.state().status, Status::Running);
            release.send(()).unwrap();
            process.wait_blocking();
            assert_eq!(process.state().status, status);
            assert!(process.state().versioning_error.is_none());
            drop(process);
            assert_eq!(visits.load(Ordering::Relaxed), 1);
        }
    }

    #[cfg(unix)]
    #[test]
    fn settles_a_confirmed_launch_failure() {
        let mut command = Command::new("/bin/bash");
        command.current_dir(format!("nonexistent-{}", Uuid::new_v4()));
        let (entered, wait) = std::sync::mpsc::sync_channel(1);
        let result = Process::spawn(command, Some(Duration::from_secs(1)), false, Some(Box::new(move || {
            entered.send(()).map(|()| None).map_err(io::Error::other)
        })));
        assert!(result.is_err());
        assert!(wait.try_recv().is_ok());
    }

    const NOTICE: &str = "wsl: 检测到 localhost 代理配置，但未镜像到 WSL。NAT 模式下的 WSL 不支持 localhost 代理。\r\n";
    const ENGLISH: &str = "wsl: A localhost proxy configuration was detected but not mirrored into WSL.\r\n";

    fn filter(chunks: &[&str], enabled: bool) -> String {
        let mut filter = StderrFilter::new(enabled);
        let mut output = Output { bytes: VecDeque::new(), end: 0, limit: 4096 };
        for chunk in chunks { filter.feed(chunk.as_bytes(), &mut output); }
        filter.finish(&mut output);
        output.text(0)
    }

    #[test]
    fn drops_wsl_proxy_notice_in_both_locales() {
        assert_eq!(filter(&[NOTICE], true), "");
        assert_eq!(filter(&[ENGLISH], true), "");
    }

    #[test]
    fn keeps_real_command_output() {
        assert_eq!(filter(&["hello\n"], true), "hello\n");
        assert_eq!(filter(&[NOTICE, "hello\n"], true), "hello\n");
        assert_eq!(filter(&["wsl: command failed\n"], true), "wsl: command failed\n");
        assert_eq!(filter(&["localhost proxy\n"], true), "localhost proxy\n");
    }

    #[test]
    fn passes_through_when_filter_is_disabled() {
        assert_eq!(filter(&[NOTICE], false), NOTICE);
    }

    #[test]
    fn handles_notice_split_across_chunks() {
        assert_eq!(filter(&["wsl: 检测到 local", "host 代理配置，被镜像\r\n", "ok\n"], true), "ok\n");
    }
}
