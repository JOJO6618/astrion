use std::path::Path;

use crate::{
    approval::ExecutionMode,
    process_runtime::{Invocation, Network, Operation, Scope},
};

use super::{Runtime, verify_workspace_binding, versioning::ActorCapture};

impl Runtime {
    pub(crate) fn child_processes_available(&self, mode: ExecutionMode) -> bool {
        self.store()
            .is_ok_and(|store| store.process_resources.available_mode(mode))
    }

    pub(crate) fn start_child_process(
        &self,
        mut scope: Scope,
        invocation: Invocation,
        fixed_write_root: Option<&Path>,
        anchor: Option<&str>,
    ) -> Result<Operation, String> {
        let mut store = self.store().map_err(|error| error.message)?;
        verify_workspace_binding(
            &store,
            &scope.owner.workspace_id,
            Some(&scope.owner.workspace),
        )
        .map_err(|error| error.message)?;
        let (header, _) = store
            .header(&scope.owner.workspace_id, &scope.owner.conversation)
            .map_err(|error| error.message)?;
        scope.access.network = Network::from_metadata(&header["metadata"]["network_permission"])
            .map_err(|error| error.to_string())?;
        let capture = match (invocation.declares_writes(), scope.owner.actor.as_deref(), anchor) {
            (true, Some(actor), Some(anchor)) => ActorCapture::for_actor(
                &store, &scope.owner.workspace_id, &scope.owner.conversation, actor, anchor,
            ).map_err(|error| error.message)?,
            _ => None,
        };
        let external = (!scope.execution_root.starts_with(&scope.owner.workspace)).then(|| scope.execution_root.clone());
        let fixed_write_root = if let Some(root) = &external {
            super::worktree::authorize_child(&store, &scope.owner.workspace, root, scope.mode == ExecutionMode::Direct)?;
            crate::worktree::Worktree::new(&scope.owner.workspace).and_then(|tree| tree.inspect(root))
                .map_err(|error| error.to_string())?;
            (scope.mode == ExecutionMode::Sandbox).then_some(root.as_path())
        } else { fixed_write_root };
        store
            .process_resources
            .start_child(scope, invocation, fixed_write_root, capture.map(ActorCapture::into_process_capture), external.as_deref())
            .map_err(|error| error.to_string())
    }

    pub(crate) fn close_child_processes(&self, workspace: &str, conversation: &str, actor: &str) {
        if let Ok(mut store) = self.store() {
            store
                .process_resources
                .close_child(workspace, conversation, actor);
        }
    }
}
