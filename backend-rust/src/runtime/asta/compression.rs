//! Four summaries share one immutable cutoff, prompt, tool menu and provider identity.
use std::{path::PathBuf,sync::{Arc,Mutex}};
use futures_util::future::try_join_all;
use serde::{Deserialize,Serialize};
use serde_json::{Value,json};
use super::{Asta,ModelConfig,Status};
use crate::legacy::LegacyDocument;

const PROMPTS:[&str;4]=[
    include_str!("../../../../prompts/asta/compaction/01-对话接续.md"),
    include_str!("../../../../prompts/asta/compaction/02-用户偏好.md"),
    include_str!("../../../../prompts/asta/compaction/03-决定与理由.md"),
    include_str!("../../../../prompts/asta/compaction/04-重要事件与结果.md"),
];
const NAMES:[&str;4]=["01-对话接续.md","02-用户偏好.md","03-决定与理由.md","04-重要事件与结果.md"];
#[derive(Default,Serialize,Deserialize)]
struct Lane{attempts:u16,empty:u16,malformed:u16,text:Option<String>,error:Option<String>,skipped:bool}
#[derive(Serialize,Deserialize)]
struct Batch{
    id:String,index:u64,created_at:String,night:Option<String>,model:String,
    prefix:Vec<Value>,request:Vec<Value>,tools:Vec<Value>,timeline_through:i64,archive_after:i64,
    lanes:[Lane;4],committed:bool,finished:bool,
}
impl Asta {
    pub(super) fn manual_requested(&self) -> bool {
        self.0.manual_compression.load(std::sync::atomic::Ordering::Acquire)
    }
    pub(super) fn set_manual_requested(&self, value: bool) {
        self.0.manual_compression.store(value, std::sync::atomic::Ordering::Release);
    }
    pub(super) fn request_manual_compression(&self, expected: &str) -> Result<Value, String> {
        let _dispatch = self.0.dispatch.lock().map_err(|e| e.to_string())?;
        self.require_no_reset()?;
        let saved = self.state()?.clone();
        if saved.conversation_id != expected || !saved.settings.enabled { return Err("Asta conversation is unavailable".into()); }
        if self.manual_requested() { return Ok(json!({"success":true,"pending":true})); }
        let _maintenance = self.0.maintenance.try_lock().map_err(|_| "Asta is already performing maintenance")?;
        if self.context_tokens()? == 0 && self.active_task(&saved)?.is_none() && !self.pending_compression()? {
            return Err("No Asta context to compress".into());
        }
        self.model_for(&saved.settings)?;
        self.set_manual_requested(true);
        self.0.wake.notify_one();
        Ok(json!({"success":true,"pending":true}))
    }
    pub(super) async fn compress_manual_idle(&self) -> Result<(), String> {
        let Ok(_maintenance) = self.0.maintenance.try_lock() else { return Ok(()) };
        if !self.manual_requested() || self.reset_pending() { return Ok(()); }
        let saved = self.state()?.clone();
        if self.active_task(&saved)?.is_some() { return Ok(()); }
        let result: Result<(), String> = async {
            if saved.settings.enabled {
                let model = self.model_for(&saved.settings)?;
                self.compress(None, &model, None).await?;
            }
            Ok(())
        }.await;
        self.set_manual_requested(false);
        if result.is_ok() && saved.error.is_some() {
            let mut state = self.state()?;
            if state.error == saved.error { state.error = None; self.persist(&state)?; }
        }
        result
    }
    fn compression_path(&self)->PathBuf{self.0.root.join("compaction/current.json")}
    fn pending_compression(&self)->Result<bool,String>{
        let path=self.compression_path();
        Ok(path.is_file()&&!super::state::load::<Batch>(&path)?.finished)
    }
    pub(super) fn context_tokens(&self)->Result<u64,String>{
        let state=self.state()?.clone();let store=self.0.runtime.store().map_err(|e|e.message)?;
        if !store.has_conversation(&state.workspace_id,&state.conversation_id).map_err(|e|e.message)?{return Ok(0);}
        let (header,_)=store.header(&state.workspace_id,&state.conversation_id).map_err(|e|e.message)?;
        Ok(header["token_statistics"]["current_context_tokens"].as_u64().unwrap_or_default())
    }
    fn request_context_tokens(&self,messages:&[Value])->Result<u64,String>{
        let state=self.state()?.clone();let store=self.0.runtime.store().map_err(|e|e.message)?;
        let(header,_)=store.header(&state.workspace_id,&state.conversation_id).map_err(|e|e.message)?;
        let measured=header["token_statistics"]["current_context_tokens"].as_u64().unwrap_or_default();
        let estimate=crate::model::RoundBudget::estimate(messages,&[]);
        let previous=header["metadata"]["asta_request_estimate"].as_u64().unwrap_or_else(||{
            let end=messages.iter().rposition(|row|row["role"]=="assistant").unwrap_or(messages.len().saturating_sub(1));
            crate::model::RoundBudget::estimate(&messages[..end],&[])
        });
        Ok(estimate.max(measured.saturating_add(estimate.saturating_sub(previous))))
    }
    pub(in crate::runtime) fn record_request_estimate(&self,messages:&[Value])->Result<(),String>{
        let state=self.state()?.clone();let estimate=crate::model::RoundBudget::estimate(messages,&[]);
        self.0.runtime.store().map_err(|e|e.message)?.update_agent_metadata(&state.workspace_id,&state.conversation_id,|metadata|{
            metadata["asta_request_estimate"]=json!(estimate);
        }).map_err(|e|e.message)
    }
    pub(in crate::runtime) async fn compress_for_task(&self,task:&str,model:&ModelConfig,messages:&[Value])->Result<Option<Vec<Value>>,String>{
        let settings=self.state()?.settings.clone();
        // Preserve the configured hard ceiling while reserving room on smaller models.
        let threshold=settings.hard_compression_tokens.min(model.context_limit().saturating_mul(3)/4);
        if !self.manual_requested() && self.request_context_tokens(messages)?<threshold&&!self.pending_compression()?{return Ok(None);}
        let _maintenance=self.0.maintenance.lock().await;
        let manual = self.manual_requested();
        if !manual && self.0.runtime.store().map_err(|e|e.message)?.tasks.get(task).is_some_and(|task|task.asta_compaction_failed){return Ok(None);}
        if !manual && self.request_context_tokens(messages)?<threshold&&!self.pending_compression()?{return Ok(None);}
        let result = self.compress(Some(task),model,None).await;
        if manual { self.set_manual_requested(false); }
        match result {
            Ok(next)=>Ok(next),
            Err(error) if self.request_context_tokens(messages)?<model.context_limit()=>{
                if let Some(task)=self.0.runtime.store().map_err(|e|e.message)?.tasks.get_mut(task){task.asta_compaction_failed=true;}
                let mut state=self.state()?;state.error=Some(error);self.persist(&state)?;Ok(None)
            }
            Err(error)=>Err(error),
        }
    }
    pub(in crate::runtime) async fn before_dream(&self)->Result<bool,String>{
        let Ok(_maintenance)=self.0.maintenance.try_lock()else{return Ok(false);};
        if self.reset_pending() || self.manual_requested(){return Ok(false);}
        let state=self.state()?.clone();
        if !state.settings.enabled{return Ok(true);}
        if !self.0.runtime.assistant_maintenance_idle().map_err(|e|e.message)?{return Ok(false);}
        let nightly=self.0.dream.snapshot()?["settings"]["nightly_time"].as_str().unwrap_or("03:00").to_owned();
        let local=jiff::Zoned::now();let time=format!("{:02}:{:02}",local.hour(),local.minute());
        let date=if time<nightly{local.date().checked_sub(jiff::Span::new().days(1)).map_err(|e|e.to_string())?}else{local.date()};
        let night=date.to_string();
        let pending=self.pending_compression()?;
        // Idle compression is evaluated throughout the day. Failed batches wait
        // for new activity or the next night rather than retrying each poll.
        let attempted=if self.compression_path().is_file(){Some(super::state::load::<Batch>(&self.compression_path())?)}else{None};
        let already_attempted=attempted.as_ref().is_some_and(|batch|batch.finished&&!batch.committed
            && batch.night.as_deref()==Some(night.as_str())
            && batch.created_at.parse::<jiff::Timestamp>().is_ok_and(|at|at.as_second() as f64>=state.last_activity.floor()));
        if pending || (!already_attempted && self.context_tokens()?>=state.settings.idle_compression_tokens){
            let model=self.model_for(&state.settings)?;
            self.compress(None,&model,Some(&night)).await?;
        }
        Ok(true)
    }
    fn prepare_compression(&self,model:&ModelConfig,night:Option<&str>)->Result<Batch,String>{
        let path=self.compression_path();
        let previous=if path.is_file(){Some(super::state::load::<Batch>(&path)?)}else{None};
        if previous.as_ref().is_some_and(|batch|!batch.finished){return Ok(previous.unwrap());}
        let state=self.state()?.clone();let workspace=self.workspace()?;
        let index=previous.as_ref().map_or(state.compression_index,|batch|batch.index.max(state.compression_index))+1;
        let store=self.0.runtime.store().map_err(|e|e.message)?;
        let mut raw=store.read(&state.workspace_id,&state.conversation_id).map_err(|e|e.message)?.into_raw();
        // Trailing user inputs have not received a model response yet. Preserve
        // their original text, media and notifications after the handoff.
        let rows=raw["messages"].as_array_mut().ok_or("Invalid Asta history")?;
        let cutoff=rows.iter().rposition(|row|row["role"]!="user").map_or(0,|index|index+1);
        rows.truncate(cutoff);
        let document=LegacyDocument::from_value(raw).map_err(|e|e.message)?;
        let request=document.agent_history_with_media(self.0.catalog.host_data_dir(),&workspace.path,&workspace.path).map_err(|e|e.message)?;
        let prefix=document.raw()["messages"].as_array().ok_or("Invalid Asta history")?.clone();
        drop(store);
        let batch=Batch{id:uuid::Uuid::new_v4().to_string(),index,
            created_at:super::super::iso_time(super::super::now()).ok_or("Invalid timestamp")?,night:night.map(str::to_owned),model:model.key().into(),
            prefix,request,tools:super::tools::profile(&self.0.runtime),timeline_through:self.0.timeline.last_sequence()?,archive_after:state.archive_sequence,
            lanes:std::array::from_fn(|_|Lane::default()),committed:false,finished:false};
        super::state::save(&path,&batch)?;Ok(batch)
    }
    async fn compress(&self,task:Option<&str>,initial:&ModelConfig,night:Option<&str>)->Result<Option<Vec<Value>>,String>{
        self.require_no_reset()?;
        let cancel=self.0.maintenance_cancel.lock().map_err(|e|e.to_string())?.clone();
        let batch=self.prepare_compression(initial,night)?;
        if cancel.is_cancelled(){return Ok(None);}
        let saved=self.state()?.clone();
        let catalog=self.0.catalog.load();
        let model=if batch.model==initial.key(){initial.clone()}else{ModelConfig::from_catalog(catalog.select(Some(&batch.model),true)?)?};
        let model=self.0.runtime.with_conversation_session(model,&saved.workspace_id,&saved.conversation_id,false);
        let directory=self.0.root.join("archives").join(format!("compact-{:06}",batch.index));
        std::fs::create_dir_all(&directory).map_err(|e|e.to_string())?;
        let shared=Arc::new(Mutex::new(batch));
        try_join_all((0..4).map(|index|self.compress_lane(task,&model,&saved.conversation_id,&directory,&cancel,shared.clone(),index))).await?;
        let mut batch=Arc::try_unwrap(shared).map_err(|_|"Compression lanes still active")?.into_inner().map_err(|e|e.to_string())?;
        self.archive_visible(&batch,&directory)?;
        let next=if batch.lanes[0].text.is_some(){self.commit_compression(&mut batch,&model,&directory)?}else{None};
        batch.finished=true;super::state::save(&self.compression_path(),&batch)?;
        if let Some(night)=night{let mut state=self.state()?;state.last_compression_night=Some(night.into());self.persist(&state)?;}
        if batch.lanes[0].text.is_none(){return Err(format!("Asta continuation failed; original history preserved: {}",batch.lanes[0].error.as_deref().unwrap_or("retry budget exhausted")));}
        Ok(next)
    }
    async fn compress_lane(&self,task:Option<&str>,model:&ModelConfig,conversation:&str,directory:&std::path::Path,
        cancel:&tokio_util::sync::CancellationToken,shared:Arc<Mutex<Batch>>,index:usize)->Result<(),String>{
        let (request,tools,actor)={
            let batch=shared.lock().map_err(|e|e.to_string())?;
            if batch.lanes[index].text.is_some()||batch.lanes[index].skipped{return Ok(());}
            let mut request=batch.request.clone();
            request.push(crate::message_origin::notice("summary_request", &PROMPTS[index].replace("{compression_index}",&batch.index.to_string())));
            let request=crate::tools::media::project(&request,self.0.catalog.host_data_dir(),model.supports_images(),model.supports_videos(),model.local_video());
            (crate::mcp::model_messages(&request,model.supports_images()).into_owned(),batch.tools.clone(),format!("asta-compact-{}-{index}",batch.id))
        };
        loop {
            if let Some(task)=task{let store=self.0.runtime.store().map_err(|e|e.message)?;if store.tasks.get(task).is_none_or(|task|task.cancel_requested||task.status!=Status::Running){return Err("Asta compression stopped".into());}}
            {
                let mut batch=shared.lock().map_err(|e|e.to_string())?;
                if batch.lanes[index].attempts>=10{batch.lanes[index].skipped=true;super::state::save(&self.compression_path(),&*batch)?;return Ok(());}
                batch.lanes[index].attempts+=1;super::state::save(&self.compression_path(),&*batch)?;
            }
            let reply=tokio::select!{biased;_=cancel.cancelled()=>return Err("Asta maintenance paused".into()),reply=self.0.runtime.auxiliary_completion(model,conversation,&actor,NAMES[index],&request,&tools)=>reply};
            let (attempt,reason,invalid)={
                let mut batch=shared.lock().map_err(|e|e.to_string())?;
                let reason=match reply{
                    Ok(reply)=>{
                        if reply.message["tool_calls"].as_array().is_some_and(|calls|!calls.is_empty()){
                            batch.lanes[index].malformed+=1;format!("{}summary returned tool calls",crate::model::retry::MALFORMED_CALL)
                        }else if let Some(text)=reply.message["content"].as_str().filter(|text|!text.trim().is_empty()){
                            let text=text.to_owned();
                            crate::dream::state::save_text(&directory.join(NAMES[index]),&format!("压缩时间：{}\n\n{text}\n",batch.created_at))?;
                            batch.lanes[index].text=Some(text);batch.lanes[index].error=None;
                            super::state::save(&self.compression_path(),&*batch)?;return Ok(());
                        }else{batch.lanes[index].empty+=1;crate::model::retry::EMPTY_REPLY.into()}
                    }
                    Err(error)=>error,
                };
                let lane=&mut batch.lanes[index];
                let attempt=crate::model::retry::Attempt::new(lane.attempts,true);
                let invalid=crate::model::retry::invalid_output(&reason);
                let retry=if invalid{lane.empty<=1&&lane.malformed<=2}else{attempt.should_retry(&reason)};
                lane.error=Some(reason.clone());
                lane.skipped=!retry||lane.attempts>=10;
                let skipped=lane.skipped;
                super::state::save(&self.compression_path(),&*batch)?;
                if skipped{return Ok(());}
                (attempt,reason,invalid)
            };
            if !invalid{tokio::select!{_=cancel.cancelled()=>return Err("Asta maintenance paused".into()),_=attempt.wait_after(&reason)=>()}}
        }
    }
    fn commit_compression(&self,batch:&mut Batch,model:&ModelConfig,directory:&std::path::Path)->Result<Option<Vec<Value>>,String>{
        let _dispatch=self.0.dispatch.lock().map_err(|e|e.to_string())?;
        self.require_no_reset()?;
        let state=self.state()?.clone();let workspace=self.workspace()?;
        let store=self.0.runtime.store().map_err(|e|e.message)?;
        let mut current=store.read(&state.workspace_id,&state.conversation_id).map_err(|e|e.message)?.into_raw();
        if current["metadata"]["asta_compaction_id"]!=batch.id{
            let messages=current["messages"].as_array_mut().ok_or("Invalid Asta history")?;
            if !messages.starts_with(&batch.prefix){return Err("Asta history changed before the fixed compression cutoff".into());}
            for row in messages.iter_mut().take(batch.prefix.len()){
                if !row["metadata"].is_object(){row["metadata"]=json!({});}
                row["metadata"]["deep_compacted"]=json!(true);row["metadata"]["deep_compacted_round"]=json!(batch.index);
            }
            // Pending human inputs survive the cutoff. The freshly frozen preferences
            // supersede any earlier preference notices left alongside those inputs.
            for row in messages.iter_mut().skip(batch.prefix.len()).filter(|row|super::personalization::is_notice(row)){
                row["metadata"]["deep_compacted"]=json!(true);row["metadata"]["deep_compacted_round"]=json!(batch.index);
            }
            messages.insert(batch.prefix.len(),json!({"role":"user","message_id":format!("asta-compact-{}",batch.id),"timestamp":batch.created_at,
                "content":batch.lanes[0].text,"metadata":{"message_source":"compression_handoff","source":"compression_handoff","is_auto_generated":true}}));
            current["metadata"]["asta_compaction_id"]=json!(batch.id);current["metadata"]["compression_count"]=json!(batch.index);
            current["metadata"]["context_baseline_pending"]=json!(true);
            super::super::system_prompt::invalidate_after_compression(current["metadata"].as_object_mut().unwrap());
            if let Some(initial) = super::super::system_prompt::freeze(&self.0.runtime,&store,&state.workspace_id,&mut current,model,super::super::system_prompt::ToolContext{workflow:true,writer:true,approval:None}).map_err(|e|e.message)? {
                crate::message_origin::install(&mut current,initial);
            }
            current["token_statistics"]["current_context_tokens"]=json!(0);
            current["metadata"]["asta_request_estimate"]=Value::Null;
            store.persist(&state.workspace_id,LegacyDocument::from_value(current.clone()).map_err(|e|e.message)?,false).map_err(|e|e.message)?;
        }
        let document=LegacyDocument::from_value(current).map_err(|e|e.message)?;
        let next=document.agent_history_with_media(self.0.catalog.host_data_dir(),&workspace.path,&workspace.path).map_err(|e|e.message)?;
        drop(store);
        self.archive_visible(batch,directory)?;
        {let mut state=self.state()?;state.compression_index=batch.index;state.archive_sequence=batch.timeline_through;self.persist(&state)?;}
        batch.committed=true;super::state::save(&self.compression_path(),batch)?;
        Ok(Some(next))
    }
    fn archive_visible(&self,batch:&Batch,directory:&std::path::Path)->Result<(),String>{
        let rows=self.0.timeline.archive(batch.archive_after,batch.timeline_through)?;
        let mut text=format!("# Asta 可见原文\n\n压缩时间：{}\n\n",batch.created_at);
        let mut last_role=String::new();
        for row in rows{
            let role=row["role"].as_str().unwrap_or_default();
            if role!="user"&&!(role=="assistant"&&row["status"]=="sent"){continue;}
            if role!=last_role{text.push_str(if role=="user"{"\n## user\n\n"}else{"\n## assistant\n\n"});last_role=role.into();}
            let time=row["created_at"].as_f64().and_then(super::super::iso_time).unwrap_or_default();
            text.push_str(&format!("[{time}] {}\n",row["id"].as_str().unwrap_or_default()));
            if let Some(content)=row["text"].as_str(){text.push_str(content);text.push('\n');}
            for field in ["card","attachments","images","videos","files"]{if !row[field].is_null(){text.push_str(&format!("{field}: {}\n",row[field]));}}
            text.push('\n');
        }
        crate::dream::state::save_text(&directory.join("visible-original.md"),&text)
    }
}

impl super::Runtime{
    pub async fn assistant_before_dream(&self)->Result<bool,String>{
        if let Some(service)=self.asta_service(){service.before_dream().await}else{Ok(true)}
    }
}

#[cfg(test)]
#[path="../../../../test/2026-12-09_Asta/compression.rs"]
mod tests;
