//! Control-side browser routing and approval for a bound desktop workspace.
use super::{
    Runtime,
    approval::{claim_process_approval, create_process_approval, task_scope},
};
use crate::approval::{ApprovalType, PermissionMode, Status, ToolRequest};
use astrion_remote_device::session::Binding;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use uuid::Uuid;

pub(crate) fn supported(name: &str) -> bool {
    matches!(
        name,
        "browser_tabs"
            | "browser_navigate"
            | "browser_snapshot"
            | "browser_find"
            | "browser_click"
            | "browser_type"
            | "browser_fill_form"
            | "browser_select_option"
            | "browser_hover"
            | "browser_drag"
            | "browser_press_key"
            | "browser_scroll"
            | "browser_wait_for"
            | "browser_take_screenshot"
            | "browser_handle_dialog"
            | "browser_file_upload"
            | "browser_drop"
            | "browser_console_messages"
            | "browser_network_requests"
            | "browser_network_request"
            | "browser_downloads"
            | "browser_emulate_media"
            | "browser_evaluate"
            | "browser_fill_saved_login"
    )
}

pub(crate) fn always_approve(op: &str) -> bool {
    matches!(op, "evaluate" | "fill_saved_login")
}

pub(crate) fn requires_site_approval(op: &str, args: &Value) -> bool {
    matches!(
        op,
        "click"
            | "type"
            | "fill_form"
            | "select_option"
            | "drag"
            | "press_key"
            | "file_upload"
            | "drop"
    ) || always_approve(op)
        || (op == "handle_dialog" && args["accept"] == true)
}

impl Runtime {
    pub(super) async fn execute_remote_browser(
        &self,
        task: &str,
        binding: &Binding,
        call: &str,
        name: &str,
        args: &Value,
        batch: &[Value],
    ) -> Value {
        let run = async {
            let (workspace, root, conversation) = self.remote_location(task)?;
            let host = self.remote_host.as_ref().ok_or("远程工作区不可用。")?;
            let permission = {
                let store = self.store().map_err(|e| e.message)?;
                let (scope, settings) = task_scope(&store, task)?;
                let (header, _) = store
                    .header(scope.principal().workspace_id(), scope.conversation_id())
                    .map_err(|e| e.message)?;
                if header["metadata"]["browser_tools_enabled"] != true
                    || header["metadata"]["pending_browser_tools"] == "off"
                {
                    return Err("请先在当前对话开启浏览器工具。".into());
                }
                settings.process_modes().ok_or("浏览器任务权限不可用。")?.0
            };
            let op = name
                .strip_prefix("browser_")
                .filter(|_| supported(name))
                .ok_or("目标浏览器不支持此操作。")?;
            let send = async |request: &Value| -> Result<Value, String> {
                let mut last = String::new();
                for delay in [0, 1, 3] {
                    if delay > 0 {
                        tokio::time::sleep(Duration::from_secs(delay)).await;
                    }
                    if self.remote_binding(task)?.as_ref() != Some(binding) {
                        return Err("远程连接已变更。".into());
                    }
                    let metadata = {
                        let store = self.store().map_err(|e| e.message)?;
                        store
                            .header(&workspace, &conversation)
                            .map_err(|e| e.message)?
                            .0["metadata"]
                            .clone()
                    };
                    if metadata["browser_tools_enabled"] != true
                        || metadata["pending_browser_tools"] == "off"
                    {
                        return Err("浏览器工具已关闭。".into());
                    }
                    match host
                        .request_bound(&workspace, &root, &conversation, binding, request)
                        .await
                    {
                        Ok(reply) => return Ok(reply),
                        Err(error) => last = error.to_string(),
                    }
                }
                Err(last)
            };
            let invoke =
                async |op: &str, args: Value, site: Option<&str>| -> Result<Value, String> {
                    // Retry transport with the original job ID, so an accepted input is never sent twice.
                    let job = Uuid::new_v4();
                    let mut reply = send(&json!({
                        "operation":"browser_start","binding_id":binding.id,"job":job,
                        "environment":binding.environment,
                        "op":op,"arguments":args,"approved_site":site,
                    }))
                    .await?;
                    let deadline = Instant::now() + Duration::from_secs(155);
                    while reply["pending"] == true {
                        if Instant::now() >= deadline {
                            return Err("目标浏览器操作超时。".into());
                        }
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        reply = send(
                        &json!({"operation":"browser_result","binding_id":binding.id,"job":job}),
                    )
                    .await?;
                    }
                    Ok(reply)
                };
            let mut site = None;
            let mut approved_url = Value::Null;
            if requires_site_approval(op, args) {
                if permission == PermissionMode::ReadOnly {
                    return Err("只读和计划模式仅允许浏览器读取操作。".into());
                }
                let location = invoke("site", json!({"tab_id":args["tab_id"]}), None).await?;
                if location["success"] == false {
                    return Ok(location);
                }
                site = location["site"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                if site.is_none() {
                    return Err("无法确认目标标签的站点。".into());
                }
                let sensitive = always_approve(op);
                approved_url = location["url"].clone();
                let base = self.store().map_err(|e| e.message)?.data_dir.clone();
                let data = permission_directory(&base, binding).map_err(|e| e.to_string())?;
                let sites = crate::knowledge::browser::authorized_sites(&data)
                    .map_err(|e| e.to_string())?;
                if permission != PermissionMode::Unrestricted
                    && (sensitive || !sites.iter().any(|s| Some(s) == site.as_ref()))
                {
                    let approval = ToolRequest {
                    tool_call_id: call.into(), tool_name: name.into(),
                    arguments: args.as_object().cloned().unwrap_or_default(),
                    preview: json!({"browser_url":location["url"],"remote_source":{
                        "device":binding.target.device_name,"workspace":binding.target.name,"binding":binding.id
                    }}).as_object().unwrap().clone(),
                    approval_type: ApprovalType::BrowserAction,
                    browser_site: site.clone(),
                };
                    {
                        let item = {
                            let mut store = self.store().map_err(|error| error.message)?;
                            create_process_approval(&mut store, task, &approval)?
                        };
                        let item = self.resolve_tool_approval(item, batch).await?;
                        if item.status != Status::Approved {
                            return Ok(
                                json!({"success":false,"error_code":"approval_rejected","error":"浏览器操作未获批准。"}),
                            );
                        }
                        let mut store = self.store().map_err(|error| error.message)?;
                        claim_process_approval(&mut store, task, &approval, &item, batch)?;
                        drop(store);
                        if !sensitive && item.remember_site == Some(true) {
                            crate::knowledge::browser::remember_site(
                                &data,
                                site.as_deref().unwrap(),
                            )
                            .map_err(|e| e.to_string())?;
                        }
                    }
                }
            }
            let mut args = args.clone();
            if let Some(fields) = args.as_object_mut() {
                fields.remove("intent");
            }
            if always_approve(op) {
                let job = Uuid::new_v4();
                let request = json!({"job":job,"call":args,"site":site,"url":approved_url});
                let metadata = self
                    .web_metadata(&workspace, &conversation)
                    .map_err(|e| e.message)?;
                if metadata["browser_tools_enabled"] != true
                    || metadata["pending_browser_tools"] == "off"
                {
                    return Err("浏览器工具已关闭。".into());
                }
                let mut reply = self
                    .send_approved_remote_change(
                        task,
                        binding,
                        &format!("{task}/{call}"),
                        name,
                        &request,
                        astrion_remote_device::edit_authorization::FileVersion::Missing,
                    )
                    .await?;
                let deadline = Instant::now() + Duration::from_secs(45);
                while reply["pending"] == true {
                    if Instant::now() >= deadline {
                        return Err("目标浏览器操作超时。".into());
                    }
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    reply = send(
                        &json!({"operation":"browser_result","binding_id":binding.id,"job":job}),
                    )
                    .await?;
                }
                return Ok(reply);
            }
            invoke(op, args, site.as_deref()).await
        };
        run.await.unwrap_or_else(|error: String| json!({"success":false,"error_code":"remote_browser_unavailable","error":error}))
    }
}

// Site consent belongs to the actual device identity, not the controller's local browser.
fn permission_directory(
    base: &std::path::Path,
    binding: &Binding,
) -> std::io::Result<std::path::PathBuf> {
    use ring::digest::{Context, SHA256};
    use std::fmt::Write;
    let mut hash = Context::new(&SHA256);
    for value in [&binding.relay, &binding.target.fingerprint] {
        hash.update(&(value.len() as u64).to_le_bytes());
        hash.update(value.as_bytes());
    }
    let key = hash
        .finish()
        .as_ref()
        .iter()
        .fold(String::new(), |mut s, byte| {
            write!(s, "{byte:02x}").expect("String writes are infallible");
            s
        });
    let root = crate::knowledge::storage::open_canonical_dir(base)?;
    let devices = crate::knowledge::storage::ensure_dir(&root, "remote_browser_permissions")?;
    crate::knowledge::storage::ensure_dir(&devices, &key)?;
    Ok(base.join("remote_browser_permissions").join(key))
}

#[cfg(test)]
#[path = "../../../test/2026-12-07_RemotePermissionsNavigation/browser_consent.rs"]
mod remote_consent_tests;
