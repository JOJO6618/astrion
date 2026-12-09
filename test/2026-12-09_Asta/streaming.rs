//! Hold the HTTP stream before tool completion and inspect the visible timeline.
use super::*;
use axum::{Router, body::{Body, Bytes}, routing::post};
use std::{convert::Infallible, time::Duration};
use tokio::sync::Notify;

async fn exercise(responses: bool, interrupted: bool) {
    let fixture = Fixture::new();
    let release = Arc::new(Notify::new());
    let calls = Arc::new(AtomicUsize::new(0));
    let texts = ["First\n\"quoted\" \\ 😀 complete", "Second独立气泡 complete"];
    let arguments: Vec<String> = texts.iter().map(|text| json!({"type":"text","text":text,"intent":"Reply"}).to_string()).collect();
    let handler = { let release=release.clone(); let calls=calls.clone(); let arguments=arguments.clone();
        move |axum::Json(_): axum::Json<Value>| {
            let turn=calls.fetch_add(1,Ordering::SeqCst); let release=release.clone(); let arguments=arguments.clone();
            async move {
                let (sender, receiver)=tokio::sync::mpsc::channel::<Result<Bytes,Infallible>>(16);
                tokio::spawn(async move {
                    let encode=|value:Value| Ok(Bytes::from(format!("data: {value}\n\n")));
                    if turn==0 {
                        for (index,raw) in arguments.iter().enumerate() {
                            let split=raw.find(" complete").unwrap();
                            let event=if responses {
                                let item=json!({"type":"function_call","id":format!("fc_{index}"),"call_id":format!("send_{index}"),"name":"send_message_to_user","arguments":""});
                                if sender.send(encode(json!({"type":"response.output_item.added","output_index":index,"item":item}))).await.is_err(){return;}
                                json!({"type":"response.function_call_arguments.delta","item_id":format!("fc_{index}"),"output_index":index,"delta":&raw[..split]})
                            }else {
                                json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":index,"id":format!("send_{index}"),"type":"function","function":{"name":"send_message_to_user","arguments":&raw[..split]}}]},"finish_reason":null}]})
                            };
                            if sender.send(encode(event)).await.is_err(){return;}
                        }
                        release.notified().await;
                        if interrupted { return; }
                        for (index,raw) in arguments.iter().enumerate() {
                            let split=raw.find(" complete").unwrap();
                            let event=if responses {
                                json!({"type":"response.function_call_arguments.delta","item_id":format!("fc_{index}"),"output_index":index,"delta":&raw[split..]})
                            }else {
                                json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":index,"function":{"arguments":&raw[split..]}}]},"finish_reason":null}]})
                            };
                            if sender.send(encode(event)).await.is_err(){return;}
                            if responses {
                                let item=json!({"type":"function_call","id":format!("fc_{index}"),"call_id":format!("send_{index}"),"name":"send_message_to_user","arguments":raw,"status":"completed"});
                                if sender.send(encode(json!({"type":"response.output_item.done","output_index":index,"item":item}))).await.is_err(){return;}
                            }
                        }
                    }
                    let final_event=if responses {
                        json!({"type":"response.completed","response":{"status":"completed","output":[]}})
                    }else {
                        json!({"choices":[{"index":0,"delta":if interrupted&&turn>0{json!({"content":"Internal recovery"})}else{json!({})},"finish_reason":if turn==0{"tool_calls"}else{"stop"}}]})
                    };
                    let _=sender.send(encode(final_event)).await;
                });
                let stream=futures_util::stream::unfold(receiver,|mut receiver|async {receiver.recv().await.map(|value|(value,receiver))});
                ([("content-type","text/event-stream")],Body::from_stream(stream))
            }
        }
    };
    let app=Router::new().route(if responses{"/responses"}else{"/chat/completions"},post(handler));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap();});
    let key=if responses {
        state::save(&fixture.root.join("config/providers_catalog.json"),&json!({"providers":[{"id":"fixture","protocol_map":{"fixture":"responses"}}]})).unwrap();
        state::save(&fixture.data.join("providers.json"),&json!({"providers":{"fixture":{"catalog_id":"fixture","base_url":base,"api_key":"synthetic","models":[{"id":"fixture"}]}}})).unwrap();
        "fixture/fixture"
    }else {
        state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[{"model_name":"fixture","model_id":"fixture","url":base,"apikey":"synthetic"}]})).unwrap(); "fixture"
    };
    let runtime=Runtime::open(&fixture.data).unwrap(); let service=fixture.service(runtime.clone());
    service.configure(&json!({"enabled":true,"model":key})).unwrap();
    {let mut saved=service.state().unwrap();saved.welcomed=true;service.persist(&saved).unwrap();}
    service.accept_user(&json!({"message_id":"human","message":"Stream two replies"})).unwrap();service.flush().unwrap();
    let preview=tokio::time::timeout(Duration::from_secs(10),async {
        loop {
            let page=service.history(None,20).unwrap();
            let rows:Vec<_>=page["messages"].as_array().unwrap().iter().filter(|row|row["status"]=="streaming").cloned().collect();
            if rows.len()==2 {break rows;}
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst),1,"No execution or follow-up before done");
    for (row,text) in preview.iter().zip(texts) {assert_eq!(row["text"],text.strip_suffix(" complete").unwrap());}
    release.notify_one();
    if interrupted {
        tokio::time::timeout(Duration::from_secs(5),async {
            loop {
                let page=service.history(None,20).unwrap();
                if page["messages"].as_array().unwrap().iter().filter(|row|row["status"]=="interrupted").count()==2 {break;}
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }).await.unwrap();
        service.configure(&json!({"enabled":false})).unwrap();
    } else {
        tokio::time::timeout(Duration::from_secs(10),async {
            while calls.load(Ordering::SeqCst)<2||service.snapshot().unwrap()["running"]==true {tokio::time::sleep(Duration::from_millis(5)).await;}
        }).await.unwrap();
        assert!(service.snapshot().unwrap()["error"].is_null());
    }
    let page=service.history(None,20).unwrap();
    let rows:Vec<_>=page["messages"].as_array().unwrap().iter().filter(|row|row["role"]=="assistant").collect();
    assert_eq!(rows.len(),2);
    for (index,row) in rows.iter().enumerate() {
        assert_eq!(row["id"],preview[index]["id"]);
        assert_eq!(row["status"],if interrupted{"interrupted"}else{"sent"});
        assert_eq!(row["text"],if interrupted{texts[index].strip_suffix(" complete").unwrap()}else{texts[index]});
    }
    server.abort();
}

#[tokio::test]
async fn asta_responses_streams_interleaved_send_previews_before_done(){exercise(true,false).await;}
#[tokio::test]
async fn asta_chat_streams_interleaved_send_previews_before_done(){exercise(false,false).await;}
#[tokio::test]
async fn asta_responses_interrupted_stream_keeps_partial_bubbles(){exercise(true,true).await;}
#[tokio::test]
async fn asta_chat_interrupted_stream_keeps_partial_bubbles(){exercise(false,true).await;}
