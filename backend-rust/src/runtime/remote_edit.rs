use crate::{
    approval::{ApprovalType, ToolRequest},
    runtime::{Runtime, approval::workspace_write_request, modify_history},
    tools::edit_archive::{ARCHIVE_CHUNK, ARCHIVE_LIMIT, ArchiveKey},
};
use astrion_remote_device::{
    edit_authorization::{EditAuthorization, FileVersion, VALID_SECONDS},
    session::Binding,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

impl Runtime {
    pub(in crate::runtime) async fn edit_remote_file(
        &self,
        task: &str,
        binding: &Binding,
        call_id: &str,
        name: &str,
        args: &Value,
        batch: &[Value],
    ) -> Value {
        let run = async {
            let (workspace, root, conversation) = self.remote_location(task)?;
            let host = self.remote_host.as_ref().ok_or("远程工作区不可用。")?;
            let mut approval = workspace_write_request(call_id, name, args.clone())?;
            if !self.can_edit_settings(task).unwrap_or(false) {
                return Ok(
                    json!({"success":false,"error_code":"readonly_denied","error":"当前任务没有远程写入权限。"}),
                );
            }
            let path = args["file_path"].as_str().ok_or("缺少目标文件路径。")?;
            let operation_id = format!("{task}/{call_id}");
            let request = json!({
                "operation":"file_edit_precondition", "arguments":{"path":path},
                "environment":binding.environment, "binding_id":binding.id,
                "operation_id":operation_id,
            });
            let precondition = host
                .request_bound(&workspace, &root, &conversation, binding, &request)
                .await
                .map_err(|error| error.to_string())?;
            if precondition["success"] != true {
                return Ok(precondition);
            }
            let expected = serde_json::from_value(precondition["expected"].clone())
                .map_err(|error| error.to_string())?;
            let source = json!({"device":binding.target.device_name,"workspace":binding.target.name,"binding":binding.id});
            approval
                .preview
                .insert("remote_source".into(), source.clone());
            approval
                .preview
                .insert("expected_version".into(), precondition["expected"].clone());
            if binding.environment.execution_mode == "direct" {
                approval.approval_type = ApprovalType::DirectExecution;
            }
            if let Err(result) = self.approve_mutation_request(task, &approval, batch).await {
                return Ok(result);
            }
            let mut result = self
                .send_approved_remote_change(task, binding, &operation_id, name, args, expected)
                .await?;
            if result["success"] != true {
                return Ok(result);
            }

            let archive = result
                .as_object_mut()
                .and_then(|fields| fields.remove("edit_archive"));
            let files = match archive.as_ref() {
                Some(archive) => self.copy_remote_archive(&workspace, &root, &conversation, binding, &operation_id, archive).await,
                None => Err("目标机未提供修改留痕。".into()),
            };
            let files = match files {
                Ok(files) => files,
                Err(error) => {
                    if result["history_error"].is_null() {
                        result["history_error"] = json!(error);
                    }
                    archive
                        .as_ref()
                        .and_then(|archive| archive["files"].as_array())
                        .cloned()
                        .filter(|files| !files.is_empty())
                        .unwrap_or_else(|| vec![json!({"path":path})])
                        .into_iter()
                        .map(|mut file| {
                            file["truncated"] = json!(true);
                            file
                        })
                        .collect()
                }
            };
            let saved = self.store().and_then(|mut store| {
                modify_history::record_remote(&mut store, task, source, files)
            });
            if let Err(error) = saved {
                result["history_error"] = json!(error.message);
            }
            Ok::<_, String>(result)
        };
        run.await.unwrap_or_else(
            |error| json!({"success":false,"error_code":"remote_edit_failed","error":error}),
        )
    }
    pub(in crate::runtime) async fn copy_remote_archive(
        &self, workspace: &str, root: &std::path::Path, conversation: &str,
        binding: &Binding, operation_id: &str, archive: &Value,
    ) -> Result<Vec<Value>, String> {
        let host = self.remote_host.as_ref().ok_or("远程工作区不可用。")?;
        let size = archive["size"].as_u64().filter(|n| *n <= ARCHIVE_LIMIT)
            .ok_or("修改留痕长度无效。")? as usize;
        let checksum = archive["sha256"].as_str().ok_or("修改留痕缺少校验值。")?;
        let mut bytes = Vec::with_capacity(size);
        while bytes.len() < size {
            let offset = bytes.len();
            let reply = host.request_bound(workspace, root, conversation, binding, &json!({
                "operation":"file_edit_archive", "environment":binding.environment,
                "binding_id":binding.id, "operation_id":operation_id, "offset":offset,
            })).await.map_err(|error| error.to_string())?;
            let encoded = reply["bytes"].as_str().ok_or("目标机未返回修改留痕片段。")?;
            let chunk = STANDARD.decode(encoded).map_err(|error| error.to_string())?;
            if chunk.len() != ARCHIVE_CHUNK.min(size - offset) {
                return Err("修改留痕片段长度无效。".into());
            }
            bytes.extend(chunk);
        }
        let key = ArchiveKey::new(binding, operation_id).map_err(|error| error.to_string())?;
        key.copy_verified(root, &bytes, checksum).map_err(|error| error.to_string())?;
        key.summarize_local(root, &archive["files"], size).map_err(|error| error.to_string())
    }

    pub(in crate::runtime) async fn archive_remote_skill(
        &self,
        task: &str,
        binding: &Binding,
        call: &str,
        args: &Value,
        batch: &[Value],
    ) -> Value {
        let Some(arguments) = args.as_object().cloned() else {
            return json!({"success":false,"error":"技能参数必须是对象。"});
        };
        let approval = ToolRequest {
            tool_call_id: call.into(),
            tool_name: "create_skill".into(),
            arguments,
            preview: json!({"path":args["source_dir"],"remote_source":{
                "device":binding.target.device_name,"workspace":binding.target.name,"binding":binding.id
            }}).as_object().unwrap().clone(),
            approval_type: ApprovalType::SandboxWrite,
            browser_site: None,
        };
        if let Err(result) = self.approve_mutation_request(task, &approval, batch).await {
            return result;
        }
        self.send_approved_remote_change(
            task,
            binding,
            &format!("{task}/{call}"),
            "create_skill",
            args,
            FileVersion::Missing,
        )
        .await
        .unwrap_or_else(|error| json!({"success":false,"error":error}))
    }

    pub(in crate::runtime) async fn send_approved_remote_change(
        &self,
        task: &str,
        binding: &Binding,
        operation_id: &str,
        name: &str,
        args: &Value,
        expected: FileVersion,
    ) -> Result<Value, String> {
        let (workspace, root, conversation) = self.remote_location(task)?;
        self.send_signed_remote_operation(&workspace, &root, &conversation, binding, operation_id, name, args, expected).await
    }

    pub(in crate::runtime) async fn send_signed_remote_operation(
        &self, workspace: &str, root: &std::path::Path, conversation: &str,
        binding: &Binding, operation_id: &str, name: &str, args: &Value, expected: FileVersion,
    ) -> Result<Value, String> {
        let host = self.remote_host.as_ref().ok_or("远程工作区不可用。")?;
        let authorization = remote_authorization(binding, operation_id, name, args, expected)?;
        let signature = host
            .sign_remote_edit(workspace, root, conversation, binding, &authorization)
            .map_err(|error| error.to_string())?;
        host.request_bound(
            workspace,
            root,
            conversation,
            binding,
            &json!({
                "operation":name, "arguments":args, "environment":binding.environment,
                "binding_id":binding.id, "operation_id":operation_id, "authorization":authorization,
                "signature":signature, "workspace_name":binding.target.name,
            }),
        )
        .await
        .map_err(|error| error.to_string())
    }
}

pub(in crate::runtime) fn remote_authorization(
    binding: &Binding, operation_id: &str, name: &str, args: &Value, expected: FileVersion,
) -> Result<EditAuthorization, String> {
        let parse_id = |raw: &str| Uuid::parse_str(raw).map_err(|error| error.to_string());
        Ok(EditAuthorization {
            target: binding.target.device.clone(),
            share: parse_id(&binding.target.share)?,
            activation: parse_id(
                binding
                    .activation
                    .as_deref()
                    .ok_or("远程工作区缺少共享代次。")?,
            )?,
            binding: parse_id(&binding.id)?,
            call: operation_id.into(),
            environment: binding.environment.clone(),
            expected,
            worktree: binding.worktree.clone(),
            tool: name.into(),
            arguments_sha256: EditAuthorization::hash_arguments(args)
                .map_err(|error| error.to_string())?,
            expires_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|error| error.to_string())?
                .as_secs()
                + VALID_SECONDS,
        })
}
