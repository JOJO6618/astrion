//! Personal schedule occurrences use durable inbox/child receipts, never fake Runtime tasks.
use serde_json::{Value,json};
use crate::{schedules::{Admission,Observation,RunState,ScheduleInvocation},sub_agents::{Create,Parent,ParentAccess}};
use super::{Asta,Runtime,Status};

fn plan_child_name(request:&ScheduleInvocation)->String {
    format!("plan-{}",&crate::conversation_transfer::sha256(format!("{}/{}",request.schedule_id,request.run_id).as_bytes())[..24])
}

impl Asta {
    pub(super) fn schedule_tool(&self,task:&str,name:&str,args:&Value)->Result<Value,String>{
        let service=self.schedule_service()?;
        if name=="query_schedules"{return super::super::schedule_tools::query(&service,args);}
        if name=="submit_schedule"{
            let path=args["file_path"].as_str().ok_or("file_path is required")?;
            let(root,path)=self.authorized_file(task,path,false)?;
            let bytes=self.file_reader(&root)?.read_bytes(&path)?;
            let text=std::str::from_utf8(&bytes).map_err(|_|"Plan must be UTF-8")?;
            let mut definition=crate::schedules::parse_definition(text).map_err(|e|e.to_string())?;
            if args["for_asta"]==true {
                if definition.get("executor").is_none(){definition["executor"]=json!("sub_agent");}
            }else{
                if definition.get("executor").is_some(){return Err("Personal schedules require for_asta=true".into());}
                if !definition["target"]["workspace_id"].is_string(){return Err("Workspace plans require target.workspace_id".into());}
            }
            let workspace=definition["target"]["workspace_id"].clone();
            let conversation=self.state()?.conversation_id.clone();
            let plan=service.submit_asta(&definition,&workspace,args["overwrite"]==true,&conversation,&path).map_err(|e|e.to_string())?;
            return Ok(json!({"success":true,"plan":plan}));
        }
        let id=args["schedule_id"].as_str().ok_or("schedule_id is required")?;
        let action=args["action"].as_str().ok_or("action is required")?;
        let result=service.manage(id,action,args["revision"].as_i64(),args["run_id"].as_str(),args["request_id"].as_str()).map_err(|e|e.to_string())?;
        Ok(json!({"success":true,"result":result}))
    }
    fn plan_run_path(&self,run:&str)->Result<std::path::PathBuf,String>{
        if !super::valid_id(run){return Err("Invalid schedule run identity".into());}
        Ok(self.0.root.join("plans/runs").join(format!("{run}.json")))
    }
    pub(super) fn link_schedule_task(&self,item:&Value,task:&str,owned:bool)->Result<(),String>{
        if item["source"]!="schedule"{return Ok(());}
        let run=item["run_id"].as_str().ok_or("Schedule delivery has no run identity")?;
        let path=self.plan_run_path(run)?;let mut receipt:Value=super::state::load(&path)?;
        receipt["runtime_task_id"]=json!(task);receipt["owns_task"]=json!(owned);super::state::save(&path,&receipt)
    }
    pub(super) fn reconcile_schedule_delivery(&self,item:&Value,marker:&Value)->Result<(),String>{
        if item["source"]!="schedule" {return Ok(());}
        let path=self.plan_run_path(item["run_id"].as_str().ok_or("Missing schedule run identity")?)?;
        let mut receipt:Value=super::state::load(&path)?;
        if receipt["runtime_task_id"].is_string(){return Ok(());}
        if marker["message_id"]==item["id"] && marker["task_id"].is_string(){
            receipt["runtime_task_id"]=marker["task_id"].clone();receipt["owns_task"]=json!(true);
        }else{
            receipt["reason"]=json!("Consumed plan delivery has no recoverable task identity");
        }
        super::state::save(&path,&receipt)
    }
    fn validate_plan(&self, definition: &Value, require_child_model: bool) -> Result<(), String> {
        match definition["executor"].as_str(){
            Some("asta")=>{self.model_for(&self.state()?.settings)?;}
            Some("sub_agent")=>{
                let child=&definition["sub_agent"];
                self.target_workspace(child["workspace_id"].as_str().ok_or("Missing child workspace")?)?;
                if !matches!(child["access_level"].as_str(),Some("workspace_readonly"|"workspace_write"))||!child["browser_enabled"].is_boolean(){return Err("Invalid schedule child scope".into());}
                if require_child_model {
                    let key = self.state()?.settings.child_model_key("low")?.to_owned();
                    crate::dream::worker::select_model(&self.0.catalog, &key, "low")?;
                }
            }
            _=>return Err("Unknown personal schedule executor".into()),
        }
        Ok(())
    }
    fn start_plan(&self,request:&ScheduleInvocation)->Result<Admission,String>{
        let _dispatch=self.0.dispatch.lock().map_err(|e|e.to_string())?;
        self.require_no_reset()?;
        if !self.state()?.settings.enabled{return Err("Asta is disabled; schedule occurrence remains pending".into());}
        self.validate_plan(&request.definition, true)?;
        self.ensure_workspace()?;
        let path=self.plan_run_path(&request.run_id)?;
        let saved=self.state()?.clone();
        let existing=if path.is_file(){Some(super::state::load::<Value>(&path)?)}else{None};
        if existing.as_ref().is_some_and(|row|matches!(row["state"].as_str(),Some("running"|"stopped"|"interrupted"))){return Ok(Admission{task_id:request.run_id.clone(),conversation_id:existing.as_ref().and_then(|row|row["conversation_id"].as_str()).unwrap_or(&saved.conversation_id).into()});}
        let mut receipt=existing.unwrap_or_else(||json!({"run_id":request.run_id,"schedule_id":request.schedule_id,"definition":request.definition,"state":"starting","created_at":super::super::now()}));
        receipt["workspace_id"]=json!(saved.workspace_id);receipt["conversation_id"]=json!(saved.conversation_id);
        if request.definition["executor"]=="asta"{
            receipt["message_id"]=json!(format!("schedule-{}",request.run_id));
            super::state::save(&path,&receipt)?;
            let id=format!("schedule-{}",request.run_id);
            let notification = crate::schedules::asta_completion_notification_instruction(&request.definition);
            self.queue(&json!({"id":id,"source":"schedule","run_id":request.run_id,"created_at":receipt["created_at"],
                "content":format!("<astrion_event source=\"schedule\" schedule_id=\"{}\" run_id=\"{}\">\n{notification}{}\n</astrion_event>",request.schedule_id,request.run_id,request.definition["message"].as_str().unwrap_or_default())}))?;
            receipt["message_id"]=json!(id);
        }else{
            let child=&request.definition["sub_agent"];
            let workspace=self.target_workspace(child["workspace_id"].as_str().ok_or("Missing schedule workspace")?)?;
            let parent=Parent{workspace_id:workspace.id,root:workspace.path,conversation_id:saved.conversation_id.clone()};
            let children=self.0.runtime.sub_agents.as_ref().ok_or("Child runtime unavailable")?;
            let existing = children.plan_child(&parent, &request.schedule_id, &request.run_id, child)?;
            let name = existing.clone().unwrap_or_else(|| plan_child_name(request));
            receipt["child_name"] = json!(name);
            super::state::save(&path, &receipt)?;
            let metadata=json!({"asta":true,"git_worktree_enabled":false,"sub_agent_model_low":saved.settings.sub_agent_model_low,
                "asta_schedule":{"schedule_id":request.schedule_id,"run_id":request.run_id,"message":request.definition["message"],"notify_on_completion":request.definition["notify_on_completion"]==true}});
            if existing.is_some() {
                children.send_schedule(&parent,&json!({"name":name,"message":request.definition["message"]}),&metadata["asta_schedule"])?;
            }else{
                let key = saved.settings.child_model_key("low")?;
                let model = crate::dream::worker::select_model(&self.0.catalog, key, "low")?;
                children.create(&parent,Create{model:&model,access:ParentAccess{limited:false,direct:false,unrestricted:true},owner:"host",remote:None,execution_root:None,reasoning_effort:None,metadata:&metadata,
                    authorize_worktree:&|_,_|Err("Personal plan uses its selected workspace".into()),
                    args:&json!({"name":name,"summary":request.definition["name"],"task":request.definition["message"],"intelligence":"same","access_level":child["access_level"],"browser_enabled":child["browser_enabled"]})})?;
            }
            let current=children.status(&parent,&json!({"names":[name]}))?;
            receipt["child_name"]=json!(name);receipt["child_round"]=current["results"][0]["round_id"].clone();
        }
        receipt["state"]=json!("running");super::state::save(&path,&receipt)?;
        Ok(Admission{task_id:request.run_id.clone(),conversation_id:saved.conversation_id})
    }
    fn observe_plan(&self,request:&ScheduleInvocation)->Result<Observation,String>{
        let path=self.plan_run_path(&request.run_id)?;
        let receipt:Value=match super::state::load(&path){
            Ok(value)=>value,
            Err(error)=>{self.abandon_plan(request)?;return Ok(Observation{state:RunState::Interrupted,task_id:None,reason:Some(format!("Plan receipt unavailable: {error}")),summary:None});}
        };
        let mut summary=None;let mut reason=None;
        let state=if receipt["state"]=="interrupted"{reason=Some(receipt["reason"].as_str().unwrap_or("process_restarted").into());RunState::Interrupted}else if receipt["state"]=="stopped"{RunState::Stopped}else if let Some(name)=receipt["child_name"].as_str(){
            let children=self.0.runtime.sub_agents.as_ref().ok_or("Child runtime unavailable")?;
            let child = children.plan_status(&self.child_parent()?, name)?;
            if child["schedule_run_id"]!=request.run_id{RunState::Interrupted}else if child["status"]=="running"{RunState::Running}else if child["pending_work"]==true{RunState::Waiting}else{
                match child["end_reason"].as_str(){
                    Some("completed")=>{summary=child["final_result"].as_str().map(str::to_owned);RunState::Success}
                    Some("stopped")=>RunState::Stopped,
                    Some("error"|"timeout")=>{reason=child["final_result"].as_str().map(str::to_owned);RunState::Failed}
                    _=>RunState::Interrupted,
                }
            }
        }else if self.plan_conversation_missing(&receipt)?{self.abandon_plan(request)?;reason=Some("Asta conversation is unavailable".into());RunState::Interrupted}
        else if !self.plan_message_consumed(&receipt)?{RunState::Waiting}else if let Some(task)=receipt["runtime_task_id"].as_str(){
            let store=self.0.runtime.store().map_err(|e|e.message)?;
            if let Some(task)=store.tasks.get(task){match task.status{Status::Running=>RunState::Running,Status::Succeeded=>{summary=task.final_text.clone();RunState::Success},Status::Failed=>{reason=task.error.clone();RunState::Failed},Status::Stopped=>RunState::Stopped}}else{RunState::Interrupted}
        }else{self.abandon_plan(request)?;reason=Some(receipt["reason"].as_str().unwrap_or("Plan task identity is unavailable").into());RunState::Interrupted};
        Ok(Observation{state,task_id:None,reason,summary})
    }
    fn plan_message_consumed(&self,receipt:&Value)->Result<bool,String>{
        let Some(id)=receipt["message_id"].as_str()else{return Ok(false);};
        let(workspace,conversation)=self.plan_identity(receipt)?;let store=self.0.runtime.store().map_err(|e|e.message)?;
        if !store.has_conversation(&workspace,&conversation).map_err(|e|e.message)?{return Ok(false);}
        store.has_user_message_id(&workspace,&conversation,id).map_err(|e|e.message)
    }
    fn plan_identity(&self,receipt:&Value)->Result<(String,String),String>{
        let saved=self.state()?.clone();
        Ok((receipt["workspace_id"].as_str().unwrap_or(&saved.workspace_id).into(),
            receipt["conversation_id"].as_str().unwrap_or(&saved.conversation_id).into()))
    }
    fn plan_conversation_missing(&self,receipt:&Value)->Result<bool,String>{
        if receipt["runtime_task_id"].is_null(){return Ok(false);}
        let(workspace,conversation)=self.plan_identity(receipt)?;
        Ok(!self.0.runtime.store().map_err(|e|e.message)?.has_conversation(&workspace,&conversation).map_err(|e|e.message)?)
    }
    #[cfg(test)]
    fn cancel_plan(&self,request:&ScheduleInvocation)->Result<(),String>{self.finish_plan(request,false,None)}
    fn abandon_plan(&self,request:&ScheduleInvocation)->Result<(),String>{self.finish_plan(request,true,None)}
    fn finish_plan(&self,request:&ScheduleInvocation,restarted:bool,expected:Option<&str>)->Result<(),String>{
        let _dispatch=self.0.dispatch.lock().map_err(|e|e.to_string())?;
        let current=self.state()?.clone();
        if self.reset_pending() || expected.is_some_and(|id|id!=current.conversation_id) {return Ok(());}
        let path=self.plan_run_path(&request.run_id)?;
        let mut receipt:Value=super::state::load(&path).unwrap_or_else(|_|json!({"run_id":request.run_id,"schedule_id":request.schedule_id,"definition":request.definition}));
        if matches!(receipt["state"].as_str(),Some("stopped"|"interrupted")){return Ok(());}
        let(workspace,conversation)=self.plan_identity(&receipt)?;
        receipt["workspace_id"]=json!(workspace);receipt["conversation_id"]=json!(conversation);
        if request.definition["executor"]=="sub_agent"{
            let name=receipt["child_name"].as_str().map(str::to_owned).unwrap_or_else(||plan_child_name(request));
            let children=self.0.runtime.sub_agents.as_ref().ok_or("Child runtime unavailable")?;
            let mut parent=self.child_parent()?;parent.conversation_id=conversation.clone();
            children.cancel_schedule(&parent,&name,&request.run_id)?;
        }else{
            let id=receipt["message_id"].as_str().map(str::to_owned).unwrap_or_else(||format!("schedule-{}",request.run_id));
            receipt["message_id"]=json!(id);
            {let mut state=self.state()?;state.canceled.insert(id.clone());self.persist(&state)?;}
            let mut store=self.0.runtime.store().map_err(|e|e.message)?;
            if store.has_conversation(&workspace,&conversation).map_err(|e|e.message)?{
                let(header,_)=store.header(&workspace,&conversation).map_err(|e|e.message)?;
                let marker=&header["metadata"]["asta_active_task"];
                // Admission and its message are one transaction, even if linking
                // the occurrence receipt was interrupted immediately afterwards.
                if receipt["runtime_task_id"].is_null()&&marker["message_id"]==id {
                    receipt["runtime_task_id"]=marker["task_id"].clone();receipt["owns_task"]=json!(true);
                }
                let mut removed=0usize;
                store.update_agent_metadata(&workspace,&conversation,|metadata|{
                    for key in ["pending","guidance"]{if let Some(rows)=metadata[super::super::guidance::QUEUE][key].as_array_mut(){let before=rows.len();rows.retain(|row|row["id"]!=id);if key=="guidance"{removed=before-rows.len();}}}
                    if receipt["owns_task"]==true&&metadata["asta_active_task"]["task_id"]==receipt["runtime_task_id"] {metadata["asta_active_task"]=Value::Null;}
                }).map_err(|e|e.message)?;
                if let Some(task)=receipt["runtime_task_id"].as_str().and_then(|id|store.tasks.get_mut(id)){
                    task.guidance_count=task.guidance_count.saturating_sub(removed);
                    for key in ["messages","guidance"]{if let Some(rows)=task.runtime_queue[key].as_array_mut(){rows.retain(|row|row["id"]!=id);}}
                }
            }
            let running=receipt["runtime_task_id"].as_str().filter(|id|store.tasks.get(*id).is_some_and(|task|task.status==Status::Running)).map(str::to_owned);
            drop(store);
            if receipt["owns_task"]==true {
                if let Some(task)=running{self.0.runtime.cancel_task(&workspace,&task).map_err(|e|e.message)?;}
            }else if self.plan_message_consumed(&receipt)? {
                // The inbox survives both an idle parent and a restart before
                // guidance linking. Busy parents consume this through the usual boundary.
                self.queue(&json!({"id":format!("cancel-{}",request.run_id),"source":"schedule_cancel","created_at":super::super::now(),
                    "content":format!("<astrion_event source=\"schedule_cancel\" run_id=\"{}\">用户停止了这一次计划执行。停止该计划尚未执行的工作，继续当前真人任务。</astrion_event>",request.run_id)}))?;
            }
        }
        receipt["state"]=json!(if restarted{"interrupted"}else{"stopped"});super::state::save(&path,&receipt)
    }

}
impl Runtime {
    pub(crate) fn validate_asta_schedule(&self, definition: &Value) -> Result<(), String> {
        self.asta_service().ok_or("Asta service unavailable")?
            .validate_plan(definition, definition["enabled"] == true)
    }
    pub(crate) fn check_asta_schedule_dispatch(&self, definition: &Value) -> Result<(), String> {
        self.asta_service().ok_or("Asta service unavailable")?.validate_plan(definition, true)
    }
    pub(crate) fn start_asta_schedule(&self,request:&ScheduleInvocation)->Result<Admission,crate::schedules::StartError>{
        use crate::schedules::{StartError,ScheduleError};
        let service=self.asta_service().ok_or_else(||StartError::Deferred(ScheduleError::unavailable("Asta service unavailable")))?;
        let path=service.plan_run_path(&request.run_id).map_err(|e|StartError::Failed(ScheduleError::invalid(e)))?;
        if path.is_file(){
            let receipt=super::state::load::<Value>(&path).map_err(|e|StartError::Failed(ScheduleError::invalid(format!("Plan receipt unavailable: {e}"))))?;
            if !receipt.is_object(){return Err(StartError::Failed(ScheduleError::invalid("Invalid plan receipt")));}
        }
        service.start_plan(request).map_err(|e| match e.as_str() {
            crate::sub_agents::PLAN_CHILD_BUSY => StartError::Busy(e),
            _ => StartError::Deferred(ScheduleError::unavailable(e)),
        })
    }
    pub(crate) fn observe_asta_schedule(&self,request:&ScheduleInvocation,_admission:&Admission)->Result<Observation,String>{self.asta_service().ok_or("Asta service unavailable")?.observe_plan(request)}
    pub(crate) fn cancel_asta_schedule(&self,request:&ScheduleInvocation,admission:&Admission)->Result<(),String>{self.asta_service().ok_or("Asta service unavailable")?.finish_plan(request,false,Some(&admission.conversation_id))}
    pub(crate) fn recover_asta_schedule(&self,request:&ScheduleInvocation)->Result<(),String>{self.asta_service().ok_or("Asta service unavailable")?.abandon_plan(request)}
}

#[cfg(test)]
#[path = "../../../../test/2026-12-09_Asta/schedules.rs"]
mod tests;
