//! Asta delegates into a chosen registered workspace while retaining one parent.
use serde_json::{Value,json};
use crate::sub_agents::{Create,Parent,ParentAccess,protocol};
use super::{Asta,ModelConfig};

impl Asta {
    pub(super) fn child_parent(&self)->Result<Parent,String>{
        let state=self.state()?.clone();
        Ok(Parent{workspace_id:state.workspace_id,conversation_id:state.conversation_id,root:self.workspace()?.path})
    }
    pub(super) fn child_tool(&self,task:&str,model:&ModelConfig,name:&str,args:&Value)->Result<Value,String>{
        let children=self.0.runtime.sub_agents.as_ref().ok_or("Child runtime is unavailable")?;
        let parent=self.child_parent()?;
        {
            let store=self.0.runtime.store().map_err(|e|e.message)?;
            if !store.tasks.get(task).is_some_and(|task|task.asta&&task.status==super::Status::Running&&!task.cancel_requested){return Err("Asta task is no longer active".into());}
        }
        match name {
            protocol::CREATE=>{
                if !matches!(args["access_level"].as_str(),Some("workspace_readonly"|"workspace_write")){return Err("Asta children require workspace_readonly or workspace_write".into());}
                if !args["browser_enabled"].is_boolean(){return Err("browser_enabled must be boolean".into());}
                let target=self.target_workspace(args["workspace_id"].as_str().ok_or("workspace_id is required")?)?;
                let target=Parent{workspace_id:target.id,root:target.path,conversation_id:parent.conversation_id};
                let settings=self.state()?.settings.clone();
                let level = protocol::text(args, "intelligence")?;
                if level != "same" {
                    settings.child_model_key(level)?;
                }
                let metadata=json!({"asta":true,"git_worktree_enabled":false,
                    "sub_agent_model_low":settings.sub_agent_model_low,"sub_agent_model_medium":settings.sub_agent_model_medium,"sub_agent_model_high":settings.sub_agent_model_high});
                children.create(&target,Create{model,access:ParentAccess{limited:false,direct:false,unrestricted:true},
                    owner:"host",remote:None,execution_root:None,reasoning_effort:None,metadata:&metadata,
                    authorize_worktree:&|_,_|Err("Asta children use their fixed selected workspace".into()),args})
            }
            protocol::SEND=>children.send(&parent,args),
            protocol::STATUS=>children.status(&parent,args),
            protocol::STOP=>children.stop_named(&parent,args,false),
            protocol::TERMINATE=>children.stop_named(&parent,args,true),
            protocol::ANSWER=>children.answer(&parent,None,args),
            _=>Err("Unknown child tool".into()),
        }
    }
    pub(super) fn poll_children(&self)->Result<(),String>{
        let Some(children)=&self.0.runtime.sub_agents else{return Ok(());};
        let parent=self.child_parent()?;
        if !self.0.runtime.store().map_err(|e|e.message)?.has_conversation(&parent.workspace_id,&parent.conversation_id).map_err(|e|e.message)?{return Ok(());}
        // Activation resumes durable queued work; idle instances remain idle.
        children.activate(&self.workspace()?,&parent.conversation_id).map_err(|e|e.to_string())?;
        let notices=children.pending_notices(&parent)?;
        for text in &notices {
            let metadata=protocol::notice_metadata(text,"");
            let id=metadata["message_id"].as_str().ok_or("Child notice has no identity")?;
            self.queue(&json!({"id":id,"source":"sub_agent","created_at":super::super::now(),"content":text}))?;
        }
        children.ack_notices(&parent,&notices)
    }
}

impl super::Runtime {
    pub(crate) fn assistant_browser_identity(&self,conversation:&str)->Result<(super::super::native_browser::DesktopBrowser,Value,u64),String>{
        let service=self.asta_service().ok_or("Asta service is unavailable")?;
        let state=service.state()?.clone();
        if !state.settings.enabled||state.conversation_id!=conversation{return Err("Assistant browser owner is unavailable".into());}
        let bridge=self.desktop_browser_bridge().ok_or("Desktop browser is unavailable")?;
        let store=self.store().map_err(|e|e.message)?;
        let (header,_)=store.header(&state.workspace_id,conversation).map_err(|e|e.message)?;
        if header["metadata"]["browser_tools_enabled"] != true || header["metadata"]["pending_browser_tools"] == "off" {
            return Err("当前对话的浏览器工具已关闭。".into());
        }
        Ok((bridge,json!({"username":"host","workspace_id":state.workspace_id,"conversation_id":conversation}),header["metadata"]["browser_snapshot_epoch"].as_u64().unwrap_or(0)))
    }
}
