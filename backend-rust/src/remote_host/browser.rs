//! Desktop browser calls scoped to the authenticated controller and shared workspace.
use super::{RemoteHost, browser_assets::BrowserAssets};
use crate::{
    runtime::{Runtime, native_browser_files, remote_browser},
    project_git::command::path_spelling,
    tools::read_file::verify_shared_browser_file,
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Component, Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::{sync::oneshot, task::JoinHandle};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct BrowserSessions(Mutex<HashMap<Scope, Session>>);

#[derive(Clone, PartialEq, Eq, Hash)]
struct Scope {
    peer: String,
    workspace: String,
    share: String,
    activation: Uuid,
    binding: Uuid,
}

impl Scope {
    fn conversation(&self) -> String {
        format!("remote-{}-{}-{}", self.peer, self.activation, self.binding)
    }

    fn identity(&self) -> Value {
        json!({"username":"host", "workspace_id":self.workspace,
            "conversation_id":self.conversation(), "remote":true})
    }
}

pub(super) const RETAIN_SECONDS: u64 = 30 * 60;
pub(super) const CONTACT_GRACE: Duration = Duration::from_secs(60);

struct Session {
    last_contact: Instant,
    paused_at: Option<Instant>,
    files: HashSet<String>,
    assets: Option<BrowserAssets>,
    job: Option<Job>,
    release: Option<Job>,
}

impl Session {
    fn expired(&self, now: Instant) -> bool {
        let deadline = self.paused_at.unwrap_or(self.last_contact + CONTACT_GRACE)
            + Duration::from_secs(RETAIN_SECONDS);
        now >= deadline
    }
}

struct Job {
    id: Uuid,
    response: oneshot::Receiver<Value>,
    task: JoinHandle<()>,
    result: Option<Value>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Job {
    fn response(&mut self) -> Value {
        if self.result.is_none() {
            match self.response.try_recv() {
                Ok(result) => self.result = Some(result),
                Err(oneshot::error::TryRecvError::Empty) => {
                    return json!({"success":true,"pending":true});
                }
                Err(oneshot::error::TryRecvError::Closed) => {
                    return failure("目标浏览器操作已中断。");
                }
            }
        }
        self.result.clone().unwrap_or_default()
    }
}

impl BrowserSessions {
    pub(super) fn active(&self) -> bool {
        self.0.lock().is_ok_and(|sessions| !sessions.is_empty())
    }

    pub(super) fn execute(
        &self,
        runtime: &Runtime,
        workspace: &str,
        root: &Path,
        data: &Path,
        share: &str,
        activation: Uuid,
        request: &Value,
    ) -> io::Result<Value> {
        let missing = || io::Error::other("远程浏览器请求缺少会话身份。");
        let id = |key: &str| {
            Uuid::parse_str(request[key].as_str().ok_or_else(missing)?).map_err(io::Error::other)
        };
        let scope = Scope {
            peer: request["_peer"].as_str().ok_or_else(missing)?.into(),
            workspace: workspace.into(),
            share: share.into(),
            activation,
            binding: id("binding_id")?,
        };
        let mut sessions = self
            .0
            .lock()
            .map_err(|_| io::Error::other("远程浏览器状态不可用。"))?;
        let now = Instant::now();
        let operation = request["operation"].as_str().unwrap_or_default();
        if operation == "browser_close_tabs" {
            if let Some(session) = sessions.get_mut(&scope) { session.assets = None; }
            let bridge = runtime
                .desktop_browser_bridge()
                .ok_or_else(|| io::Error::other("目标机内置浏览器不可用。"))?;
            let identity = json!({"identity":scope.identity()});
            tokio::spawn(async move {
                let _ = bridge
                    .post("release", &identity, Duration::from_secs(3))
                    .await;
            });
            return Ok(json!({"success":true}));
        }
        if operation == "browser_release" {
            let Some(session) = sessions.get_mut(&scope) else {
                return Ok(json!({"success":true}));
            };
            session.job = None;
            session.assets = None;
            let job = session
                .release
                .get_or_insert_with(|| start_release(runtime, &scope));
            let result = job.response();
            if result["pending"] != true && result["success"] == true {
                sessions.remove(&scope);
            }
            return Ok(result);
        }
        if let Some(session) = sessions.get_mut(&scope) {
            if session.release.is_some() || session.expired(now) {
                return Ok(failure("远程浏览器会话已结束。"));
            }
            match operation {
                "browser_pause" => {
                    session.paused_at.get_or_insert(now);
                    if let Some(assets) = &session.assets { assets.contact(false); }
                    return Ok(json!({"success":true}));
                }
                "browser_resume" => {
                    session.paused_at = None;
                    session.last_contact = now;
                    if let Some(assets) = &session.assets { assets.contact(true); }
                    return Ok(json!({"success":true,"resumed":true}));
                }
                _ if session.paused_at.is_some() => {
                    return Ok(failure("远程浏览器会话已暂停。"));
                }
                _ => {
                    session.last_contact = now;
                    if let Some(assets) = &session.assets { assets.contact(true); }
                }
            }
        }
        match operation {
            "browser_pause" | "browser_keepalive" => return Ok(json!({"success":true})),
            "browser_resume" => return Ok(json!({"success":true,"resumed":false})),
            _ => {}
        }
        let job_id = id("job")?;
        if operation == "browser_result" {
            let Some(session) = sessions.get_mut(&scope) else {
                return Ok(failure("远程浏览器会话已结束。"));
            };
            return Ok(match session.job.as_mut().filter(|job| job.id == job_id) {
                Some(job) => job.response(),
                None => failure("远程浏览器请求已失效。"),
            });
        }
        if let Some(previous) = sessions
            .get_mut(&scope)
            .and_then(|session| session.job.as_mut())
        {
            let result = previous.response();
            if previous.id == job_id {
                return Ok(result);
            }
            if result["pending"] == true {
                return Ok(failure("此会话的目标浏览器仍在处理上一个请求。"));
            }
        }
        let bridge = runtime
            .desktop_browser_bridge()
            .ok_or_else(|| io::Error::other("目标机内置浏览器不可用。"))?;
        let op = request["op"].as_str().unwrap_or_default();
        if op != "site" && !remote_browser::supported(&format!("browser_{op}")) {
            return Ok(failure("目标浏览器不支持此操作。"));
        }
        let mut args = request["arguments"].clone();
        let approved_site = request["approved_site"].as_str();
        if remote_browser::requires_site_approval(op, &args)
            && approved_site.is_none_or(str::is_empty)
        {
            return Ok(failure("远程浏览器动作缺少站点批准。"));
        }
        // The publishing Host checked the environment against its policy.
        // Older controllers without that field retain the sandbox boundary.
        let direct = request["environment"]["execution_mode"] == "direct";
        if !direct && let Some(guard) = crate::process_runtime::data_guard::current() { guard.check(root)?; }
        let file_url = if matches!(op, "navigate" | "tabs") {
            args["url"]
                .as_str()
                .filter(|url| url.trim_start().to_ascii_lowercase().starts_with("file:"))
                .map(|url| browser_file(root, data, url, direct))
                .transpose()?
        } else {
            None
        };
        if let Some(url) = &file_url {
            args["url"] = json!(url);
        }
        let readable_paths = browser_paths(root, data, &mut args, direct)?;
        let mut payload = json!({"call_id":format!("remote-{job_id}"),"op":op,"identity":scope.identity(),
            "args":args,"reveal":false,"readable_paths":readable_paths,
            "allowed_sites":approved_site.into_iter().collect::<Vec<_>>()});
        if remote_browser::always_approve(op) {
            payload["approved_url"] = request["approved_url"].clone();
        }
        if matches!(
            op,
            "navigate"
                | "handle_dialog"
                | "hover"
                | "scroll"
                | "click"
                | "type"
                | "fill_form"
                | "select_option"
                | "press_key"
                | "drag"
                | "file_upload"
                | "drop"
                | "evaluate"
        ) || (op == "tabs" && payload["args"]["action"] == "new")
        {
            use crate::knowledge::storage::{ensure_dir, open_canonical_dir};
            if !direct && let Some(guard) = crate::process_runtime::data_guard::current() {
                guard.check(&root.join(".astrion/browser_downloads"))?;
            }
            let folder = ensure_dir(&open_canonical_dir(root)?, ".astrion")?;
            ensure_dir(&folder, "browser_downloads")?;
            payload["download_dir"] = json!(root.join(".astrion/browser_downloads"));
        }
        let session = sessions.entry(scope).or_insert_with(|| Session {
            last_contact: now,
            paused_at: None,
            files: HashSet::new(),
            assets: None,
            job: None,
            release: None,
        });
        // Recheck files on B for every call, including history navigation and restored tabs.
        session
            .files
            .retain(|url| browser_file(root, data, url, direct).is_ok());
        session.files.extend(file_url);
        payload["file_urls"] = json!(session.files);
        if !session.files.is_empty() {
            if session.assets.as_ref().is_none_or(|assets| !assets.matches(root, direct)) {
                session.assets = Some(BrowserAssets::new(root, data, direct)?);
            }
            payload["file_resource_base"] = json!(session.assets.as_ref().unwrap().base);
        } else {
            session.assets = None;
        }
        let (send, response) = oneshot::channel();
        let root = root.to_owned();
        let task = tokio::spawn(async move {
            let result = bridge
                .post("call", &payload, Duration::from_secs(150))
                .await;
            let result = match result {
                Ok(mut result) => {
                    if let Some(image) = result
                        .as_object_mut()
                        .and_then(|fields| fields.remove("image_base64"))
                    {
                        if !direct && crate::process_runtime::data_guard::current().is_some_and(|guard| guard.check(&root.join(".astrion/browser_screenshots")).is_err()) {
                            let _ = send.send(failure(crate::process_runtime::data_guard::MESSAGE));
                            return;
                        }
                        match image
                            .as_str()
                            .map(|bytes| native_browser_files::screenshot(&root, bytes))
                        {
                            Some(Ok(path)) => result["screenshot_path"] = json!(path),
                            _ => result = failure("目标机未能保存浏览器截图。"),
                        }
                    }
                    result["op"] = payload["op"].clone();
                    if result.to_string().len() > 600_000 {
                        failure("远程浏览器返回内容过大。")
                    } else {
                        result
                    }
                }
                Err(error) => failure(&error),
            };
            let _ = send.send(result);
        });
        session.job = Some(Job {
            id: job_id,
            response,
            task,
            result: None,
        });
        Ok(json!({"success":true,"pending":true}))
    }

    pub(super) fn cleanup(&self, host: &RemoteHost, runtime: &Runtime) {
        let Ok(catalog) = host.0.registry.load() else {
            return;
        };
        let Ok(namespace) = host.store().and_then(|store| store.share_namespace()) else {
            return;
        };
        self.reap(runtime, |scope| {
            catalog.remote_activation(&scope.workspace, &namespace) != Some(scope.activation)
        });
    }

    pub(super) fn release_all(&self, runtime: &Runtime) {
        self.reap(runtime, |_| true);
    }

    fn reap(&self, runtime: &Runtime, invalid: impl Fn(&Scope) -> bool) {
        if let Ok(mut sessions) = self.0.lock() {
            let now = Instant::now();
            sessions.retain(|scope, session| {
                if session.release.is_none() && !session.expired(now) && !invalid(scope) {
                    return true;
                }
                session.job = None;
                session.assets = None;
                let Some(job) = session.release.as_mut() else {
                    session.release = Some(start_release(runtime, scope));
                    return true;
                };
                let result = job.response();
                if result["pending"] == true {
                    return true;
                }
                if result["success"] != true {
                    session.release = Some(start_release(runtime, scope));
                    return true;
                }
                false
            });
        }
    }
}

fn start_release(runtime: &Runtime, scope: &Scope) -> Job {
    let bridge = runtime.desktop_browser_bridge();
    let request = json!({"identity":scope.identity()});
    let (send, response) = oneshot::channel();
    let task = tokio::spawn(async move {
        let result = match bridge {
            Some(bridge) => {
                bridge
                    .post("release", &request, Duration::from_secs(3))
                    .await
            }
            None => Ok(json!({"success":true})),
        };
        let _ = send.send(result.unwrap_or_else(|error| failure(&error)));
    });
    Job {
        id: scope.binding,
        response,
        task,
        result: None,
    }
}

fn browser_file(root: &Path, data: &Path, url: &str, direct: bool) -> io::Result<String> {
    let invalid = || io::Error::other("远程浏览器文件地址无效。");
    let url = reqwest::Url::parse(url.trim()).map_err(|_| invalid())?;
    if url.scheme() != "file"
        || !url.host_str().is_none_or(|host| host == "localhost")
        || url.query().is_some()
    {
        return Err(invalid());
    }
    let path = url.to_file_path().map_err(|_| invalid())?;
    if !direct && let Some(guard) = crate::process_runtime::data_guard::current() { guard.check(&path)?; }
    let relative = path.strip_prefix(path_spelling(root))
        .map_err(|_| io::Error::new(io::ErrorKind::PermissionDenied, "本地文件不在远程工作区内。"))?;
    verify_shared_browser_file(root, data, relative.to_str().ok_or_else(invalid)?)?;
    let mut destination = reqwest::Url::from_file_path(path).map_err(|_| invalid())?;
    destination.set_fragment(url.fragment());
    Ok(destination.to_string())
}

fn browser_paths(root: &Path, data: &Path, args: &mut Value, direct: bool) -> io::Result<Vec<PathBuf>> {
    let Some(paths) = args["paths"].as_array() else {
        return Ok(Vec::new());
    };
    let absolute = paths
        .iter()
        .map(|path| {
            let raw = path
                .as_str()
                .ok_or_else(|| io::Error::other("上传路径必须是文本。"))?;
            let path = Path::new(raw);
            if path.is_absolute()
                || path
                    .components()
                    .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
            {
                return Err(io::Error::other("请使用目标工作区相对路径。"));
            }
            if !direct && let Some(guard) = crate::process_runtime::data_guard::current() { guard.check(&root.join(path))?; }
            verify_shared_browser_file(root, data, raw)?;
            Ok(root.join(path))
        })
        .collect::<io::Result<Vec<_>>>()?;
    args["paths"] = json!(absolute);
    Ok(absolute)
}

fn failure(error: &str) -> Value {
    json!({"success":false,"error":error})
}

#[cfg(test)]
#[path = "../../../test/2026-12-05_RemoteBrowserLease/expiry.rs"]
mod tests;
