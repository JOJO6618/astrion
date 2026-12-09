use super::*;
use axum::{Router, routing::post};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asta_child_unavailable_selected_and_low_fall_back_to_global_default() {
    let fixture = Fixture::new();
    let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
    let app = Router::new().route("/chat/completions", post({
        let requests = requests.clone();
        move |axum::Json(body): axum::Json<Value>| {
            requests.lock().unwrap().push(body.clone());
            async move {
                if body["model"] != "global-upstream" {
                    return (axum::http::StatusCode::UNAUTHORIZED, [("content-type", "application/json")], "{\"error\":{\"message\":\"invalid_api_key fixture\"}}".to_owned());
                }
                (axum::http::StatusCode::OK, [("content-type", "text/event-stream")], "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"global result\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_owned())
            }
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    crate::dream::state::save(&fixture.root.join("config/custom_models.json"), &json!({"models":[
        {"model_name":"low-fixture","model_id":"low-upstream","url":base,"apikey":"synthetic"},
        {"model_name":"global-fixture","model_id":"global-upstream","url":base,"apikey":"synthetic"}
    ]})).unwrap();
    crate::dream::state::save(
        &fixture.data.join("personalization.json"),
        &json!({"sub_agent_model_low":"low-fixture","default_model":"global-fixture"}),
    )
    .unwrap();
    let model = ModelConfig::fixed(
        format!("{base}/chat/completions"),
        Some("synthetic".into()),
        "selected-unavailable".into(),
    );
    fixture.create(&model, 0, None);
    tokio::time::timeout(Duration::from_secs(10), async {
        while fixture
            .children
            .status(&fixture.parent, &json!({"names":["child-0"]}))
            .unwrap()["results"][0]["end_reason"]
            != "completed"
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let bodies = requests.lock().unwrap();
    assert_eq!(
        bodies
            .iter()
            .map(|body| body["model"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["selected-unavailable", "low-upstream", "global-upstream"]
    );
    let doc = fixture.children.registry.document().unwrap();
    let record = doc["tasks"].as_object().unwrap().values().next().unwrap();
    assert_eq!(record["model_key"], "global-fixture");
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asta_child_responses_cache_identity_survives_compaction_and_next_occurrence() {
    let fixture = Fixture::new();
    let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
    let app = Router::new().route("/responses", post({let requests=requests.clone();move |axum::Json(body):axum::Json<Value>| {
        requests.lock().unwrap().push(body); async {
            ([("content-type","text/event-stream")],"data: {\"type\":\"response.output_text.delta\",\"delta\":\"done\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{\"output\":[],\"usage\":{\"input_tokens\":3,\"output_tokens\":1,\"total_tokens\":4}}}\n\n")
        }
    }}));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let model = ModelConfig::fixed(
        format!("http://{}/responses", listener.local_addr().unwrap()),
        None,
        "responses-fixture".into(),
    );
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    fixture.create(&model, 0, None);
    async fn finished(f: &Fixture) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while f
                .children
                .status(&f.parent, &json!({"names":["child-0"]}))
                .unwrap()["results"][0]["status"]
                != "idle"
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    }
    finished(&fixture).await;
    let doc = fixture.children.registry.document().unwrap();
    let id = doc["tasks"].as_object().unwrap().keys().next().unwrap();
    let mut context =
        crate::sub_agents::worker::Context::load(&fixture.children.registry, id).unwrap();
    context.document["external_session_id"] = json!(id);
    for index in 0..12 {
        context.document["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"role":"user","content":format!("old material {index}")}));
    }
    context.document["stats"]["current_context_tokens"] = json!(250000);
    assert_eq!(
        crate::sub_agents::compression::compact(&mut context, &fixture.parent.root, &fixture.data)
            .unwrap(),
        Some(1)
    );
    assert_eq!(context.document["external_session_id"], id.as_str());
    fixture
        .children
        .registry
        .save_context(&mut context)
        .unwrap();
    fixture
        .children
        .send_schedule(
            &fixture.parent,
            &json!({"name":"child-0","message":"next occurrence"}),
            &json!({"schedule_id":"plan","run_id":"next"}),
        )
        .unwrap();
    finished(&fixture).await;
    let bodies = requests.lock().unwrap();
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[0]["prompt_cache_key"], id.as_str());
    assert_eq!(bodies[1]["prompt_cache_key"], bodies[0]["prompt_cache_key"]);
    server.abort();
}
