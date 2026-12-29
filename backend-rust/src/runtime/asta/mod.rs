//! The account's persistent assistant uses the ordinary Runtime writer and tool loop.
mod state;
pub(in crate::runtime) mod activity;
pub(in crate::runtime) mod prompt;
pub(in crate::runtime) mod personalization;
pub(in crate::runtime) mod stream;
pub(in crate::runtime) mod messages;
mod routes;
mod composer;
mod history;
mod presentation;
mod notifications;
mod dispatch;
mod recovery;
mod reset;
mod children;
mod child_paths;
mod compression;
mod schedules;
pub(crate) mod time_notice;
pub(in crate::runtime) mod tools;

use std::{path::{Path,PathBuf},sync::{Arc,Mutex}};
use serde_json::{Value,json};
use crate::{catalog::CatalogSource,dream::Dream,workspace_catalog::{HostCatalog,RegisteredWorkspace}};
use super::{AdmissionNotices,Runtime,RuntimeError,ModelConfig,Status,TaskAdmission,Origin,system_prompt::AstaPersonalization};
use state::{Settings,State,Timeline};

type Workspaces=dyn Fn()->Result<HostCatalog,String>+Send+Sync;
#[derive(Clone)]
pub struct Asta(pub(super) Arc<Inner>);
pub(super) struct Inner {
    root:PathBuf,
    runtime:Runtime,
    catalog:CatalogSource,
    dream:Dream,
    workspaces:Arc<Workspaces>,
    state:Mutex<State>,
    timeline:Timeline,
    pub(in crate::runtime) activity: tokio::sync::broadcast::Sender<activity::Frame>,
    activity_shutdown: tokio_util::sync::CancellationToken,
    dispatch:Mutex<()>,
    inbound:Mutex<()>,
    card_writes:Mutex<()>,
    reset:Mutex<()>,
    tool_execution:Mutex<()>,
    memory_writes:Mutex<()>,
    pub(super) maintenance:tokio::sync::Mutex<()>,
    manual_compression: std::sync::atomic::AtomicBool,
    wake:tokio::sync::Notify,
    registry:std::sync::OnceLock<crate::workspace_catalog::manage::WorkspaceRegistry>,
    maintenance_cancel:Mutex<tokio_util::sync::CancellationToken>,
}
impl Asta {
    pub fn open(data:&Path,runtime:Runtime,catalog:CatalogSource,dream:Dream,
        workspaces:impl Fn()->Result<HostCatalog,String>+Send+Sync+'static)->Result<Self,String> {
        let root=data.join("asta");
        for directory in ["memory","archives"]{std::fs::create_dir_all(root.join(directory)).map_err(|e|e.to_string())?;}
        let path=root.join("state.json");
        let mut state=if path.is_file(){state::load(&path)?}else{State::default()};
        state.settings.migrate();
        if state.settings.name.is_empty() {
            // Existing installs displayed the shared name. Copy it once into Asta's own settings.
            let legacy = personalization::read_config(catalog.host_data_dir()).map_err(|e| e.to_string())?;
            state.settings.set_name(legacy["self_identify"].as_str().unwrap_or_default())?;
        }
        state::save(&path,&state)?;
        let timeline=Timeline::open(&root)?;
        timeline.close_streams(None)?;
        let service=Self(Arc::new(Inner{root,runtime:runtime.clone(),catalog,dream,workspaces:Arc::new(workspaces),
            manual_compression: Default::default(),
            state:Mutex::new(state),timeline,activity:tokio::sync::broadcast::channel(128).0,
            activity_shutdown:tokio_util::sync::CancellationToken::new(),dispatch:Mutex::new(()),inbound:Mutex::new(()),card_writes:Mutex::new(()),reset:Mutex::new(()),tool_execution:Mutex::new(()),memory_writes:Mutex::new(()),maintenance:tokio::sync::Mutex::new(()),wake:tokio::sync::Notify::new(),registry:std::sync::OnceLock::new(),maintenance_cancel:Mutex::new(tokio_util::sync::CancellationToken::new())}));
        runtime.asta.set(Arc::downgrade(&service.0)).map_err(|_|"Asta is already attached")?;
        Ok(service)
    }
    pub fn set_workspace_registry(&self,registry:crate::workspace_catalog::manage::WorkspaceRegistry)->Result<(),String>{self.0.registry.set(registry).map_err(|_|"Asta workspace registry is already attached".into())}
    fn state(&self)->Result<std::sync::MutexGuard<'_,State>,String>{self.0.state.lock().map_err(|e|e.to_string())}
    fn persist(&self,state:&State)->Result<(),String>{state::save(&self.0.root.join("state.json"),state)}
    pub fn router(&self)->axum::Router{routes::router(self.clone())}
    fn workspace(&self)->Result<RegisteredWorkspace,String>{
        let state=self.state()?;
        let path=state.default_root.clone().or_else(crate::workspace_catalog::default_workspace_path).ok_or("Default workspace is unavailable")?;
        Ok(RegisteredWorkspace{id:"asta".into(),label:"Asta".into(),path})
    }
    fn ensure_workspace(&self)->Result<RegisteredWorkspace,String>{
        let workspace=self.workspace()?;
        if let Some(registry)=self.0.registry.get(){
            let catalog=registry.load().map_err(|e|e.to_string())?;
            if catalog.for_directory(&workspace.path).is_none(){registry.create(workspace.path.to_str().ok_or("Invalid Default path")?,"Default",false).map_err(|e|e.to_string())?;}
        }
        if self.0.runtime.bound_workspace(&workspace.id).map_err(|e|e.message)?.as_ref()==Some(&workspace.path){return Ok(workspace);}
        std::fs::create_dir_all(&workspace.path).map_err(|e|e.to_string())?;
        let workspace=RegisteredWorkspace{path:workspace.path.canonicalize().map_err(|e|e.to_string())?,..workspace};
        {let mut state=self.state()?;state.default_root=Some(workspace.path.clone());self.persist(&state)?;}
        let tools=crate::tools::ToolSet::for_workspace(&workspace.path,self.0.catalog.host_data_dir()).map_err(|e|e.to_string())?;
        self.0.runtime.bind_workspace_with_tools(&workspace.id,&workspace.path,tools).map_err(|e|e.message)?;
        Ok(workspace)
    }
    pub fn snapshot(&self)->Result<Value,String>{
        let state=self.state()?.clone();
        // Copy the projection before calling helpers that also acquire the runtime store.
        let (task_id, activity, hint, after) = {
            let store=self.0.runtime.store().map_err(|e|e.message)?;
            let active=store.tasks.values().find(|task|task.workspace_id==state.workspace_id && task.conversation_id==state.conversation_id && task.status==Status::Running);
            let tracker = active.and_then(|task| task.asta_activity.as_ref());
            (
                active.map(|task| task.start.id.clone()),
                tracker.and_then(|t| t.current().cloned()),
                tracker.and_then(|t| t.polling_hint().cloned()),
                tracker.and_then(|t| t.last_message.clone()),
            )
        };
        let file_workspace=(self.0.workspaces)()?.for_directory(&self.workspace()?.path).map(|workspace|workspace.id.clone());
        // The same measurement compression watches, plus the configured model ceiling.
        let context_tokens=self.context_tokens().unwrap_or_default();
        let context_limit=self.model_for(&state.settings).map(|model|model.context_limit()).unwrap_or_default();
        Ok(json!({"success":true,"settings":state.settings,"name":state.settings.name,
            "conversation_id":state.conversation_id,"workspace_id":state.workspace_id,"file_workspace_id":file_workspace,"welcomed":state.welcomed,
            "running":task_id.is_some(),"task_id":task_id,"error":state.error,
            "resetting":self.reset_pending(),"context_reset_at":state.context_reset_at,
            "compression_pending":self.manual_requested(),"compression_index":state.compression_index,
            "context_tokens":context_tokens,"context_limit":context_limit,
            "activity":activity,"activity_hint":hint,"activity_after":after,
            "revision":self.0.timeline.revision()?}))
    }
    fn subscribe_activity(&self) -> Result<(activity::Frame, tokio::sync::broadcast::Receiver<activity::Frame>), String> {
        let store = self.0.runtime.store().map_err(|error| error.message)?;
        // Subscribe under the same store lock used to publish transitions.
        let receiver = self.0.activity.subscribe();
        let initial = store.tasks.values()
            .find(|task| task.asta && task.status == Status::Running && !task.cancel_requested)
            .map(|task| activity::Frame {
                task_id: Some(task.start.id.clone()),
                activity: task.asta_activity.as_ref().and_then(|tracker| tracker.current().cloned()),
            }).unwrap_or_default();
        Ok((initial, receiver))
    }
    pub fn close_activity_streams(&self) { self.0.activity_shutdown.cancel(); }
    fn resolve_preferences(&self, prefs: &Value) -> Result<AstaPersonalization, String> {
        Ok(AstaPersonalization::resolve(prefs, &self.state()?.settings.name))
    }
    pub fn configure(&self,patch:&Value)->Result<Value,String>{
        let _dispatch=self.0.dispatch.lock().map_err(|e|e.to_string())?;
        self.require_no_reset()?;
        let fields=patch.as_object().ok_or("Expected Asta settings")?;
        let allowed=["enabled","name","model","notifications","free_pokes","idle_compression_tokens","hard_compression_tokens","appearance",
            "sub_agent_model_low","sub_agent_model_medium","sub_agent_model_high"];
        if fields.keys().any(|key|!allowed.contains(&key.as_str())){return Err("Unknown Asta setting".into());}
        let disabled={
            let mut state=self.state()?;
            let mut raw=serde_json::to_value(&state.settings).map_err(|e|e.to_string())?;
            raw.as_object_mut().ok_or("Invalid settings")?.extend(fields.clone());
            let mut settings:Settings=serde_json::from_value(raw).map_err(|e|e.to_string())?;
            if let Some(name) = fields.get("name").and_then(Value::as_str) {
                settings.set_name(name)?;
            }
            settings.validate()?;
            if settings.enabled {self.model_for(&settings)?;}
            let disabled=state.settings.enabled && !settings.enabled;
            let mut next=state.clone();next.settings=settings;next.error=None;
            self.persist(&next)?;if !next.settings.enabled||!next.settings.notifications{self.0.timeline.clear_notifications()?;}*state=next;disabled
        };
        if disabled {self.set_manual_requested(false);self.0.maintenance_cancel.lock().map_err(|e|e.to_string())?.cancel();self.stop_owned()?;}
        else if self.state()?.settings.enabled {let mut cancel=self.0.maintenance_cancel.lock().map_err(|e|e.to_string())?;if cancel.is_cancelled(){*cancel=tokio_util::sync::CancellationToken::new();}}
        self.0.wake.notify_one();
        self.snapshot()
    }
    fn model_for(&self,settings:&Settings)->Result<ModelConfig,String>{
        let catalog=self.0.catalog.load();
        let key=(!settings.model.is_empty()).then_some(settings.model.as_str());
        catalog.select(key,true).and_then(ModelConfig::from_catalog)
    }
    pub fn history(&self,before:Option<i64>,limit:usize)->Result<Value,String>{
        let mut result=self.0.timeline.page(before,limit)?;result["success"]=json!(true);Ok(result)
    }
    pub fn accept_user(&self,payload:&Value)->Result<Value,String>{
        let _inbound=self.0.inbound.lock().map_err(|e|e.to_string())?;
        self.require_no_reset()?;
        if !self.state()?.settings.enabled {return Err("Asta is disabled".into());}
        if let Some(expected) = payload.get("conversation_id") && expected != &self.state()?.conversation_id {
            return Err("Asta has already changed; reload and try again".into());
        }
        let id=payload["message_id"].as_str().filter(|id|valid_id(id)).ok_or("A stable message_id is required")?;
        let text=payload["message"].as_str().unwrap_or_default();
        if text.trim().is_empty()&&!super::guidance::has_attachments(payload){return Err("Message cannot be empty".into());}
        if let Some(existing)=self.0.timeline.get(id)? {
            if existing["payload"]!=*payload{return Err("message_id was reused for another message".into());}
            return Ok(json!({"success":true,"message":existing,"duplicate":true}));
        }
        self.validate_incoming(payload)?;
        let path = self.inbox_path(id);
        let item = if path.is_file() {
            // An earlier submission may have committed its inbox entry before the timeline write.
            let existing: Value = state::load(&path)?;
            if !existing["source"].is_null() || existing["payload"] != *payload {
                return Err("message_id was reused for another message".into());
            }
            existing
        } else {
            let prefs = personalization::read_config(self.0.catalog.host_data_dir()).map_err(|e| e.to_string())?;
            let notice = self.composer_notice(payload)?;
            json!({"id":id,"source":null,"created_at":super::now(),"payload":payload,"composer_notice":notice,
                (personalization::INPUT): self.resolve_preferences(&prefs)?})
        };
        self.queue(&item)?;
        let message=json!({"role":"user","type":"text","text":text,"images":payload["images"],"videos":payload["videos"],
            "files":payload["files"],"payload":payload,"created_at":item["created_at"],"status":"accepted"});
        self.0.timeline.put(id,message)?;
        {let mut state=self.state()?;state.last_activity=super::now();state.error=None;self.persist(&state)?;}
        self.0.wake.notify_one();
        Ok(json!({"success":true,"message":self.0.timeline.get(id)?}))
    }
    fn accept_avatar_poke(
        &self, conversation: &str, context_reset_at: f64, streak: uuid::Uuid, count: u64,
    ) -> Result<Value, String> {
        if count < 10 {
            return Err("Invalid Asta avatar poke count".into());
        }
        let _inbound = self.0.inbound.lock().map_err(|e| e.to_string())?;
        self.require_no_reset()?;
        {
            let saved = self.state()?;
            if !saved.settings.enabled { return Err("Asta is disabled".into()); }
            if saved.conversation_id != conversation || saved.context_reset_at != context_reset_at {
                return Err("Asta conversation has changed".into());
            }
            if saved.settings.free_pokes {
                return Ok(json!({"success":true,"ignored":true}));
            }
        }
        // A streak has a single start and a single final total, even on retries.
        let (phase, description) = if count == 10 {
            ("start", "用户正在连续戳你的形象，已经戳了 10 次。".to_owned())
        } else {
            ("final", format!("用户已经停止戳你的形象。本轮累计戳了 {count} 次，包含前 10 次。"))
        };
        self.queue(&json!({
            "id": format!("avatar-poke-{streak}-{phase}"), "source": "avatar_poke", "created_at": super::now(),
            "content": format!("<astrion_event source=\"avatar_poke\">\n{description}你可以根据当前情境自然回应，也可以继续手头的事。\n</astrion_event>"),
        }))?;
        Ok(json!({"success":true}))
    }
    fn inbox_path(&self, id: &str) -> PathBuf {
        self.0.root.join("inbox").join(format!("{id}.json"))
    }
    pub fn queue(&self,item:&Value)->Result<(),String>{
        let id=item["id"].as_str().filter(|id|valid_id(id)).ok_or("Invalid Asta delivery identity")?;
        let path=self.inbox_path(id);
        if path.is_file(){
            let existing:Value=state::load(&path)?;
            for field in ["source","payload","content"] {if existing[field]!=item[field]{return Err("Delivery identity was reused with different content".into());}}
        }else{state::save(&path,item)?;}
        self.0.wake.notify_one();Ok(())
    }
    fn stop_owned(&self)->Result<(),String>{
        let state=self.state()?.clone();
        if let Some(id)=self.active_task(&state)? {
            self.0.runtime.cancel_task(&state.workspace_id,&id).map_err(|e|e.message)?;
        }
        if let Some(children)=&self.0.runtime.sub_agents {
            let workspace=self.workspace()?;
            let parent=crate::sub_agents::Parent{workspace_id:state.workspace_id.clone(),conversation_id:state.conversation_id.clone(),root:workspace.path};
            children.stop_assistant_children(&parent)?;
        }
        if self.0.runtime.desktop_browser_supported(){self.0.runtime.release_browser_tools(&state.workspace_id,&state.conversation_id).map_err(|error|format!("Browser release failed: {error:?}"))?;}
        Ok(())
    }
    fn active_task(&self,state:&State)->Result<Option<String>,String>{
        Ok(self.0.runtime.store().map_err(|e|e.message)?.tasks.values().find(|task|task.workspace_id==state.workspace_id
            &&task.conversation_id==state.conversation_id&&task.status==Status::Running).map(|task|task.start.id.clone()))
    }
    pub async fn run(&self,mut stop:tokio::sync::watch::Receiver<bool>){
        let mut poll=tokio::time::interval(std::time::Duration::from_secs(1));
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select!{biased;_ = stop.changed()=>{if let Ok(cancel)=self.0.maintenance_cancel.lock(){cancel.cancel();}return;},_ = poll.tick()=>(),_ = self.0.wake.notified()=>()}
            // An ending turn may have passed its last safe point before the click.
            // Consume the same request while idle, before starting the next inbox item.
            if self.manual_requested() {
                tokio::select! {
                    biased;
                    _ = stop.changed() => { if let Ok(cancel)=self.0.maintenance_cancel.lock(){cancel.cancel();} return; },
                    result = self.compress_manual_idle() => if let Err(error) = result {
                        if let Ok(mut state) = self.state() { state.error=Some(error); let _=self.persist(&state); }
                    }
                }
            }
            let service=self.clone();
            let result=tokio::task::spawn_blocking(move||{
                if service.reset_pending() { service.resume_reset() } else { service.flush() }
            }).await.map_err(|e|e.to_string()).and_then(|result|result);
            if let Err(error)=result{
                if let Ok(mut state)=self.state(){if state.error.as_ref()!=Some(&error){state.error=Some(error);let _=self.persist(&state);}}
            }
        }
    }
    fn flush(&self)->Result<(),String>{
        let _dispatch=self.0.dispatch.lock().map_err(|e|e.to_string())?;
        if self.reset_pending(){return Ok(());}
        let Ok(_maintenance)=self.0.maintenance.try_lock()else{return Ok(());};
        let saved=self.state()?.clone();
        if !saved.settings.enabled{return Ok(());}
        let workspace=self.ensure_workspace()?;
        let roots=(self.0.workspaces)()?.workspaces.into_iter().map(|workspace|workspace.path).collect();
        let data=self.0.catalog.host_data_dir();
        let writable=vec![self.0.root.join("memory"),self.0.root.join("archives"),data.join("chat/memory")].into_iter().filter(|path|path.is_dir()).collect();
        let readable=vec![data.join("dream/batches")].into_iter().filter(|path|path.is_dir()).collect();
        self.0.runtime.store().map_err(|e|e.message)?.process_resources.configure_assistant(roots,writable,readable);
        if !saved.welcomed&&saved.context_reset_at==0.0&&saved.error.is_none(){
            let id = format!("welcome-{}", saved.conversation_id);
            let path = self.0.root.join("inbox").join(format!("{id}.json"));
            // Keep the original payload if a previous build already queued this event.
            if !path.is_file() {
                self.queue(&json!({
                    "id": id,
                    "source": "welcome",
                    "created_at": saved.created_at,
                    "content": include_str!("../../../../prompts/asta/welcome.txt").trim(),
                }))?;
            }
        }
        self.poll_delegated()?;
        self.poll_children()?;
        self.recover_main(&saved)?;
        let directory=self.0.root.join("inbox");
        if !directory.is_dir(){return Ok(());}
        // The durable inbox is keyed by event ID. Skip settled entries before
        // decoding their payloads or checking the timeline for crash recovery.
        let mut items = Vec::new();
        for entry in std::fs::read_dir(directory).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().is_none_or(|ext| ext != "json") { continue; }
            if let Some(id) = path.file_stem().and_then(|s| s.to_str())
                && (saved.consumed.contains(id) || saved.canceled.contains(id))
            { continue; }
            items.push(state::load::<Value>(&path)?);
        }
        items.sort_by(|a,b|a["created_at"].as_f64().unwrap_or_default().total_cmp(&b["created_at"].as_f64().unwrap_or_default()).then_with(||a["id"].as_str().cmp(&b["id"].as_str())));
        for item in items {
            let id=item["id"].as_str().ok_or("Missing Asta event identity")?;
            let created=item["created_at"].as_f64().unwrap_or_default();
            let origin=item["batch_created_at"].as_f64().unwrap_or(created);
            if (saved.full_reset_at>0.0 && origin<saved.full_reset_at)
                || (saved.context_reset_at>0.0 && created<=saved.context_reset_at) {continue;}
            {let state=self.state()?;if state.consumed.contains(id)||state.canceled.contains(id){continue;}}
            if item["source"].is_null() && self.0.timeline.get(id)?.is_none() {
                let payload=&item["payload"];
                self.0.timeline.put(id,json!({"role":"user","type":"text","text":payload["message"],"payload":payload,
                    "images":payload["images"],"videos":payload["videos"],"files":payload["files"],"created_at":item["created_at"],"status":"accepted"}))?;
            }
            let model=self.model_for(&self.state()?.settings)?;
            match self.0.runtime.deliver_asta(&workspace,&saved,&item,model){
                Ok(true)=>{let mut state=self.state()?;state.consumed.insert(id.into());self.persist(&state)?;},
                Ok(false)=>(),
                Err(error) if error.status==409=>break,
                Err(error)=>return Err(error.message),
            }
        }
        Ok(())
    }
}
fn valid_id(id:&str)->bool{!id.is_empty()&&id.len()<=180&&id.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'))}
impl Runtime {
    pub(crate) fn assistant_identity(&self)->Option<(String,String)>{let service=self.asta_service()?;let state=service.state().ok()?;Some((state.workspace_id.clone(),state.conversation_id.clone()))}
    pub(super) fn asta_service(&self)->Option<Asta>{self.asta.get()?.upgrade().map(Asta)}
    fn deliver_asta(&self,workspace:&RegisteredWorkspace,saved:&State,item:&Value,model:ModelConfig)->Result<bool,RuntimeError>{
        let id=item["id"].as_str().ok_or_else(||RuntimeError::bad_request("Missing event identity"))?;
        let source=item["source"].as_str();
        let preferences = source.is_none().then(|| item.get(personalization::INPUT)).flatten();
        let mut payload=item["payload"].as_object().cloned().map(Value::Object).unwrap_or_else(||json!({"message":item["content"]}));
        let notice = item["composer_notice"].as_str();
        if let Some(fields) = payload.as_object_mut() {
            fields.remove("skill_refs"); // Already resolved at acceptance, including busy guidance.
            fields.remove("composer_notice");
        }
        payload["conversation_id"]=json!(saved.conversation_id);
        let (exists,active,delivered,marker)={
            let store=self.store()?;
            let exists=store.has_conversation(&saved.workspace_id,&saved.conversation_id)?;
            let mut delivered=false;let mut marker=Value::Null;
            if exists {
                let path=store.conversation_path(&saved.workspace_id,&saved.conversation_id)?;
                let db=crate::conversation_db::Database::open(path.parent().unwrap()).map_err(RuntimeError::storage)?;
                delivered=db.has_user_message_id(&saved.conversation_id,id).map_err(RuntimeError::storage)?;
                if delivered {marker=store.header(&saved.workspace_id,&saved.conversation_id)?.0["metadata"]["asta_active_task"].clone();}
            }
            let active=store.tasks.values().find(|task|task.workspace_id==saved.workspace_id&&task.conversation_id==saved.conversation_id&&task.status==Status::Running).map(|task|task.start.id.clone());
            (exists,active,delivered,marker)
        };
        if delivered {
            if let Some(service)=self.asta_service(){service.reconcile_schedule_delivery(item,&marker).map_err(RuntimeError::storage)?;}
            return Ok(true);
        }
        if let Some(active)=active {
            if let Some(text) = notice { payload["composer_notice"] = json!(text); }
            self.enqueue_guidance(workspace,&active,&payload,Some((id,source)),preferences)?;
            if let Some(service)=self.asta_service(){service.link_schedule_task(item,&active,false).map_err(RuntimeError::storage)?;}
            return Ok(false);
        }
        if !exists{payload.as_object_mut().unwrap().remove("conversation_id");}
        let principal=crate::approval::ApprovalPrincipal::new("host",&saved.workspace_id).map_err(|e|RuntimeError::storage(e))?;
        let mut approval=super::resolve_task_approval_settings(principal,&self.asta_service().ok_or_else(||RuntimeError::storage("Asta unavailable"))?.0.catalog)?;
        approval.apply_conversation_modes(&json!({"permission_mode":"unrestricted","execution_mode":"sandbox","work_mode":"execute"}));
        let admitted={
            let mut store=self.store()?;
            let base=store.workspace_tools.get(&saved.workspace_id).ok_or_else(||RuntimeError::storage("Asta workspace unavailable"))?.clone();
            if exists {store.update_agent_metadata(&saved.workspace_id,&saved.conversation_id,|metadata|{
                for key in ["pending","guidance"] {if let Some(items)=metadata[super::guidance::QUEUE][key].as_array_mut(){items.retain(|item|item["id"]!=id);}}
            })?;}
            self.admit_goal_task_with_notice(&mut store,&saved.workspace_id,&payload,&model,TaskAdmission{
                first_submission:None,exclusive_workspace:false,title:Some("Asta".into()),
                metadata:Some(json!({"asta":true,"permission_mode":"unrestricted","execution_mode":"sandbox","work_mode":"execute",
                    "git_worktree_enabled":false,"skip_auto_title_generation":true,"browser_tools_enabled":true,"network_permission":"full","tool_loading":null})),
                new_conversation_id:(!exists).then(||saved.conversation_id.clone()),
                user_message_metadata:Some(if let Some(source)=source{json!({"message_id":id,"source":source,"runtime_injected":true,"is_auto_generated":true})}else{json!({"message_id":id,"asta_user":true})}),
                tools:Arc::new(tools::Tools{base}),
            },Some(approval),if source.is_some(){Origin::Automatic}else{Origin::User},
                AdmissionNotices { asta_preferences: preferences, hidden: notice, ..Default::default() })?
        };
        if let Some(service)=self.asta_service(){service.link_schedule_task(item,&admitted.task_id,true).map_err(RuntimeError::storage)?;}
        self.spawn_admitted(admitted,model);Ok(true)
    }
}

#[cfg(test)]
#[path="../../../../test/2026-12-09_Asta/core.rs"]
mod tests;

#[cfg(test)]
#[path="../../../../test/2026-12-10_Asta同步死锁/snapshot.rs"]
mod snapshot_tests;

#[cfg(test)]
#[path = "../../../../test/2026-12-20_Asta空闲数据库/asta.rs"]
mod idle_sqlite;

#[cfg(test)]
#[path = "../../../../test/2026-12-28_MobileAstaActivity/snapshot.rs"]
mod mobile_activity;

#[cfg(test)]
#[path = "../../../../test/2026-12-30_MediaRouting/asta_http.rs"]
mod media_routing_tests;
