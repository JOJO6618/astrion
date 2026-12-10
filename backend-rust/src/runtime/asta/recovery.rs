//! Durable Asta turns resume after process loss without replaying human input.
use serde_json::{Value,json};
use super::{Asta,State,Status};

impl Asta {
    pub(super) fn recover_main(&self,saved:&State)->Result<(),String>{
        let marker={
            let store=self.0.runtime.store().map_err(|e|e.message)?;
            if !store.has_conversation(&saved.workspace_id,&saved.conversation_id).map_err(|e|e.message)?{return Ok(());}
            let(header,_)=store.header(&saved.workspace_id,&saved.conversation_id).map_err(|e|e.message)?;
            let marker=header["metadata"]["asta_active_task"].clone();
            if marker["task_id"].as_str().is_none_or(|id|store.tasks.contains_key(id)){return Ok(());}
            marker
        };
        let task=marker["task_id"].as_str().ok_or("Invalid Asta recovery identity")?;
        self.queue(&json!({"id":format!("resume-{task}"),"source":"recovery","created_at":marker["created_at"],
            "content":"<astrion_event source=\"recovery\">宿主进程在本轮工作完成前中断。保留原对话、真人输入和已提交工具结果，继续处理尚未完成的请求。缺失工具结果表示执行状态未知，先核实已发生的操作，再决定是否重做；不要把本通知当作新的真人指令。</astrion_event>"}))
    }
    pub(in crate::runtime) fn task_finished(&self,store:&super::super::Store,id:&str)->Result<(),String>{
        let Some(task)=store.tasks.get(id)else{return Ok(());};
        if task.asta {
            self.0.timeline.close_streams(Some(id))?;
            let mut saved=self.state()?;
            saved.error=task.error.clone();saved.last_activity=super::super::now();self.persist(&saved)?;
        }
        let directory=self.0.root.join("dispatch");
        if !directory.is_dir(){return Ok(());}
        for entry in std::fs::read_dir(directory).map_err(|e|e.to_string())?{
            let path=entry.map_err(|e|e.to_string())?.path();
            if path.extension()!=Some(std::ffi::OsStr::new("json")){continue;}
            let mut receipt:Value=match super::state::load(&path){Ok(value)=>value,Err(error)=>{eprintln!("Asta dispatch {}: {error}",path.display());continue;}};
            if receipt["status"]=="reported"||receipt["workspace_id"]!=task.workspace_id||receipt["conversation_id"]!=task.conversation_id{continue;}
            if receipt["task_id"].as_str().is_some_and(|expected|expected!=id){continue;}
            let consumed=receipt["message_id"].as_str().is_some_and(|message|store.has_user_message_id(&task.workspace_id,&task.conversation_id,message).unwrap_or(false));
            if receipt["task_id"].is_null()&&!consumed{continue;}
            receipt["task_id"]=json!(id);
            receipt["report"]=json!({"workspace_id":task.workspace_id,"conversation_id":task.conversation_id,"task_id":id,"status":task.status,
                "error":task.error,"instruction_consumed":consumed,"final_text":if task.status==Status::Succeeded&&consumed{task.final_text.as_deref().unwrap_or_default()}else{""}});
            super::state::save(&path,&receipt)?;
        }
        self.0.wake.notify_one();
        Ok(())
    }
}
