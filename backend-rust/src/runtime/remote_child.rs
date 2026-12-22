//! Child model workers stay on A while their project capabilities stay on the original target.
use super::{
    Runtime,
    remote_connection::{remote_edit::remote_authorization, remote_media},
};
use crate::{
    knowledge,
    process_runtime::Invocation,
    sub_agents::Parent,
    tools::{
        edit_archive::{ARCHIVE_CHUNK, ARCHIVE_LIMIT, ArchiveKey},
        media, web,
    },
};
use astrion_remote_device::{edit_authorization::FileVersion, session::Binding};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::{Component, Path},
    time::Duration,
};
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct RemoteChild {
    pub parent: Binding,
    pub directory: String,
    pub access: String,
    pub tree: Option<Value>,
}

impl RemoteChild {
    pub(crate) fn binding(&self, actor: &str) -> Result<Binding, String> {
        let mut binding = self.parent.clone();
        binding.id = Uuid::parse_str(actor.strip_prefix("sub_").ok_or("无效子智能体身份。")?)
            .map_err(|error| error.to_string())?
            .to_string();
        if self.access != "full_access" {
            binding.environment.execution_mode = "sandbox".into();
        }
        Ok(binding)
    }

    pub(crate) fn display_path(&self) -> String {
        self.parent.worktree.as_deref().map_or_else(
            || self.directory.clone(),
            |tree| {
                if self.directory == "." {
                    tree.to_owned()
                } else {
                    format!("{tree}/{}", self.directory)
                }
            },
        )
    }

    fn arguments(
        &self,
        args: &Value,
        path_key: &str,
        write: bool,
    ) -> Result<(Value, String), String> {
        let mut args = args.clone();
        let raw = args[path_key].as_str().ok_or("缺少目标文件路径。")?;
        let (path, directory) = if let Some(path) = raw.strip_prefix("/workspace/") {
            if write && self.access == "working_dir_write" && self.directory != "." {
                return Err("子智能体仅可写入自己的工作目录。".into());
            }
            (path, ".")
        } else {
            (raw, self.directory.as_str())
        };
        if path.is_empty()
            || path.trim() != path
            || Path::new(path)
                .components()
                .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
        {
            return Err("请使用目标工作区内的相对路径。".into());
        }
        args[path_key] = json!(path);
        Ok((args, directory.to_owned()))
    }
}

pub(crate) fn project_tool(name: &str) -> bool {
    matches!(
        name,
        "read_file" | "write_file" | "edit_file" | media::READ | web::SAVE
    ) || knowledge::is_read_only_tool(name)
        || crate::process_runtime::tools_category(name).is_some()
        || crate::worktree::tools::supports(name)
}

impl Runtime {
    pub(crate) fn check_remote_child(
        &self,
        parent: &Parent,
        child: &RemoteChild,
    ) -> Result<(), String> {
        self.remote_host
            .as_ref()
            .ok_or("远程执行服务不可用。")?
            .check_pinned_binding(
                &parent.workspace_id,
                &parent.root,
                &parent.conversation_id,
                &child.parent,
            )
            .map_err(|error| error.to_string())
    }

    pub(crate) fn release_remote_child(&self, child: &RemoteChild, actor: &str) {
        if let Some(host) = &self.remote_host
            && let Ok(binding) = child.binding(actor)
        {
            host.release_browser(binding);
        }
    }

    pub(crate) async fn prepare_remote_child(
        &self,
        parent: &Parent,
        child: &RemoteChild,
        actor: &str,
    ) -> Result<Binding, String> {
        let mut execution = child.binding(actor)?;
        if let Some(target) = &child.tree {
            let tree = self
                .pinned_signed(
                    parent,
                    child,
                    &execution,
                    "enter_worktree",
                    &format!("{actor}/child-tree"),
                    json!({"target":target}),
                    FileVersion::Missing,
                    Value::Null,
                )
                .await?;
            require_success(&tree)?;
            execution.worktree =
                serde_json::from_value(tree["worktree"].clone()).map_err(|e| e.to_string())?;
        }
        if child.directory != "." {
            let directory = self
                .pinned_signed(
                    parent,
                    child,
                    &execution,
                    "remote_child_directory",
                    &format!("{actor}/child-directory"),
                    json!({"directory":child.directory}),
                    FileVersion::Missing,
                    Value::Null,
                )
                .await?;
            require_success(&directory)?;
        }
        Ok(execution)
    }

    async fn pinned_request(
        &self,
        parent: &Parent,
        child: &RemoteChild,
        execution: &Binding,
        request: Value,
    ) -> Result<Value, String> {
        let result = self
            .remote_host
            .as_ref()
            .ok_or("远程执行服务不可用。")?
            .request_pinned(
                &parent.workspace_id,
                &parent.root,
                &parent.conversation_id,
                &child.parent,
                execution,
                request,
                None,
            )
            .await
            .map_err(|error| error.to_string())?;
        if result["error_code"] == "remote_publication_revoked" {
            self.stop_remote_children(&child.parent.id, true)?;
        }
        Ok(result)
    }

    async fn pinned_signed(
        &self,
        parent: &Parent,
        child: &RemoteChild,
        execution: &Binding,
        name: &str,
        operation: &str,
        arguments: Value,
        expected: FileVersion,
        directory: Value,
    ) -> Result<Value, String> {
        let proof = remote_authorization(execution, operation, name, &arguments, expected)?;
        let request = json!({"operation":name,"operation_id":operation,"arguments":arguments,"child_directory":directory});
        let result = self
            .remote_host
            .as_ref()
            .ok_or("远程执行服务不可用。")?
            .request_pinned(
                &parent.workspace_id,
                &parent.root,
                &parent.conversation_id,
                &child.parent,
                execution,
                request,
                Some(proof),
            )
            .await
            .map_err(|error| error.to_string())?;
        if result["error_code"] == "remote_publication_revoked" {
            self.stop_remote_children(&child.parent.id, true)?;
        }
        Ok(result)
    }

    pub(crate) async fn remote_child_tool(
        &self,
        parent: &Parent,
        child: &RemoteChild,
        execution: &Binding,
        actor: &str,
        call: &str,
        name: &str,
        args: &Value,
        data: &Path,
        images: bool,
        videos: bool,
        local_video: bool,
    ) -> Result<Value, String> {
        let operation = format!("{actor}/{call}");
        match name {
            "read_file" => {
                let (args, directory) = child.arguments(args, "path", false)?;
                self.pinned_request(parent, child, execution, json!({"operation":name,"operation_id":operation,"arguments":args,"child_directory":directory})).await
            }
            "write_file" | "edit_file" => {
                self.remote_child_write(parent, child, execution, &operation, name, args)
                    .await
            }
            media::READ => {
                let (args, directory) = child.arguments(args, "path", false)?;
                let path = args["path"].as_str().ok_or("缺少媒体路径。")?;
                let name = crate::tools::shared_media::format(path, media::IMAGE)
                    .map(|_| media::IMAGE)
                    .or_else(|| {
                        crate::tools::shared_media::format(path, media::VIDEO).map(|_| media::VIDEO)
                    })
                    .ok_or("不支持的目标项目媒体。")?;
                if name == media::IMAGE && !images || name == media::VIDEO && !videos && !local_video {
                    return Err("子智能体模型不支持该媒体类型。".into());
                }
                let directory = directory.as_str();
                let (bytes, mime, kind, path) =
                    remote_media::fetch_chunks(path, name, |mut request| async move {
                        request["child_directory"] = json!(directory);
                        self.pinned_request(parent, child, execution, request).await
                    })
                    .await?;
                if name == media::VIDEO && local_video {
                    return crate::tools::video::remote(data,bytes,&args).await;
                }
                let mut reference =
                    super::guidance::media::store_verified_media(data, &bytes, mime, kind, None)?;
                reference["remote_source"] = json!({"device":execution.target.device_name,"workspace":execution.target.name,"path":path});
                Ok(json!({"success":true,"media_ref":reference}))
            }
            web::SAVE => {
                if execution.environment.network_access == "none" {
                    return Err("当前子智能体的网络权限已关闭。".into());
                }
                let save = match web::prepare_save(data, args).await {
                    Ok(save) => save,
                    Err(result) => return Ok(result),
                };
                self.remote_child_write(
                    parent,
                    child,
                    execution,
                    &operation,
                    "write_file",
                    &save.arguments,
                )
                .await
                .map(|result| save.result(result))
            }
            name if knowledge::is_read_only_tool(name) => {
                self.pinned_request(
                    parent,
                    child,
                    execution,
                    json!({"operation":name,"operation_id":operation,"arguments":args}),
                )
                .await
            }
            name if crate::process_runtime::tools_category(name).is_some() => {
                if !execution.process_available {
                    return Err("目标机未提供进程执行能力。".into());
                }
                let invocation = Invocation::parse(name, args).map_err(str::to_owned)?;
                if matches!(
                    invocation,
                    Invocation::Command {
                        background: true,
                        ..
                    } | Invocation::Command {
                        full_access: true,
                        ..
                    } | Invocation::Sleep { .. }
                        | Invocation::Wait { .. }
                ) {
                    return Err("子智能体无权发起此进程操作。".into());
                }
                let job = Uuid::new_v4();
                let mut reply = self.pinned_signed(parent, child, execution, "remote_process", &operation,
                    json!({"job":job,"tool":name,"call":args,"write":true,"child_access":child.access,
                        "child_directory":child.directory}), FileVersion::Missing, Value::Null).await?;
                while reply["pending"] == true {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    reply = self
                        .pinned_request(
                            parent,
                            child,
                            execution,
                            json!({"operation":"process_result","job":job}),
                        )
                        .await?;
                }
                self.mirror_child_edit(parent, child, execution, &operation, &mut reply)
                    .await;
                Ok(reply)
            }
            _ => Err("该工具不属于子智能体创建时确定的远程执行范围。".into()),
        }
    }

    async fn remote_child_write(
        &self,
        parent: &Parent,
        child: &RemoteChild,
        execution: &Binding,
        operation: &str,
        name: &str,
        args: &Value,
    ) -> Result<Value, String> {
        let (mut args, directory) = child.arguments(args, "file_path", true)?;
        let probe = self.pinned_request(parent, child, execution, json!({"operation":"file_edit_precondition",
            "operation_id":operation,"child_directory":directory,"arguments":{"path":args["file_path"]}})).await?;
        if probe["success"] != true {
            return Ok(probe);
        }
        let expected =
            serde_json::from_value(probe["expected"].clone()).map_err(|error| error.to_string())?;
        args["_child_directory"] = json!(directory);
        let mut result = self
            .pinned_signed(
                parent,
                child,
                execution,
                name,
                operation,
                args,
                expected,
                json!(directory),
            )
            .await?;
        self.mirror_child_edit(parent, child, execution, operation, &mut result)
            .await;
        Ok(result)
    }

    async fn mirror_child_edit(
        &self,
        parent: &Parent,
        child: &RemoteChild,
        execution: &Binding,
        operation: &str,
        result: &mut Value,
    ) {
        let Some(archive) = result
            .as_object_mut()
            .and_then(|fields| fields.remove("edit_archive"))
        else {
            return;
        };
        let copied = async {
            let size = archive["size"]
                .as_u64()
                .filter(|n| *n <= ARCHIVE_LIMIT)
                .ok_or("远程修改留痕长度无效。")? as usize;
            let hash = archive["sha256"].as_str().ok_or("远程修改留痕缺少摘要。")?;
            let mut bytes = Vec::with_capacity(size);
            while bytes.len() < size {
                let offset = bytes.len();
                let reply = self
                    .pinned_request(
                        parent,
                        child,
                        execution,
                        json!({"operation":"file_edit_archive",
                    "operation_id":operation,"offset":offset}),
                    )
                    .await?;
                let chunk = STANDARD
                    .decode(reply["bytes"].as_str().ok_or("远程修改留痕片段不可用。")?)
                    .map_err(|error| error.to_string())?;
                if chunk.len() != ARCHIVE_CHUNK.min(size - offset) {
                    return Err("远程修改留痕片段长度无效。".to_owned());
                }
                bytes.extend_from_slice(&chunk);
            }
            ArchiveKey::new(execution, operation)
                .and_then(|key| key.copy_verified(&parent.root, &bytes, hash))
                .map_err(|error| error.to_string())
        }
        .await;
        if let Err(error) = copied {
            result["history_error"] = json!(error);
        }
    }
}

fn require_success(reply: &Value) -> Result<(), String> {
    if reply["success"] == true {
        Ok(())
    } else {
        Err(reply["error"]
            .as_str()
            .unwrap_or("目标子智能体工作目录不可用。")
            .into())
    }
}
