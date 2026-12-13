//! Account-owned, resumable nightly conversation review. Dream workers have no
//! access to Asta tools or registration and publish only immutable reports.
mod routes;
pub(crate) mod source;
pub(crate) mod state;
pub(crate) mod worker;

use std::{collections::BTreeSet, path::{Path, PathBuf}, sync::{Arc, Mutex}, time::{SystemTime, UNIX_EPOCH}};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use crate::{catalog::CatalogSource, runtime::Runtime, workspace_catalog::RegisteredWorkspace};
use state::{Batch, State, Unit};
pub use state::Settings;

type Workspaces = dyn Fn() -> Result<Vec<RegisteredWorkspace>, String> + Send + Sync;

#[derive(Clone)]
pub struct Dream(Arc<Inner>);

struct Inner {
    directory: PathBuf,
    runtime: Runtime,
    catalog: CatalogSource,
    workspaces: Arc<Workspaces>,
    state: Mutex<State>,
    execution: tokio::sync::Mutex<()>,
    cancel: Mutex<CancellationToken>,
    stopping: std::sync::atomic::AtomicBool,
}

impl Dream {
    pub fn open(data: &Path, runtime: Runtime, catalog: CatalogSource,
        workspaces: impl Fn() -> Result<Vec<RegisteredWorkspace>, String> + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let directory = data.join("dream");
        let path = directory.join("state.json");
        let state = if path.is_file() { state::read(&path)? } else { State::default() };
        Ok(Self(Arc::new(Inner { directory, runtime, catalog, workspaces: Arc::new(workspaces),
            state: Mutex::new(state), execution: tokio::sync::Mutex::new(()), cancel: Mutex::new(CancellationToken::new()),
            stopping: std::sync::atomic::AtomicBool::new(false) })))
    }

    pub fn router(&self) -> axum::Router { routes::router(self.clone()) }

    pub async fn run(&self, mut stop: tokio::sync::watch::Receiver<bool>) {
        let mut ticks = tokio::time::interval(std::time::Duration::from_secs(10));
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut active = None::<tokio::task::JoinHandle<()>>;
        loop {
            tokio::select! {
                biased;
                _ = stop.changed() => {
                    self.0.stopping.store(true,std::sync::atomic::Ordering::SeqCst);
                    if let Ok(cancel) = self.0.cancel.lock() { cancel.cancel(); }
                    if let Some(worker) = active { let _ = worker.await; }
                    return;
                },
                _ = ticks.tick() => {
                    // A select! guard is evaluated only once per wait. Keep the timer
                    // armed and skip just this tick while the previous worker runs.
                    if active.as_ref().is_some_and(|worker| !worker.is_finished()) {
                        continue;
                    }
                    let dream = self.clone();
                    active = Some(tokio::spawn(async move {
                        match dream.0.runtime.assistant_before_dream().await {
                            Ok(true)=>(),Ok(false)=>return,Err(error)=>{eprintln!("Asta nightly maintenance: {error}");return;}
                        }
                        match dream.0.runtime.assistant_maintenance_idle() {
                            Ok(idle) => if let Err(error) = dream.tick(idle).await { eprintln!("Dream maintenance: {error}"); },
                            Err(error) => eprintln!("Dream idle observation: {error}"),
                        }
                    }));
                }
            }
        }
    }

    fn state(&self) -> Result<std::sync::MutexGuard<'_, State>, String> {
        self.0.state.lock().map_err(|e| e.to_string())
    }

    fn persist(&self, state: &State) -> Result<(), String> { state::save(&self.0.directory.join("state.json"), state) }

    pub fn snapshot(&self) -> Result<Value, String> {
        let state = self.state()?;
        let sources: Vec<_> = (self.0.workspaces)()?.iter().map(|ws| json!({"id":ws.id,"label":ws.label})).chain(
            std::iter::once(json!({"id":"chat","label":"Chat"}))).collect();
        let batch_result=state.active_batch.as_ref().map(|id|self.read_batch(id)).transpose();
        let batch_error=batch_result.as_ref().err().cloned();
        let batch=batch_result.ok().flatten();
        let retry_error=if state.settings.enabled {self.retry_error(&state)}else{None};
        Ok(json!({"success":true,"settings":state.settings,"sources":sources,
            "progress":{"completed_days":state.completed_days.len(),"running":self.0.execution.try_lock().is_err(),
                "batch_id":state.active_batch,"groups_total":batch.as_ref().map(|b| b.groups.len()),
                "groups_completed":batch.as_ref().map(|b| b.groups.iter().filter(|g| g.report.is_some()).count()),
                "last_night":state.last_night,"retry_batches":state.retry_batches.len()+usize::from(state.active_batch.as_ref().is_some_and(|id|!state.retry_batches.contains(id))),
                "error":batch_error.or_else(||state.error.clone()).or(retry_error)}}))
    }

    fn retry_error(&self, state: &State) -> Option<String> {
        state.retry_batches.iter().find_map(|id| match self.read_batch(id) {
            Ok(batch) => batch.summary.error.or_else(||batch.groups.iter().find_map(|g|g.error.clone())).or_else(||batch.source_errors.first().cloned()),
            Err(error) => Some(format!("Dream checkpoint {id} is unavailable: {error}")),
        })
    }

    /// Both the settings page and Asta's management tool use this same patch.
    /// Host-owned first-use state and progress can never be assigned by callers.
    pub fn configure(&self, patch: &Value) -> Result<Value, String> {
        let object = patch.as_object().ok_or("Expected Dream settings object")?;
        let allowed = ["enabled", "initial_lookback_days", "nightly_time", "excluded_sources", "group_model", "summary_model"];
        if object.keys().any(|key| !allowed.contains(&key.as_str())) { return Err("Unknown Dream setting".into()); }
        {
            let mut state = self.state()?;
            let mut raw = serde_json::to_value(&state.settings).map_err(|e| e.to_string())?;
            raw.as_object_mut().ok_or("Invalid settings")?.extend(object.clone());
            let mut settings: Settings = serde_json::from_value(raw).map_err(|e| e.to_string())?;
            validate_settings(&settings)?;
            if settings.enabled && !state.settings.initialized {
                if !object.contains_key("initial_lookback_days") { return Err("initial_lookback_days is required on first enable".into()); }
                settings.initialized = true;
                settings.enabled_at = now();
            }
            // The first-use boundary is durable and survives disable/re-enable.
            settings.initial_lookback_days = if state.settings.initialized { state.settings.initial_lookback_days } else { settings.initial_lookback_days };
            let disabled = state.settings.enabled && !settings.enabled;
            let mut next = state.clone();
            next.settings = settings;
            if disabled { next.error=None; }
            self.persist(&next)?;
            *state = next;
            if disabled { self.0.cancel.lock().map_err(|e| e.to_string())?.cancel(); }
        }
        self.snapshot()
    }

    fn batch_path(&self, id: &str) -> PathBuf { self.0.directory.join("batches").join(id).join("batch.json") }
    fn read_batch(&self, id: &str) -> Result<Batch, String> { state::read(&self.batch_path(id)) }
    fn save_batch(&self, batch: &Batch) -> Result<(), String> { state::save(&self.batch_path(&batch.id), batch) }

    fn prepare(&self, night: &str) -> Result<Option<Batch>, String> {
        let mut state = self.state()?;
        if state.active_batch.is_none() {
            let retry=state.retry_batches.iter().find(|id|self.read_batch(id).is_ok_and(|batch|batch.night!=night)).cloned();
            if let Some(id)=retry {state.active_batch=Some(id);self.persist(&state)?;}
        }
        if let Some(id) = state.active_batch.clone() {
            let mut batch = match self.read_batch(&id){
                Ok(batch)=>batch,
                Err(error)=>{
                    // Keep every original artifact for inspection, release only
                    // the invalid pointer. Committed cursors remain unchanged.
                    state.active_batch=None;state.error=Some(format!("Dream checkpoint {id} is unavailable: {error}"));
                    self.persist(&state)?;return Err(state.error.clone().unwrap());
                }
            };
            // A retry night preserves every successful unit and the fixed inputs.
            if batch.night != night {
                batch.night = night.into();
                for group in batch.groups.iter_mut().filter(|g| g.report.is_none()) { group.attempts = 0; group.error = None; }
                self.save_batch(&batch)?;
            }
            return Ok(Some(batch));
        }
        let id = uuid::Uuid::new_v4().to_string();
        let directory = self.0.directory.join("batches").join(&id);
        let (mut inputs, source_errors) = source::scan(self.0.catalog.host_data_dir(), &directory, &(self.0.workspaces)()?, &state)?;
        // Keep failed conversations on their original immutable snapshots while
        // continuing to collect new work from the other conversations.
        let mut pending_sources=BTreeSet::new();
        for id in &state.retry_batches {if let Ok(batch)=self.read_batch(id){
            for group in batch.groups.iter().filter(|group|group.report.is_none()) {
                for index in &group.inputs {let input=&batch.inputs[*index];pending_sources.insert((input.source.clone(),input.conversation.clone()));}
            }
        }}
        inputs.retain(|input|!pending_sources.contains(&(input.source.clone(),input.conversation.clone())));
        if inputs.is_empty() && source_errors.is_empty() {
            state.last_night = Some(night.into());
            state.error = self.retry_error(&state);
            self.persist(&state)?;
            return Ok(None);
        }
        let groups = state::pack(&inputs);
        let batch = Batch { id: id.clone(), created_at: now(), night: night.into(), inputs, groups,
            summary: Unit::new("summary-1".into(), vec![]), delivered_groups: BTreeSet::new(),
            generation: 1, pending_delivery: None, complete: false, source_errors };
        self.save_batch(&batch)?;
        state.active_batch = Some(id);
        state.error = None;
        self.persist(&state)?;
        Ok(Some(batch))
    }

    /// Called by the host maintenance loop after Asta's compression barrier.
    /// `idle` includes Asta and its delegated work, and is supplied by that owner.
    pub async fn tick(&self, idle: bool) -> Result<(), String> {
        if !idle { return Ok(()); }
        let local = jiff::Zoned::now();
        let settings = self.state()?.settings.clone();
        if !settings.enabled { return Ok(()); }
        let time = format!("{:02}:{:02}", local.hour(), local.minute());
        let due_date = if time < settings.nightly_time {
            local.date().checked_sub(jiff::Span::new().days(1)).map_err(|e| e.to_string())?
        } else { local.date() };
        let night = due_date.to_string();
        let state = self.state()?.clone();
        if state.last_night.as_deref().is_some_and(|last| last >= night.as_str()) { return Ok(()); }
        let Ok(_execution) = self.0.execution.try_lock() else { return Ok(()); };
        let (settings,cancel,count)={
            let state=self.state()?;
            let mut token=self.0.cancel.lock().map_err(|e|e.to_string())?;
            if !state.settings.enabled||self.0.stopping.load(std::sync::atomic::Ordering::SeqCst){return Ok(());}
            let cancel=CancellationToken::new();*token=cancel.clone();
            (state.settings.clone(),cancel,state.retry_batches.len()+usize::from(state.active_batch.is_some())+1)
        };
        let mut result=Ok(());
        for _ in 0..count {
            if cancel.is_cancelled(){return Ok(());}
            if let Err(error)=self.process(&night,&settings,&cancel).await{result=Err(error);}
        }
        if cancel.is_cancelled(){return Ok(());}
        if let Err(error) = &result {
            let mut state = self.state()?;
            state.error = Some(error.clone());
            // Exhausted model/summary requests resume on the next due night.
            // A deliberate pause keeps the checkpoint eligible on re-enable.
            if !cancel.is_cancelled() { state.last_night = Some(night); }
            self.persist(&state)?;
        }
        result
    }

    async fn process(&self, night: &str, settings: &Settings, cancel: &CancellationToken) -> Result<(), String> {
        let Some(mut batch) = self.prepare(night)? else { return Ok(()) };
        self.deliver(&mut batch)?;
        if batch.complete { self.finish_night(&batch)?; return Ok(()); }
        let root = self.batch_path(&batch.id).parent().ok_or("Missing batch directory")?.to_owned();
        let pending: Vec<_> = batch.groups.iter().enumerate().filter(|(_,g)| g.report.is_none() && g.attempts < 10).map(|(i,g)| (i,g.clone())).collect();
        let all_inputs = batch.inputs.clone();
        let mut workers = stream::iter(pending).map(|(index, group)| {
            let root = root.clone();
            let inputs: Vec<_> = group.inputs.iter().map(|i| all_inputs[*i].clone()).collect();
            async move {
                let result = self.group(&root, &group, &inputs, settings, cancel).await;
                (index, result)
            }
        }).buffer_unordered(8);
        while let Some((index, result)) = workers.next().await {
            if cancel.is_cancelled() { return Err("Dream paused".into()); }
            let group = &mut batch.groups[index];
            match result {
                Ok(path) => { group.report = Some(path); group.error = None; },
                Err(error) => { group.attempts = 10; group.error = Some(error); },
            }
            self.save_batch(&batch)?;
        }
        drop(workers);
        let completed: BTreeSet<_> = batch.groups.iter().filter(|g| g.report.is_some()).map(|g| g.id.clone()).collect();
        if completed == batch.delivered_groups && batch.summary.error.is_none() {
            if batch.summary.report.is_none() {
                // No model can summarize unread material. Publish a host-authored
                // gap report without inventing findings or making another request.
                let mut text=String::from("# Dream 本批资料缺口\n\n本批没有成功整理的材料，不含内容结论；以下范围保留到后续夜间补读。\n\n");
                for group in &batch.groups {
                    text.push_str(&format!("- {}：{}\n",group.id,group.error.as_deref().unwrap_or("未完成")));
                    for index in &group.inputs { text.push_str(&input_range(&batch.inputs[*index])); }
                }
                for error in &batch.source_errors { text.push_str(&format!("- 来源读取失败：{error}\n")); }
                let path=root.join(format!("report-{}.md",batch.generation));
                state::save_text(&path,&text)?;
                batch.summary.report=Some(path.to_string_lossy().into_owned());
                batch.pending_delivery=Some(format!("dream-{}-{}",batch.id,batch.generation));
                self.save_batch(&batch)?;
                self.deliver(&mut batch)?;
            }
            self.finish_night(&batch)?;
            return Ok(());
        }
        let retry_only=completed==batch.delivered_groups&&batch.summary.error.is_some()&&batch.summary.report.is_some();
        if batch.summary.report.is_some() {
            batch.generation += 1;
            batch.summary = Unit::new(format!("summary-{}", batch.generation), vec![]);
        }
        self.save_batch(&batch)?;
        let manifest = json!({"batch":batch.id,"groups":batch.groups,"inputs":batch.inputs,
            "source_errors":batch.source_errors,"previously_delivered_groups":batch.delivered_groups});
        state::save(&root.join("summary-manifest.json"), &manifest)?;
        let summarized=async {
            let model=worker::select_model(&self.0.catalog,&settings.summary_model,"high")?;
            let runner=worker::Worker{runtime:&self.0.runtime,catalog:&self.0.catalog,root:&root,
                session:&batch.summary.session,id:&batch.summary.id,model,cancel};
            runner.run(include_str!("../../../prompts/asta/dream/summary_system.txt"),
                "清单文件为 summary-manifest.json。阅读每个成功组报告，列出失败组及其对话范围，再用 finish_task 提交最终报告。").await
        }.await;
        let report=match summarized {
            Ok(report)=>{batch.summary.error=None;report},
            Err(error) if cancel.is_cancelled()=>return Err(error),
            Err(error)=>{
                batch.summary.error=Some(error.clone());
                let mut report=format!("# Dream 部分交付\n\n汇总模型未完成：{error}\n以下保留成功整理员的原组稿，尚未进行跨组汇总。\n\n");
                for group in &batch.groups {
                    report.push_str(&format!("## {}\n\n",group.id));
                    for index in &group.inputs {report.push_str(&input_range(&batch.inputs[*index]));}
                    if let Some(path)=&group.report{
                        report.push_str(&format!("\n组稿路径：{path}\n\n"));
                        report.push_str(&std::fs::read_to_string(path).map_err(|e|e.to_string())?);
                    }else{report.push_str(&format!("\n未完成：{}\n",group.error.as_deref().unwrap_or("尚无报告")));}
                    report.push_str("\n\n");
                }
                for error in &batch.source_errors{report.push_str(&format!("来源缺口：{error}\n"));}
                report
            }
        };
        let report_path = root.join(format!("report-{}.md", batch.generation));
        state::save_text(&report_path, &report)?;
        batch.summary.report = Some(report_path.to_string_lossy().into_owned());
        batch.pending_delivery = if retry_only&&batch.summary.error.is_some(){None}else{Some(format!("dream-{}-{}", batch.id, batch.generation))};
        self.save_batch(&batch)?;
        self.deliver(&mut batch)?;
        self.finish_night(&batch)
    }

    async fn group(&self, batch_root: &Path, group: &Unit, inputs: &[state::Input], settings: &Settings,
        cancel: &CancellationToken) -> Result<String, String> {
        let root = batch_root.join(&group.id);
        // Each low-level worker sees only its own group's immutable copies.
        let mut manifest = Vec::new();
        for (index, input) in inputs.iter().enumerate() {
            let name = format!("input-{}.md", index + 1);
            let text = std::fs::read_to_string(&input.path).map_err(|e| e.to_string())?;
            state::save_text(&root.join(&name), &text)?;
            manifest.push(json!({"file":name,"source":input.source,"conversation_id":input.conversation,
                "title":input.title,"start_message":input.start + 1,"new_characters":input.chars,
                "original_snapshot":input.path}));
        }
        state::save(&root.join("manifest.json"), &manifest)?;
        let model = worker::select_model(&self.0.catalog, &settings.group_model, "low")?;
        let runner = worker::Worker { runtime: &self.0.runtime, catalog: &self.0.catalog, root: &root,
            session: &group.session, id: "worker", model, cancel };
        let report = runner.run(include_str!("../../../prompts/asta/dream/group_system.txt"),
            "本组清单为 manifest.json。阅读所列全部新增内容，保留来源和原文行号，用 finish_task 提交。清单 original_snapshot 是稳定归档引用，读取本目录的 file 副本。").await?;
        let path = batch_root.join(format!("{}.md", group.id));
        state::save_text(&path, &report)?;
        Ok(path.to_string_lossy().into_owned())
    }

    fn deliver(&self, batch: &mut Batch) -> Result<(), String> {
        let Some(delivery) = batch.pending_delivery.clone() else { return Ok(()) };
        let report = batch.summary.report.as_ref().ok_or("Missing Dream report")?;
        if !Path::new(report).is_file() {
            batch.summary.report=None;batch.pending_delivery=None;batch.complete=false;
            batch.summary.error=Some("Dream report was removed; rebuilding from preserved group reports".into());
            self.save_batch(batch)?;return Ok(());
        }
        let inbox = self.0.catalog.host_data_dir().join("asta/inbox").join(format!("{delivery}.json"));
        state::save(&inbox, &json!({"id":delivery,"source":"dream","created_at":now(),"batch_created_at":batch.created_at,
            "content":format!("<dream_report batch_id=\"{}\">\n报告已保存到 {}。请读取报告并结合最新对话、原话和记忆判断后续动作。\n</dream_report>", batch.id, report)}))?;
        {
            let mut state = self.state()?;
            for group in batch.groups.iter().filter(|g| g.report.is_some()&&!batch.delivered_groups.contains(&g.id)) {
                for index in &group.inputs {
                    let input = &batch.inputs[*index];
                    state.cursors.insert(format!("{}/{}", input.source, input.conversation), input.cursor.clone());
                    state.completed_days.extend(input.days.iter().cloned());
                }
            }
            self.persist(&state)?;
        }
        batch.delivered_groups = batch.groups.iter().filter(|g| g.report.is_some()).map(|g| g.id.clone()).collect();
        batch.pending_delivery = None;
        batch.complete = batch.groups.iter().all(|g| g.report.is_some()) && batch.summary.error.is_none();
        self.save_batch(batch)
    }

    fn finish_night(&self, batch: &Batch) -> Result<(), String> {
        let mut state = self.state()?;
        state.last_night = Some(batch.night.clone());
        state.active_batch = None;
        if batch.complete {state.retry_batches.retain(|id|id!=&batch.id);}
        else if !state.retry_batches.contains(&batch.id){state.retry_batches.push(batch.id.clone());}
        state.error = batch.summary.error.clone().or_else(||batch.groups.iter().find_map(|g| g.error.clone())).or_else(||batch.source_errors.first().cloned()).or_else(||self.retry_error(&state));
        self.persist(&state)
    }
}

fn input_range(input: &state::Input) -> String {
    format!("- {}/{} {}：从第 {} 条交流开始；新增 {} 字符；日期 {}；快照 {}\n", input.source, input.conversation, input.title,
        input.start + 1, input.chars, input.days.iter().cloned().collect::<Vec<_>>().join(", "), input.path)
}

fn validate_settings(settings: &Settings) -> Result<(), String> {
    let valid_time = settings.nightly_time.is_ascii() && settings.nightly_time.len() == 5 && settings.nightly_time.as_bytes()[2] == b':'
        && settings.nightly_time[..2].parse::<u8>().is_ok_and(|h| h < 24)
        && settings.nightly_time[3..].parse::<u8>().is_ok_and(|m| m < 60);
    if !valid_time { return Err("Nightly time must use HH:MM".into()); }
    if settings.initial_lookback_days > 36_500 { return Err("Lookback days must be between 0 and 36500".into()); }
    Ok(())
}

pub(crate) fn now() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() }

#[cfg(test)]
#[path = "../../../test/2026-12-09_Dream/dream_contract.rs"]
mod tests;
