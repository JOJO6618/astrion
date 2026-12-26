//! One lazy, private, multiplexed Node pipe per Linux Web Host. No command
//! arguments or page data are logged. A broken pipe fails in-flight calls and
//! only a subsequent independent request can start another worker.
use crate::{approval::ExecutionMode, remote_host::browser_assets::BrowserAssets};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::{mpsc, oneshot},
    time::timeout,
};

const MAX_FRAME: usize = 40 * 1024 * 1024;
const UNAVAILABLE: &str = "Linux 浏览器进程不可用，请检查安装状态。";
const CHROME: &str = "/usr/local/libexec/astrion-browser/chrome-linux64/chrome";

#[derive(Clone)]
pub(crate) struct LinuxBrowser(Arc<Host>);
struct Host {
    script: PathBuf,
    profile: PathBuf,
    socket: PathBuf,
    port: u16,
    handle: tokio::runtime::Handle,
    sender: Mutex<Option<mpsc::Sender<Request>>>,
    files: Mutex<HashMap<String, (Instant, BrowserAssets)>>,
}
struct Request {
    id: String,
    frame: Vec<u8>,
    response: oneshot::Sender<Value>,
}

impl LinuxBrowser {
    pub(super) fn discover(resources: &Path, data: &Path, port: u16) -> Option<Self> {
        #[cfg(target_os = "linux")]
        let uid = {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata("/proc/self").ok()?.uid()
        };
        #[cfg(not(target_os = "linux"))]
        let uid = 0u32;
        let script = resources.join("browser-runtime/linux/main.mjs");
        if uid == 0
            || !script.is_file()
            || !Path::new(CHROME).is_file()
            || !resources
                .join("node_modules/playwright-core/package.json")
                .is_file()
        {
            return None;
        }
        Some(Self(Arc::new(Host {
            script: script.canonicalize().ok()?,
            profile: data.canonicalize().ok()?.join("linux-browser"),
            socket: PathBuf::from(format!("/run/astrion-browser-{uid}/vault.sock")),
            port,
            handle: tokio::runtime::Handle::try_current().ok()?,
            sender: Mutex::default(),
            files: Mutex::default(),
        })))
    }

    pub(super) fn maintain(&self, store: std::sync::Weak<Mutex<super::Store>>) {
        let host = Arc::downgrade(&self.0);
        self.0.handle.spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(15));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                let Some(host) = host.upgrade() else { break };
                if let Ok(mut files) = host.files.lock() {
                    files.retain(|_, (last, _)| last.elapsed() < Duration::from_secs(60));
                }
                if !host.sender.lock().is_ok_and(|s| s.as_ref().is_some_and(|tx| !tx.is_closed())) { continue; }
                let Some(store) = store.upgrade() else { break };
                let active = {
                    let Ok(store) = store.try_lock() else { continue };
                    store.tasks.values().filter(|t| t.status == super::Status::Running)
                        .map(|t| json!({"username":"host", "workspace_id":t.workspace_id, "conversation_id":t.conversation_id}))
                        .collect::<Vec<_>>()
                };
                let _ = Self(host).post("retention", &json!({"active":active}), Duration::from_secs(5)).await;
            }
        });
    }

    fn owner(identity: &Value) -> String {
        json!([identity["workspace_id"], identity["conversation_id"]]).to_string()
    }

    pub(super) fn assets(
        &self,
        identity: &Value,
        root: &Path,
        data: &Path,
        execution: ExecutionMode,
    ) -> io::Result<String> {
        let mut all = self
            .0
            .files
            .lock()
            .map_err(|_| io::Error::other("resource lock"))?;
        all.retain(|_, (last, _)| last.elapsed() < Duration::from_secs(60));
        let key = Self::owner(identity);
        let direct = execution == ExecutionMode::Direct;
        if let Some((last, assets)) = all.get_mut(&key)
            && assets.matches(root, direct)
        {
            *last = Instant::now();
            assets.contact(true);
            return Ok(assets.base.clone());
        }
        let _enter = self.0.handle.enter();
        let assets = BrowserAssets::new(root, data, direct)?;
        let base = assets.base.clone();
        all.insert(key, (Instant::now(), assets));
        Ok(base)
    }

    pub(crate) async fn post(
        &self,
        operation: &str,
        payload: &Value,
        limit: Duration,
    ) -> Result<Value, String> {
        if operation == "release"
            && let Ok(mut files) = self.0.files.lock()
        {
            files.remove(&Self::owner(&payload["identity"]));
        }
        let tx = {
            let mut slot = self.0.sender.lock().map_err(|_| UNAVAILABLE)?;
            if slot.as_ref().is_none_or(mpsc::Sender::is_closed) {
                if matches!(operation, "release" | "cancel" | "prompt" | "retention") {
                    return Ok(json!({"success":true,"prompt":null}));
                }
                let (tx, rx) = mpsc::channel(64);
                let worker = worker_command(&self.0);
                self.0.handle.spawn(serve(worker, rx));
                *slot = Some(tx);
            }
            slot.as_ref().ok_or(UNAVAILABLE)?.clone()
        };
        let id = uuid::Uuid::new_v4().simple().to_string();
        let mut frame =
            serde_json::to_vec(&json!({"id":id,"operation":operation,"payload":payload}))
                .map_err(|_| UNAVAILABLE)?;
        if frame.len() > 2 * 1024 * 1024 {
            return Err("浏览器请求过大。".into());
        }
        frame.push(b'\n');
        let (response, reply) = oneshot::channel();
        timeout(limit, async {
            tx.send(Request {
                id,
                frame,
                response,
            })
            .await
            .map_err(|_| UNAVAILABLE.to_owned())?;
            reply.await.map_err(|_| UNAVAILABLE.to_owned())
        })
        .await
        .map_err(|_| "Linux 浏览器请求超时。".to_owned())?
    }
}

fn worker_command(host: &Host) -> Command {
    let mut cmd =
        Command::new(std::env::var_os("ASTRION_BROWSER_NODE").unwrap_or_else(|| "node".into()));
    cmd.arg(&host.script)
        .arg(CHROME)
        .arg(&host.profile)
        .arg(&host.socket)
        .arg(host.port.to_string())
        .current_dir(host.script.parent().expect("browser entry directory"))
        .kill_on_drop(true)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for key in ["PATH", "LANG", "LC_ALL", "TZ"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd.env("HOME", &host.profile);
    cmd
}

async fn serve(mut cmd: Command, mut queue: mpsc::Receiver<Request>) {
    let Ok(mut child) = cmd.spawn() else { return };
    let (Some(mut sink), Some(source)) = (child.stdin.take(), child.stdout.take()) else {
        return;
    };
    let mut source = BufReader::new(source);
    let mut pending = HashMap::new();
    let mut line = Vec::new();
    loop {
        // read_until is cancellation-safe. Preserve a partially received line
        // when a concurrent cancellation or another tab wins the select.
        let mut reader = (&mut source).take((MAX_FRAME - line.len()) as u64);
        tokio::select! {
            item = queue.recv() => {
                let Some(item) = item else { break };
                if item.response.is_closed() { continue; }
                pending.retain(|_, tx: &mut oneshot::Sender<Value>| !tx.is_closed());
                if pending.len() >= 128 { break; }
                if !matches!(timeout(Duration::from_secs(10), sink.write_all(&item.frame)).await, Ok(Ok(()))) { break; }
                pending.insert(item.id, item.response);
            }
            read = reader.read_until(b'\n', &mut line) => {
                if !matches!(read, Ok(n) if n > 0) || !line.ends_with(b"\n") { break; }
                let Ok(mut message) = serde_json::from_slice::<Value>(&line) else { break };
                line.clear();
                if let Some(id) = message["id"].as_str()
                    && let Some(reply) = pending.remove(id) && message["result"].is_object() {
                    let _ = reply.send(message["result"].take());
                }
            }
        }
    }
    drop(queue);
    drop(pending);
    drop(sink);
    let _ = timeout(Duration::from_secs(4), child.wait()).await;
}
