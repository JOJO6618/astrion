use super::*;
use axum::{Router,routing::post};

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn asta_real_loop_continues_after_failed_compaction_without_repeating_four_lanes() {
    let fixture=Fixture::new();let main=Arc::new(AtomicUsize::new(0));let summaries=Arc::new(AtomicUsize::new(0));let requests=Arc::new(Mutex::new(Vec::<Value>::new()));
    let prompts=[include_str!("../../prompts/asta/compaction/01-对话接续.md"),include_str!("../../prompts/asta/compaction/02-用户偏好.md"),include_str!("../../prompts/asta/compaction/03-决定与理由.md"),include_str!("../../prompts/asta/compaction/04-重要事件与结果.md")].map(|prompt|prompt.replace("{compression_index}","1"));
    let app=Router::new().route("/chat/completions",post({let main=main.clone();let summaries=summaries.clone();let requests=requests.clone();move|axum::Json(body):axum::Json<Value>|{
        let text=body["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap_or_default();
        let lane=prompts.iter().position(|prompt|crate::message_origin::event("summary_request", prompt)==text);
        requests.lock().unwrap().push(body);
        let index=if lane.is_some(){summaries.fetch_add(1,Ordering::SeqCst)}else{main.fetch_add(1,Ordering::SeqCst)};
        async move {
            if lane==Some(0){return(axum::http::StatusCode::UNAUTHORIZED,[("content-type","application/json")],"{\"error\":{\"message\":\"invalid_api_key fixture\"}}".into());}
            let delta=if lane.is_some(){json!({"content":"archived summary"})}else if index<2{json!({"tool_calls":[{"index":0,"id":format!("send-{index}"),"type":"function","function":{"name":"send_message_to_user","arguments":json!({"intent":"回复用户","type":"text","text":if index==0{"Before compression"}else{"Continued with original history"}}).to_string()}}]})}else{json!({"content":"internal final"})};
            let part=json!({"choices":[{"index":0,"delta":delta,"finish_reason":null}]});let end=json!({"choices":[{"index":0,"delta":{},"finish_reason":if lane.is_none()&&index<2{"tool_calls"}else{"stop"}}],"usage":{"prompt_tokens":400000,"completion_tokens":8,"total_tokens":400008}});
            (axum::http::StatusCode::OK,[("content-type","text/event-stream")],format!("data: {part}\n\ndata: {end}\n\ndata: [DONE]\n\n"))
        }
    }}));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let base=format!("http://{}",listener.local_addr().unwrap());let server=tokio::spawn(async move{axum::serve(listener,app).await.unwrap();});
    state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[{"model_name":"fixture","model_id":"fixture","url":base,"apikey":"synthetic","context_window":1000000}]})).unwrap();
    let service=fixture.service(Runtime::open(&fixture.data).unwrap());service.configure(&json!({"enabled":true,"model":"fixture"})).unwrap();{let mut saved=service.state().unwrap();saved.welcomed=true;service.persist(&saved).unwrap();}
    service.accept_user(&json!({"message_id":"original-human","message":"Keep this exact original instruction"})).unwrap();service.flush().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(15),async{while main.load(Ordering::SeqCst)<3||service.snapshot().unwrap()["running"]==true{tokio::time::sleep(std::time::Duration::from_millis(5)).await;}}).await.unwrap();
    assert_eq!(summaries.load(Ordering::SeqCst),4);assert_eq!(main.load(Ordering::SeqCst),3);
    let visible=service.history(None,20).unwrap();assert_eq!(visible["messages"][2]["text"],"Continued with original history");
    let requests=requests.lock().unwrap();assert!(requests.last().unwrap().to_string().contains("Keep this exact original instruction"));assert!(!requests.last().unwrap().to_string().contains("archived summary"));
    let id=service.state().unwrap().conversation_id.clone();let raw=service.0.runtime.store().unwrap().read("asta",&id).unwrap().into_raw();assert!(raw["metadata"]["asta_compaction_id"].is_null());
    server.abort();
}
