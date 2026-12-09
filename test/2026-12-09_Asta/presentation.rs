use super::*;
use crate::runtime::asta::{state,tests::Fixture};
use crate::runtime::Runtime;
use crate::tools::read_file::ReadFile;
use crate::schedules::{ScheduleService,RuntimeScheduleAdapter,WorkspaceOption};
use std::sync::Arc;

fn setup(fixture:&Fixture)->Asta {
    state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[{"model_name":"fixture","model_id":"fixture","url":"http://127.0.0.1:1","apikey":"synthetic"}]})).unwrap();
    let service=fixture.service(Runtime::open(&fixture.data).unwrap());
    service.configure(&json!({"enabled":true,"model":"fixture"})).unwrap();service
}
fn png()->Vec<u8>{
    let mut output=std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(1,1).write_to(&mut output,image::ImageFormat::Png).unwrap();output.into_inner()
}
fn register_task(service:&Asta){
    let(saved,_)=tokio::sync::oneshot::channel();let state=service.state().unwrap().clone();
    let mut task=crate::runtime::store::Task::new(crate::runtime::store::TaskStart{id:"task".into(),created_at:1.0,message:"fixture".into(),model_key:Some("fixture".into()),message_source:None},"asta",state.conversation_id,saved);
    task.asta = true;
    task.asta_activity = Some(crate::runtime::asta::activity::Tracker::new(service.0.activity.clone()));
    service.0.runtime.store().unwrap().tasks.insert("task".into(), task);
}

#[test]
fn asta_material_capabilities_keep_runtime_private_and_reject_links(){
    let fixture=Fixture::new();let service=setup(&fixture);
    for namespace in ["asta/memory","asta/archives","chat/memory","dream/batches"] {
        let root=fixture.data.join(namespace);std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("note.txt"),b"material").unwrap();
        let reader=service.file_reader(&root).unwrap();assert_eq!(reader.read_bytes("note.txt").unwrap(),b"material");
        assert!(reader.read_bytes("../state.json").is_err());
        assert!(ReadFile::open(&root,&fixture.data).is_err(),"Ordinary tools must still refuse runtime data");
        std::fs::write(root.join("picture.png"),png()).unwrap();
        let result=crate::tools::media::execute_with_reader(&fixture.data,&reader,crate::tools::media::READ,"picture.png",true,false);
        assert_eq!(result["success"],true);assert_eq!(result["media_ref"]["kind"],"image");
        #[cfg(unix)] {
            std::os::unix::fs::symlink(root.join("note.txt"),root.join("linked.txt")).unwrap();
            assert!(reader.read_bytes("linked.txt").is_err());
            std::fs::hard_link(root.join("note.txt"),root.join("hard.txt")).unwrap();
            assert!(reader.read_bytes("hard.txt").is_err());
        }
    }
    for namespace in ["","asta","asta/inbox","asta/state","dream"] {
        let root=fixture.data.join(namespace);std::fs::create_dir_all(&root).unwrap();assert!(service.file_reader(&root).is_err(),"{namespace}");
    }
    assert!(service.authorized_file("",fixture.data.join("asta/state.json").to_str().unwrap(),false).is_err());
}

#[test]
fn asta_visible_sends_are_idempotent_typed_and_validate_uploaded_media(){
    let fixture=Fixture::new();let service=setup(&fixture);register_task(&service);
    let payload=json!({"message_id":"fake","message":"bad media","images":[{"media_id":"invented","store_path":"anything"}]});
    assert!(service.accept_user(&payload).is_err());assert!(service.history(None,20).unwrap()["messages"].as_array().unwrap().is_empty());
    let reference=crate::runtime::guidance::media::store_verified_media(&fixture.data,&png(),"image/png","image",None).unwrap();
    service.accept_user(&json!({"message_id":"real","message":"photo","images":[reference.clone()]})).unwrap();
    assert!(service.accept_user(&json!({"message_id":"wrong-kind","message":"video","videos":[reference]})).is_err());
    assert!(service.send_message("task","mixed",&json!({"type":"text","text":"intro","card":{"type":"avatar"}})).is_err());
    let intro=service.send_message("task","intro",&json!({"type":"text","text":"Here is a choice"})).unwrap();
    assert_eq!(service.send_message("task","intro",&json!({"type":"text","text":"Here is a choice"})).unwrap()["duplicate"],true);
    let question=service.send_message("task","question",&json!({"type":"card","card":{"type":"ask_user","question":"Choose","options":["Keep original text  ","Second"]}})).unwrap();
    let answer=service.answer_card(question["message_id"].as_str().unwrap(),0).unwrap();
    assert_eq!(answer["message"]["text"],"Keep original text  ");
    assert_eq!(answer["card_message"]["answer"],0);
    assert_eq!(answer["card_message"]["id"],question["message_id"]);
    assert_eq!(service.answer_card(question["message_id"].as_str().unwrap(),1).unwrap()["duplicate"],true);
    let rows=service.history(None,20).unwrap();let rows=rows["messages"].as_array().unwrap();
    assert_eq!(rows.len(),4);assert_eq!(rows[1]["id"],intro["message_id"]);assert_eq!(rows[2]["id"],question["message_id"]);
    assert_eq!(rows[2]["answer"],0);assert_eq!(rows[3]["text"],"Keep original text  ");
    assert!(service.send_message("task","bad-card",&json!({"type":"card","card":{"type":"approval"}})).is_err());
    assert!(service.send_message("task","bad-settings",&json!({"type":"card","card":{"type":"settings","section":"tools"}})).is_err());
}

#[tokio::test]
async fn asta_plan_card_enable_checks_displayed_revision_over_http(){
    use tower::ServiceExt;use axum::{body::Body,http::Request};
    let fixture=Fixture::new();let service=setup(&fixture);register_task(&service);
    let adapter=RuntimeScheduleAdapter::new(service.0.runtime.clone(),WorkspaceOption{id:"default".into(),label:"Default".into()},&fixture.project,fixture.catalog(),None).unwrap();
    let schedules=ScheduleService::open(&fixture.data,Arc::new(adapter)).unwrap();service.0.runtime.set_schedule_service(&schedules);
    let input=json!({"executor":"asta","message":"Inspect","schedule":{"type":"daily","timezone":"UTC","times":["09:00"]}});
    let plan=schedules.submit_asta(&input,&Value::Null,false,"conv-fixture","plan.yml").unwrap();let mut definition=plan["definition"].clone();let plan_id=definition["id"].as_str().unwrap().to_owned();
    let result=service.send_message("task","plan",&json!({"type":"card","card":{"type":"schedule","schedule_id":plan_id}})).unwrap();let card=result["message_id"].as_str().unwrap();
    assert_eq!(service.0.timeline.get(card).unwrap().unwrap()["card"]["revision"],1);
    definition["message"]=json!("Updated instructions");schedules.submit_asta(&definition,&Value::Null,true,"conv-fixture","plan.yml").unwrap();
    let response=service.router().oneshot(Request::post(format!("/api/asta/cards/{card}/enable")).header("content-type","application/json").body(Body::from("{\"revision\":1}")).unwrap()).await.unwrap();
    assert_eq!(response.status(),409);assert_eq!(schedules.detail(&plan_id).unwrap()["definition"]["enabled"],false);
    assert_eq!(service.card_details(card).unwrap()["plan"]["definition"]["revision"],2);
    service.enable_plan_card(card,2).unwrap();
    let enabled=schedules.detail(&plan_id).unwrap();
    assert_eq!(enabled["definition"]["enabled"],true);
    assert_eq!(enabled["definition"]["revision"],3);
    service.enable_plan_card(card,3).unwrap();
    assert_eq!(schedules.detail(&plan_id).unwrap()["definition"]["revision"],3);
    assert_eq!(service.enable_plan_card(card,2).unwrap_err().status,409);
    let source:String=rusqlite::Connection::open(fixture.data.join("scheduled_tasks.sqlite3")).unwrap().query_row("SELECT source FROM plans WHERE id=?",[&plan_id],|row|row.get(0)).unwrap();assert_eq!(serde_json::from_str::<Value>(&source).unwrap()["kind"],"asta");
    let scope=crate::schedules::AgentScheduleScope{workspace:"default".into(),conversation:"conv-agent".into(),permission:crate::approval::PermissionMode::Unrestricted,execution:crate::approval::ExecutionMode::Sandbox,network:"full".into()};
    let override_input=json!({"id":plan_id,"revision":2,"name":"other","message":"override","target":{"workspace_id":"default"},"schedule":{"type":"daily","timezone":"UTC","times":["09:00"]}});
    assert_eq!(schedules.submit_agent(&scope,"plan.json",override_input.to_string().as_bytes(),true).unwrap_err().status,403);
    schedules.manage(&plan_id,"delete",None,None,None).unwrap();assert_eq!(service.card_details(card).unwrap()["deleted"],true);
}

#[test]
fn asta_unadmitted_welcome_retry_keeps_one_stable_event(){
    let fixture=Fixture::new();let service=setup(&fixture);let id=format!("welcome-{}",service.state().unwrap().conversation_id);
    service.queue(&json!({"id":id,"source":"welcome","created_at":1,"content":"welcome fixture"})).unwrap();
    {let mut saved=service.state().unwrap();saved.error=Some("Model unavailable".into());service.persist(&saved).unwrap();}
    service.retry_welcome().unwrap();
    assert_eq!(std::fs::read_dir(service.0.root.join("inbox")).unwrap().count(),1);
    assert!(!service.state().unwrap().consumed.contains(&id));
}

#[tokio::test]
async fn asta_command_activity_projects_before_execution_and_rejects_other_process_tools() {
    let fixture=Fixture::new();let service=setup(&fixture);register_task(&service);
    let runtime=&service.0.runtime;
    let missing=runtime.execute_process_tool("task","missing","run_command",json!({"command":"unused","timeout":1}),&[]).await.unwrap();
    assert_eq!(missing["success"],false);assert!(missing["error"].as_str().unwrap().contains("activity"));
    let (_, mut frames) = service.subscribe_activity().unwrap();
    for activity in ["read", "write", "search", "execute"] {
        let args = json!({"intent":"fixture command","activity":activity,"command":"unused","timeout":0});
        runtime.emit("task", "tool_start", json!({"id":activity,"name":"run_command","arguments":args})).unwrap();
        let first = frames.try_recv().unwrap().activity;
        assert_eq!(json!(first), json!({"state":"tool","activity":activity,"intent":"fixture command","tool":"run_command"}));
        runtime.emit("task", "tool_start", json!({"id":"send","name":"send_message_to_user","arguments":{"intent":"Deliver result"}})).unwrap();
        assert!(frames.try_recv().is_err());
        // Invalid timeout stops before spawning a process.
        let result = runtime.execute_process_tool("task", activity, "run_command", args, &[]).await.unwrap();
        assert_eq!(result["success"], false);
        runtime.record_asta_activity("task", "asta_tool_end", &json!({"id":activity})).unwrap();
        let message_id = crate::runtime::asta::messages::message_id("task", "send");
        assert_eq!(json!(frames.try_recv().unwrap().activity), json!({"state":"tool","activity":null,"intent":"Deliver result","tool":"send_message_to_user","message_id":message_id}));
        runtime.record_asta_activity("task", "asta_tool_end", &json!({"id":"send"})).unwrap();
        assert!(frames.try_recv().unwrap().activity.is_none());
    }
    runtime.emit("task", "api_request_start", json!({})).unwrap();
    assert_eq!(frames.try_recv().unwrap().activity, Some(crate::runtime::asta::activity::Activity::Wait));
    runtime.store().unwrap().tasks.get_mut("task").unwrap().finish_asta_activity();
    let finished = frames.try_recv().unwrap();
    assert!(finished.task_id.is_none());
    assert!(finished.activity.is_none());
    let other=runtime.execute_process_tool("task","terminal","terminal_session",json!({"action":"open","session_name":"forbidden"}),&[]).await.unwrap();
    assert_eq!(other["success"],false);assert!(other["error"].as_str().unwrap().contains("not available to Asta"));
}
