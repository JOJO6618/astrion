//! Private durable receipts route delegated work and deduplicate terminal reports.
use std::sync::Arc;
use serde_json::{Value,json};
use super::{Asta,TaskAdmission,Origin,Status};

impl Asta {
    pub(super) fn conversation_status(&self,args:&Value,stop:bool)->Result<Value,String>{
        let workspace=self.target_workspace(args["workspace_id"].as_str().ok_or("workspace_id is required")?)?;
        let id=args["conversation_id"].as_str().ok_or("conversation_id is required")?;
        let (active,latest)={
            let store=self.0.runtime.store().map_err(|e|e.message)?;
            let document=store.read(&workspace.id,id).map_err(|e|e.message)?;
            super::super::goals::verify_conversation_root(&workspace.path,document.raw()).map_err(|e|e.message)?;
            let latest=store.tasks.values().filter(|task|task.workspace_id==workspace.id&&task.conversation_id==id)
                .max_by(|a,b|a.start.created_at.total_cmp(&b.start.created_at));
            (latest.filter(|task|task.status==Status::Running).map(|task|task.start.id.clone()),latest.map(|task|json!({"status":task.status,"error":task.error})))
        };
        if stop {
            if let Some(task)=active {self.0.runtime.cancel_task(&workspace.id,&task).map_err(|e|e.message)?;return Ok(json!({"success":true,"stopped":true}));}
            return Ok(json!({"success":true,"stopped":false,"message":"This conversation has no running task"}));
        }
        Ok(json!({"success":true,"running":active.is_some(),"last_task":latest}))
    }
    pub(super) fn dispatch_conversation(&self,task:&str,call:&str,new:bool,args:&Value)->Result<Value,String>{
        let key=crate::conversation_transfer::sha256(format!("{task}/{call}").as_bytes());
        let receipt_path=self.0.root.join("dispatch").join(format!("{key}.json"));
        let mut receipt=if receipt_path.exists(){super::state::load::<Value>(&receipt_path)?}else{
            let workspace=self.target_workspace(args["workspace_id"].as_str().ok_or("workspace_id is required")?)?;
            let conversation=if new{format!("conv_asta_dispatch_{}",uuid::Uuid::new_v4().simple())}else{args["conversation_id"].as_str().ok_or("conversation_id is required")?.into()};
            let mut payload=json!({"message":args["message"].as_str().filter(|s|!s.trim().is_empty()).ok_or("message is required")?,"message_source":"asta_dispatch"});
            payload["asta_sender"] = json!(self.state()?.settings.name);
            let mut images=Vec::new();let mut files=Vec::new();
            for item in args["attachments"].as_array().into_iter().flatten(){
                let raw=item["path"].as_str().ok_or("Attachment path is required")?;
                let(root,path)=self.authorized_file(task,raw,false)?;
                let reader=self.file_reader(&root)?;
                let bytes=reader.read_bytes(&path)?;
                let hash=crate::conversation_transfer::sha256(&bytes);
                let (filename,mime)=match item["type"].as_str(){
                    Some("image")=>{
                        let format=image::guess_format(&bytes).map_err(|_|"Image attachment format is invalid")?;
                        let extension=format.extensions_str().first().copied().ok_or("Unsupported image")?;
                        (format!("asta-{hash}.{extension}"),Some(format.to_mime_type()))
                    }
                    Some("file")=>{
                        let name=std::path::Path::new(&path).file_name().and_then(|name|name.to_str()).ok_or("Invalid attachment filename")?;
                        (format!("asta-{hash}-{name}"),None)
                    }
                    _=>return Err("Dispatch attachments must be images or files".into()),
                };
                let target=crate::knowledge::storage::open_canonical_dir(&workspace.path).map_err(|e|e.to_string())?;
                let astrion=crate::knowledge::storage::ensure_dir(&target,".astrion").map_err(|e|e.to_string())?;
                let uploads=crate::knowledge::storage::ensure_dir(&astrion,"user_upload").map_err(|e|e.to_string())?;
                let present=uploads.metadata(&filename).is_ok();
                crate::knowledge::storage::publish(&uploads,&filename,&bytes,present).map_err(|e|e.to_string())?;
                let destination=format!(".astrion/user_upload/{filename}");
                if let Some(mime)=mime{images.push(json!({"path":destination,"mime_type":mime}));}else{files.push(destination);}
            }
            if !images.is_empty(){payload["images"]=json!(images);}
            if !files.is_empty(){payload["files"]=json!(files);}
            let value=json!({"id":key,"source_task":task,"source_call":call,"workspace_id":workspace.id,"conversation_id":conversation,"new":new,
                "message_id":format!("dispatch-{key}"),"payload":payload,"args":args,"status":"preparing","created_at":super::super::now()});
            super::state::save(&receipt_path,&value)?;value
        };
        if receipt["args"]!=*args{return Err("Dispatch identity was reused with different arguments".into());}
        if receipt["task_id"].is_string()||receipt["status"]=="reported" {return Ok(json!({"success":true,"accepted":true,"duplicate":true}));}
        let workspace=self.target_workspace(receipt["workspace_id"].as_str().ok_or("Missing dispatch workspace")?)?;
        let conversation=receipt["conversation_id"].as_str().ok_or("Missing dispatch conversation")?.to_owned();
        let message_id=receipt["message_id"].as_str().ok_or("Missing dispatch message")?.to_owned();
        let (exists,active,metadata)={
            let store=self.0.runtime.store().map_err(|e|e.message)?;
            let exists=store.has_conversation(&workspace.id,&conversation).map_err(|e|e.message)?;
            let metadata=if exists{store.header(&workspace.id,&conversation).map_err(|e|e.message)?.0["metadata"].clone()}else{Value::Null};
            if receipt["new"]!=true&&!exists{return Err("Target conversation is unavailable".into());}
            let active=store.tasks.values().find(|task|task.workspace_id==workspace.id&&task.conversation_id==conversation&&task.status==Status::Running).map(|task|task.start.id.clone());
            (exists,active,metadata)
        };
        let mut payload=receipt["payload"].clone();
        if let Some(active)=active {
            payload["conversation_id"]=json!(conversation);
            self.0.runtime.enqueue_guidance(&workspace,&active,&payload,Some((&message_id,Some("asta_dispatch"))),None).map_err(|e|e.message)?;
            receipt["task_id"]=json!(active);receipt["status"]=json!("accepted");
        } else {
            let catalog=self.0.catalog.load();
            let creation=if !exists {
                let settings=crate::web_status::new_agent_defaults(self.0.catalog.host_data_dir(),&catalog);
                let preferences=self.0.runtime.personalization.as_ref().ok_or("Creation preferences are unavailable")?.agent_creation_preferences().map_err(|e|e.to_string())?;
                let policy=crate::web_status::admin_policy(self.0.catalog.host_data_dir(),&catalog).map_err(|e|e.to_string())?;
                Some(super::super::agent_creation_metadata(&settings,preferences,&catalog,&policy).map_err(|e|e.message)?)
            } else {None};
            let selected=creation.clone().map(Value::Object).unwrap_or(metadata);
            let model=super::super::sub_agent_execution::notice_model(&selected,&self.0.catalog,None).map_err(|e|e.message)?;
            for field in ["model_key","run_mode","thinking_mode","reasoning_effort","chatgpt_fast_mode"]{if let Some(value)=selected.get(field){payload[field]=value.clone();}}
            if exists{payload["conversation_id"]=json!(conversation);}
            let principal=crate::approval::ApprovalPrincipal::new("host",&workspace.id).map_err(|e|e.to_string())?;
            let approval=super::super::resolve_task_approval_settings(principal,&self.0.catalog).map_err(|e|e.message)?;
            let admitted={
                let mut store=self.0.runtime.store().map_err(|e|e.message)?;
                if exists&&store.has_user_message_id(&workspace.id,&conversation,&message_id).map_err(|e|e.message)?{
                    receipt["status"]=json!("interrupted");
                    super::state::save(&receipt_path,&receipt)?;
                    return Ok(json!({"success":true,"accepted":true,"duplicate":true}));
                }
                let tools=store.workspace_tools.get(&workspace.id).ok_or("Target workspace tools are unavailable")?.clone();
                self.0.runtime.admit_goal_task(&mut store,&workspace.id,&payload,&model,TaskAdmission{
                    first_submission:None,exclusive_workspace:false,title:None,metadata:creation.map(Value::Object),
                    new_conversation_id:(!exists).then(||conversation.clone()),
                    user_message_metadata:Some(json!({
                        "message_id":message_id,
                        "message_source":"asta_dispatch",
                        "source":"asta_dispatch",
                        "is_auto_generated":true,
                        "asta_dispatch":true,
                        "asta_sender":payload["asta_sender"],
                        "starts_work":true,
                    })),
                    tools:Arc::new(tools),
                },Some(approval),Origin::Automatic).map_err(|e|e.message)?
            };
            receipt["task_id"]=json!(admitted.task_id);receipt["status"]=json!("accepted");
            // Save before spawning; the original Runtime owns the actual task.
            super::state::save(&receipt_path,&receipt)?;
            self.0.runtime.spawn_admitted(admitted,model);
        }
        super::state::save(&receipt_path,&receipt)?;
        if let Some(task)=receipt["task_id"].as_str(){let mut state=self.state()?;if !state.delegated_tasks.iter().any(|id|id==task){state.delegated_tasks.push(task.into());self.persist(&state)?;}}
        Ok(json!({"success":true,"accepted":true}))
    }
    pub(super) fn poll_delegated(&self)->Result<(),String>{
        let directory=self.0.root.join("dispatch");if !directory.is_dir(){return Ok(());}
        for entry in std::fs::read_dir(directory).map_err(|e|e.to_string())?{
            let path=entry.map_err(|e|e.to_string())?.path();if path.extension()!=Some(std::ffi::OsStr::new("json")){continue;}
            if let Err(error)=self.poll_receipt(&path){eprintln!("Asta dispatch {}: {error}",path.display());}
        }
        Ok(())
    }
    fn poll_receipt(&self,path:&std::path::Path)->Result<(),String>{
        let mut receipt:Value=super::state::load(path)?;
        if receipt["status"]=="reported"{return Ok(());}
        if receipt["status"]=="preparing" && !receipt["report"].is_object() {
            if let (Some(task),Some(call))=(receipt["source_task"].as_str(),receipt["source_call"].as_str()) {
                self.dispatch_conversation(task,call,receipt["new"]==true,&receipt["args"])?;
                receipt=super::state::load(path)?;
            }
        }
        let workspace=receipt["workspace_id"].as_str().ok_or("Missing receipt workspace")?;
        let conversation=receipt["conversation_id"].as_str().ok_or("Missing receipt conversation")?;
        let task_id=receipt["task_id"].as_str().unwrap_or_default().to_owned();
        let report=if receipt["report"].is_object(){receipt["report"].clone()}else{
            let store=self.0.runtime.store().map_err(|e|e.message)?;
            let task=store.tasks.get(&task_id).filter(|task|task.workspace_id==workspace&&task.conversation_id==conversation);
            if task.is_some_and(|task|task.status==Status::Running){return Ok(());}
            let consumed=receipt["message_id"].as_str().is_some_and(|id|store.has_user_message_id(workspace,conversation,id).unwrap_or(false));
            json!({"workspace_id":workspace,"conversation_id":conversation,"task_id":task_id,
                "status":task.map(|task|json!(task.status)).unwrap_or(json!("interrupted")),
                "error":task.and_then(|task|task.error.clone()).or_else(||task.is_none().then(||"No terminal task receipt survived the Host restart".to_owned())),
                "instruction_consumed":consumed,"final_text":task.filter(|task|task.status==Status::Succeeded&&consumed).and_then(|task|task.final_text.as_deref()).unwrap_or_default()})
        };
        let id=format!("dispatch-result-{}",receipt["id"].as_str().ok_or("Missing receipt identity")?);
        self.queue(&json!({"id":id,"source":"workspace_task","created_at":super::super::now(),
            "content":format!("<astrion_event source=\"workspace_task\">\n{}\n</astrion_event>",report)}))?;
        receipt["status"]=json!("reported");receipt["report"]=report;super::state::save(path,&receipt)?;
        let mut state=self.state()?;state.delegated_tasks.retain(|id|id!=&task_id);state.last_activity=super::super::now();self.persist(&state)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../../test/2026-12-09_Asta/dispatch.rs"]
mod tests;
