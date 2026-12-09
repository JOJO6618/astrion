use super::*;
use crate::schedules::{ScheduleAdapter,StartError,Admission,Observation,ScheduleInvocation};
use std::sync::{Arc,atomic::{AtomicBool,Ordering}};
struct Adapter { fail: AtomicBool }
impl ScheduleAdapter for Adapter {
    fn validate(&self,_:&Value,_:&Value)->Result<Option<Value>>{Ok(Some(json!({})))}
    fn start(&self,run:&ScheduleInvocation)->std::result::Result<Admission,StartError>{Ok(Admission{task_id:run.run_id.clone(),conversation_id:"conv-fixture".into()})}
    fn observe(&self,_:&ScheduleInvocation,_:&Admission)->Result<Observation>{Ok(Observation::new(if self.fail.load(Ordering::SeqCst){RunState::Running}else{RunState::Stopped}))}
    fn cancel(&self,_:&ScheduleInvocation,_:&Admission)->Result<()>{if self.fail.load(Ordering::SeqCst){Err(ScheduleError::unavailable("fixture cancel error"))}else{Ok(())}}
}
#[test]
fn asta_scheduler_cancel_failure_is_visible_and_retried() {
    let root=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/2026-12-09_Asta").join(format!("scheduler-{}",uuid::Uuid::new_v4()));
    let adapter=Arc::new(Adapter{fail:AtomicBool::new(true)});let service=ScheduleService::open(&root,adapter.clone()).unwrap();let owner=service.acquire_owner().unwrap();
    let plan=service.submit(&HostPrincipal::new(None),&json!({"schema_version":1,"id":"fixture-plan","name":"Fixture","message":"inspect","target":{"workspace_id":"fixture"},"schedule":{"type":"daily","timezone":"UTC","times":["09:00"]}}),&Value::Null,false).unwrap();let id=plan["definition"]["id"].as_str().unwrap();
    let run=service.manage(id,"run",None,None,Some("one")).unwrap();let run_id=run["id"].as_str().unwrap();owner.tick(Timestamp::now()).unwrap();
    service.manage(id,"stop",None,Some(run_id),None).unwrap();owner.tick(Timestamp::now()).unwrap();
    let runs=service.runs(id).unwrap();assert_eq!(runs[0]["state"],"stopping");assert!(runs[0]["reason"].as_str().unwrap().contains("fixture cancel error"));
    adapter.fail.store(false,Ordering::SeqCst);owner.tick(Timestamp::now()).unwrap();
    assert_eq!(service.runs(id).unwrap()[0]["state"],"stopped");
    drop(owner);drop(service);let _=std::fs::remove_dir_all(root);
}
