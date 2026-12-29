//! Asta's explicit tool surface. The ordinary loop still owns browser/process approvals.
use std::{path::{Path,PathBuf},sync::Arc};
use serde_json::{Value,json};
use crate::{tools::{ToolSet,write_file::WorkspaceFileWriter},workspace_catalog::RegisteredWorkspace};
use super::{Asta,ModelConfig,Runtime};
use super::super::{AgentTools,ToolFuture};

pub(super) struct Tools {pub base:ToolSet}
pub(in crate::runtime) const END_TURN: &str = "end_turn";
const BUILTINS:&[&str]=&["send_message_to_user",END_TURN,"list_workspaces","read_mediafile","update_memory",
    "read_skill","search_project_memory","recall_project_memory","update_project_memory","manage_dream_settings",
    "manage_personalization","web_search","extract_webpage","conversation_search","conversation_review","create_workspace_conversation","send_to_conversation","get_conversation_status","stop_conversation_task",
    "create_sub_agent","send_message_to_sub_agent","get_sub_agent_status","answer_sub_agent_question","stop_sub_agent","terminate_sub_agent","query_schedules","submit_schedule","manage_schedule"];
pub(in crate::runtime) fn definitions()->Vec<Value> {
    let definitions:Vec<Value>=serde_json::from_str(include_str!("../../../../prompts/asta/tools.json")).expect("Asta tool definitions are valid JSON");
    definitions.into_iter().filter(|schema|schema["function"]["name"].as_str().is_some_and(|name|BUILTINS.contains(&name))).collect()
}
pub(in crate::runtime) fn profile(runtime:&Runtime)->Vec<Value>{
    let mut schemas=definitions();schemas.extend(runtime.browser_schemas());
    if runtime.child_processes_available(crate::approval::ExecutionMode::Sandbox){
        let definitions:Vec<Value>=serde_json::from_str(include_str!("../../../../prompts/asta/tools.json")).expect("Asta schemas");
        schemas.extend(definitions.into_iter().filter(|schema|schema["function"]["name"]=="run_command"));
    }
    schemas
}
impl AgentTools for Tools {
    fn schemas(&self)->Vec<Value>{definitions()}
    fn writer(&self)->Option<Arc<WorkspaceFileWriter>>{self.base.writer()}
    fn allows_workflow(&self)->bool{true}
    fn is_asta(&self)->bool{true}
    fn handles(&self,name:&str)->bool{BUILTINS.contains(&name)&&!matches!(name,"web_search"|"extract_webpage")}
    fn validate(&self,name:&str,args:&Value)->Result<(),String>{
        if !BUILTINS.contains(&name)||!args.is_object(){return Err("Unknown Asta tool or invalid arguments".into());}
        let schemas=definitions();
        let schema=schemas.iter().find(|schema|schema["function"]["name"]==name).ok_or("Missing tool definition")?;
        let video_schema;
        let parameters = if name == crate::tools::media::READ {
            video_schema = crate::tools::video::definition(name);
            &video_schema["function"]["parameters"]
        } else { &schema["function"]["parameters"] };
        for key in schema["function"]["parameters"]["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if args[key].is_null(){return Err(format!("{key} is required"));}
        }
        if name == "send_message_to_user" {
            if args.get("end_turn").is_some() {
                return Err("请移除发送参数 end_turn 后重试。若本批完成即可收尾，同批并行调用独立工具 end_turn()。".into());
            }
            if !args["notify"].is_null() && !args["notify"].is_boolean() {
                return Err("notify must be a boolean".into());
            }
        }
        if args.as_object().unwrap().keys().any(|key|parameters["properties"].get(key).is_none()){return Err("Unknown tool argument".into());}
        Ok(())
    }
    fn execute<'a>(&'a self,name:&'a str,args:Value)->ToolFuture<'a>{Box::pin(self.base.execute(name,args))}
    fn execute_for<'a>(&'a self,runtime:&'a Runtime,task:&'a str,call:&'a str,model:&'a ModelConfig,name:&'a str,args:Value)->ToolFuture<'a>{
        Box::pin(async move {
            let service=runtime.asta_service().ok_or("Asta is unavailable")?;
            if name=="read_mediafile"{
                let path=args["path"].as_str().ok_or("path is required")?;
                if let Some(id) = path.strip_prefix("/api/asta/media/") {
                    let reference = service.incoming_media(task, id)?;
                    let data = service.0.catalog.host_data_dir();
                    if reference["kind"] == "video" && model.local_video() {
                        let bytes = crate::legacy::media::BlobStore::open(data)
                            .and_then(|store| store.registered_bytes(id)).ok_or("Asta video unavailable")?;
                        return crate::tools::video::remote(data, bytes, &args).await;
                    }
                    if !(reference["kind"] == "image" && model.supports_images()
                        || reference["kind"] == "video" && model.supports_videos()) {
                        return Err("当前模型无法读取该类媒体。".into());
                    }
                    return Ok(json!({"success":true,"path":path,"size":reference["size"],
                        "media_ref":reference,"message":"媒体已附加。"}));
                }
                let(root,path)=service.authorized_file(task,path,false)?;
                let reader=service.file_reader(&root)?;
                return Ok(crate::tools::media::execute_with_reader(service.0.catalog.host_data_dir(),&reader,
                    crate::tools::media::READ,&path,model.supports_images(),model.supports_videos()));
            }
            let task=task.to_owned();let call=call.to_owned();let name=name.to_owned();let model=model.clone();
            tokio::task::spawn_blocking(move||{
                let _execution=service.0.tool_execution.lock().map_err(|e|e.to_string())?;
                service.require_no_reset()?;
                {
                    let mut store=service.0.runtime.store().map_err(|e|e.message)?;
                    super::super::writable_task(&mut store,&task)?;
                }
                match name.as_str(){
                // Only the loop can finish, after committing the entire batch.
                END_TURN => Ok(json!({"success":true,"end_turn_requested":true})),
                "send_message_to_user"=>{let result=service.send_message(&task,&call,&args);if result.is_err(){service.interrupt_messages(&task,&std::collections::BTreeSet::from([call.clone()]))?;}result},
                "query_schedules"|"submit_schedule"|"manage_schedule"=>service.schedule_tool(&task,&name,&args),
                "create_sub_agent"|"send_message_to_sub_agent"|"get_sub_agent_status"|"answer_sub_agent_question"|"stop_sub_agent"|"terminate_sub_agent"=>service.child_tool(&task,&model,&name,&args),
                "list_workspaces"=>{
                    let catalog=(service.0.workspaces)()?;
                    let default=service.workspace()?.path;
                    Ok(json!({"success":true,"workspaces":catalog.workspaces.iter().map(|workspace|json!({"workspace_id":workspace.id,"name":workspace.label,"path":workspace.path,"is_default":workspace.path==default})).collect::<Vec<_>>()}))
                }
                "create_workspace_conversation"=>service.dispatch_conversation(&task,&call,true,&args),
                "send_to_conversation"=>service.dispatch_conversation(&task,&call,false,&args),
                "get_conversation_status"=>service.conversation_status(&args,false),
                "stop_conversation_task"=>service.conversation_status(&args,true),
                "conversation_search"=>service.search_history(&args),
                "conversation_review"=>service.review_history(&args),
                "update_memory"=>service.update_memory(&args),
                "manage_personalization" if service.0.runtime.can_edit_settings(&task).unwrap_or(false) => service.manage_personalization(&args),
                "manage_personalization" => Err("当前对话没有个人偏好权限。".into()),
                "manage_dream_settings"=>match args["action"].as_str(){Some("read")=>service.0.dream.snapshot(),Some("update")=>service.0.dream.configure(&args["changes"]),_=>Err("Invalid Dream action".into())},
                "read_skill"|"search_project_memory"|"recall_project_memory"|"update_project_memory"=>service.knowledge(&task,&name,&args),
                _=>Err("Unknown Asta tool".into()),
                }
            }).await.map_err(|e|e.to_string())?
        })
    }
}
impl Asta {
    pub(super) fn file_reader(&self,root:&Path)->Result<crate::tools::read_file::ReadFile,String>{
        let data=self.0.catalog.host_data_dir();
        let reader=if root.starts_with(data){crate::tools::read_file::ReadFile::open_assistant_materials(root,data)}
            else{crate::tools::read_file::ReadFile::open(root,data)};
        reader.map_err(|error|error.to_string())
    }

    pub(super) fn schedule_service(&self)->Result<crate::schedules::ScheduleService,String>{
        self.0.runtime.schedules.get().and_then(|link|link.get()).ok_or("Schedule service is unavailable".into())
    }
    pub(super) fn target_workspace(&self,id:&str)->Result<RegisteredWorkspace,String>{
        let catalog=(self.0.workspaces)()?;
        let workspace=catalog.by_id(id).ok_or("Workspace is not registered")?.clone();
        if self.0.runtime.bound_workspace(id).map_err(|e|e.message)?.as_ref()!=Some(&workspace.path){
            let tools=ToolSet::for_workspace(&workspace.path,self.0.catalog.host_data_dir()).map_err(|e|e.to_string())?;
            self.0.runtime.bind_named_workspace(&workspace,tools,||{
                let current=(self.0.workspaces)().map_err(super::RuntimeError::storage)?;
                if current.by_id(id).is_some_and(|entry|entry.path==workspace.path){Ok(())}else{Err(super::RuntimeError::new(409,"Workspace registration changed"))}
            }).map_err(|e|e.message)?;
        }
        Ok(workspace)
    }
    // An upload ID alone is not a read grant. Resolve only user attachments
    // recorded in the active Asta conversation, never arbitrary Host blobs.
    fn incoming_media(&self, task: &str, id: &str) -> Result<Value, String> {
        let store = self.0.runtime.store().map_err(|e| e.message)?;
        let task = store.tasks.get(task).filter(|t| t.asta && t.status == super::Status::Running && !t.cancel_requested)
            .ok_or("Asta task is no longer active")?;
        let document = store.read(&task.workspace_id, &task.conversation_id).map_err(|e| e.message)?;
        document.raw()["messages"].as_array().into_iter().flatten().rev()
            .filter(|row| row["role"] == "user" && row["metadata"]["asta_user"] == true)
            .flat_map(|row| row["media_refs"].as_array().into_iter().flatten())
            .find(|entry| entry["media_id"].as_str() == Some(id)).cloned()
            .ok_or_else(|| "Media is not attached to this Asta conversation".into())
    }
    pub(super) fn authorized_file(&self,task:&str,raw:&str,write:bool)->Result<(PathBuf,String),String>{
        let raw=raw.trim();
        let path=Path::new(raw);
        if path.components().any(|part|matches!(part,std::path::Component::ParentDir)){return Err("Path traversal is not allowed".into());}
        let default=self.workspace()?.path;
        let absolute=if path.is_absolute(){path.to_owned()}else{default.join(path)};
        let policy=super::super::host_policy::load_paths(self.0.catalog.deploy_config_dir()).map_err(|e|e.message)?;
        if super::super::host_policy::forbidden_path(&absolute,&policy).map_err(|e|e.message)?{return Err("This path is protected by the Host policy".into());}
        let mut internal = vec![self.0.root.join("memory"), self.0.root.join("archives"), self.0.catalog.host_data_dir().join("chat/memory")];
        if !write { internal.push(self.0.catalog.host_data_dir().join("dream/batches")); }
        // Never derive an internal capability from an ordinary path grant.
        if let Some(root) = internal.into_iter().find(|root| absolute.starts_with(root)) {
            return Ok((root, absolute.to_string_lossy().into_owned()));
        }
        self.0.runtime.check_host_data_path(crate::approval::ExecutionMode::Sandbox, &absolute)?;
        let mut roots=(self.0.workspaces)()?.workspaces.into_iter().map(|workspace|workspace.path).collect::<Vec<_>>();
        roots.push(default);
        for workspace in (self.0.workspaces)()?.workspaces {
            let local=&policy["workspaces"][workspace.path.to_string_lossy().as_ref()];
            for value in [policy.get("macos_writable_paths"),local.get("writable")].into_iter().chain([policy.get("macos_readable_extra_paths"),local.get("readable_extra")].into_iter().filter(|_|!write)) {
                for path in crate::process_runtime::policy::strings(value).map_err(|e|e.to_string())? {roots.push(crate::process_runtime::policy::expand(&path).map_err(|e|e.to_string())?);}
            }
        }
        if let Some(root)=roots.into_iter().filter(|root|absolute.starts_with(root)).max_by_key(|root|root.components().count()){
            return Ok((root,absolute.to_string_lossy().into_owned()));
        }
        let store=self.0.runtime.store().map_err(|e|e.message)?;
        let root=super::super::host_policy::native_path_root(&store,task,raw,write)?.ok_or("Path is outside the available workspaces")?;
        Ok((root,absolute.to_string_lossy().into_owned()))
    }
    fn knowledge(&self,task:&str,name:&str,args:&Value)->Result<Value,String>{
        let workspace=if name=="read_skill"{self.workspace()?}else{self.target_workspace(args["workspace_id"].as_str().ok_or("workspace_id is required")?)?};
        // The version map is keyed by absolute topic paths, so recalls from two
        // workspaces cannot authorize overwriting each other's topics.
        let data=self.0.catalog.host_data_dir();
        let reads_path=self.0.root.join("knowledge-reads.json");
        let _writes=self.0.memory_writes.lock().map_err(|e|e.to_string())?;
        let mut reads:crate::knowledge::KnowledgeReads=if reads_path.exists(){super::state::load(&reads_path)?}else{Default::default()};
        {let store=self.0.runtime.store().map_err(|e|e.message)?;if !store.tasks.get(task).is_some_and(|task|task.asta&&task.status==super::Status::Running&&!task.cancel_requested){return Err("Asta task is no longer active".into());}}
        let knowledge=crate::knowledge::Knowledge::open(&workspace.path,data).map_err(|e|e.to_string())?;
        let result=knowledge.execute(name,args,crate::knowledge::KnowledgeAccess::ReadWrite,&mut reads).ok_or("Unknown knowledge tool")?;
        if result["success"]==true {super::state::save(&reads_path,&reads)?;}
        Ok(result)
    }
}
