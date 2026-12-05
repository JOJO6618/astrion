use super::{Runtime, tool_categories};
use crate::remote_host::RemoteHost;
use astrion_remote_device::catalog::LIST;
use serde_json::Value;

impl Runtime {
    pub fn with_remote_host(mut self, host: Option<RemoteHost>) -> Self {
        self.remote_host = host;
        self
    }

    pub(super) async fn list_remote_workspaces(
        &self,
        task_id: &str,
        args: &Value,
    ) -> Result<Value, String> {
        let fields = args
            .as_object()
            .ok_or("Invalid remote directory arguments")?;
        if fields
            .iter()
            .any(|(key, value)| key != "intent" || !value.is_string())
        {
            return Err("Invalid remote directory arguments".into());
        }
        // An administrator may remove the category altogether or redefine its tools.
        let categories = self.task_tool_categories(task_id)?;
        if !categories.rows.iter().any(|row| {
            row["id"] == "remote_workspace"
                && row["enabled"] == true
                && tool_categories::category_tool_names(row).any(|name| name == LIST)
        }) {
            return Err(tool_categories::DISABLED_MESSAGE.into());
        }
        let host = self
            .remote_host
            .as_ref()
            .ok_or("Remote directory unavailable")?;
        let (workspace, root, conversation) = {
            let store = self.store().map_err(|error| error.message)?;
            let task = store.tasks.get(task_id).ok_or("Task not found")?;
            let root = store
                .workspaces
                .get(&task.workspace_id)
                .ok_or("Workspace unavailable")?;
            (
                task.workspace_id.clone(),
                root.clone(),
                task.conversation_id.clone(),
            )
        };
        host.list_for_main_agent(&workspace, &root, &conversation)
            .await
            .map_err(|error| error.to_string())
    }
}
