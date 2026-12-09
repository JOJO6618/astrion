//! The observed sequence: explicit text, explicit card, normal empty termination.
use super::*;
use axum::{Router,routing::post};

async fn exercise(responses:bool) {
    let fixture=Fixture::new();
    std::fs::copy(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../static/src/components/asta/assets/apricot.png"),fixture.project.join("fixture.png")).unwrap();
    let calls=Arc::new(AtomicUsize::new(0));
    let handler={let calls=calls.clone();move|axum::Json(_body):axum::Json<Value>|{
        let index=calls.fetch_add(1,Ordering::SeqCst);
        async move {
            // 0..2: successful visible reply; 3..4: empty first response on new input;
            // 5..7: a failed card send followed by empty completion and retry.
            let args=match index {
                0=>Some(json!({"intent":"Reply","type":"text","text":"Delivered once"})),
                1=>Some(json!({"intent":"Offer settings","type":"card","card":{"type":"settings","section":"personalization"}})),
                5=>Some(json!({"intent":"Invalid card fixture","type":"card","card":{"type":"settings","section":"invalid-fixture"}})),
                _=>None,
            };
            let mut events=Vec::new();
            let media=json!({"intent":"Read local image","path":"fixture.png"});
            if responses {
                if let Some(args)=args {
                    let item=json!({"type":"function_call","id":format!("fc_{index}"),"call_id":format!("send_{index}"),"name":"send_message_to_user","arguments":args.to_string(),"status":"completed"});
                    events.push(json!({"type":"response.output_item.added","output_index":0,"item":item}));
                    events.push(json!({"type":"response.output_item.done","output_index":0,"item":item}));
                    if index==0 {
                        let image=json!({"type":"function_call","id":"fc_media","call_id":"read_media","name":"read_mediafile","arguments":media.to_string()});
                        events.push(json!({"type":"response.output_item.added","output_index":1,"item":image}));
                        events.push(json!({"type":"response.output_item.done","output_index":1,"item":image}));
                    }
                }
                events.push(json!({"type":"response.completed","response":{"status":"completed","output":[],"usage":{"input_tokens":100,"output_tokens":1,"total_tokens":101}}}));
            } else {
                let has_call=args.is_some();
                if let Some(args)=args {
                    events.push(json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":format!("send_{index}"),"type":"function","function":{"name":"send_message_to_user","arguments":args.to_string()}}]},"finish_reason":null}]}));
                }
                if index==0 {events.push(json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":1,"id":"read_media","type":"function","function":{"name":"read_mediafile","arguments":media.to_string()}}]},"finish_reason":null}]}));}
                events.push(json!({"choices":[{"index":0,"delta":{},"finish_reason":if has_call{"tool_calls"}else{"stop"}}],"usage":{"prompt_tokens":100,"completion_tokens":1,"total_tokens":101}}));
            }
            let body=events.into_iter().map(|event|format!("data: {event}\n\n")).collect::<String>();
            ([("content-type","text/event-stream")],body)
        }
    }};
    let app=Router::new().route(if responses{"/responses"}else{"/chat/completions"},post(handler));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move{axum::serve(listener,app).await.unwrap();});
    let key=if responses {
        state::save(&fixture.root.join("config/providers_catalog.json"),&json!({"providers":[{"id":"fixture","protocol_map":{"fixture":"responses"}}]})).unwrap();
        state::save(&fixture.data.join("providers.json"),&json!({"providers":{"fixture":{"catalog_id":"fixture","base_url":base,"api_key":"synthetic","models":[{"id":"fixture"}]}}})).unwrap();
        "fixture/fixture"
    }else {
        state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[{"model_name":"fixture","model_id":"fixture","url":base,"apikey":"synthetic","multimodal":"image"}]})).unwrap();
        "fixture"
    };
    let runtime=Runtime::open(&fixture.data).unwrap();let service=fixture.service(runtime.clone());
    service.configure(&json!({"enabled":true,"model":key})).unwrap();
    {let mut saved=service.state().unwrap();saved.welcomed=true;service.persist(&saved).unwrap();}
    for (id,expected,success) in [("first",3,true),("new-empty-turn",5,false),("failed-send",8,false)] {
        service.accept_user(&json!({"message_id":id,"message":id})).unwrap();service.flush().unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(10),async{
            while calls.load(Ordering::SeqCst)<expected||service.snapshot().unwrap()["running"]==true {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        }).await.unwrap_or_else(|error|panic!("{error}: input={id} calls={} snapshot={}",calls.load(Ordering::SeqCst),service.snapshot().unwrap()));
        assert_eq!(calls.load(Ordering::SeqCst),expected,"No retry or repeated send after successful final");
        let snapshot=service.snapshot().unwrap();
        assert_eq!(snapshot["error"].is_null(),success,"{snapshot}");
        if !success {assert_eq!(snapshot["error"],crate::model::retry::EMPTY_REPLY);}
        let store=runtime.store().unwrap();let task=store.tasks.values().max_by(|a,b|a.start.created_at.total_cmp(&b.start.created_at)).unwrap();
        assert_eq!(task.status==Status::Succeeded,success);
        if success {assert!(!task.activity(0)["events"].as_array().unwrap().iter().any(|event|event["type"]=="error"));}
    }
    let history=runtime.session_history("asta",service.snapshot().unwrap()["conversation_id"].as_str().unwrap()).unwrap();
    assert!(history.to_string().contains("media_refs"),"The send batch must include a real successful media read");
    let timeline=service.history(None,30).unwrap();let rows=timeline["messages"].as_array().unwrap();
    assert_eq!(rows.iter().filter(|row|row["role"]=="assistant").count(),2);
    assert_eq!(rows.iter().filter(|row|row["text"]=="Delivered once").count(),1);
    server.abort();
}

#[tokio::test]
async fn asta_chat_empty_final_after_sent_messages_succeeds_but_new_empty_turn_and_failed_send_fail(){exercise(false).await;}
#[tokio::test]
async fn asta_responses_empty_final_after_sent_messages_succeeds_but_new_empty_turn_and_failed_send_fail(){exercise(true).await;}
