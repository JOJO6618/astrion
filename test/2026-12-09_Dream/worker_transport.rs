use super::*;
use axum::{Router, extract::State as HttpState, routing::post};
use std::sync::atomic::{AtomicUsize, Ordering};

#[tokio::test]
async fn dream_worker_submits_once_and_resumes_without_another_model_call() {
    let fixture = Fixture::new();
    let root = fixture.root.join("worker");
    state::save_text(&root.join("input.md"),"user：actual source\nassistant：actual reply\n").unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let bodies = Arc::new(Mutex::new(Vec::<Value>::new()));
    let app = Router::new().route("/chat/completions",post({
        let bodies = bodies.clone();
        move |HttpState(calls): HttpState<Arc<AtomicUsize>>, axum::Json(body): axum::Json<Value>| {
            let bodies = bodies.clone();
            async move {
                bodies.lock().unwrap().push(body);
                let index = calls.fetch_add(1,Ordering::SeqCst);
                let (name,args) = if index == 0 { ("run_command",json!({"command":"cat input.md","timeout":10})) }
                    else { ("finish_task",json!({"content":"# Actual report\nSource input.md lines 1–2."})) };
                let chunk = json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":format!("call_{index}"),"type":"function","function":{"name":name,"arguments":args.to_string()}}]},"finish_reason":null}]});
                let end = json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":30,"completion_tokens":20,"total_tokens":50}});
                ([("content-type","text/event-stream")],format!("data: {chunk}\n\ndata: {end}\n\ndata: [DONE]\n\n"))
            }
        }
    })).with_state(calls.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/chat/completions",listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener,app).await.unwrap(); });
    let runtime = Runtime::open(&fixture.data).unwrap();
    let catalog = fixture.catalog();
    let cancel = CancellationToken::new();
    let runner = worker::Worker { runtime:&runtime,catalog:&catalog,root:&root,session:"persisted-dream-worker",id:"worker",
        model:crate::runtime::ModelConfig::fixed(endpoint,None,"test-model".into()),cancel:&cancel };
    let report = runner.run("Review the assigned source", "Read input.md and submit the report").await.unwrap();
    assert!(report.contains("Actual report"));
    assert_eq!(calls.load(Ordering::SeqCst),2);
    let captured = bodies.lock().unwrap();
    let last = captured[1]["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(last["role"],"tool");
    let result: Value = serde_json::from_str(last["content"].as_str().unwrap()).unwrap();
    assert_eq!(result["success"],true,"{result}");
    assert!(result.to_string().contains("actual source"),"{result}");
    drop(captured);
    assert_eq!(runner.run("ignored replacement", "ignored replacement").await.unwrap(),report);
    assert_eq!(calls.load(Ordering::SeqCst),2);
    server.abort();
}

#[tokio::test]
async fn dream_settings_http_rejects_progress_and_preserves_first_choice() {
    use tower::ServiceExt;
    let fixture = Fixture::new();
    let dream = fixture.dream();
    let response = dream.router().oneshot(axum::http::Request::builder().method("PATCH").uri("/api/dream")
        .header("content-type","application/json").body(axum::body::Body::from("{\"completed_days\":100}")).unwrap()).await.unwrap();
    assert_eq!(response.status(),axum::http::StatusCode::BAD_REQUEST);
    let response = dream.router().oneshot(axum::http::Request::builder().method("PATCH").uri("/api/dream")
        .header("content-type","application/json").body(axum::body::Body::from("{\"enabled\":true,\"initial_lookback_days\":7}")).unwrap()).await.unwrap();
    assert_eq!(response.status(),axum::http::StatusCode::OK);
    assert_eq!(dream.snapshot().unwrap()["progress"]["completed_days"],0);
}

#[tokio::test]
async fn dream_finish_receipt_survives_restart_without_duplicate_request() {
    let fixture = Fixture::new();
    let root = fixture.root.join("receipt");
    std::fs::create_dir_all(&root).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route("/chat/completions",post(|HttpState(calls): HttpState<Arc<AtomicUsize>>| async move {
        calls.fetch_add(1,Ordering::SeqCst);
        let chunk = json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"finish-stable","type":"function","function":{"name":"finish_task","arguments":"{\"content\":\"saved report\"}"}}]},"finish_reason":null}]});
        let end = json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]});
        ([("content-type","text/event-stream")],format!("data: {chunk}\n\ndata: {end}\n\ndata: [DONE]\n\n"))
    })).with_state(calls.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/chat/completions",listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener,app).await.unwrap(); });
    let runtime = Runtime::open(&fixture.data).unwrap();
    let catalog = fixture.catalog();
    let cancel = CancellationToken::new();
    let runner = worker::Worker { runtime:&runtime,catalog:&catalog,root:&root,session:"durable-session",id:"worker",
        model:crate::runtime::ModelConfig::fixed(endpoint,None,"test-model".into()),cancel:&cancel };
    assert_eq!(runner.run("system","task").await.unwrap(),"saved report");
    server.abort();
    assert_eq!(runner.run("ignored","ignored").await.unwrap(),"saved report");
    assert_eq!(calls.load(Ordering::SeqCst),1);
    let checkpoint: Value = state::read(&root.join("worker.context.json")).unwrap();
    assert_eq!(checkpoint["session"],"durable-session");
    assert_eq!(checkpoint["messages"].as_array().unwrap().last().unwrap()["tool_call_id"],"finish-stable");
}

#[tokio::test]
async fn dream_responses_requests_keep_the_same_cache_identity() {
    let fixture = Fixture::new();
    let received = Arc::new(Mutex::new(Vec::<Value>::new()));
    let app = Router::new().route("/responses",post({
        let received = received.clone();
        move |axum::Json(body):axum::Json<Value>| {
            received.lock().unwrap().push(body);
            async { ([("content-type","text/event-stream")],concat!(
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"done\"}\n\n",
                "data: {\"type\":\"response.completed\",\"response\":{\"output\":[],\"usage\":{\"input_tokens\":3,\"output_tokens\":1,\"total_tokens\":4}}}\n\n")) }
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let model = crate::runtime::ModelConfig::fixed(format!("http://{}/responses",listener.local_addr().unwrap()),None,"test".into()).with_session("dream-stable",false);
    let server = tokio::spawn(async move { axum::serve(listener,app).await.unwrap(); });
    for _ in 0..2 {
        model.complete(&[json!({"role":"user","content":"test"})],&[], |_|{}).await.unwrap();
    }
    let bodies = received.lock().unwrap();
    assert_eq!(bodies.len(),2);
    assert!(bodies.iter().all(|body| body["prompt_cache_key"] == "dream-stable"));
    server.abort();
    drop(fixture);
}

#[cfg(target_os="macos")]
#[test]
fn dream_sandbox_plan_does_not_include_account_path_grants() {
    use crate::process_runtime::{policy::HostPolicy,SandboxAccess,Network,ExecutionMode};
    let fixture = Fixture::new();
    let deploy = fixture.root.join("config");
    state::save(&deploy.join("host_sandbox_policy.json"),&json!({
        "macos_writable_paths":[fixture.data],"macos_readable_extra_paths":[fixture.project]
    })).unwrap();
    let root = fixture.root.join("fixed-input");
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let mut policy = HostPolicy::new(&deploy,&fixture.data).unwrap();
    policy.isolate();
    let command = policy.command(&root,&root,SandboxAccess{write:false,network:Network::None},ExecutionMode::Sandbox,Some("cat input.md"),None,false,&[],&[]).unwrap();
    let profile = command.get_args().nth(1).unwrap().to_str().unwrap();
    assert!(profile.contains(&format!("(subpath {})",serde_json::to_string(&root).unwrap())));
    // The data root must be named by a deny rule, never by an inherited grant.
    let private = serde_json::to_string(&fixture.data.canonicalize().unwrap()).unwrap();
    assert!(profile.contains(&format!("(deny file-read* file-write* (subpath {private}))")));
    for denied in [&fixture.data,&fixture.project] {
        let subpath = format!("(subpath {})",serde_json::to_string(denied).unwrap());
        assert!(!profile.lines().any(|line| line.starts_with("(allow ") && line.contains(&subpath)));
    }
    assert!(!profile.contains("allow network-outbound"));
    assert!(!profile.contains("allow file-write* (subpath"));
}

#[tokio::test]
async fn dream_unavailable_upstream_falls_back_to_low_with_stable_session() {
    unavailable_fallback(false).await;
}

#[tokio::test]
async fn dream_unavailable_selected_and_low_fall_back_to_global_default() {
    unavailable_fallback(true).await;
}

async fn unavailable_fallback(low_unavailable: bool) {
    let fixture = Fixture::new();
    let captured = Arc::new(Mutex::new(Vec::<Value>::new()));
    let app = Router::new().route("/chat/completions",post({
        let captured = captured.clone();
        move |axum::Json(body):axum::Json<Value>| {
            captured.lock().unwrap().push(body.clone());
            async move {
                if body["model"] == "unavailable" || (low_unavailable && body["model"] == "low-upstream") {
                    return (axum::http::StatusCode::UNAUTHORIZED,[("content-type","application/json")],
                        "{\"error\":{\"code\":\"invalid_api_key\",\"message\":\"fixture credential rejected\"}}".to_owned());
                }
                let chunk=json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"fallback-finish","type":"function","function":{"name":"finish_task","arguments":"{\"content\":\"low model report\"}"}}]},"finish_reason":null}]});
                let end=json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]});
                (axum::http::StatusCode::OK,[("content-type","text/event-stream")],format!("data: {chunk}\n\ndata: {end}\n\ndata: [DONE]\n\n"))
            }
        }
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base=format!("http://{}",listener.local_addr().unwrap());
    state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[
        {"model_name":"low-fixture","model_id":"low-upstream","url":base,"apikey":"synthetic","api_protocol":"chat_completions"},
        {"model_name":"global-fixture","model_id":"global-upstream","url":base,"apikey":"synthetic","api_protocol":"chat_completions"}
    ]})).unwrap();
    state::save(&fixture.data.join("personalization.json"),&json!({"sub_agent_model_low":"low-fixture","default_model":"global-fixture"})).unwrap();
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap();});
    let runtime=Runtime::open(&fixture.data).unwrap();
    let catalog=fixture.catalog();
    let cancel=CancellationToken::new();
    let root=fixture.root.join("fallback");
    let runner=worker::Worker{runtime:&runtime,catalog:&catalog,root:&root,session:"fallback-stable",id:"worker",
        model:crate::runtime::ModelConfig::fixed(format!("{base}/chat/completions"),Some("synthetic".into()),"unavailable".into()),cancel:&cancel};
    assert_eq!(runner.run("system","task").await.unwrap(),"low model report");
    let bodies=captured.lock().unwrap();
    assert_eq!(bodies.len(),if low_unavailable {3}else{2});
    assert_eq!(bodies[0]["model"],"unavailable");
    assert_eq!(bodies[1]["model"],"low-upstream");
    if low_unavailable {assert_eq!(bodies[2]["model"],"global-upstream");}
    let checkpoint:Value=state::read(&root.join("worker.context.json")).unwrap();
    assert_eq!(checkpoint["session"],"fallback-stable");
    server.abort();
}
