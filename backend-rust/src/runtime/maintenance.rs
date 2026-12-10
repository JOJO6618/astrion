//! Shared idle observation for the personal assistant's nightly maintenance.
use serde_json::Value;
use super::{Runtime, RuntimeError, Status};

impl Runtime {
    pub fn assistant_maintenance_idle(&self) -> Result<bool, RuntimeError> {
        let (saved, running, workspace) = {
            let store = self.store()?;
            let path = store.data_dir.join("asta/state.json");
            let saved: Value = match std::fs::read(path) {
                Ok(bytes) => serde_json::from_slice(&bytes).map_err(RuntimeError::storage)?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(true),
                Err(error) => return Err(RuntimeError::storage(error)),
            };
            let parent = saved["conversation_id"].as_str().unwrap_or_default();
            let delegated = saved["delegated_tasks"].as_array();
            let running = store.tasks.values().any(|task| task.status == Status::Running && (
                task.conversation_id == parent || delegated.is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(task.start.id.as_str())))
            ));
            let workspace = saved["workspace_id"].as_str().and_then(|id| store.workspaces.get(id).map(|path| crate::workspace_catalog::RegisteredWorkspace {
                id:id.into(),label:store.workspace_labels.get(id).cloned().unwrap_or_default(),path:path.clone()
            }));
            (saved,running,workspace)
        };
        if running { return Ok(false); }
        if let (Some(children),Some(workspace),Some(parent)) = (&self.sub_agents,workspace,saved["conversation_id"].as_str()) {
            if children.has_running(&workspace,parent).map_err(RuntimeError::storage)? { return Ok(false); }
        }
        Ok(super::now() - saved["last_activity"].as_f64().unwrap_or_default() >= 600.0)
    }
}
