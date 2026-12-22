use super::*;
use axum::{Router, routing::post};
use std::sync::atomic::{AtomicUsize, Ordering};

#[tokio::test]
async fn dream_delivery_waits_for_asta_reenable_then_reads_report_once() {
    let fixture = Fixture::new();
    let report = fixture.data.join("dream/batches/handoff/report.md");
    state::save_text(&report, "DREAM_HANDOFF_REPORT_CONTENT").unwrap();
    let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
    let calls = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route("/chat/completions", post({
        let requests=requests.clone(); let calls=calls.clone(); let report=report.clone();
        move |axum::Json(body):axum::Json<Value>| {
            requests.lock().unwrap().push(body.clone());
            let index=calls.fetch_add(1,Ordering::SeqCst);
            let call=match index {
                0 => Some(("read-dream", "run_command", json!({"intent":"读取Dream报告","activity":"read","command":format!("cat '{}'",report.display()),"timeout":10,"run_in_background":false}))),
                1 => Some(("reply-dream", "send_message_to_user", json!({"intent":"交付回顾","type":"text","text":if body["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap_or_default().contains("DREAM_HANDOFF_REPORT_CONTENT"){"Read Dream report successfully"}else{"Report was not read"}}))),
                _ => None,
            };
            async move {
                let has_tool=call.is_some();
                let delta=match call {Some((id,name,args))=>json!({"tool_calls":[{"index":0,"id":id,"type":"function","function":{"name":name,"arguments":args.to_string()}}]}),None=>json!({"content":"INTERNAL handoff final"})};
                let part=json!({"choices":[{"index":0,"delta":delta,"finish_reason":null}]});
                let end=json!({"choices":[{"index":0,"delta":{},"finish_reason":if has_tool{"tool_calls"}else{"stop"}}]});
                ([("content-type","text/event-stream")],format!("data: {part}\n\ndata: {end}\n\ndata: [DONE]\n\n"))
            }
        }
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap();});
    state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[{"model_name":"handoff-fixture","model_id":"fixture","url":endpoint,"apikey":"synthetic"}]})).unwrap();
    state::save(&fixture.data.join("personalization.json"),&json!({"default_model":"handoff-fixture"})).unwrap();
    state::save(&fixture.data.join("asta/state.json"),&json!({"default_root":fixture.project,"welcomed":true})).unwrap();
    let runtime=Runtime::open(&fixture.data).unwrap();
    runtime.configure_host_processes(&fixture.root.join("config")).unwrap();
    let workspaces=fixture.workspaces();
    let dream=Dream::open(&fixture.data,runtime.clone(),fixture.catalog(),move||Ok(workspaces.clone())).unwrap();
    let project=fixture.project.clone();
    let asta=crate::runtime::asta::Asta::open(&fixture.data,runtime.clone(),fixture.catalog(),dream.clone(),move||{
        let mut catalog=crate::workspace_catalog::HostCatalog::default();
        catalog.workspaces.push(RegisteredWorkspace{id:"default".into(),label:"Default".into(),path:project.clone()});catalog.default_workspace_id=Some("default".into());Ok(catalog)
    }).unwrap();
    let mut summary=Unit::new("summary".into(),vec![]);summary.report=Some(report.to_string_lossy().into_owned());
    let mut batch=Batch{id:"handoff".into(),created_at:now(),night:"2026-12-09".into(),inputs:vec![],groups:vec![],summary,delivered_groups:BTreeSet::new(),generation:1,pending_delivery:Some("handoff-delivery".into()),complete:false,source_errors:vec![]};
    dream.deliver(&mut batch).unwrap();
    let (stop,receiver)=tokio::sync::watch::channel(false);
    let service=asta.clone();let runner=tokio::spawn(async move {service.run(receiver).await;});
    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    assert_eq!(calls.load(Ordering::SeqCst),0);
    assert!(fixture.data.join("asta/inbox/handoff-delivery.json").is_file());
    asta.configure(&json!({"enabled":true})).unwrap();
    let completed=tokio::time::timeout(std::time::Duration::from_secs(20),async {loop {
        let snapshot=asta.snapshot().unwrap();
        if snapshot["error"].is_string() || calls.load(Ordering::SeqCst)>=3&&snapshot["running"]==false {break;}
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }}).await;
    assert!(completed.is_ok()&&calls.load(Ordering::SeqCst)>=3, "calls={}, snapshot={}", calls.load(Ordering::SeqCst), asta.snapshot().unwrap());
    let read_request = requests.lock().unwrap()[1].clone();
    assert!(read_request["messages"].as_array().unwrap().iter().any(|row| row["role"] == "tool" && row["tool_call_id"] == "read-dream" && row["content"].as_str().is_some_and(|text| text.contains("DREAM_HANDOFF_REPORT_CONTENT"))), "Dream report tool result missing: {read_request}");
    let visible=asta.history(None,20).unwrap();
    assert_eq!(visible["messages"].as_array().unwrap().len(),1);
    assert_eq!(visible["messages"][0]["text"],"Read Dream report successfully");
    assert!(requests.lock().unwrap()[0]["messages"].to_string().contains("dream_report"));
    batch.pending_delivery=Some("handoff-delivery".into());dream.deliver(&mut batch).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(calls.load(Ordering::SeqCst),3);
    stop.send(true).unwrap();runner.await.unwrap();server.abort();
}
