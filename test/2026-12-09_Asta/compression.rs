use super::*;
use super::super::tests::Fixture;
use std::sync::{Arc,Mutex};
use axum::{Router,routing::post};

async fn fixture(fail_first:bool)->(Fixture,Asta,ModelConfig,Arc<Mutex<Vec<Value>>>,tokio::task::JoinHandle<()>) {
    let fixture=Fixture::new();let runtime=super::super::Runtime::open(&fixture.data).unwrap();let service=fixture.service(runtime.clone());service.ensure_workspace().unwrap();
    {let mut state=service.state().unwrap();state.settings.enabled=true;state.welcomed=true;service.persist(&state).unwrap();}
    let saved=service.state().unwrap().clone();
    let raw=json!({"id":saved.conversation_id,"created_at":"2026-12-09T00:00:00Z","updated_at":"2026-12-09T00:00:00Z","title":"Asta",
        "metadata":{"asta":true,"project_path":fixture.project,"frozen_system_prompt":"ORIGINAL FROZEN SYSTEM","external_session_id":"stable-external"},
        "messages":[{"role":"user","content":"original human","message_id":"human-one"},{"role":"assistant","content":"internal hidden"}],"token_statistics":{"current_context_tokens":155000}});
    runtime.store().unwrap().persist("asta",LegacyDocument::from_value(raw).unwrap(),true).unwrap();
    service.0.timeline.put("human-one",json!({"role":"user","text":"original human","created_at":100})).unwrap();
    service.0.timeline.put("sent-one",json!({"role":"assistant","text":"actually sent","status":"sent","created_at":101})).unwrap();
    service.0.timeline.put("interrupted",json!({"role":"assistant","text":"not delivered","status":"interrupted"})).unwrap();
    let bodies=Arc::new(Mutex::new(Vec::<Value>::new()));
    let barrier=Arc::new(tokio::sync::Barrier::new(4));
    let handler={let bodies=bodies.clone();let barrier=barrier.clone();move|axum::Json(body):axum::Json<Value>|{
        let chat=body["messages"].is_array();let barrier=barrier.clone();
        let rows=if chat{&body["messages"]}else{&body["input"]};
        let content=&rows.as_array().unwrap().last().unwrap()["content"];
        let text=content.as_str().or_else(||content[0]["text"].as_str()).expect("lane prompt text");
        let index=PROMPTS.iter().position(|prompt|(1..=2).any(|round|crate::message_origin::event("summary_request", &prompt.replace("{compression_index}",&round.to_string()))==text)).expect("known lane prompt for first or second compression");
        bodies.lock().unwrap().push(body);
        async move{
            tokio::time::timeout(std::time::Duration::from_secs(10),barrier.wait()).await.expect("all four requests must be in flight together");
            if fail_first&&index==0{return(axum::http::StatusCode::UNAUTHORIZED,[("content-type","application/json")],"{\"error\":{\"message\":\"fixture invalid_api_key\"}}".into());}
            let delta=if chat{json!({"choices":[{"index":0,"delta":{"content":format!("summary lane {}",index+1)},"finish_reason":null}]})}else{json!({"type":"response.output_text.delta","delta":format!("summary lane {}",index+1)})};
            let done=if chat{json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":8,"total_tokens":108}})}else{json!({"type":"response.completed","response":{"output":[],"usage":{"input_tokens":100,"output_tokens":8,"total_tokens":108}}})};
            (axum::http::StatusCode::OK,[("content-type","text/event-stream")],format!("data: {delta}\n\ndata: {done}\n\n"))
        }
    }};
    let app=Router::new().route("/responses",post(handler.clone())).route("/responses/chat/completions",post(handler));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let model=ModelConfig::fixed(format!("http://{}/responses",listener.local_addr().unwrap()),None,"fixture".into());
    let server=tokio::spawn(async move{axum::serve(listener,app).await.unwrap();});
    (fixture,service,model,bodies,server)
}

#[tokio::test]
async fn asta_four_lanes_keep_identical_prefix_cache_identity_and_late_input(){
    let(fixture,service,model,bodies,server)=fixture(false).await;
    let snapshot=service.prepare_compression(&model,None).unwrap();
    crate::dream::state::save_text(&service.memory_path(),"1. LATEST MEMORY AFTER SNAPSHOT").unwrap();
    service.accept_user(&json!({"message_id":"late-user","message":"arrived while summarizing"})).unwrap();
    let saved=service.state().unwrap().clone();
    service.0.runtime.store().unwrap().append_messages("asta",&saved.conversation_id,vec![json!({"role":"user","message_id":"late-durable","content":"new durable suffix"})],super::super::super::now(),None,None).unwrap();
    let next=service.compress(None,&model,None).await.unwrap().unwrap();
    let requests=bodies.lock().unwrap();assert_eq!(requests.len(),4);
    for request in requests.iter(){assert_eq!(request["prompt_cache_key"],saved.conversation_id);assert_eq!(request["tools"],requests[0]["tools"]);}
    let prefix=|request:&Value|{let mut input=request["input"].as_array().unwrap().clone();input.pop();input};
    assert!(requests.iter().all(|request|prefix(request)==prefix(&requests[0])));
    assert!(requests[0].to_string().contains("ORIGINAL FROZEN SYSTEM"));assert!(!requests[0].to_string().contains("LATEST MEMORY"));drop(requests);
    let text=serde_json::to_string(&next).unwrap();assert!(text.contains("summary lane 1"));assert!(!text.contains("summary lane 2"));assert!(text.contains("new durable suffix"));assert!(text.contains("LATEST MEMORY AFTER SNAPSHOT"));
    let raw=service.0.runtime.store().unwrap().read("asta",&saved.conversation_id).unwrap().into_raw();assert_eq!(raw["metadata"]["external_session_id"],"stable-external");
    let rows=raw["messages"].as_array().unwrap();let handoff=rows.iter().position(|row|row["metadata"]["message_source"]=="compression_handoff").unwrap();let late=rows.iter().position(|row|row["message_id"]=="late-durable").unwrap();assert!(handoff<late);
    let directory=fixture.data.join("asta/archives/compact-000001");for name in NAMES{assert!(directory.join(name).is_file());}
    let archive=std::fs::read_to_string(directory.join("visible-original.md")).unwrap();assert!(archive.contains("original human"));assert!(archive.contains("actually sent"));assert!(!archive.contains("not delivered"));assert!(!archive.contains("internal hidden"));assert!(!archive.contains("arrived while"));
    assert!(fixture.data.join("asta/inbox/late-user.json").is_file());assert!(snapshot.timeline_through<service.0.timeline.last_sequence().unwrap());
    server.abort();
}

#[tokio::test]
async fn asta_failed_continuation_preserves_history_while_other_lanes_archive(){
    let(fixture,service,model,bodies,server)=fixture(true).await;
    let id=service.state().unwrap().conversation_id.clone();let before=service.0.runtime.store().unwrap().read("asta",&id).unwrap().into_raw();
    assert!(service.compress(None,&model,None).await.is_err());assert_eq!(bodies.lock().unwrap().len(),4);
    let after=service.0.runtime.store().unwrap().read("asta",&id).unwrap().into_raw();assert_eq!(after["messages"],before["messages"]);assert_eq!(after["metadata"]["frozen_system_prompt"],before["metadata"]["frozen_system_prompt"]);
    let checkpoint:Batch=super::super::state::load(&service.compression_path()).unwrap();assert!(checkpoint.finished);assert!(checkpoint.lanes[0].skipped);assert!(checkpoint.lanes[1].text.is_some());
    assert!(fixture.data.join("asta/archives/compact-000001/02-用户偏好.md").is_file());server.abort();
}

#[tokio::test]
async fn asta_compression_keeps_unanswered_inputs_and_failed_archives(){
    let(fixture,service,model,_,server)=fixture(true).await;
    let id=service.state().unwrap().conversation_id.clone();
    let trailing=json!({"role":"user","message_id":"unanswered-human","content":"keep exact words","metadata":{"media_refs":[{"media_id":"attachment-id","kind":"image","mime_type":"image/png"}]}});
    use super::super::personalization::{BASELINE, FROZEN, is_notice, notice};
    use crate::runtime::system_prompt::AstaPersonalization;
    let old_prefs = json!({"enabled":true,"tone":"outdated tone"});
    let old_snapshot = serde_json::to_value(AstaPersonalization::resolve(&old_prefs, "Asta")).unwrap();
    let old_notice = notice(&mut Value::Null, &old_snapshot).unwrap().unwrap();
    service.0.runtime.store().unwrap().append_messages("asta",&id,vec![old_notice,trailing.clone(),json!({"role":"user","message_id":"unanswered-guidance","content":"second exact message"})],super::super::super::now(),None,None).unwrap();
    let prepared=service.prepare_compression(&model,None).unwrap();
    assert!(!prepared.prefix.iter().any(|row|row["message_id"]=="unanswered-human"));
    assert!(service.compress(None,&model,None).await.is_err());
    let old=std::fs::read(fixture.data.join("asta/archives/compact-000001/02-用户偏好.md")).unwrap();
    let next=service.prepare_compression(&model,None).unwrap();assert_eq!(next.index,2);
    let old_after=std::fs::read(fixture.data.join("asta/archives/compact-000001/02-用户偏好.md")).unwrap();assert_eq!(old,old_after);
    let mut next=next;next.lanes[0].text=Some("manual handoff".into());
    let dir=fixture.data.join("asta/archives/compact-000002");std::fs::create_dir_all(&dir).unwrap();
    let prefs = json!({"enabled":true,"tone":"updated tone"});
    super::super::state::save(&fixture.data.join("personalization.json"), &prefs).unwrap();
    let projected = service.commit_compression(&mut next,&model,&dir).unwrap().unwrap();
    assert_eq!(projected[0]["role"], "system");
    assert_eq!(projected[1]["role"], "user");
    assert!(projected[0]["content"].as_str().unwrap().contains("updated tone"));
    let context = projected[1]["content"].as_str().unwrap();
    assert!(context.starts_with("<astrion_context>"));
    assert!(!projected.iter().any(|row| row["content"].as_str().is_some_and(|text| text.contains("outdated tone"))));
    let raw=service.0.runtime.store().unwrap().read("asta",&id).unwrap().into_raw();
    let rows=raw["messages"].as_array().unwrap();let handoff=rows.iter().position(|row|row["metadata"]["message_source"]=="compression_handoff").unwrap();
    assert_eq!(raw["metadata"][BASELINE], raw["metadata"][FROZEN]);
    assert_eq!(raw["metadata"][BASELINE]["active"]["tone"], "updated tone");
    assert!(is_notice(&rows[handoff+1]));
    assert_eq!(rows[handoff+1]["metadata"]["deep_compacted"], true);
    assert_eq!(rows[handoff+2]["content"],trailing["content"]);assert_eq!(rows[handoff+2]["metadata"],trailing["metadata"]);assert_eq!(rows[handoff+3]["content"],"second exact message");
    server.abort();
}

fn task(service:&Asta) {
    let(stop,_)=tokio::sync::oneshot::channel();
    let id=service.state().unwrap().conversation_id.clone();
    let mut task=crate::runtime::store::Task::new(crate::runtime::store::TaskStart{id:"compression-fixture".into(),created_at:1.0,message:"fixture".into(),model_key:None,message_source:None},"asta",id,stop);
    task.asta=true;service.0.runtime.store().unwrap().tasks.insert("compression-fixture".into(),task);
}
fn tokens(service:&Asta,count:u64) {
    let id=service.state().unwrap().conversation_id.clone();let store=service.0.runtime.store().unwrap();
    let mut raw=store.read("asta",&id).unwrap().into_raw();raw["token_statistics"]["current_context_tokens"]=json!(count);
    store.persist("asta",LegacyDocument::from_value(raw).unwrap(),false).unwrap();
}

#[tokio::test]
async fn asta_hard_threshold_includes_new_tool_results_and_exact_boundary() {
    for added in [false,true] {
        let(_fixture,service,mut model,bodies,server)=fixture(false).await;
        model.context_window=Some(1_000_000); task(&service);
        let mut messages=vec![json!({"role":"system","content":"frozen"}),json!({"role":"user","content":"previous input"})];
        service.record_request_estimate(&messages).unwrap();tokens(&service,399999);
        assert_eq!(service.request_context_tokens(&messages).unwrap(),399999);
        assert!(service.compress_for_task("compression-fixture",&model,&messages).await.unwrap().is_none());
        assert_eq!(bodies.lock().unwrap().len(),0);
        if added { messages.push(json!({"role":"tool","tool_call_id":"new-result","content":"new result content crossing threshold"})); }
        else { tokens(&service,400000); }
        assert!(service.request_context_tokens(&messages).unwrap()>=400000);
        assert!(service.compress_for_task("compression-fixture",&model,&messages).await.unwrap().is_some());
        assert_eq!(bodies.lock().unwrap().len(),4); server.abort();
    }
}

#[tokio::test]
async fn asta_failed_hard_compression_keeps_original_and_does_not_repeat_in_task() {
    let(_fixture,service,mut model,bodies,server)=fixture(true).await;model.context_window=Some(1_000_000);task(&service);
    let messages=vec![json!({"role":"system","content":"frozen"}),json!({"role":"user","content":"current input"})];
    service.record_request_estimate(&messages).unwrap();tokens(&service,400000);
    let id=service.state().unwrap().conversation_id.clone();let before=service.0.runtime.store().unwrap().read("asta",&id).unwrap().into_raw();
    assert!(service.compress_for_task("compression-fixture",&model,&messages).await.unwrap().is_none());
    assert!(service.0.runtime.store().unwrap().tasks["compression-fixture"].asta_compaction_failed);
    assert!(service.compress_for_task("compression-fixture",&model,&messages).await.unwrap().is_none());
    assert_eq!(bodies.lock().unwrap().len(),4);
    let after=service.0.runtime.store().unwrap().read("asta",&id).unwrap().into_raw();assert_eq!(before["messages"],after["messages"]);
    server.abort();
}

#[tokio::test]
async fn asta_idle_threshold_is_inclusive_and_requires_ten_minutes_idle() {
    let(fixture,service,model,bodies,server)=fixture(false).await;
    super::super::state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[{"model_name":"idle-fixture","model_id":"idle-fixture","url":model.endpoint,"apikey":"synthetic"}]})).unwrap();
    {let mut state=service.state().unwrap();state.settings.model="idle-fixture".into();state.last_activity=super::super::super::now();service.persist(&state).unwrap();}
    tokens(&service,150000);assert!(!service.before_dream().await.unwrap());assert_eq!(bodies.lock().unwrap().len(),0);
    {let mut state=service.state().unwrap();state.last_activity-=601.0;service.persist(&state).unwrap();}
    tokens(&service,149999);assert!(service.before_dream().await.unwrap());assert_eq!(bodies.lock().unwrap().len(),0);
    tokens(&service,150000);assert!(service.before_dream().await.unwrap());assert_eq!(bodies.lock().unwrap().len(),4);
    server.abort();
}

#[tokio::test]
async fn asta_ordinary_compression_api_preserves_identity_and_registers_no_task() {
    let(_fixture,service,model,bodies,server)=fixture(false).await;
    let workspace=service.workspace().unwrap();let id=service.state().unwrap().conversation_id.clone();
    let principal=crate::approval::ApprovalPrincipal::new("host","asta").unwrap();
    for _ in 0..6 {
        let settings=crate::runtime::resolve_task_approval_settings(principal.clone(),&service.0.catalog).unwrap();
        let error=service.0.runtime.request_compression(&workspace,&id,model.clone(),settings).unwrap_err();assert_eq!(error.status,409);
    }
    let store=service.0.runtime.store().unwrap();assert!(store.tasks.is_empty());assert!(store.compression_requests.is_empty());
    let raw=store.read("asta",&id).unwrap().into_raw();assert_eq!(raw["metadata"]["external_session_id"],"stable-external");assert_eq!(raw["metadata"]["frozen_system_prompt"],"ORIGINAL FROZEN SYSTEM");
    assert_eq!(bodies.lock().unwrap().len(),0);server.abort();
}

#[tokio::test]
async fn asta_smaller_model_reserves_capacity_without_changing_configured_hard_limit() {
    let(_fixture,service,mut model,bodies,server)=fixture(false).await;model.context_window=Some(200000);task(&service);
    let messages=vec![json!({"role":"user","content":"current input"})];service.record_request_estimate(&messages).unwrap();
    tokens(&service,149999);assert!(service.compress_for_task("compression-fixture",&model,&messages).await.unwrap().is_none());
    tokens(&service,150000);assert!(service.compress_for_task("compression-fixture",&model,&messages).await.unwrap().is_some());
    assert_eq!(service.state().unwrap().settings.hard_compression_tokens,400000);assert_eq!(bodies.lock().unwrap().len(),4);server.abort();
}

#[tokio::test]
async fn asta_opencode_header_is_emitted_with_stable_external_identity_across_compression() {
    let(_fixture,service,_,_,unused)=fixture(false).await;unused.abort();
    let headers=Arc::new(Mutex::new(Vec::<String>::new()));
    let app=Router::new().route("/chat/completions",post({let headers=headers.clone();move|request_headers:axum::http::HeaderMap|{
        headers.lock().unwrap().push(request_headers["x-opencode-session"].to_str().unwrap().to_owned());async{
            ([("content-type","text/event-stream")],"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"handoff\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n")
        }
    }}));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let local=format!("http://{}/chat/completions",listener.local_addr().unwrap());let server=tokio::spawn(async move{axum::serve(listener,app).await.unwrap();});
    let id=service.state().unwrap().conversation_id.clone();
    // Bind through the production OpenCode identity path, then send to this test's
    // loopback transport. No request or credential reaches opencode.ai.
    let base=ModelConfig::fixed("https://opencode.ai/v1/chat/completions".into(),None,"fixture".into());
    let mut bound=service.0.runtime.with_conversation_session(base.clone(),"asta",&id,false);bound.endpoint=local.clone();
    service.compress(None,&bound,None).await.unwrap();
    let mut after=service.0.runtime.with_conversation_session(base,"asta",&id,false);after.endpoint=local;
    after.complete(&[json!({"role":"user","content":"after compression"})],&[],|_|{}).await.unwrap();
    let headers=headers.lock().unwrap();assert_eq!(headers.len(),5);assert!(headers.iter().all(|value|value=="stable-external"));server.abort();
}

include!("../2026-12-16_Asta输入栏/compression.rs");
