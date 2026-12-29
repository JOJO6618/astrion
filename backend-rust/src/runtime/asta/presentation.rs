//! Resolve visible cards and attachments against their current trusted objects.
use serde_json::{Value,json};
use super::Asta;

impl Asta {
    pub(super) fn enable_plan_card(&self,id:&str,revision:i64)->crate::schedules::Result<Value>{
        use crate::schedules::ScheduleError;
        let _cards=self.0.card_writes.lock().map_err(|error| ScheduleError::new(500,error.to_string()))?;
        self.require_no_reset().map_err(ScheduleError::unavailable)?;
        let row=self.0.timeline.get(id).map_err(|error|ScheduleError::new(500,error))?
            .filter(|row|row["status"]=="sent"&&row["card"]["type"]=="schedule").ok_or_else(||ScheduleError::invalid("Plan card is unavailable"))?;
        let service=self.schedule_service().map_err(ScheduleError::unavailable)?;
        let plan=row["card"]["schedule_id"].as_str().ok_or_else(||ScheduleError::invalid("Missing plan"))?;
        let current=service.detail(plan)?;
        if current["definition"]["revision"].as_i64()!=Some(revision){return Err(ScheduleError::new(409,"计划已更新，请核对当前内容后再启用"));}
        if current["definition"]["enabled"]==true{return Ok(current);}
        service.manage(plan,"enable",Some(revision),None,None)
    }

    pub(super) fn validate_incoming(&self,payload:&Value)->Result<(),String>{
        let data=self.0.catalog.host_data_dir();
        let uploads = std::cell::OnceCell::new();
        for (kind,key,limit) in [("image","images",50*1024*1024),("video","videos",100*1024*1024)] {
            if payload[key].is_null(){continue;}
            for item in payload[key].as_array().ok_or("Media must be an array")? {
                let id=item["media_id"].as_str().ok_or("Uploaded media identity is required")?;
                let store = uploads.get_or_init(|| crate::legacy::media::BlobStore::open(data))
                    .as_ref().ok_or("Media storage is unavailable")?;
                let entry=store.entry(id).ok_or("Uploaded media does not exist")?;
                if entry["kind"]!=kind{return Err("Media kind does not match uploaded content".into());}
                let bytes=store.registered_bytes(id).ok_or("Uploaded media is unavailable")?;
                if bytes.is_empty()||bytes.len()>limit{return Err("Uploaded media exceeds its size limit".into());}
                if kind=="image"{image::guess_format(&bytes).map_err(|_|"Uploaded image format is invalid")?;}
            }
        }
        for key in ["files","host_files"] {
            if payload[key].is_null(){continue;}
            for item in payload[key].as_array().ok_or("Files must be an array")? {
                let path=item.as_str().ok_or("File path is required")?;
                let(root,path)=self.authorized_file("",path,false)?;
                self.file_reader(&root)?.verified_path(&path)?;
            }
        }
        Ok(())
    }
    pub(super) fn card_details(&self,id:&str)->Result<Value,String>{
        let row=self.0.timeline.get(id)?.filter(|row|row["status"]=="sent"&&row["type"]=="card").ok_or("Card is unavailable")?;
        let card=&row["card"];
        match card["type"].as_str(){
            Some("schedule")=>match self.schedule_service()?.detail(card["schedule_id"].as_str().ok_or("Missing plan identity")?){
                Ok(plan)=>Ok(json!({"success":true,"plan":plan})),
                Err(error) if error.status==404=>Ok(json!({"success":true,"deleted":true})),
                Err(error)=>Err(error.to_string()),
            },
            Some("conversation")=>{
                let workspace=self.target_workspace(card["workspace_id"].as_str().ok_or("Missing workspace")?)?;
                let store=self.0.runtime.store().map_err(|e|e.message)?;
                let document=store.read(&workspace.id,card["conversation_id"].as_str().ok_or("Missing conversation")?).map_err(|e|e.message)?;
                super::super::goals::verify_conversation_root(&workspace.path,document.raw()).map_err(|e|e.message)?;
                let task_status=store.tasks.values().filter(|task|task.workspace_id==workspace.id&&Some(task.conversation_id.as_str())==card["conversation_id"].as_str())
                    .max_by(|a,b|a.start.created_at.total_cmp(&b.start.created_at)).map(|task|task.status);
                Ok(json!({"success":true,"workspace":workspace.label,"title":document.raw()["title"],"task_status":task_status}))
            }
            _=>Ok(json!({"success":true})),
        }
    }
    fn attachment_path(&self, id: &str, index: usize) -> Result<String, String> {
        let row = self.0.timeline.get(id)?.ok_or("Message is unavailable")?;
        let path = if row["role"] == "user" {
            row["files"].get(index).and_then(Value::as_str)
        } else {
            if row["status"] != "sent" || row["type"] != "file" { return Err("File message is unavailable".into()); }
            row["attachments"].get(index).and_then(|file| file["path"].as_str())
        }.ok_or("Message attachment does not exist")?;
        Ok(path.to_owned())
    }

    pub(super) fn open_attachment(&self, id: &str, index: usize) -> Result<Value, String> {
        self.open_authorized_file(&self.attachment_path(id, index)?)
    }

    pub(super) fn download_attachment(&self, id: &str, index: usize) -> Result<(std::fs::File, String), String> {
        let path = self.attachment_path(id, index)?;
        let (root, path) = self.authorized_file("", &path, false)?;
        let file = self.file_reader(&root)?.open_registered_file(&path).map_err(|_| "Attachment unavailable")?;
        let name = std::path::Path::new(&path).file_name().ok_or("Invalid attachment")?.to_string_lossy().into_owned();
        Ok((file, name))
    }

    pub(super) fn open_authorized_file(&self, path: &str) -> Result<Value, String> {
        let (root, path) = self.authorized_file("", path, false)?;
        let path = self.file_reader(&root)?.verified_path(&path)?;
        crate::native_actions::open_verified_path(&path).map_err(|error| error.to_string())?;
        Ok(json!({"success":true}))
    }
    pub(super) fn retry_welcome(&self)->Result<Value,String>{
        let _dispatch=self.0.dispatch.lock().map_err(|e|e.to_string())?;
        self.require_no_reset()?;
        let saved=self.state()?.clone();
        if !saved.settings.enabled||saved.welcomed||saved.context_reset_at>0.0{return Err("Welcome retry is unavailable".into());}
        if self.active_task(&saved)?.is_some(){return Err("Asta is already running".into());}
        let id=format!("welcome-{}",saved.conversation_id);
        let mut item:Value=super::state::load(&self.0.root.join("inbox").join(format!("{id}.json")))?;
        if saved.consumed.contains(&id) {
            item["id"]=json!(format!("welcome-retry-{}",uuid::Uuid::new_v4().simple()));item["created_at"]=json!(super::super::now());
        }
        self.queue(&item)?;
        {let mut state=self.state()?;state.error=None;self.persist(&state)?;}
        self.0.wake.notify_one();Ok(json!({"success":true}))
    }
}

#[cfg(test)]
#[path = "../../../../test/2026-12-09_Asta/presentation.rs"]
mod tests;
