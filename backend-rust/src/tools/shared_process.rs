//! Connection-owned process resources used by the Host and standalone Runner.
use super::{
    edit_archive::capture_remote_command,
    shared_edit::{authorize, request_binding},
    shared_worktree,
};
use crate::process_runtime::{
    ExecutionMode, Invocation, Network, Owner, ProcessResources, SandboxAccess, Scope,
    terminal_allowed,
};
use astrion_remote_device::identity::DeviceStore;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::{sync::oneshot, task::JoinHandle};
use uuid::Uuid;

const CONTACT_GRACE: Duration = Duration::from_secs(60);
const RETENTION: Duration = Duration::from_secs(30 * 60);

#[derive(Default)]
pub(crate) struct ProcessSessions(Mutex<State>);

#[derive(Default)]
struct State {
    sessions: HashMap<Key, Session>,
    resources: ProcessResources,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct Key {
    owner: Owner,
    share: String,
    activation: Uuid,
}

struct Session {
    last_contact: Instant,
    paused_at: Option<Instant>,
    job: Option<Job>,
}

struct Job {
    id: Uuid,
    result: Option<Value>,
    receiver: oneshot::Receiver<(Value, Option<(Owner, String)>)>,
    task: JoinHandle<()>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Job {
    fn poll(&mut self, resources: &mut ProcessResources) -> Value {
        if let Some(reply) = &self.result {
            return reply.clone();
        }
        let result = match self.receiver.try_recv() {
            Ok((result, consumed)) => {
                if let Some((owner, id)) = consumed {
                    resources.consume(&owner, &id);
                }
                result
            }
            Err(oneshot::error::TryRecvError::Empty) => {
                return json!({"success":true,"pending":true});
            }
            Err(oneshot::error::TryRecvError::Closed) => failure("目标进程请求已中断。"),
        };
        self.result = Some(result.clone());
        result
    }
}

pub(crate) fn handles(operation: &str) -> bool {
    matches!(
        operation,
        "remote_process" | "process_result" | "process_state" | "process_cancel"
    )
}

pub(crate) fn controls(operation: &str) -> bool {
    matches!(
        operation,
        "browser_pause" | "browser_resume" | "browser_keepalive" | "browser_release"
    )
}

impl ProcessSessions {
    pub(crate) fn configure(&self, deploy: &Path, data: &Path) -> io::Result<()> {
        self.state()?.resources.configure(deploy, data)
    }

    pub(crate) fn available(&self) -> bool {
        self.state().is_ok_and(|state| state.resources.available())
    }

    pub(crate) fn active(&self) -> bool {
        self.state().is_ok_and(|state| !state.sessions.is_empty())
    }

    fn state(&self) -> io::Result<MutexGuard<'_, State>> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("目标进程状态不可用。"))
    }

    pub(crate) fn execute(
        &self,
        store: &DeviceStore,
        workspace: &str,
        root: &Path,
        data: &Path,
        share: &str,
        activation: Uuid,
        request: &Value,
    ) -> io::Result<Value> {
        let missing = || io::Error::other("远程进程请求身份无效。");
        let binding_id = Uuid::parse_str(request["binding_id"].as_str().ok_or_else(missing)?)
            .map_err(io::Error::other)?;
        let peer = request["_peer"].as_str().ok_or_else(missing)?;
        let review_id = if request["operation"] == "remote_process" {
            &request["arguments"]["review_id"]
        } else {
            &request["review_id"]
        };
        let review_id = if review_id.is_null() {
            None
        } else {
            Some(
                Uuid::parse_str(review_id.as_str().ok_or_else(missing)?)
                    .map_err(io::Error::other)?
                    .to_string(),
            )
        };
        let review = review_id.is_some();
        let key = Key {
            owner: Owner {
                user: "remote".into(),
                workspace_id: workspace.into(),
                workspace: root.to_owned(),
                conversation: format!("remote-{peer}-{activation}-{binding_id}"),
                actor: review_id.as_ref().map(|id| format!("review-{id}")),
            },
            share: share.into(),
            activation,
        };
        let operation = request["operation"].as_str().unwrap_or_default();
        let mut state = self.state()?;
        let State {
            sessions,
            resources,
        } = &mut *state;
        if operation == "browser_release" {
            sessions.retain(|other, _| {
                other.owner.workspace_id != workspace
                    || other.owner.conversation != key.owner.conversation
            });
            resources.close_conversation(workspace, Some(&key.owner.conversation));
            return Ok(json!({"success":true}));
        }
        let now = Instant::now();
        if sessions
            .get(&key)
            .is_some_and(|session| expired(session, now))
        {
            sessions.remove(&key);
            close_owner(resources, &key.owner);
            return Ok(if controls(operation) {
                json!({"success":true,"resumed":false})
            } else {
                failure("远程进程会话已到期。")
            });
        }
        if let Some(session) = sessions.get_mut(&key) {
            match operation {
                "browser_pause" => {
                    session.paused_at.get_or_insert(now);
                    return Ok(json!({"success":true}));
                }
                "browser_resume" => {
                    session.paused_at = None;
                    session.last_contact = now;
                    return Ok(json!({"success":true,"resumed":true}));
                }
                _ if session.paused_at.is_some() => return Ok(failure("远程进程会话已暂停。")),
                _ => session.last_contact = now,
            }
        }
        if controls(operation) {
            return Ok(json!({"success":true,"resumed":false}));
        }
        if operation == "process_state" {
            return process_state(resources, &key.owner, data, request);
        }
        let arguments = &request["arguments"];
        let job_id = if operation == "remote_process" {
            &arguments["job"]
        } else {
            &request["job"]
        };
        let job_id =
            Uuid::parse_str(job_id.as_str().ok_or_else(missing)?).map_err(io::Error::other)?;
        let previous = sessions
            .get_mut(&key)
            .and_then(|session| session.job.as_mut());
        if operation == "process_cancel" {
            if let Some(job) = previous.filter(|job| job.id == job_id) {
                if job.poll(resources)["pending"] == true {
                    job.task.abort();
                    job.result = Some(failure("目标进程请求已取消。"));
                }
                if review {
                    sessions.remove(&key);
                    close_owner(resources, &key.owner);
                }
            }
            return Ok(json!({"success":true}));
        }
        if operation == "process_result" {
            return Ok(previous.filter(|job| job.id == job_id).map_or_else(
                || failure("目标进程请求已失效。"),
                |job| job.poll(resources),
            ));
        }
        if operation != "remote_process" {
            return Err(missing());
        }
        let binding = request_binding(store, share, request)?;
        let proof = authorize(request, &binding)?;
        let tool = arguments["tool"].as_str().ok_or_else(missing)?;
        let invocation = Invocation::parse(tool, &arguments["call"]).map_err(io::Error::other)?;
        let full = matches!(
            invocation,
            Invocation::Command {
                full_access: true,
                ..
            }
        );
        let direct = !review && binding.environment.execution_mode == "direct";
        binding.policy.check(direct, full)?;
        let write = arguments["write"] == true;
        if review
            && (write
                || !matches!(&invocation, Invocation::Command {
            timeout, background: false, full_access: false, modified_files, ..
        } if *timeout <= Duration::from_secs(60) && modified_files.is_empty())
                || !arguments["child_access"].is_null())
        {
            return Err(io::Error::other("审核取证仅允许60秒内的前台只读沙箱命令。"));
        }
        if direct && full || invocation.declares_writes() && !write {
            return Err(io::Error::other("目标进程调用超出已批准的写入范围。"));
        }
        if let Some(job) = previous {
            let result = job.poll(resources);
            if job.id == job_id {
                return Ok(result);
            }
            if result["pending"] == true {
                return Ok(failure("目标会话仍在处理上一条进程请求。"));
            }
        }
        let base = shared_worktree::execution_root(root, request)?;
        let child = arguments["child_access"].as_str();
        let cwd = if child.is_some() {
            shared_worktree::child_directory(
                root,
                &json!({"worktree":request["worktree"],"child_directory":arguments["child_directory"]}),
                false,
            )?
        } else {
            base.clone()
        };
        let fixed = match child {
            Some("working_dir_write") if !direct => Some(cwd.clone()),
            Some("workspace_write") if !direct => Some(base),
            Some("sandbox_write") if !direct => None,
            Some("full_access") if direct => None,
            None => None,
            _ => return Err(io::Error::other("子智能体进程权限超出当前批准范围。")),
        };
        let mut owner = key.owner.clone();
        if child.is_some() {
            owner.actor = Some(binding_id.to_string());
        }
        let scope = Scope {
            owner,
            execution_root: cwd,
            access: SandboxAccess {
                write,
                network: if review {
                    Network::Restricted
                } else {
                    Network::from_metadata(&json!(binding.environment.network_access))?
                },
            },
            mode: if direct || full {
                ExecutionMode::Direct
            } else {
                ExecutionMode::Sandbox
            },
            approval_required: false,
        };
        let capture = invocation
            .declares_writes()
            .then(|| capture_remote_command(root.into(), data.into(), binding, proof.call));
        let started = if child.is_some() {
            resources.start_child(scope, invocation, fixed.as_deref(), capture, None)?
        } else {
            resources.start_with_attachments(scope, invocation, &[], capture)?
        };
        let (sender, receiver) = oneshot::channel();
        let task = tokio::spawn(async move {
            let (mut result, consumed) = started.finish().await;
            if result["result"].is_object() {
                truncate_output(&mut result["result"], 180_000);
            }
            truncate_output(&mut result, 180_000);
            let _ = sender.send((result, consumed));
        });
        sessions
            .entry(key)
            .or_insert_with(|| Session {
                last_contact: now,
                paused_at: None,
                job: None,
            })
            .job = Some(Job {
            id: job_id,
            result: None,
            receiver,
            task,
        });
        Ok(json!({"success":true,"pending":true}))
    }

    pub(crate) fn reap(&self, invalid: impl Fn(&str, &str, Uuid, &PathBuf) -> bool) {
        if let Ok(mut state) = self.state() {
            let State {
                sessions,
                resources,
            } = &mut *state;
            let now = Instant::now();
            sessions.retain(|key, session| {
                if !expired(session, now)
                    && !invalid(
                        &key.owner.workspace_id,
                        &key.share,
                        key.activation,
                        &key.owner.workspace,
                    )
                {
                    return true;
                }
                session.job = None;
                close_owner(resources, &key.owner);
                false
            });
        }
    }
}

fn close_owner(resources: &mut ProcessResources, owner: &Owner) {
    if let Some(actor) = &owner.actor {
        resources.close_child(&owner.workspace_id, &owner.conversation, actor);
    } else {
        resources.close_conversation(&owner.workspace_id, Some(&owner.conversation));
    }
}

fn expired(session: &Session, now: Instant) -> bool {
    now >= session
        .paused_at
        .unwrap_or(session.last_contact + CONTACT_GRACE)
        + RETENTION
}

fn process_state(
    resources: &mut ProcessResources,
    owner: &Owner,
    data: &Path,
    request: &Value,
) -> io::Result<Value> {
    let action = request["action"].as_str().unwrap_or_default();
    let id = request["id"].as_str().unwrap_or_default();
    if matches!(action, "terminals" | "terminal_output") && !terminal_allowed(data)? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Realtime terminal has been disabled by the administrator",
        ));
    }
    let mut reply = match action {
        "terminals" => resources.terminal_list(Some(owner)),
        "terminal_output" => resources.terminal_output(
            owner,
            id,
            request["lines"].as_u64().unwrap_or(100).clamp(1, 2000) as usize,
        )?,
        "background_list" => {
            let mut result = resources.background_list(
                Some(owner),
                request["limit"].as_u64().unwrap_or(200).clamp(1, 200) as usize,
            );
            if let Some(rows) = result["data"].as_array_mut() {
                for row in rows {
                    row.as_object_mut().unwrap().remove("conversation_id");
                    if let Some(command) = row["command"].as_str() {
                        row["command"] = json!(&command[..command.floor_char_boundary(2_000)]);
                    }
                }
            }
            result
        }
        "background_detail" => {
            let mut result = resources.background_detail(owner, id)?;
            result["data"]
                .as_object_mut()
                .unwrap()
                .remove("conversation_id");
            truncate_output(&mut result["data"], 100_000);
            result
        }
        "background_cancel" => resources.cancel_background(owner, id)?.finish_blocking()?,
        "background_stop" => {
            json!({"success":true,"data":{"stopped_count":resources.stop_background(owner)}})
        }
        "notices" => {
            let notices = resources
                .pending_notices(owner, 8)
                .into_iter()
                .map(|mut notice| {
                    truncate_output(&mut notice, 20_000);
                    notice.as_object_mut().unwrap().remove("command");
                    notice
                })
                .collect::<Vec<_>>();
            json!({"success":true,"has_pending":resources.has_pending(owner),"notices":notices})
        }
        "ack_notices" => {
            for id in request["ids"]
                .as_array()
                .into_iter()
                .flatten()
                .take(8)
                .filter_map(Value::as_str)
            {
                resources.consume(owner, id);
            }
            json!({"success":true})
        }
        _ => return Err(io::Error::other("未知的远程进程操作。")),
    };
    truncate_output(&mut reply, 100_000);
    if reply.to_string().len() > 600_000 {
        return Ok(failure("目标进程返回内容过大。"));
    }
    Ok(reply)
}

fn failure(message: &str) -> Value {
    json!({"success":false,"error":message})
}

fn truncate_output(result: &mut Value, limit: usize) {
    if let Some(output) = result["output"].as_str().filter(|text| text.len() > limit) {
        let cut = output.ceil_char_boundary(output.len() - limit);
        result["output"] = json!(format!("[输出已截断]\n{}", &output[cut..]));
    }
}

#[cfg(test)]
#[path = "../../../test/2026-12-07_RemotePermissionsNavigation/target_review_process.rs"]
mod remote_review_tests;
