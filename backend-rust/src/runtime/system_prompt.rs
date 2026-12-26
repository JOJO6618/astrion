//! The complete initial Agent system is persisted with the first admitted turn.

mod sections;
pub use sections::asta_personalization_prompt;
pub(super) use sections::{AstaPersonalization, start_time};
pub(crate) use sections::personalization as personalization_prompt;

/// 运行期模式切换通知复用同一份段落渲染，避免与首次冻结的系统提示词规则漂移。
pub(super) use sections::{execution_section, permission_section, work_section};

use std::{collections::HashSet, path::Path};

#[cfg(test)]
use serde_json::json;
use serde_json::{Map, Value};

use crate::knowledge::{Knowledge, prompt::workspace_name};

use super::{ModelConfig, Runtime, RuntimeError, TaskApprovalSettings, store::Store};

const KEY: &str = "frozen_system_prompt";
const LEGACY_KEYS: [&str; 18] = [
    "frozen_main_system_prompt", "frozen_permission_prompt", "frozen_execution_prompt",
    "frozen_work_mode_prompt", "frozen_recent_conversations_prompt", "frozen_personalization_prompt",
    "frozen_workspace_prompt", "frozen_agents_md_prompt", "frozen_claude_md_prompt",
    "frozen_skills_prompt", "frozen_tool_loading_prompt", "frozen_preview_panel_prompt",
    "frozen_native_browser_prompt", "frozen_inline_ui_prompt", "frozen_memory_prompt",
    "frozen_workspace_memory_prompt", "frozen_custom_system_prompt", "frozen_disabled_tools_prompt",
];
const LEGACY_COLLABORATION: &str = concat!(
    "子智能体按name命名并保留上下文，所有任务后台执行，结束一轮后最后回复会以user消息通知。",
    "完成后默认保留idle；本轮完成、暂时无任务或准备最终回复都不是终结理由，不要例行清理或预防性释放名额。",
    "仅在用户明确要求、经核实实例发生无法恢复且无法继续使用的错误，或严重违反明确指令且纠正后仍继续偏离时，才可终结；",
    "实际达到实例上限、已有实例无法复用且确需新建时，也可终结不再需要的空闲实例。",
    "发现正在或即将执行未经授权的破坏性操作时，立即stop_sub_agent，不必等待纠正；无法可靠继续协作时再terminate_sub_agent。",
    "普通报错、可恢复故障、理解偏差或意见分歧不构成终结理由。停止和终结不能撤销已发生的操作。",
    "后续优先复用已有实例，向原name发送消息，不重复创建同名实例。无需角色模板、finish工具或sleep等待。",
    "主子、子子提问可正常通信，及时处理问题。目录写入档位只约束内置工具，MCP沿用外置插件权限。",
);
const STATIC: &str = include_str!("../../../prompts/main_agent/static.txt");

macro_rules! dynamic {
    ($name:literal) => { include_str!(concat!("../../../prompts/main_agent/dynamic/", $name, ".txt")) };
}

pub(super) struct ToolContext<'a> {
    pub(super) workflow: bool,
    pub(super) writer: bool,
    pub(super) approval: Option<&'a TaskApprovalSettings>,
}

/// Call while holding the same store lock as the turn commit.
pub(super) fn freeze(
    runtime: &Runtime, store: &Store, workspace_id: &str, document: &mut Value,
    model: &ModelConfig, tools: ToolContext<'_>,
) -> Result<Option<Value>, RuntimeError> {
    let mut context = Vec::new();
    let created = document["created_at"].clone();
    let created_at = created.as_str().unwrap_or_default().to_owned();
    let conversation_id = document["id"].as_str().unwrap_or_default().to_owned();
    let metadata = document["metadata"].as_object_mut()
        .ok_or_else(|| RuntimeError::bad_request("Invalid conversation metadata"))?;
    let prefix = model.subscription.as_ref().map_or("", |request| request.instructions.as_str());
    freeze_metadata(metadata, prefix, |metadata| {
        let asta = metadata.get("asta") == Some(&Value::Bool(true));
        let computer = if tools.workflow && (tools.approval.is_some() || asta) {
            super::computer_use::state::initial(runtime, store, workspace_id, &conversation_id, &created, metadata)
        } else { None };
        if asta {
            let service=runtime.asta_service().ok_or_else(||RuntimeError::storage("Asta service is unavailable"))?;
            let mut prompt = super::asta::prompt::build(&service,metadata,model,&created_at,&mut context)?;
            if store.native_browser.is_some() {
                let enabled = metadata.get("browser_tools_enabled") == Some(&Value::Bool(true));
                metadata.insert("browser_tools_notified".into(), Value::Bool(enabled));
                prompt.push_str(if enabled { "\n\n内置浏览器：开启" } else { "\n\n内置浏览器：关闭" });
            }
            if let Some(state) = computer {
                prompt.push_str("\n\n");
                prompt.push_str(&state);
            }
            return Ok(prompt);
        }
        let root = &store.workspaces[workspace_id];
        let knowledge = Knowledge::open(root, &store.data_dir).map_err(RuntimeError::storage)?;
        let preferences = metadata.get("custom_personalization_config")
            .filter(|prefs| prefs.as_object().is_some_and(|fields| !fields.is_empty()))
            .cloned().unwrap_or_else(|| knowledge.prompt_preferences());
        let recent = sections::recent_conversations(store, workspace_id, &conversation_id, &preferences);
        let project_name = store.workspace_labels.get(workspace_id).map(String::as_str)
            .filter(|label| !label.trim().is_empty()).unwrap_or_else(|| workspace_name(root));
        let settings = Value::Object(metadata.clone());
        let can_write = tools.writer && tools.approval.is_some();
        let mut modes = crate::web_status::effective_modes(&store.data_dir, &settings);
        // No approved task scope (e.g. a fixed read-only Git review) must
        // never be described as a writable or direct execution environment.
        if !can_write {
            modes[1].1 = "readonly";
            modes[2].1 = "sandbox";
        }
        let (catalog, disabled) = if tools.workflow {
            let overrides = &settings["runtime_tool_category_overrides"];
            let categories = super::tool_categories::effective_categories(&store.data_dir, overrides)
                .map_err(RuntimeError::storage)?;
            let blocked = super::tool_categories::disabled_tools(&categories.rows);
            let mut available: HashSet<_> = super::agent::tool_menu::workflow_schemas(
                runtime, super::worktree::schemas(&settings), can_write,
            ).iter().filter_map(|tool| tool["function"]["name"].as_str().map(str::to_owned)).collect();
            if tools.approval.is_some_and(|approval| approval.principal.username() == "host")
                && crate::mcp::main_has_servers(&store.data_dir, workspace_id, overrides)
            {
                available.insert(crate::mcp::LIST_TOOL.into());
            }
            if categories.omit_disabled {
                available.retain(|tool| !blocked.contains(tool));
            }
            let catalog = super::tool_loading::catalog(&settings["tool_loading"], &available);
            (catalog, sections::disabled_tools(&blocked))
        } else {
            (String::new(), None)
        };
        let history_dir = if can_write && crate::web_assets::personalization::modify_history_enabled(&store.data_dir) {
            let active = Runtime::worktree_execution_root(store, workspace_id, &settings)?;
            Some(active.as_deref().unwrap_or(root).join(".astrion").join("modify_history").join(&conversation_id))
        } else {
            None
        };
        // A Linux browser can execute tools without a desktop link handler.
        let desktop = store.native_browser.as_ref().is_some_and(|bridge| bridge.desktop().is_some())
            || std::env::var_os("ASTRION_DESKTOP_VERSION").is_some_and(|version| !version.is_empty());
        let browser_tools = (store.native_browser.is_some() && tools.workflow && tools.approval.is_some())
            .then(|| settings["browser_tools_enabled"] == true);
        if let Some(enabled) = browser_tools {
            metadata.insert("browser_tools_notified".into(), Value::Bool(enabled));
        }
        let mut features = feature_prompt(desktop, browser_tools);
        if let Some(state) = computer {
            features.push_str("\n\n");
            features.push_str(&state);
        }
        let input = Inputs {
            root, project_name, created_at: &created_at, knowledge: &knowledge, preferences: &preferences, model,
            modes, recent, features, catalog, disabled, history_dir,
        };
        build(metadata, input, &mut context)
    })?;
    Ok((!context.is_empty()).then(|| crate::message_origin::initial(&context)))
}

fn freeze_metadata(
    metadata: &mut Map<String, Value>, prefix: &str,
    build: impl FnOnce(&mut Map<String, Value>) -> Result<String, RuntimeError>,
) -> Result<(), RuntimeError> {
    match metadata.get(KEY) {
        Some(Value::String(text)) if !text.trim().is_empty() => return Ok(()),
        None | Some(Value::Null) => {}
        Some(_) => return Err(RuntimeError::new(422, "Invalid frozen system prompt")),
    }
    let body = match legacy_body(metadata) {
        Some(text) => text,
        None => build(metadata)?,
    };
    let text = if prefix.is_empty() { body } else { format!("{prefix}\n\n{body}") };
    if text.trim().is_empty() {
        return Err(RuntimeError::storage("empty Agent system prompt"));
    }
    metadata.insert(KEY.into(), Value::String(text));
    for key in LEGACY_KEYS {
        metadata.shift_remove(key);
    }
    Ok(())
}

fn legacy_body(metadata: &Map<String, Value>) -> Option<String> {
    let saved = |key| metadata.get(key).and_then(Value::as_str).filter(|part| !part.is_empty());
    if !LEGACY_KEYS.into_iter().any(|key| saved(key).is_some()) {
        return None;
    }
    let mut parts = Vec::new();
    for key in LEGACY_KEYS {
        if key == "frozen_disabled_tools_prompt" {
            parts.push(LEGACY_COLLABORATION);
        }
        parts.extend(saved(key));
    }
    Some(parts.join("\n\n"))
}

/// Stage invalidation inside a successful compression document update.
/// The caller must commit it atomically with the changed history.
pub(super) fn invalidate_after_compression(metadata: &mut Map<String, Value>) {
    for key in std::iter::once(KEY).chain(LEGACY_KEYS) {
        metadata.insert(key.into(), Value::Null);
    }
}

struct Inputs<'a> {
    root: &'a Path,
    project_name: &'a str,
    created_at: &'a str,
    knowledge: &'a Knowledge,
    preferences: &'a Value,
    model: &'a ModelConfig,
    modes: [(&'static str, &'static str); 4],
    features: String,
    recent: String,
    catalog: String,
    disabled: Option<String>,
    history_dir: Option<std::path::PathBuf>,
}

fn feature_prompt(desktop: bool, browser_tools: Option<bool>) -> String {
    let browser_state = match browser_tools {
        Some(true) => "开启",
        Some(false) => "关闭",
        None => "不可用",
    };
    let page_links = if desktop { dynamic!("desktop_links") } else { dynamic!("web_preview") };
    render(dynamic!("features"), &[("browser_state", browser_state), ("page_links", page_links.trim())])
}

fn build(metadata: &mut Map<String, Value>, input: Inputs<'_>, context: &mut Vec<String>) -> Result<String, RuntimeError> {
    use crate::message_origin::{RULES, block, rules};
    let Inputs { root, project_name, created_at, knowledge, preferences, model, modes, recent, features, catalog, disabled, history_dir } = input;
    let mut parts = vec![STATIC.trim().to_owned(), RULES.trim().to_owned()];
    parts.extend(sections::personalization(preferences));
    for (name, enabled) in [("AGENTS.md", "agents_md_auto_inject"), ("CLAUDE.md", "claude_md_auto_inject")] {
        if preferences[enabled] == true {
            context.extend(knowledge.prompt_rules(name).map(|file| rules(name, &sections::project_rules(name, file))));
        }
    }
    let skills = knowledge.skill_list_lines().unwrap_or_default();
    if !skills.is_empty() {
        context.push(block("available_skills", &render(dynamic!("skills"), &[("skills_list", &skills.join("\n"))])));
    }
    context.push(sections::memory(knowledge, preferences));
    if metadata.get("workspace_memory_enabled") == Some(&Value::Bool(true)) {
        let memory = knowledge.prompt_workspace_memory().map_err(RuntimeError::storage)?;
        let text = render(dynamic!("workspace_memory"), &[
            ("workspace_memory_path", memory.record["path"].as_str().unwrap_or_default()),
            ("workspace_memory_maintenance", "这是当前工作区的私有记忆。请遵循实际提供的记忆和文件工具权限。"),
            ("workspace_memory_content", if memory.text.is_empty() { "（当前记忆为空。）" } else { &memory.text }),
        ]);
        context.push(block("workspace_memory", &text));
        metadata.insert("workspace_memory_write_version".into(), memory.record["version"].clone());
        metadata.insert("workspace_memory_snapshot".into(), memory.record);
    }
    if let Some(custom) = metadata.get("custom_system_prompt").and_then(Value::as_str).filter(|text| !text.trim().is_empty()) {
        parts.push(render(dynamic!("custom_system"), &[("custom_system_prompt", custom)]));
    }
    parts.push(render(dynamic!("model"), &[("model_description", &model.prompt_description)]));
    parts.push(match model.prompt_multimodal {
        "image,gpt_video" => dynamic!("vision_gpt_video"),
        "image,video" | "video" => dynamic!("vision_video"),
        "image" => dynamic!("vision_image"),
        _ => dynamic!("vision_text"),
    }.trim().into());
    parts.extend(sections::modes(modes));
    if metadata.get("ultra_effective").and_then(Value::as_bool) == Some(true) {
        parts.push(super::ultra::ENABLED.trim().to_owned());
    }
    parts.push(features);
    if let Some(worktree) = sections::worktree(metadata, root) {
        parts.push(worktree);
    }
    if !catalog.is_empty() {
        parts.push(render(dynamic!("tool_loading"), &[("tool_catalog", &catalog)]));
    }
    if let Some(disabled) = disabled {
        parts.push(render(dynamic!("disabled_tools"), &[("disabled_notice", &disabled)]));
    }
    if !recent.is_empty() {
        context.push(block("conversation_history", &render(dynamic!("recent_conversations"), &[("recent_conversations", &recent)])));
    }
    let started = sections::start_time(created_at);
    let tree = format!("（以下为工作区根目录的部分文件和文件夹）\n{}", knowledge.prompt_tree());
    let limits = format!("工作区：{}。可用能力由当前对话的工具及审批配置确定。", root.display());
    let environment = format!("{} / {}，Astrion Host", std::env::consts::OS, std::env::consts::ARCH);
    let recent_uploads = knowledge.prompt_recent_uploads();
    context.push(block("workspace_info", &render(include_str!("../../../prompts/workspace_system.txt"), &[
        ("project_name", project_name), ("runtime_environment", &environment),
        ("resource_limit", &limits), ("conversation_start_time", &started),
        ("file_tree", &tree), ("recent_uploads", &recent_uploads),
    ])));
    if let Some(history) = history_dir {
        parts.push(render(dynamic!("modify_history"), &[("modify_history_dir", &history.to_string_lossy())]));
    }
    Ok(parts.join("\n\n"))
}

/// Expand trusted template slots once so injected values cannot introduce new slots.
fn render(template: &str, values: &[(&str, &str)]) -> String {
    let mut result = String::new();
    let mut rest = template;
    while let Some((before, opened)) = rest.split_once('{') {
        result.push_str(before);
        let Some((key, after)) = opened.split_once('}') else {
            result.push('{');
            rest = opened;
            break;
        };
        if let Some((_, value)) = values.iter().find(|(name, _)| name == &key) {
            result.push_str(value);
        } else {
            result.push('{');
            result.push_str(key);
            result.push('}');
        }
        rest = after;
    }
    result.push_str(rest);
    result.trim().to_owned()
}

#[cfg(test)]
#[path = "../../../test/2026-11-24_Rust后端/system_prompt_contract.rs"]
mod contract;

#[cfg(test)]
#[path = "../../../test/2026-12-15_桌面网页交付提示词/page_links.rs"]
mod page_links;
