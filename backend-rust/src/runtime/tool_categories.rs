use std::{collections::BTreeSet, path::Path};
use serde_json::{Value, json};
use super::{Runtime, RuntimeError, verify_workspace_binding};
use crate::{
    conversation_db::Database,
    web_assets::personalization::{RuntimeToolCategories, runtime_categories},
    workspace_catalog::RegisteredWorkspace,
};

fn apply_overrides(rows: &mut [Value], overrides: &Value) {
    for row in rows {
        let Some(id) = row["id"].as_str() else { continue };
        if row["locked"] != true && let Some(flag) = overrides[id].as_bool() { row["enabled"] = json!(flag); }
    }
}

pub(super) fn category_tool_names(row: &Value) -> impl Iterator<Item = &str> {
    row["tools"].as_array().into_iter().flatten().filter_map(Value::as_str)
}

pub(super) fn effective_categories(data: &Path, overrides: &Value) -> Result<RuntimeToolCategories, String> {
    let mut categories = runtime_categories(data).map_err(|error| error.to_string())?;
    apply_overrides(&mut categories.rows, overrides);
    Ok(categories)
}

pub(super) const DISABLED_MESSAGE: &str = "用户禁用了这个工具";

pub(super) fn disabled_tools(rows: &[Value]) -> BTreeSet<String> {
    disabled_tool_names(rows).map(str::to_owned).collect()
}

pub(super) fn disabled_tool_names(rows: &[Value]) -> impl Iterator<Item = &str> {
    rows.iter()
        .filter(|row| row["enabled"] == false
            && !row["id"].as_str().is_some_and(|id| id == "mcp" || id.starts_with("mcp_server__")))
        .flat_map(category_tool_names)
        .filter(|name| !crate::mcp::is_tool(name))
}

impl Runtime {
    pub fn tool_settings(&self, ws: &RegisteredWorkspace, id: Option<&str>, patch: Option<&Value>) -> Result<Value,RuntimeError> {
        let mut store = self.store()?;
        verify_workspace_binding(&store, &ws.id, Some(&ws.path))?;
        let id = id.filter(|s| !s.is_empty() && *s != "new");
        let RuntimeToolCategories { mut rows, block_toggles, .. } =
            runtime_categories(&store.data_dir).map_err(RuntimeError::storage)?;
        let allowed_mcp = crate::mcp::main_categories(&store.data_dir,&ws.id);
        rows.retain(|row| row["id"].as_str().is_none_or(|id|!id.starts_with("mcp_server__") || allowed_mcp.contains(id)));
        let mut overrides = if let Some(id) = id {
            store.header(&ws.id,id)?.0["metadata"]["runtime_tool_category_overrides"].clone()
        } else { store.draft_categories.get(&ws.id).cloned().unwrap_or_default() };
        if let Some(body) = patch {
            if block_toggles { return Err(RuntimeError::new(403,"工具开关已由管理员禁用")); }
            let category = body["category"].as_str().filter(|s| !s.is_empty()).ok_or_else(||RuntimeError::bad_request("缺少 category 字段"))?;
            let flag = body["enabled"].as_bool().ok_or_else(||RuntimeError::bad_request("enabled 必须为布尔值"))?;
            let row = rows.iter().find(|r| r["id"]==category).ok_or_else(||RuntimeError::bad_request("未知工具类别"))?;
            if row["locked_state"].as_bool().is_some_and(|value| value!=flag) { return Err(RuntimeError::new(403,"该类别已由管理员指定状态")); }
            if !overrides.is_object() { overrides=json!({}); }
            overrides[category]=json!(flag);
            if let Some(id) = id {
                let path = store.conversation_path(&ws.id,id)?;
                Database::open(path.parent().unwrap()).map_err(RuntimeError::storage)?
                    .set_field(id,"metadata","runtime_tool_category_overrides",&overrides).map_err(RuntimeError::storage)?;
            } else { store.draft_categories.insert(ws.id.clone(),overrides.clone()); }
        }
        apply_overrides(&mut rows,&overrides);
        Ok(json!({"success":true,"categories":rows}))
    }

    pub(super) fn task_tool_categories(&self, task_id: &str) -> Result<RuntimeToolCategories, String> {
        let store = self.store().map_err(|error| error.message)?;
        let task = store.tasks.get(task_id).ok_or("Task not found")?;
        let path = store.conversation_path(&task.workspace_id, &task.conversation_id).map_err(|error| error.message)?;
        let overrides = Database::open(path.parent().unwrap())?
            .field(&task.conversation_id, "metadata", "runtime_tool_category_overrides")?
            .unwrap_or_default();
        effective_categories(&store.data_dir, &overrides)
    }
}
