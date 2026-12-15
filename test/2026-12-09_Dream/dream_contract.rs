use super::*;
use crate::conversation_db::Database;
use state::{Cursor, Input};

struct Fixture { root: PathBuf, data: PathBuf, project: PathBuf }
impl Fixture {
    fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/2026-12-09_Dream").join(format!("run-{}", uuid::Uuid::new_v4()));
        let data = root.join("data");
        let project = root.join("project");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        Self { root: root.canonicalize().unwrap(), data: data.canonicalize().unwrap(), project: project.canonicalize().unwrap() }
    }
    fn catalog(&self) -> CatalogSource { CatalogSource::with_paths(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), &self.root.join("config"), &self.data) }
    fn workspaces(&self) -> Vec<RegisteredWorkspace> { vec![RegisteredWorkspace { id: "default".into(), label: "Default".into(), path: self.project.clone() }] }
    fn dream(&self) -> Dream {
        let workspaces = self.workspaces();
        Dream::open(&self.data, Runtime::open(&self.data).unwrap(), self.catalog(), move || Ok(workspaces.clone())).unwrap()
    }
    fn raw(&self, messages: Value) -> Value { json!({"id":"conv_dream_test","title":"Dream fixture","created_at":"2026-12-09T00:00:00Z","updated_at":"2026-12-09T00:00:00Z","metadata":{"project_path":self.project},"messages":messages}) }
    fn save(&self, messages: Value) {
        let mut db = Database::open(&self.data.join("conversations/default")).unwrap();
        db.import(&self.raw(messages), &json!({"title":"Dream fixture"})).unwrap();
    }
}
impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); } }

fn input(chars: usize) -> Input { Input { source: "default".into(), conversation: "conv_dream_test".into(), title: "title".into(), path: "input.md".into(), start: 0, chars, cursor: Cursor::default(), days: BTreeSet::new() } }

#[test]
fn dream_packs_whole_conversations_at_exact_boundary() {
    let inputs = vec![input(20_000),input(20_000),input(1),input(60_000),input(1)];
    let groups = state::pack(&inputs);
    assert_eq!(groups.iter().map(|g| g.inputs.clone()).collect::<Vec<_>>(), vec![vec![0,1],vec![2],vec![3],vec![4]]);
    assert!(state::pack(&[]).is_empty());
    assert_ne!(groups[0].session, groups[1].session);
}

#[test]
fn dream_first_enable_and_progress_survive_restart() {
    let fixture = Fixture::new();
    let dream = fixture.dream();
    assert!(dream.configure(&json!({"enabled":true})).is_err());
    let snapshot = dream.configure(&json!({"enabled":true,"initial_lookback_days":0})).unwrap();
    assert_eq!(snapshot["progress"]["completed_days"],0);
    let enabled_at = snapshot["settings"]["enabled_at"].clone();
    assert!(dream.configure(&json!({"initialized":false})).is_err());
    assert!(dream.configure(&json!({"nightly_time":"é:00"})).is_err());
    assert!(dream.configure(&json!({"nightly_time":"25:00"})).is_err());
    dream.configure(&json!({"enabled":false})).unwrap();
    drop(dream);
    let reopened = fixture.dream();
    let snapshot = reopened.configure(&json!({"enabled":true})).unwrap();
    assert_eq!(snapshot["settings"]["enabled_at"],enabled_at);
    assert_eq!(snapshot["settings"]["initial_lookback_days"],0);
}

#[test]
fn dream_projection_keeps_human_guidance_and_omits_machine_traffic() {
    let fixture = Fixture::new();
    let rows = source::dialogue(fixture.raw(json!([
        {"role":"user","content":"human"},
        {"role":"user","content":"hidden","metadata":{"source":"sub_agent","starts_work":false}},
        {"role":"assistant","content":"answer"},
        {"role":"tool","content":"result"},
        {"role":"user","content":"[系统通知|guidance] original","metadata":{"source":"guidance","is_auto_generated":true,"runtime_guidance_original":"original"}},
        {"role":"user","content":"notice","metadata":{"visibility":"hidden"}}
    ]))).unwrap();
    assert_eq!(rows.iter().map(|r| r["content"].as_str().unwrap()).collect::<Vec<_>>(),vec!["human","answer","original"]);
}

#[test]
fn dream_opening_is_not_content_and_edits_export_current_branch() {
    let fixture = Fixture::new();
    let stamp = now();
    fixture.save(json!([{"role":"user","content":"first","message_id":"m1","timestamp":stamp}]));
    let mut state = State::default();
    state.settings.enabled_at = stamp - 1.0;
    let first = source::collect(&fixture.data,&fixture.root.join("batch1"),&fixture.workspaces(),&state).unwrap();
    assert_eq!(first.len(),1);
    state.cursors.insert("default/conv_dream_test".into(),first[0].cursor.clone());
    assert!(source::collect(&fixture.data,&fixture.root.join("batch2"),&fixture.workspaces(),&state).unwrap().is_empty());
    let mut db = Database::open(&fixture.data.join("conversations/default")).unwrap();
    db.append("conv_dream_test",vec![json!({"role":"assistant","content":"later","message_id":"m2","timestamp":stamp})], |mut header,batch,_,_,summary| {
        header["messages"] = json!(batch);
        Ok((header,summary))
    }).unwrap();
    let next = source::collect(&fixture.data,&fixture.root.join("batch3"),&fixture.workspaces(),&state).unwrap();
    assert_eq!(next[0].start,1);
    assert_eq!(next[0].chars,5);
    let edited = Cursor { hashes: vec!["changed-old-message".into()] };
    state.cursors.insert("default/conv_dream_test".into(),edited);
    let next = source::collect(&fixture.data,&fixture.root.join("batch4"),&fixture.workspaces(),&state).unwrap();
    assert_eq!(next[0].start,0);
    state.settings.excluded_sources.insert("default".into());
    assert!(source::collect(&fixture.data,&fixture.root.join("batch5"),&fixture.workspaces(),&state).unwrap().is_empty());
}

#[test]
fn dream_partial_delivery_commits_only_completed_ranges_and_deduplicates_days() {
    let fixture = Fixture::new();
    let dream = fixture.dream();
    let root = fixture.root.join("batch");
    let report = root.join("report.md");
    state::save_text(&report,"report").unwrap();
    let mut first = input(10);
    first.days.insert("2026-12-09".into());
    first.cursor.hashes.push("first".into());
    let mut second = input(20);
    second.conversation = "conv_failed".into();
    let mut groups = state::pack(&[input(40_000),input(1)]);
    groups[0].report = Some(report.to_string_lossy().into_owned());
    groups[1].error = Some("unavailable".into());
    let mut summary = Unit::new("summary".into(),vec![]);
    summary.report = Some(report.to_string_lossy().into_owned());
    let mut batch = Batch { id:"batch-test".into(),created_at:now(),night:"2026-12-09".into(),inputs:vec![first,second],groups,summary,
        delivered_groups:BTreeSet::new(),generation:1,pending_delivery:Some("delivery-test".into()),complete:false,source_errors:vec![] };
    dream.deliver(&mut batch).unwrap();
    assert_eq!(dream.state().unwrap().cursors.len(),1);
    assert_eq!(dream.snapshot().unwrap()["progress"]["completed_days"],1);
    assert!(!batch.complete);
    batch.pending_delivery = Some("delivery-test".into());
    dream.deliver(&mut batch).unwrap();
    assert_eq!(dream.snapshot().unwrap()["progress"]["completed_days"],1);
    assert!(fixture.data.join("asta/inbox/delivery-test.json").is_file());
}

#[path = "worker_transport.rs"]
mod worker_transport;

#[test]
fn dream_legacy_missing_times_use_content_time_and_skip_asta() {
    let fixture = Fixture::new();
    fixture.save(json!([{"role":"user","content":"legacy without time","message_id":"old"}]));
    let mut state = State::default();
    state.settings.enabled_at = 1_796_774_400.0;
    state.settings.initial_lookback_days = 7;
    let input = source::collect(&fixture.data,&fixture.root.join("missing-times"),&fixture.workspaces(),&state).unwrap();
    assert_eq!(input.len(),1);
    assert_eq!(input[0].days.len(),1);
    let mut raw = fixture.raw(json!([{"role":"user","content":"internal"}]));
    raw["metadata"]["asta"] = json!(true);
    Database::open(&fixture.data.join("conversations/default")).unwrap().save(&raw,&json!({"title":"Asta"})).unwrap();
    assert!(source::collect(&fixture.data,&fixture.root.join("asta-excluded"),&fixture.workspaces(),&state).unwrap().is_empty());
}

#[test]
fn dream_chat_edit_and_branch_switch_export_the_real_current_branch() {
    let fixture = Fixture::new();
    let mut raw = fixture.raw(json!([
        {"message_id":"root","role":"user","content":"question","timestamp":now(),"metadata":{"chat":{"parent_id":null,"turn_id":null}}},
        {"message_id":"left","role":"assistant","content":"left answer","timestamp":now(),"metadata":{"chat":{"parent_id":"root","turn_id":"turn-left"}}},
        {"message_id":"right","role":"assistant","content":"right answer","timestamp":now(),"metadata":{"chat":{"parent_id":"root","turn_id":"turn-right"}}}
    ]));
    raw["metadata"]["conversation_kind"] = json!("chat");
    raw["metadata"]["chat"] = json!({"version":1,"latest_leaf_id":"left","active_turn_id":null,"revision":1,
        "turns":[{"id":"turn-left","parent_id":"root","tip_id":"left","status":"complete"},{"id":"turn-right","parent_id":"root","tip_id":"right","status":"complete"}],"commands":{}});
    let mut database = Database::open(&fixture.data.join("chat/conversations")).unwrap();
    database.import(&raw,&json!({"title":"Chat"})).unwrap();
    let mut state = State::default();
    let collect = |state: &State, name: &str| source::collect(&fixture.data,&fixture.root.join(name),&fixture.workspaces(),state).unwrap();
    let first = collect(&state,"left");
    assert_eq!(first.len(),1);
    let text = std::fs::read_to_string(&first[0].path).unwrap();
    assert!(text.contains("left answer") && !text.contains("right answer"));
    state.cursors.insert("chat/conv_dream_test".into(),first[0].cursor.clone());
    raw["messages"][0]["content"] = json!("edited question");
    database.save(&raw,&json!({"title":"Chat"})).unwrap();
    let edited = collect(&state,"edited");
    assert_eq!(edited[0].start,0);
    assert!(std::fs::read_to_string(&edited[0].path).unwrap().contains("edited question"));
    state.cursors.insert("chat/conv_dream_test".into(),edited[0].cursor.clone());
    raw["metadata"]["chat"]["latest_leaf_id"] = json!("right");
    database.save(&raw,&json!({"title":"Chat"})).unwrap();
    let switched = collect(&state,"right");
    assert_eq!(switched[0].start,0);
    let text = std::fs::read_to_string(&switched[0].path).unwrap();
    assert!(text.contains("right answer") && !text.contains("left answer"));
}

#[tokio::test]
async fn dream_no_model_failure_waits_until_next_due_night() {
    let fixture = Fixture::new();
    fixture.save(json!([{"role":"user","content":"new material","timestamp":now()}]));
    let dream = fixture.dream();
    dream.configure(&json!({"enabled":true,"initial_lookback_days":7})).unwrap();
    // Group model selection fails without real providers. The batch records
    // that night's result and the 10s poll does not keep retrying it.
    dream.tick(true).await.unwrap();
    let before = dream.state().unwrap().last_night.clone();
    assert!(before.is_some());
    let id = dream.state().unwrap().retry_batches[0].clone();
    let batch = dream.read_batch(&id).unwrap();
    assert_eq!(batch.groups[0].attempts,10);
    dream.tick(true).await.unwrap();
    assert_eq!(dream.state().unwrap().last_night,before);
    assert_eq!(dream.read_batch(&id).unwrap().groups[0].attempts,10);
    let next = dream.prepare("2099-01-01").unwrap().unwrap();
    assert_eq!(next.id,id);
    assert_eq!(next.groups[0].attempts,0);
}

#[test]
fn dream_legacy_naive_dates_and_machine_sources_are_projected_correctly() {
    let fixture=Fixture::new();
    fixture.save(json!([
        {"role":"user","content":"day one","timestamp":"2026-12-07T10:00:00.001"},
        {"role":"user","content":"synthetic handoff","metadata":{"message_source":"compression_handoff"}},
        {"role":"user","content":"workflow activation","metadata":{"message_source":"workflow","starts_work":true}},
        {"role":"assistant","content":"day two","timestamp":"2026-12-08T10:00:00.001"}
    ]));
    let mut saved=State::default();
    saved.settings.enabled_at=1_796_774_400.0;
    saved.settings.initial_lookback_days=30;
    let input=source::collect(&fixture.data,&fixture.root.join("naive"),&fixture.workspaces(),&saved).unwrap();
    assert_eq!(input.len(),1);
    assert_eq!(input[0].days.iter().map(String::as_str).collect::<Vec<_>>(),vec!["2026-12-07","2026-12-08"]);
    let text=std::fs::read_to_string(&input[0].path).unwrap();
    assert!(!text.contains("synthetic handoff") && !text.contains("workflow activation"));
}

#[test]
fn dream_bad_source_preserves_other_sources_and_reading_never_migrates() {
    let fixture=Fixture::new();
    fixture.save(json!([{"role":"user","content":"healthy","timestamp":now()}]));
    let path=fixture.data.join("conversations/default").join(crate::conversation_db::FILENAME);
    let before=std::fs::read(&path).unwrap();
    let bad=fixture.data.join("chat/conversations");
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join(crate::conversation_db::FILENAME),"corrupt fixture").unwrap();
    let (inputs,errors)=source::scan(&fixture.data,&fixture.root.join("bad-source"),&fixture.workspaces(),&State::default()).unwrap();
    assert_eq!(inputs.len(),1);
    assert_eq!(errors.len(),1);
    assert!(errors[0].starts_with("Chat:"));
    assert_eq!(std::fs::read(path).unwrap(),before);
}

#[test]
fn dream_legacy_linear_chat_and_quick_entry_keep_real_human_text(){
    let fixture=Fixture::new();let mut raw=fixture.raw(json!([
        {"role":"user","content":"quick human","metadata":{"message_source":"quick_entry","starts_work":false}},
        {"role":"user","content":"legacy human","metadata":{"source":"user","starts_work":false}},
        {"role":"user","content":"machine","metadata":{"message_source":"background_command","starts_work":false}},
        {"role":"assistant","content":"answer"}
    ]));raw["metadata"]["conversation_kind"]=json!("chat");
    let rows=source::dialogue(raw).unwrap();assert_eq!(rows.len(),3);assert_eq!(rows[0]["content"],"quick human");assert_eq!(rows[1]["content"],"legacy human");
}

#[test]
fn dream_bad_checkpoint_keeps_settings_usable_and_preserves_committed_cursor(){
    let fixture=Fixture::new();let dream=fixture.dream();
    {let mut state=dream.state().unwrap();state.active_batch=Some("missing-batch".into());state.cursors.insert("kept".into(),Cursor{hashes:vec!["committed".into()]});dream.persist(&state).unwrap();}
    assert!(dream.snapshot().unwrap()["progress"]["error"].is_string());
    assert_eq!(dream.configure(&json!({"enabled":false})).unwrap()["settings"]["enabled"],false);
    assert!(dream.prepare("2099-01-01").is_err());
    let state=dream.state().unwrap();assert!(state.active_batch.is_none());assert_eq!(state.cursors["kept"].hashes,vec!["committed"]);
}

#[tokio::test]
async fn dream_summary_failure_delivers_original_successful_groups_and_retries_summary(){
    let fixture=Fixture::new();let dream=fixture.dream();let root=fixture.data.join("dream/batches/partial-summary");
    let report=root.join("group-1.md");state::save_text(&report,"Group evidence: original words, input-1.md:10.").unwrap();
    let first=input(40_000);let second=input(1);let mut groups=state::pack(&[first.clone(),second.clone()]);
    groups[0].report=Some(report.to_string_lossy().into_owned());groups[1].attempts=10;groups[1].error=Some("reader unavailable".into());
    let batch=Batch{id:"partial-summary".into(),created_at:now(),night:"2099-01-01".into(),inputs:vec![first,second],groups,
        summary:Unit::new("summary-1".into(),vec![]),delivered_groups:BTreeSet::new(),generation:1,pending_delivery:None,complete:false,source_errors:vec!["source gap".into()]};
    dream.save_batch(&batch).unwrap();{let mut state=dream.state().unwrap();state.active_batch=Some(batch.id.clone());dream.persist(&state).unwrap();}
    let cancel=CancellationToken::new();dream.process("2099-01-01",&Settings::default(),&cancel).await.unwrap();
    let batch=dream.read_batch("partial-summary").unwrap();assert!(!batch.complete);assert!(batch.summary.error.is_some());
    let text=std::fs::read_to_string(batch.summary.report.unwrap()).unwrap();assert!(text.contains("Group evidence: original words"));assert!(text.contains("reader unavailable"));assert!(text.contains("source gap"));
    assert!(text.contains("从第 1 条交流开始；新增 1 字符"));
    assert!(text.contains("快照 input.md"));
    assert_eq!(batch.delivered_groups.len(),1);assert!(fixture.data.join("asta/inbox/dream-partial-summary-1.json").is_file());
    assert!(dream.state().unwrap().retry_batches.contains(&"partial-summary".to_owned()));
    {let mut saved=dream.state().unwrap();saved.cursors.insert("default/conv_dream_test".into(),Cursor{hashes:vec!["newer committed content".into()]});dream.persist(&saved).unwrap();}
    dream.process("2099-01-02",&Settings::default(),&cancel).await.unwrap();
    assert_eq!(std::fs::read_dir(fixture.data.join("asta/inbox")).unwrap().count(),1);
    assert_eq!(dream.state().unwrap().cursors["default/conv_dream_test"].hashes,vec!["newer committed content"]);
}

#[tokio::test]
async fn dream_failed_conversation_does_not_block_new_conversations_next_night() {
    let fixture=Fixture::new();
    fixture.save(json!([{"role":"user","message_id":"old","content":"old unread material","timestamp":now()}]));
    let dream=fixture.dream();dream.configure(&json!({"enabled":true,"initial_lookback_days":7})).unwrap();
    let settings=dream.state().unwrap().settings.clone();let cancel=CancellationToken::new();
    dream.process("2099-01-01",&settings,&cancel).await.unwrap();
    let old_id=dream.state().unwrap().retry_batches[0].clone();
    let old=dream.read_batch(&old_id).unwrap();let original=std::fs::read(&old.inputs[0].path).unwrap();
    let mut new=fixture.raw(json!([{"role":"user","message_id":"new","content":"new conversation material","timestamp":now()}]));
    new["id"]=json!("conv_new_dream_material");
    Database::open(&fixture.data.join("conversations/default")).unwrap().import(&new,&json!({"title":"New"})).unwrap();
    dream.process("2099-01-02",&settings,&cancel).await.unwrap();
    dream.process("2099-01-02",&settings,&cancel).await.unwrap();
    let ids=dream.state().unwrap().retry_batches.clone();assert_eq!(ids.len(),2);
    let fresh=dream.read_batch(ids.iter().find(|id|**id!=old_id).unwrap()).unwrap();
    assert_eq!(fresh.inputs.len(),1);assert_eq!(fresh.inputs[0].conversation,"conv_new_dream_material");
    assert_eq!(std::fs::read(&old.inputs[0].path).unwrap(),original);
    assert!(dream.state().unwrap().cursors.is_empty());
    assert_eq!(std::fs::read_dir(fixture.data.join("asta/inbox")).unwrap().count(),2);
    dream.process("2099-01-03",&settings,&cancel).await.unwrap();
    dream.process("2099-01-03",&settings,&cancel).await.unwrap();
    assert_eq!(std::fs::read_dir(fixture.data.join("asta/inbox")).unwrap().count(),2);
    assert!(dream.prepare("2099-01-03").unwrap().is_none());
    let progress=dream.snapshot().unwrap()["progress"].clone();
    assert_eq!(progress["retry_batches"],2);
    assert!(progress["error"].is_string(),"An empty new scan must not hide failed work");
    drop(dream);
    let reopened=fixture.dream();
    assert_eq!(reopened.snapshot().unwrap()["progress"]["retry_batches"],2);
    assert!(reopened.snapshot().unwrap()["progress"]["error"].is_string());
    reopened.configure(&json!({"enabled":false})).unwrap();
    assert!(reopened.snapshot().unwrap()["progress"]["error"].is_null());
}

#[tokio::test]
async fn dream_missing_final_report_is_rebuilt_from_preserved_groups() {
    let fixture=Fixture::new();let dream=fixture.dream();let root=fixture.data.join("dream/batches/missing-report");
    let group_path=root.join("group-1.md");state::save_text(&group_path,"Preserved group evidence.").unwrap();
    let mut group=Unit::new("group-1".into(),vec![0]);group.report=Some(group_path.to_string_lossy().into_owned());
    let missing=root.join("report-1.md");let mut summary=Unit::new("summary-1".into(),vec![]);summary.report=Some(missing.to_string_lossy().into_owned());
    let batch=Batch{id:"missing-report".into(),created_at:now(),night:"2099-01-01".into(),inputs:vec![input(10)],groups:vec![group],summary,
        delivered_groups:BTreeSet::new(),generation:1,pending_delivery:Some("dream-missing-report-1".into()),complete:false,source_errors:vec![]};
    dream.save_batch(&batch).unwrap();{let mut saved=dream.state().unwrap();saved.active_batch=Some(batch.id);dream.persist(&saved).unwrap();}
    dream.process("2099-01-01",&Settings::default(),&CancellationToken::new()).await.unwrap();
    assert!(std::fs::read_to_string(&missing).unwrap().contains("Preserved group evidence."));
    assert!(fixture.data.join("asta/inbox/dream-missing-report-1.json").is_file());
    assert!(dream.read_batch("missing-report").unwrap().pending_delivery.is_none());
}

#[tokio::test]
async fn dream_stop_and_disable_do_not_replace_cancel_or_report_pause_as_failure() {
    let fixture=Fixture::new();let dream=fixture.dream();dream.configure(&json!({"enabled":true,"initial_lookback_days":7})).unwrap();
    let token=dream.0.cancel.lock().unwrap().clone();
    {let mut state=dream.state().unwrap();state.error=Some("earlier failure".into());dream.persist(&state).unwrap();}
    dream.configure(&json!({"enabled":false})).unwrap();assert!(token.is_cancelled());
    dream.tick(true).await.unwrap();assert!(dream.state().unwrap().error.is_none());
    dream.configure(&json!({"enabled":true})).unwrap();dream.0.stopping.store(true,std::sync::atomic::Ordering::SeqCst);
    dream.tick(true).await.unwrap();assert!(dream.state().unwrap().last_night.is_none());assert!(token.is_cancelled());
}

#[path = "asta_handoff.rs"]
mod asta_handoff;

#[path = "../2026-12-13_Dream持续轮询/polling.rs"]
mod polling;
