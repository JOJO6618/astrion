//! Review evidence is pinned to the reviewed execution target, never to a fallback Host.
use super::{Runtime, Store, TaskStatus, process_approval_scope, task_scope};
use crate::{
    approval::{Approval, TaskScope},
    process_runtime::{ExecutionMode, Invocation, Network, Owner, SandboxAccess, Scope},
    workflows::ReviewEvidence,
};
use astrion_remote_device::{edit_authorization::FileVersion, session::Binding};
use serde_json::{Value, json};
use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    time::Duration,
};
use uuid::Uuid;

pub(super) struct Evidence {
    runtime: Runtime,
    scope: TaskScope,
    approval: Option<Approval>,
    binding: Option<Binding>,
    workspace: String,
    root: PathBuf,
    conversation: String,
    review: Uuid,
}

fn review_scope(store: &Store, task_id: &str) -> Result<TaskScope, String> {
    let task = store
        .tasks
        .get(task_id)
        .filter(|task| task.status == TaskStatus::Running && !task.cancel_requested)
        .ok_or("Task stopped")?;
    if task.approval.is_some() {
        return task_scope(store, task_id).map(|(scope, _)| scope);
    }
    // A workflow started by the browser has no main-agent process authority.
    let principal = task
        .review_principal
        .as_ref()
        .filter(|p| p.workspace_id() == task.workspace_id && p.username() == "host")
        .ok_or("审核任务缺少已认证的工作区身份。")?;
    let root = store
        .workspaces
        .get(&task.workspace_id)
        .ok_or("Workspace unavailable")?;
    TaskScope::new(
        principal.clone(),
        &task.conversation_id,
        task_id,
        &task.start.id,
        task.execution_root.as_ref().unwrap_or(root).clone(),
        crate::approval::ExecutionMode::Sandbox,
    )
    .map_err(|e| e.to_string())
}

impl Evidence {
    pub(super) fn for_task(
        runtime: &Runtime,
        task: &str,
        workspace_root: &Path,
    ) -> Result<Self, String> {
        let scope = {
            let store = runtime.store().map_err(|e| e.message)?;
            review_scope(&store, task)?
        };
        if scope.workspace_root() != workspace_root {
            return Err("审核的任务执行目录已变更。".into());
        }
        let (workspace, root, conversation) = runtime.remote_location(task)?;
        let binding = runtime.remote_binding(task)?;
        let evidence = Self {
            runtime: runtime.clone(),
            scope,
            approval: None,
            binding,
            workspace,
            root,
            conversation,
            review: Uuid::new_v4(),
        };
        evidence.check()?;
        Ok(evidence)
    }

    pub(super) fn new(runtime: &Runtime, approval: &Approval) -> Result<Self, String> {
        let task = approval.scope().task_id();
        let (workspace, root, conversation) = runtime.remote_location(task)?;
        let binding = if let Some(source) = approval.request().preview.get("remote_source") {
            let binding = runtime
                .remote_binding(task)?
                .ok_or("审核的远程连接已结束。")?;
            if source["binding"] != binding.id
                || approval
                    .request()
                    .preview
                    .get("remote_binding")
                    .is_some_and(|expected| {
                        serde_json::to_value(&binding).ok().as_ref() != Some(expected)
                    })
            {
                return Err("审核的远程连接已变更。".into());
            }
            Some(binding)
        } else {
            None
        };
        Ok(Self {
            runtime: runtime.clone(),
            scope: approval.scope().clone(),
            approval: Some(approval.clone()),
            binding,
            workspace,
            root,
            conversation,
            review: Uuid::new_v4(),
        })
    }

    fn check_scope(&self, store: &Store) -> Result<(), String> {
        let task = self.scope.task_id();
        let scope = match &self.approval {
            Some(item) => process_approval_scope(store, task, item.request())?.0,
            None => review_scope(store, task)?,
        };
        if scope != self.scope || store.workspaces.get(&self.workspace) != Some(&self.root) {
            return Err("审核的任务执行目录或环境已变更。".into());
        }
        Ok(())
    }

    fn check(&self) -> Result<(), String> {
        let store = self.runtime.store().map_err(|e| e.message)?;
        self.check_scope(&store)?;
        drop(store);
        if (self.approval.is_none() || self.binding.is_some())
            && self.runtime.remote_binding(self.scope.task_id())? != self.binding
        {
            return Err("审核的远程执行位置已变更。".into());
        }
        Ok(())
    }

    pub(super) fn local_scope(&self, store: &Store) -> Result<Scope, String> {
        if self.binding.is_some() {
            return Err("远程审核不能在本机取证。".into());
        }
        self.check_scope(store)?;
        Ok(Scope {
            owner: Owner {
                user: self.scope.principal().username().into(),
                workspace_id: self.workspace.clone(),
                workspace: self.root.clone(),
                conversation: self.conversation.clone(),
                actor: Some(format!("review-{}", self.review)),
            },
            execution_root: self.scope.workspace_root().into(),
            access: SandboxAccess {
                write: false,
                network: Network::Restricted,
            },
            mode: ExecutionMode::Sandbox,
            approval_required: false,
        })
    }

    async fn command(&self, command: &str) -> Result<Value, String> {
        self.check()?;
        // Goal and workflow reviewers emit their own progress before dispatch.
        if let Some(item) = &self.approval {
            self.runtime.emit(
                self.scope.task_id(),
                "auto_approval_progress",
                json!({
                    "approval_id":item.approval_id,"conversation_id":self.conversation,
                    "progress":{"stage":"run_command","command":command}
                }),
            )?;
        }
        let call = json!({"command":command,"timeout":60});
        if let Some(binding) = &self.binding {
            if !binding.process_available {
                return Err("目标工作区未提供只读命令执行能力。".into());
            }
            let host = self
                .runtime
                .remote_host
                .as_ref()
                .ok_or("远程执行服务不可用。")?;
            let job = Uuid::new_v4();
            let review = Uuid::new_v4();
            let mut cancellation = RemoteCancellation {
                runtime: self.runtime.clone(),
                binding: binding.clone(),
                workspace: self.workspace.clone(),
                root: self.root.clone(),
                conversation: self.conversation.clone(),
                review,
                job,
                finished: false,
            };
            let owner = self
                .approval
                .as_ref()
                .map(|item| item.approval_id.clone())
                .unwrap_or_else(|| self.review.to_string());
            let mut reply = self.runtime.send_signed_remote_operation(&self.workspace, &self.root, &self.conversation,
                binding, &format!("review/{owner}/{job}"), "remote_process",
                &json!({"tool":"run_command","call":call,"job":job,"write":false,"review_id":review}), FileVersion::Missing).await?;
            while reply["pending"] == true {
                tokio::time::sleep(Duration::from_millis(200)).await;
                self.check()?;
                reply = host.request_bound(&self.workspace, &self.root, &self.conversation, binding,
                    &json!({"operation":"process_result","binding_id":binding.id,"job":job,"review_id":review})).await
                    .map_err(|e| e.to_string())?;
            }
            // Bound cleanup latency and preserve evidence already returned by the target.
            // On failure, Drop retries cancellation without touching another command's actor.
            let release = json!({"operation":"process_cancel","binding_id":binding.id,"job":job,"review_id":review});
            match tokio::time::timeout(
                Duration::from_secs(2),
                host.request_bound(
                    &self.workspace,
                    &self.root,
                    &self.conversation,
                    binding,
                    &release,
                ),
            )
            .await
            {
                Ok(Ok(_)) => cancellation.finished = true,
                Ok(Err(error)) => {
                    reply["cleanup_warning"] =
                        json!(format!("审核进程回收尚未确认，将重试：{error}"))
                }
                Err(_) => reply["cleanup_warning"] = json!("审核进程回收确认超时，将重试。"),
            }
            self.check()?;
            return Ok(reply);
        }
        let started = {
            let mut store = self.runtime.store().map_err(|e| e.message)?;
            let scope = self.local_scope(&store)?;
            store
                .process_resources
                .start_child(
                    scope,
                    Invocation::parse("run_command", &call).map_err(str::to_owned)?,
                    None,
                    None,
                    None,
                )
                .map_err(|e| e.to_string())?
        };
        let (mut result, _) = started.finish().await;
        if let Some(output) = result["output"].as_str().filter(|s| s.len() > 180_000) {
            result["output"] = json!(format!(
                "{}\n[输出已截断]",
                &output[..output.floor_char_boundary(180_000)]
            ));
        }
        self.check()?;
        Ok(result)
    }
}

impl Drop for Evidence {
    fn drop(&mut self) {
        if self.binding.is_none() {
            if let Ok(mut store) = self.runtime.store() {
                store.process_resources.close_child(
                    &self.workspace,
                    &self.conversation,
                    &format!("review-{}", self.review),
                );
            }
        }
    }
}

impl ReviewEvidence for Evidence {
    fn run<'a>(
        &'a self,
        workspace: &'a Path,
        command: &'a str,
    ) -> Pin<Box<dyn Future<Output = Value> + Send + 'a>> {
        Box::pin(async move {
            // macOS may spell the same temporary root as /var or /private/var.
            // Execution always uses the original pinned path, never the supplied alias.
            let pinned = self.scope.workspace_root();
            if workspace != pinned && workspace.canonicalize().ok().as_deref() != Some(pinned) {
                return json!({"success":false,"error":"审核执行目录与任务不一致。"});
            }
            self.command(command)
                .await
                .unwrap_or_else(|error| json!({"success":false,"error":error}))
        })
    }
}

struct RemoteCancellation {
    runtime: Runtime,
    binding: Binding,
    workspace: String,
    root: PathBuf,
    conversation: String,
    review: Uuid,
    job: Uuid,
    finished: bool,
}
impl Drop for RemoteCancellation {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let Some(host) = self.runtime.remote_host.clone() else {
            return;
        };
        let (workspace, root, conversation, binding, review, job) = (
            self.workspace.clone(),
            self.root.clone(),
            self.conversation.clone(),
            self.binding.clone(),
            self.review,
            self.job,
        );
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let _ = host.request_bound(&workspace,&root,&conversation,&binding,
                    &json!({"operation":"process_cancel","binding_id":binding.id,"job":job,"review_id":review})).await;
            });
        }
    }
}
