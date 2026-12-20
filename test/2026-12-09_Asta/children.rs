use super::*;
use serde_json::json;
use std::sync::atomic::{AtomicBool,AtomicUsize,Ordering};
use crate::sub_agents::{execution::{Create,Parent},scope::{ParentAccess,ChildScope},SubAgents};
use crate::runtime::{Runtime,ModelConfig};

struct Fixture{root:PathBuf,data:PathBuf,parent:Parent,runtime:Runtime,children:SubAgents,catalog:CatalogSource}
impl Fixture{
    fn new()->Self{
        let root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/2026-12-09_Asta").join(format!("children-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("workspace")).unwrap();std::fs::create_dir_all(root.join("config")).unwrap();
        let root=root.canonicalize().unwrap();let data=root.join("data");
        let runtime=Runtime::open(&data).unwrap();let project=root.join("workspace");runtime.bind_workspace("fixture",&project).unwrap();
        let catalog=CatalogSource::with_paths(&root,&root.join("config"),&data);
        let children=SubAgents::new(&data,runtime.clone()).with_catalog(catalog.clone(),None);
        Self{root,data,parent:Parent{workspace_id:"fixture".into(),root:project,conversation_id:"conv_asta_children".into()},runtime,children,catalog}
    }
    fn create(&self,model:&ModelConfig,index:usize,timeout:Option<u64>){
        self.children.create(&self.parent,Create{model,access:ParentAccess{limited:false,direct:false,unrestricted:true},owner:"host",remote:None,execution_root:None,reasoning_effort:None,
            metadata:&json!({"asta":true}),authorize_worktree:&|_,_|Err("unexpected worktree".into()),
            args:&json!({"name":format!("child-{index}"),"summary":"fixture","task":"read only","intelligence":"same","access_level":"workspace_readonly","browser_enabled":false,"timeout_seconds":timeout})}).unwrap();
    }
}
impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}

#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn asta_children_limit_running_requests_to_fifty_and_cancel_waiters(){
    use axum::{Router,routing::post};
    let fixture=Fixture::new();let active=Arc::new(AtomicUsize::new(0));let maximum=Arc::new(AtomicUsize::new(0));let calls=Arc::new(AtomicUsize::new(0));let release=Arc::new(AtomicBool::new(false));
    let app=Router::new().route("/chat/completions",post({let active=active.clone();let maximum=maximum.clone();let calls=calls.clone();let release=release.clone();move||{
        let active=active.clone();let maximum=maximum.clone();let calls=calls.clone();let release=release.clone();async move{
            let count=active.fetch_add(1,Ordering::SeqCst)+1;maximum.fetch_max(count,Ordering::SeqCst);calls.fetch_add(1,Ordering::SeqCst);
            while !release.load(Ordering::SeqCst){tokio::time::sleep(Duration::from_millis(5)).await;}
            active.fetch_sub(1,Ordering::SeqCst);
            ([("content-type","text/event-stream")],"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"done\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n")
        }
    }}));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let model=ModelConfig::fixed(format!("http://{}/chat/completions",listener.local_addr().unwrap()),None,"fixture".into());
    let server=tokio::spawn(async move{axum::serve(listener,app).await.unwrap();});
    // Admit the first fifty before creating named waiters; spawn order alone
    // does not imply semaphore acquisition order.
    for index in 0..50{fixture.create(&model,index,None);}
    tokio::time::timeout(Duration::from_secs(15),async{while calls.load(Ordering::SeqCst)<50{tokio::time::sleep(Duration::from_millis(10)).await;}}).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst),50);
    fixture.create(&model,50,Some(1));fixture.create(&model,51,Some(1));
    tokio::time::timeout(Duration::from_secs(5),async {loop {
        let state=fixture.children.status(&fixture.parent,&json!({"names":["child-50","child-51"]})).unwrap();
        if state["results"].as_array().unwrap().iter().all(|row|row["waiting_for_slot"]==true){break;}
        tokio::time::sleep(Duration::from_millis(5)).await;
    }}).await.unwrap();
    let state=fixture.children.status(&fixture.parent,&json!({})).unwrap();
    assert_eq!(state["results"].as_array().unwrap().iter().filter(|row|row["waiting_for_slot"]==true).count(),2);
    fixture.children.stop_named(&fixture.parent,&json!({"name":"child-51"}),false).unwrap();
    tokio::time::sleep(Duration::from_millis(1100)).await;
    release.store(true,Ordering::SeqCst);
    tokio::time::timeout(Duration::from_secs(15),async{loop{let state=fixture.children.status(&fixture.parent,&json!({})).unwrap();if state["results"].as_array().unwrap().iter().all(|row|row["status"]=="idle"){break;}tokio::time::sleep(Duration::from_millis(10)).await;}}).await.unwrap();
    assert_eq!(maximum.load(Ordering::SeqCst),50);assert_eq!(calls.load(Ordering::SeqCst),51);
    let state=fixture.children.status(&fixture.parent,&json!({"names":["child-50","child-51"]})).unwrap();
    assert_eq!(state["results"][0]["end_reason"],"completed");assert_eq!(state["results"][1]["end_reason"],"stopped");
    let other=Parent{workspace_id:"asta".into(),conversation_id:fixture.parent.conversation_id.clone(),root:fixture.root.clone()};
    assert_eq!(fixture.children.status(&other,&json!({})).unwrap()["results"].as_array().unwrap().len(),52);
    server.abort();
}

#[tokio::test]
async fn asta_readonly_child_rejects_native_write_and_has_readonly_process_scope(){
    let fixture=Fixture::new();fixture.children.execution.shutting_down.store(true,Ordering::Release);
    let model=ModelConfig::fixed("http://127.0.0.1:1/chat/completions".into(),None,"fixture".into());fixture.create(&model,0,None);
    let doc=fixture.children.registry.document().unwrap();let(id,record)=doc["tasks"].as_object().unwrap().iter().next().unwrap();
    let scope=ChildScope::bind(record.as_object().unwrap(),"fixture",&fixture.parent.root,&fixture.data).unwrap();
    assert!(!scope.process_scope(id).unwrap().0.access.write);
    assert!(scope.write(&fixture.runtime,&fixture.data,None,"call","write_file",json!({"file_path":"no.txt","content":"forbidden"}),&[]).is_err());
    assert!(!fixture.parent.root.join("no.txt").exists());
}

#[tokio::test]
async fn asta_plan_cancellation_clears_idle_pending_and_next_run_reuses_instance(){
    use axum::{Router,routing::post};
    let fixture=Fixture::new();let requests=Arc::new(Mutex::new(Vec::<Value>::new()));
    let app=Router::new().route("/chat/completions",post({let requests=requests.clone();move|axum::Json(body):axum::Json<Value>|{requests.lock().unwrap().push(body);async{
        ([("content-type","text/event-stream")],"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"done\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n")
    }}}));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let model=ModelConfig::fixed(format!("http://{}/chat/completions",listener.local_addr().unwrap()),None,"fixture".into());
    let server=tokio::spawn(async move{axum::serve(listener,app).await.unwrap();});
    fixture.children.execution.shutting_down.store(true,Ordering::Release);fixture.create(&model,0,None);
    let id={let state=fixture.children.parent_state(&fixture.parent.conversation_id).unwrap();let _live=state.lock().unwrap();let mut doc=fixture.children.registry.parent_document(&fixture.parent.conversation_id).unwrap();let id=doc["tasks"].as_object().unwrap().keys().next().unwrap().clone();
        doc["tasks"][&id]["asta_schedule"]=json!({"schedule_id":"plan","run_id":"old"});fixture.children.registry.store(&doc,Some(&id)).unwrap();id};
    fixture.children.cancel_schedule(&fixture.parent,"child-0","other").unwrap();
    assert!(!fixture.children.registry.document().unwrap()["tasks"][&id]["pending_work"].as_array().unwrap().is_empty());
    fixture.children.cancel_schedule(&fixture.parent,"child-0","old").unwrap();fixture.children.cancel_schedule(&fixture.parent,"child-0","old").unwrap();
    {let state=fixture.children.parent_state(&fixture.parent.conversation_id).unwrap();let mut live=state.lock().unwrap();fixture.children.execution.shutting_down.store(false,Ordering::Release);let mut doc=fixture.children.registry.parent_document(&fixture.parent.conversation_id).unwrap();
        assert_eq!(doc["tasks"][&id]["pending_work"],json!([]));assert_eq!(doc["tasks"][&id]["work_paused"],true);assert_eq!(doc["tasks"][&id]["status"],"idle");
        fixture.children.launch_locked(&mut live,&mut doc,&fixture.parent,&id).unwrap();assert!(!live.workers.contains_key(&id));}
    assert!(requests.lock().unwrap().is_empty());
    fixture.children.send_schedule(&fixture.parent,&json!({"name":"child-0","message":"NEW occurrence only"}),&json!({"schedule_id":"plan","run_id":"next","notify_on_completion":true})).unwrap();
    tokio::time::timeout(Duration::from_secs(10),async{loop{if fixture.children.status(&fixture.parent,&json!({"names":["child-0"]})).unwrap()["results"][0]["end_reason"]=="completed"{break;}tokio::time::sleep(Duration::from_millis(10)).await;}}).await.unwrap();
    let requests=requests.lock().unwrap();assert_eq!(requests.len(),1);assert!(requests[0].to_string().contains("NEW occurrence only"));assert!(!requests[0].to_string().contains("任务：fixture\\n\\nread only"));
    assert!(!requests[0].to_string().contains("notify: true"));
    let document = fixture.children.registry.document().unwrap();
    assert_eq!(document["tasks"].as_object().unwrap().len(), 1);
    let report = document["states"][&fixture.parent.conversation_id]["pending_master_messages"][0].as_str().unwrap();
    assert!(report.contains("notify: true") && report.contains("run_id=\"next\""));
    server.abort();
}

#[tokio::test]
async fn asta_schedule_cancel_does_not_revive_terminated_child() {
    let fixture=Fixture::new();fixture.children.execution.shutting_down.store(true,Ordering::Release);
    let model=ModelConfig::fixed("http://127.0.0.1:1/chat/completions".into(),None,"fixture".into());fixture.create(&model,0,None);
    {let mut doc=fixture.children.registry.parent_document(&fixture.parent.conversation_id).unwrap();let id=doc["tasks"].as_object().unwrap().keys().next().unwrap().clone();doc["tasks"][&id]["asta_schedule"]=json!({"run_id":"old"});fixture.children.registry.store(&doc,Some(&id)).unwrap();}
    fixture.children.stop_named(&fixture.parent,&json!({"name":"child-0"}),true).unwrap();
    fixture.children.cancel_schedule(&fixture.parent,"child-0","old").unwrap();
    assert_eq!(fixture.children.status(&fixture.parent,&json!({"names":["child-0"]})).unwrap()["results"][0]["status"],"terminated");
    assert!(fixture.children.send_schedule(&fixture.parent,&json!({"name":"child-0","message":"next"}),&json!({"run_id":"new"})).is_err());
}

#[path = "child_transport.rs"]
mod child_transport;

#[path = "../2026-12-13_Asta定时子智能体/slots.rs"]
mod plan_slots;
