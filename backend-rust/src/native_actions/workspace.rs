use super::{Actions, FAILED, Failure, MISSING, RegisteredWorkspace, Scope, registered_root};
use crate::native_actions::scope::RootError;
use axum::http::StatusCode;
use serde_json::json;
use std::{io, path::PathBuf};

impl Actions {
    pub(super) fn scope(
        &self,
        workspace: &RegisteredWorkspace,
        conversation: &str,
    ) -> Result<Scope, Failure> {
        let root = self.checked_root(workspace)?;
        Ok(Scope::from_registered_root(
            &self.runtime,
            workspace,
            root,
            conversation,
        )?)
    }

    pub(super) fn checked_root(&self, workspace: &RegisteredWorkspace) -> Result<PathBuf, Failure> {
        registered_root(workspace).map_err(|error| self.root_failure(workspace, error))
    }

    pub(super) fn root_failure(
        &self,
        workspace: &RegisteredWorkspace,
        error: RootError,
    ) -> Failure {
        let (stage, resolved, source) = match &error {
            RootError::Resolve(err) => ("canonicalize", None, Some(err)),
            RootError::Metadata(path, err) => ("metadata", Some(path), Some(err)),
            RootError::Changed(path) => ("identity", Some(path), None),
        };
        // Keep system details in the Host log. No requested file or conversation content.
        (self.log)(json!({
            "event": "native_workspace_check_failed", "stage": stage,
            "workspace_id": workspace.id, "registered_root": workspace.path.to_string_lossy(),
            "resolved_root": resolved.map(|path| path.to_string_lossy()),
            "os_error": source.and_then(io::Error::raw_os_error),
            "detail": source.map(ToString::to_string),
        }));
        match source.map(io::Error::kind) {
            Some(io::ErrorKind::NotFound) => Failure::new(
                MISSING,
                "找不到工作区目录，请检查目录位置或磁盘连接。",
                "Workspace directory not found. Check its location or drive connection.",
            ),
            Some(io::ErrorKind::PermissionDenied) => Failure::new(
                StatusCode::FORBIDDEN,
                "没有权限访问工作区目录。",
                "Permission denied for the workspace directory.",
            ),
            Some(io::ErrorKind::NotADirectory) => Failure::new(
                StatusCode::CONFLICT,
                "工作区路径已不再指向目录。",
                "The workspace path is no longer a directory.",
            ),
            None => Failure::new(
                StatusCode::CONFLICT,
                "工作区目录已变更，请重新选择工作区。",
                "Workspace directory changed. Select the workspace again.",
            ),
            Some(_) => Failure::new(
                FAILED,
                "无法读取工作区目录，请检查文件系统后重试。",
                "Could not read the workspace directory. Check the file system and try again.",
            ),
        }
    }
}
