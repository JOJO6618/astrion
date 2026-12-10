//! Native child capabilities mirror the selected workspace's explicit grants.
use std::{path::{Path,PathBuf},sync::Arc};
use serde_json::{Value,json};
use crate::{approval::{TaskScope,ToolRequest,ExecutionMode,exempt_workspace_write},tools::{read_file::ReadFile,write_file::WorkspaceFileWriter}};
use super::super::{Runtime,host_policy,verify_workspace_binding};

impl Runtime {
    pub(crate) fn assistant_child_file_root(&self,id:&str,workspace:&Path,path:&Path,write:bool)->Result<PathBuf,String>{
        let store=self.store().map_err(|e|e.message)?;
        verify_workspace_binding(&store,id,Some(workspace)).map_err(|e|e.message)?;
        let deploy=store.process_resources.deployment().ok_or("Host path policy is unavailable")?;
        let policy=host_policy::load_paths(deploy).map_err(|e|e.message)?;
        if path.components().any(|part|matches!(part,std::path::Component::ParentDir))||host_policy::forbidden_path(path,&policy).map_err(|e|e.message)?{return Err("Path is protected by the Host policy".into());}
        if path.starts_with(workspace){return Ok(workspace.to_owned());}
        let local=&policy["workspaces"][workspace.to_string_lossy().as_ref()];
        for entry in [policy.get("macos_writable_paths"),local.get("writable")].into_iter().chain([policy.get("macos_readable_extra_paths"),local.get("readable_extra")].into_iter().filter(|_|!write)) {
            for root in crate::process_runtime::policy::strings(entry).map_err(|e|e.to_string())? {
                let root=crate::process_runtime::policy::expand(&root).map_err(|e|e.to_string())?;
                if path.starts_with(&root)&&root.is_dir(){return Ok(root);}
            }
        }
        Err("Path is outside this child's workspace and explicit grants".into())
    }
    pub(crate) fn read_assistant_child_path(&self,id:&str,workspace:&Path,args:&Value)->Option<Value>{
        let path=Path::new(args["path"].as_str()?);
        let result=self.assistant_child_file_root(id,workspace,path,false).and_then(|root|{
            let data=self.store().map_err(|e|e.message)?.data_dir.clone();
            Ok(ReadFile::open(&root,&data).map_err(|e|e.to_string())?.execute(args))
        });
        Some(result.unwrap_or_else(|error|json!({"success":false,"error":error})))
    }
    pub(crate) fn write_assistant_child_path(&self,id:&str,workspace:&Path,request:&ToolRequest,child:&TaskScope,history:&[Value])->Result<Value,String>{
        let path=Path::new(request.arguments["file_path"].as_str().ok_or("file_path is required")?);
        let root=self.assistant_child_file_root(id,workspace,path,true)?;
        let data=self.store().map_err(|e|e.message)?.data_dir.clone();
        let task=TaskScope::new(child.principal().clone(),child.conversation_id(),child.task_id(),child.task_id(),root.clone(),ExecutionMode::Sandbox).map_err(|e|e.to_string())?;
        let scope=exempt_workspace_write(&task,request).map_err(|e|e.to_string())?;
        let writer=WorkspaceFileWriter::new(Arc::new(ReadFile::open(&root,&data).map_err(|e|e.to_string())?));
        Ok(writer.execute(scope,child.conversation_id(),history))
    }
}
