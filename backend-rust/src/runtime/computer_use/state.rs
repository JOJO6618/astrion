//! Keep declaration, model knowledge and permission to execute separate.
use super::super::{Runtime, emit_user_message, now, store::Store, writable_task};
use super::DesktopBrowser;
use serde_json::{Map, Value, json};
use std::time::Duration;

const BASELINE: &str = "computer_use_notified";
const TEMPLATE: &str = include_str!("../../../../prompts/main_agent/dynamic/computer_use.txt");

pub(super) fn supported(meta: &Map<String, Value>) -> bool {
    !matches!(meta.get("quick_entry"), Some(Value::Bool(true)))
        && meta.get("conversation_kind").and_then(Value::as_str) != Some("chat")
}

async fn probe(bridge: &DesktopBrowser, envelope: &Value) -> Option<bool> {
    let result = bridge
        .post("computer/probe", envelope, Duration::from_millis(500))
        .await
        .ok()?;
    result["enabled"].as_bool()
}

fn initial_text(meta: &mut Map<String, Value>, state: Option<bool>) -> String {
    meta.insert(BASELINE.into(), json!(state));
    let label = match state {
        Some(true) => "已开启",
        Some(false) => "已关闭",
        None => "状态未确认",
    };
    TEMPLATE.trim().replace("{state}", label)
}

// Only the freeze builder calls this. It is synchronous, including during a
// shallow compression transaction. The local Electron probe only resolves its
// own policy and never calls the backend. Bound the wait even on a stalled shell.
pub(in crate::runtime) fn initial(
    runtime: &Runtime,
    store: &Store,
    workspace: &str,
    conversation: &str,
    created: &Value,
    meta: &mut Map<String, Value>,
) -> Option<String> {
    if !super::PLATFORM_SUPPORTED
        || !supported(meta)
        || runtime
            .attachments_are_local_only(workspace, conversation)
            .ok()?
    {
        return None;
    }
    let bridge = store.native_browser.as_ref()?.desktop()?.clone();
    let envelope = json!({"workspace":workspace,"conversation":conversation,
        "created":created,"draft":meta.get("computer_use_draft")});
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let started = std::thread::Builder::new()
        .name("computer-initial-state".into())
        .spawn(move || {
            let state = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()
                .and_then(|rt| rt.block_on(probe(&bridge, &envelope)));
            let _ = tx.send(state);
        });
    let state = started
        .ok()
        .and_then(|_| rx.recv_timeout(Duration::from_millis(550)).ok())
        .flatten();
    Some(initial_text(meta, state))
}

fn change(meta: &Value, state: bool) -> Option<Value> {
    if meta[BASELINE].as_bool() == Some(state) {
        return None;
    }
    let content = if state && cfg!(target_os = "windows") {
        "【电脑操作】本对话已开启 computer_use。核对授权和范围。优先后台，必要时可短暂使用前台键鼠。"
    } else if state {
        "【电脑操作】本对话已开启 computer_use。使用前请核对应用授权和窗口范围，默认后台操作。"
    } else {
        "【电脑操作】本对话已关闭 computer_use。请停止调用，直到收到开启通知。"
    };
    Some(json!({"role":"user","content":content,"metadata":{
        "source":"computer_use_change","message_source":"runtime_notice",
        "runtime_mode_notice":true,"visibility":"compact","starts_work":false,
        "kind":"computer_use","mode":if state {"on"} else {"off"}
    }}))
}

impl Runtime {
    // Probe outside the writer lock, then commit the notice and its baseline
    // together. Legacy frozen conversations receive a single state notice.
    pub(in crate::runtime) async fn computer_notice(
        &self,
        task: &str,
    ) -> Result<Option<Value>, String> {
        let Some(ctx) = self.computer_context(task) else {
            return Ok(None);
        };
        let Some(state) = probe(&ctx.bridge, &ctx.envelope).await else {
            return Ok(None);
        };
        if self.remote_binding(task)?.is_some() {
            return Ok(None);
        }
        let mut store = self.store().map_err(|e| e.message)?;
        let current = writable_task(&mut store, task)?;
        let (ws, id) = (
            current.workspace_id.clone(),
            current.conversation_id.clone(),
        );
        let (header, _) = store.header(&ws, &id).map_err(|e| e.message)?;
        let Some(notice) = change(&header["metadata"], state) else {
            return Ok(None);
        };
        store
            .append_with_metadata(
                &ws,
                &id,
                vec![notice.clone()],
                now(),
                None,
                None,
                None,
                |meta| meta[BASELINE] = json!(state),
            )
            .map_err(|e| e.message)?;
        let content = notice["content"].as_str().unwrap_or_default();
        emit_user_message(
            writable_task(&mut store, task)?,
            content,
            notice["metadata"].clone(),
        );
        Ok(Some(crate::legacy::dispatch::user_message(&notice)))
    }
}

#[cfg(test)]
#[path = "../../../../test/2026-12-18_电脑操作预览与状态/state.rs"]
mod tests;
