use super::read_file::ReadFile;
use astrion_remote_device::{ExecutionPolicy, session::Environment};
use serde_json::{Value, json};
use std::{
    io,
    path::{Component, Path},
};

/// The registered root and device policy come from the receiving Host or Runner.
pub(crate) fn shared_read(
    root: &Path,
    data: &Path,
    policy: ExecutionPolicy,
    request: &Value,
) -> io::Result<Value> {
    match request["operation"].as_str() {
        Some("workspace_policy") => Ok(json!({"success":true,"policy":policy})),
        Some("workspace_info") => {
            let reader = ReadFile::open(root, data)?;
            let rules =
                reader.execute(&json!({"path":"AGENTS.md","type":"read","max_chars":32000}));
            Ok(json!({"success":true,"policy":policy,"agents_md":rules["content"]}))
        }
        Some("read_file") => {
            let environment: Environment = serde_json::from_value(request["environment"].clone())?;
            environment.check(policy)?;
            let args = &request["arguments"];
            let path = args["path"]
                .as_str()
                .ok_or_else(|| io::Error::other("Missing workspace path"))?;
            if path.is_empty()
                || Path::new(path)
                    .components()
                    .any(|p| !matches!(p, Component::Normal(_) | Component::CurDir))
            {
                return Err(io::Error::other("Use a relative workspace path"));
            }
            Ok(ReadFile::open(root, data)?.execute(args))
        }
        _ => Err(io::Error::other("Unknown workspace operation")),
    }
}

#[cfg(test)]
#[path = "../../../test/2026-12-02_AstrionRemote/shared_read.rs"]
mod tests;
