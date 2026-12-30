//! Local desktop capability. Only the main loop can mint this envelope. The
//! renderer management channel and its verbs never enter a tool schema.
use super::{DesktopBrowser, Runtime, approval::task_scope, native_browser_files};
use crate::approval::PermissionMode;
use serde_json::{Value, json};
use std::{path::PathBuf, time::Duration};

pub(super) mod state;
pub(super) const NAME: &str = "computer_use";
// Tool declaration, initial state and session cleanup must use the same target.
pub(super) const PLATFORM_SUPPORTED: bool = cfg!(any(
    all(target_os = "macos", any(target_arch = "aarch64", target_arch = "x86_64")),
    all(target_os = "windows", target_arch = "x86_64")
));

const ACTIONS: [&str; 30] = [
    "status",
    "list",
    "connect",
    "launch_app",
    "quit_app",
    "force_quit_app",
    "control_window",
    "set_window_frame",
    "list_displays",
    "virtual_display",
    "snapshot",
    "find",
    "take_screenshot",
    "wait_for",
    "get_cursor_position",
    "move_pointer",
    "click",
    "drag",
    "scroll",
    "type",
    "press_key",
    "set_value",
    "invoke_menu",
    "clipboard_read",
    "clipboard_write",
    "run_steps",
    "run_script",
    "select_text",
    "paste",
    "perform_action",
];
fn schema() -> Value {
    let mut spec = json!({"type":"function","function":{
    "name":NAME,"description":"在本机 macOS 应用窗口操作。先 read_skill computer-use。list 加 include_installed 查应用，用 launch_ref 启动。pending_launch 仅提供线索，先核实实际窗口，不重复启动。connect 选窗口，snapshot 读控件。move_pointer 只移动并悬停，hover_ms 指到达后停留时间，只有显式 foreground 移动真实鼠标。默认后台，虚拟屏也共享焦点，后台失败先重新观察，不得据此切前台。用户接管后等待交还。网页沿用浏览器工具。未经确认不要重复输入。",
    "parameters":{"type":"object","additionalProperties":false,"required":["action","arguments"],"properties":{
        "intent":{"type":"string","description":"简短说明本次操作目的"},
        "action":{"type":"string","enum":ACTIONS},"arguments":{"type":"object","description":"操作参数对象，无参数传空对象。使用窗口、控件或截图引用，不能传 PID、原生窗口号或会话标识。"},
        "delivery":{"type":"string","enum":["background","foreground"],"description":"省略或填 background。仅用户明确允许前台或本次操作必须用前台时才可填 foreground。run_steps 和 run_script 整批沿用此值，必须前台的步骤单独调用，后续恢复后台。"}
    }}}});
    if cfg!(target_os = "windows") {
        let function = &mut spec["function"];
        function["description"] = json!("在本机 Windows 应用窗口操作。先 read_skill computer-use。list 获取窗口引用，connect 选择，snapshot 获取控件。优先用控件，操作后回读。只悬停、不点击用 move_pointer，hover_ms 为到达后停留时间。桌面观察用 list_displays 后 take_screenshot 传 display_ref。桌面键鼠传 display_ref、最新 capture_ref 和目标 window_ref。应用搜索加 include_installed，用 launch_ref 启动。选中文本用 select_text，条件或循环用 run_script 中的 desktop(action, arguments)，每一步均按普通操作校验。网页操作沿用浏览器工具。");
        let props = &mut function["parameters"]["properties"];
        props["delivery"]["description"] = json!("通常省略。优先后台，明确未派发且驱动建议前台时可对该步短暂使用键鼠。用户明确要求仅后台时填 background。显式 foreground 只用于确实需要前台的操作。结果未确认时先回读，勿重复执行。");
        props["action"]["enum"] = json!(ACTIONS.iter().filter(|a| supports_action(a)).collect::<Vec<_>>());
    }
    spec
}
fn supports_action(action: &str) -> bool {
    ACTIONS.contains(&action) && !(cfg!(target_os = "windows") && matches!(action,
        "virtual_display"))
}
fn valid(v: &Value) -> bool {
    v.as_object().is_some_and(|o| {
        o.keys()
            .all(|k| matches!(k.as_str(), "action" | "arguments" | "delivery" | "intent"))
    }) && v["action"].as_str().is_some_and(supports_action)
        && v["arguments"].is_object()
        && v.get("delivery")
            .is_none_or(|d| d == "background" || d == "foreground")
}
struct Context {
    bridge: DesktopBrowser,
    data: PathBuf,
    root: PathBuf,
    envelope: Value,
}
struct Pending(Option<(DesktopBrowser, String)>);
impl Drop for Pending {
    fn drop(&mut self) {
        if let Some((bridge, id)) = self.0.take() {
            tokio::spawn(async move {
                let _ = bridge
                    .post("computer/cancel", &json!({"id":id}), Duration::from_secs(3))
                    .await;
            });
        }
    }
}
impl Runtime {
    fn computer_context(&self, task: &str) -> Option<Context> {
        if !PLATFORM_SUPPORTED || self.remote_binding(task).ok()?.is_some() {
            return None;
        }
        let store = self.store().ok()?;
        let bridge = store.native_browser.as_ref()?.desktop()?.clone();
        let (scope, settings) = task_scope(&store, task).ok()?;
        let (permission, _) = settings.process_modes()?;
        let workspace = scope.principal().workspace_id();
        let conversation = scope.conversation_id();
        let (header, _) = store.header(workspace, conversation).ok()?;
        let meta = &header["metadata"];
        if !state::supported(meta.as_object()?) {
            return None;
        }
        let root = scope.workspace_root().to_owned();
        Some(Context {
            bridge,
            data: store.data_dir.clone(),
            envelope: json!({"workspace":workspace,"conversation":conversation,
            "created":header["created_at"],"draft":meta["computer_use_draft"],"root":root,
            "readonly":permission==PermissionMode::ReadOnly,"asta":meta["asta"]==true}),
            root,
        })
    }
    pub(super) fn computer_schema(&self, task: &str) -> Option<Value> {
        self.computer_context(task).map(|_| schema())
    }
    pub(super) async fn execute_computer(&self, task: &str, args: Value) -> Value {
        let failure = |code: &str| json!({"success":false,"code":code,"error":code});
        if !valid(&args) {
            return failure("invalid_computer_use_arguments");
        }
        let Some(mut ctx) = self.computer_context(task) else {
            return failure("computer_use_unavailable");
        };
        let Ok(interrupt) = self.guidance_interrupt(task) else {
            return failure("cancelled");
        };
        let id = uuid::Uuid::new_v4().to_string();
        ctx.envelope["id"] = json!(id);
        ctx.envelope["request"] = args;
        let mut pending = Pending(Some((ctx.bridge.clone(), id)));
        let mut result = tokio::select! {
            biased;
            _=interrupt.cancelled()=>return super::guidance::interrupted_tool(),
            response=ctx.bridge.post("computer/call",&ctx.envelope,Duration::from_secs(300))=>match response {
                Ok(value)=>value,
                Err(_)=>return failure("computer_bridge_disconnected"),
            },
        };
        pending.0 = None;
        if let Some(fields) = result.as_object_mut() {
            fields.shift_remove("screenshot_path");
            fields.shift_remove("media_ref");
            fields.shift_remove("media_refs");
            if let Some(Value::String(data)) = fields.shift_remove("png") {
                if self.computer_context(task).is_none() {
                    return failure("cancelled");
                }
                match native_browser_files::screenshot(&ctx.root, &data) {
                    Ok(path) => {
                        use base64::Engine;
                        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&data)
                            && let Ok(reference) = super::guidance::media::store_verified_media(
                                &ctx.data,
                                &bytes,
                                "image/png",
                                "image",
                                path.to_str(),
                            )
                        {
                            fields.insert("media_ref".into(), reference);
                        }
                        fields.insert("screenshot_path".into(), json!(path));
                    }
                    Err(_) => {
                        fields.insert("image_error".into(), json!("screenshot_storage_failed"));
                    }
                }
            }
        }
        result
    }
    pub(super) fn computer_image(&self, task: &str, path: &str) -> Option<Value> {
        let ctx = self.computer_context(task)?;
        let url = native_browser_files::screenshot_url(&ctx.root, path.as_ref()).ok()?;
        Some(json!({"type":"image_url","image_url":{"url":url}}))
    }
}
#[cfg(test)]
#[path = "../../../test/2026-12-17_ComputerUse集成/protocol.rs"]
mod tests;
