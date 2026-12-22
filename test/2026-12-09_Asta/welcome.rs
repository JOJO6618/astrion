use super::*;

#[tokio::test]
async fn asta_welcome_uses_machine_event_shared_name_and_only_explicit_send(){
    use axum::{Router,routing::post};
    let fixture=Fixture::new();let requests=Arc::new(Mutex::new(Vec::<Value>::new()));
    let calls=Arc::new(AtomicUsize::new(0));
    let app=Router::new().route("/chat/completions",post({let requests=requests.clone();let calls=calls.clone();move|axum::Json(body):axum::Json<Value>|{
        requests.lock().unwrap().push(body);let index=calls.fetch_add(1,Ordering::SeqCst);
        async move{
            let delta=if index==0 {json!({"tool_calls":[{"index":0,"id":"welcome-send","type":"function","function":{"name":"send_message_to_user","arguments":json!({"intent":"欢迎","type":"text","text":"Hello, I can help with your projects. Would you like to set up your preferences?"}).to_string()}}]})}else{json!({"content":"INTERNAL welcome bookkeeping"})};
            let part=json!({"choices":[{"index":0,"delta":delta,"finish_reason":null}]});let end=json!({"choices":[{"index":0,"delta":{},"finish_reason":if index==0{"tool_calls"}else{"stop"}}]});
            ([("content-type","text/event-stream")],format!("data: {part}\n\ndata: {end}\n\ndata: [DONE]\n\n"))
        }
    }}));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let base=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move{axum::serve(listener,app).await.unwrap();});
    state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[{"model_name":"fixture","model_id":"fixture","url":base,"apikey":"synthetic"}]})).unwrap();
    state::save(&fixture.data.join("personalization.json"),&json!({"enabled":true,"self_identify":"Regular agent","user_name":"Harry","reply_language":"en-US","default_model":"fixture"})).unwrap();
    let runtime=Runtime::open(&fixture.data).unwrap();let service=fixture.service(runtime.clone());service.configure(&json!({"enabled":true,"model":"fixture","name":"Welcome assistant"})).unwrap();
    service.flush().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10),async{loop{if calls.load(Ordering::SeqCst)>=2&&service.snapshot().unwrap()["running"]==false{break;}tokio::time::sleep(std::time::Duration::from_millis(10)).await;}}).await.unwrap();
    assert!(service.state().unwrap().welcomed);let visible=service.history(None,20).unwrap();
    assert_eq!(visible["messages"].as_array().unwrap().len(),1);assert_eq!(visible["messages"][0]["role"],"assistant");assert!(!visible.to_string().contains("INTERNAL"));
    let captured=requests.lock().unwrap().clone();let system=captured[0]["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("Welcome assistant"));assert!(!system.contains("Regular agent"));assert!(system.contains("Harry"));assert!(system.contains("en-US"));
    assert!(system.starts_with(include_str!("../../prompts/asta/static.txt").trim()));
    let welcome = include_str!("../../prompts/asta/welcome.txt").trim();
    assert!(captured[0]["messages"].as_array().unwrap().iter().any(|row| {
        row["role"] == "user" && row["content"].as_str() == Some(crate::message_origin::event("welcome", welcome).as_str())
    }));
    service.flush().unwrap();assert_eq!(calls.load(Ordering::SeqCst),2);
    let identity=service.state().unwrap().conversation_id.clone();
    assert!(service.retry_welcome().is_err());
    drop(service);drop(runtime);
    let runtime=Runtime::open(&fixture.data).unwrap();
    let reopened=fixture.service(runtime);reopened.flush().unwrap();assert_eq!(reopened.state().unwrap().conversation_id,identity);assert_eq!(calls.load(Ordering::SeqCst),2);
    assert!(reopened.retry_welcome().is_err());server.abort();
}
