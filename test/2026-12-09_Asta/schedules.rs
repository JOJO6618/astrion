use super::*;
use crate::runtime::asta::{state,tests::Fixture};

#[path = "../2026-12-10_Asta子智能体模型/model_configuration.rs"]
mod model_configuration;

#[path = "../2026-12-13_Asta定时子智能体/dispatch.rs"]
mod plan_dispatch;

fn request()->ScheduleInvocation {ScheduleInvocation{run_id:"plan-occurrence-one".into(),schedule_id:"personal-one".into(),scheduled_for:"2026-12-09T00:00:00Z".into(),occurrence_key:"once".into(),principal:json!({}),definition:json!({"executor":"asta","revision":1,"name":"Personal task","message":"Inspect the task and report only changes"})}}
fn setup(fixture:&Fixture)->Asta {
    state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[{"model_name":"fixture","model_id":"fixture","url":"http://127.0.0.1:1","apikey":"synthetic"}]})).unwrap();
    let service=fixture.service(Runtime::open(&fixture.data).unwrap());service.configure(&json!({"enabled":true,"model":"fixture"})).unwrap();service
}

#[test]
fn asta_plan_starting_receipt_resumes_once_and_waits_for_consumption(){
    let fixture=Fixture::new();let service=setup(&fixture);let mut request=request();
    request.definition["notify_on_completion"] = json!(true);
    let path=service.plan_run_path(&request.run_id).unwrap();
    state::save(&path,&json!({"state":"starting","created_at":123.0,"run_id":request.run_id,"schedule_id":request.schedule_id,"definition":request.definition})).unwrap();
    service.start_plan(&request).unwrap();service.start_plan(&request).unwrap();
    assert_eq!(service.observe_plan(&request).unwrap().state,RunState::Waiting);
    let receipt:Value=state::load(&path).unwrap();assert_eq!(receipt["state"],"running");
    let message:Value=state::load(&service.0.root.join("inbox/schedule-plan-occurrence-one.json")).unwrap();assert_eq!(message["created_at"],123.0);
    let content = message["content"].as_str().unwrap();
    assert!(content.contains("任务开始时保持静默") && content.contains("notify: true"));
    assert!(content.contains(request.definition["message"].as_str().unwrap()));
    assert_eq!(std::fs::read_dir(service.0.root.join("inbox")).unwrap().count(),1);
    assert!(service.claim_notifications().unwrap()["data"].as_array().unwrap().is_empty());
    assert!(service.history(None,20).unwrap()["messages"].as_array().unwrap().is_empty(),"Machine plans never impersonate human input");
    service.cancel_plan(&request).unwrap();service.cancel_plan(&request).unwrap();
    let saved=service.state().unwrap();assert!(saved.canceled.contains("schedule-plan-occurrence-one"));assert!(!saved.consumed.contains("schedule-plan-occurrence-one"));drop(saved);
    assert_eq!(service.observe_plan(&request).unwrap().state,RunState::Stopped);
}

#[test]
fn asta_disabled_plan_remains_unadmitted_without_leaving_receipt(){
    let fixture=Fixture::new();let service=setup(&fixture);service.configure(&json!({"enabled":false})).unwrap();let request=request();
    assert!(service.start_plan(&request).unwrap_err().contains("disabled"));
    assert!(!service.plan_run_path(&request.run_id).unwrap().exists());
}

#[test]
fn asta_plan_recovery_revokes_inbox_without_changing_human_recovery_marker(){
    let fixture=Fixture::new();let service=setup(&fixture);let request=request();
    {let mut saved=service.state().unwrap();saved.welcomed=true;service.persist(&saved).unwrap();}
    service.start_plan(&request).unwrap();service.abandon_plan(&request).unwrap();service.abandon_plan(&request).unwrap();
    assert_eq!(service.observe_plan(&request).unwrap().state,RunState::Interrupted);
    service.flush().unwrap();assert_eq!(service.snapshot().unwrap()["running"],false);
    assert!(!service.state().unwrap().consumed.contains("schedule-plan-occurrence-one"));
    let receipt:Value=state::load(&service.plan_run_path(&request.run_id).unwrap()).unwrap();
    assert_eq!(receipt["workspace_id"],"asta");assert!(receipt["conversation_id"].as_str().unwrap().starts_with("conv_asta_"));
}

#[test]
fn asta_missing_receipt_has_visible_interruption_and_revokes_pending_delivery(){
    let fixture=Fixture::new();let service=setup(&fixture);let request=request();service.start_plan(&request).unwrap();
    std::fs::remove_file(service.plan_run_path(&request.run_id).unwrap()).unwrap();
    let observed=service.observe_plan(&request).unwrap();assert_eq!(observed.state,RunState::Interrupted);assert!(observed.reason.unwrap().contains("receipt"));
    assert!(service.state().unwrap().canceled.contains("schedule-plan-occurrence-one"));
}

#[test]
fn asta_lost_linked_conversation_is_interrupted_instead_of_waiting(){
    let fixture=Fixture::new();let service=setup(&fixture);let request=request();service.start_plan(&request).unwrap();
    let path=service.plan_run_path(&request.run_id).unwrap();let mut receipt:Value=state::load(&path).unwrap();
    receipt["runtime_task_id"]=json!("lost-task");state::save(&path,&receipt).unwrap();
    assert_eq!(service.observe_plan(&request).unwrap().state,RunState::Interrupted);
}

fn history(service:&Asta,marker:Value,extra:Vec<Value>) {
    let saved=service.state().unwrap().clone();let mut rows=vec![json!({"role":"user","message_id":"human","content":"human instruction"})];rows.extend(extra);
    let raw=json!({"id":saved.conversation_id,"created_at":"2026-12-09T00:00:00Z","updated_at":"2026-12-09T00:00:00Z","metadata":{"asta":true,"project_path":service.workspace().unwrap().path,"asta_active_task":marker},"messages":rows});
    service.0.runtime.store().unwrap().persist("asta",crate::legacy::LegacyDocument::from_value(raw).unwrap(),true).unwrap();
}

#[test]
fn asta_plan_owned_marker_is_revoked_and_human_marker_is_preserved() {
    for owned in [false,true] {
        let fixture=Fixture::new();let service=setup(&fixture);service.ensure_workspace().unwrap();let request=request();
        service.start_plan(&request).unwrap();
        let message=if owned{"schedule-plan-occurrence-one"}else{"human"};
        let marker=json!({"task_id":"lost-task","message_id":message,"created_at":1.0});history(&service,marker.clone(),vec![]);
        service.abandon_plan(&request).unwrap();
        let id=service.state().unwrap().conversation_id.clone();let(header,_)=service.0.runtime.store().unwrap().header("asta",&id).unwrap();
        assert_eq!(header["metadata"]["asta_active_task"],if owned{Value::Null}else{marker});
        service.recover_main(&service.state().unwrap().clone()).unwrap();
        assert_eq!(service.0.root.join("inbox/resume-lost-task.json").exists(),!owned);
    }
}

#[test]
fn asta_consumed_plan_cancel_survives_idle_parent_without_link_and_is_idempotent() {
    let fixture=Fixture::new();let service=setup(&fixture);service.ensure_workspace().unwrap();let request=request();service.start_plan(&request).unwrap();
    history(&service,json!({"task_id":"human-task","message_id":"human","created_at":1.0}),vec![json!({"role":"user","message_id":"schedule-plan-occurrence-one","content":"consumed schedule","metadata":{"source":"schedule"}})]);
    service.cancel_plan(&request).unwrap();service.cancel_plan(&request).unwrap();
    let path=service.0.root.join("inbox/cancel-plan-occurrence-one.json");let event:Value=state::load(&path).unwrap();assert_eq!(event["source"],"schedule_cancel");
    let id=service.state().unwrap().conversation_id.clone();let(header,_)=service.0.runtime.store().unwrap().header("asta",&id).unwrap();assert_eq!(header["metadata"]["asta_active_task"]["task_id"],"human-task");
    assert_eq!(std::fs::read_dir(service.0.root.join("inbox")).unwrap().filter_map(Result::ok).filter(|entry|entry.file_name().to_string_lossy().starts_with("cancel-")).count(),1);
}

#[test]
fn asta_duplicate_consumed_delivery_repairs_owned_receipt_without_launching() {
    let fixture=Fixture::new();let service=setup(&fixture);let workspace=service.ensure_workspace().unwrap();let request=request();service.start_plan(&request).unwrap();
    let id="schedule-plan-occurrence-one";history(&service,json!({"task_id":"recovered-task","message_id":id,"created_at":1.0}),vec![json!({"role":"user","message_id":id,"content":"already consumed"})]);
    let item:Value=state::load(&service.0.root.join(format!("inbox/{id}.json"))).unwrap();let saved=service.state().unwrap().clone();let model=service.model_for(&saved.settings).unwrap();
    assert!(service.0.runtime.deliver_asta(&workspace,&saved,&item,model).unwrap());
    let receipt:Value=state::load(&service.plan_run_path(&request.run_id).unwrap()).unwrap();assert_eq!(receipt["runtime_task_id"],"recovered-task");assert_eq!(receipt["owns_task"],true);assert!(service.0.runtime.store().unwrap().tasks.is_empty());
}

#[test]
fn asta_corrupt_queued_receipt_fails_instead_of_deferring_forever() {
    use crate::schedules::{ScheduleAdapter,RuntimeScheduleAdapter,WorkspaceOption,StartError};
    let fixture=Fixture::new();let service=setup(&fixture);let request=request();
    let path=service.plan_run_path(&request.run_id).unwrap();std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(&path,b"{invalid").unwrap();
    let adapter=RuntimeScheduleAdapter::new(service.0.runtime.clone(),WorkspaceOption{id:"default".into(),label:"Default".into()},&fixture.project,fixture.catalog(),None).unwrap();
    assert!(matches!(adapter.start(&request),Err(StartError::Failed(_))));
    assert!(!service.0.root.join("inbox/schedule-plan-occurrence-one.json").exists());
}

#[test]
fn asta_scheduler_owner_restart_revokes_active_but_keeps_queued_occurrence() {
    use crate::schedules::{ScheduleService,RuntimeScheduleAdapter,WorkspaceOption};
    let fixture=Fixture::new();let service=setup(&fixture);
    {let mut saved=service.state().unwrap();saved.welcomed=true;service.persist(&saved).unwrap();}
    let open=|service:&Asta|ScheduleService::open(&fixture.data,std::sync::Arc::new(RuntimeScheduleAdapter::new(service.0.runtime.clone(),WorkspaceOption{id:"default".into(),label:"Default".into()},&fixture.project,fixture.catalog(),None).unwrap())).unwrap();
    let schedules=open(&service);let owner=schedules.acquire_owner().unwrap();
    let plan=schedules.submit_asta(&json!({"executor":"asta","message":"inspect","schedule":{"type":"daily","timezone":"UTC","times":["09:00"]}}),&Value::Null,false,"conv-fixture","plan.yml").unwrap();let plan_id=plan["definition"]["id"].as_str().unwrap();
    let active=schedules.manage(plan_id,"run",None,None,Some("active")).unwrap();let active_id=active["id"].as_str().unwrap();owner.tick(jiff::Timestamp::now()).unwrap();
    assert_eq!(schedules.runs(plan_id).unwrap()[0]["state"],"running");
    let queued=schedules.manage(plan_id,"run",None,None,Some("queued")).unwrap();let queued_id=queued["id"].as_str().unwrap();
    let conversation=service.state().unwrap().conversation_id.clone();
    drop(owner);drop(schedules);drop(service);
    let runtime=Runtime::open(&fixture.data).unwrap();let service=fixture.service(runtime);let schedules=open(&service);let owner=schedules.acquire_owner().unwrap();
    let runs=schedules.runs(plan_id).unwrap();let rows=runs.as_array().unwrap();assert_eq!(rows.iter().find(|row|row["id"]==active_id).unwrap()["state"],"interrupted");assert_eq!(rows.iter().find(|row|row["id"]==queued_id).unwrap()["state"],"queued");
    assert!(service.state().unwrap().canceled.contains(&format!("schedule-{active_id}")));assert_eq!(service.state().unwrap().conversation_id,conversation);
    service.flush().unwrap();assert!(service.0.runtime.store().unwrap().tasks.is_empty());
    owner.tick(jiff::Timestamp::now()).unwrap();assert!(service.0.root.join(format!("inbox/schedule-{queued_id}.json")).is_file());
}

#[path="busy_plans.rs"]
mod busy_plans;
