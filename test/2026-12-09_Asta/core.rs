use super::*;
use serde_json::json;
use std::sync::atomic::{AtomicUsize,Ordering};

pub(super) struct Fixture{pub(super) root:PathBuf,pub(super) data:PathBuf,pub(super) project:PathBuf}
impl Fixture{
    pub(super) fn new()->Self{
        let root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/2026-12-09_Asta").join(format!("run-{}",uuid::Uuid::new_v4()));
        let data=root.join("data");let project=root.join("project");
        std::fs::create_dir_all(&data).unwrap();std::fs::create_dir_all(&project).unwrap();
        Self{root:root.canonicalize().unwrap(),data:data.canonicalize().unwrap(),project:project.canonicalize().unwrap()}
    }
    pub(super) fn catalog(&self)->CatalogSource{CatalogSource::with_paths(&self.root,&self.root.join("config"),&self.data)}
    pub(super) fn service(&self,runtime:Runtime)->Asta{
        let catalog=self.catalog();
        let project=self.project.clone();
        let dream=Dream::open(&self.data,runtime.clone(),catalog.clone(),||Ok(vec![])).unwrap();
        let service=Asta::open(&self.data,runtime,catalog,dream,move||{
            let mut catalog=HostCatalog::default();catalog.workspaces.push(RegisteredWorkspace{id:"default".into(),label:"Default".into(),path:project.clone()});catalog.default_workspace_id=Some("default".into());Ok(catalog)
        }).unwrap();
        service.state().unwrap().default_root=Some(self.project.clone());
        service
    }
}
impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}

#[test]
fn asta_timeline_revision_observes_updates_without_reordering_messages(){
    let fixture=Fixture::new();let timeline=Timeline::open(&fixture.data.join("asta")).unwrap();
    timeline.put("first",json!({"text":"a","created_at":10})).unwrap();
    timeline.put("user",json!({"text":"interjection","created_at":11})).unwrap();
    let before=timeline.page(None,20).unwrap();let revision=before["revision"].as_i64().unwrap();
    timeline.put("first",json!({"text":"complete","created_at":999})).unwrap();
    let changes=timeline.changes(revision).unwrap();assert_eq!(changes["messages"].as_array().unwrap().len(),1);
    assert_eq!(changes["messages"][0]["id"],"first");assert_eq!(changes["messages"][0]["created_at"].as_f64(),Some(10.0));
    let page=timeline.page(None,1).unwrap();assert_eq!(page["messages"][0]["id"],"user");assert_eq!(page["has_more"],true);
    let first=timeline.page(page["before"].as_i64(),1).unwrap();assert_eq!(first["messages"][0]["text"],"complete");
    assert_eq!(timeline.last_sequence().unwrap(),2);
}

#[tokio::test]
async fn asta_real_loop_sends_only_explicit_messages_and_keeps_human_input(){
    use axum::{Router,routing::post};
    let fixture=Fixture::new();
    let received=Arc::new(Mutex::new(Vec::<Value>::new()));let calls=Arc::new(AtomicUsize::new(0));
    let app=Router::new().route("/chat/completions",post({let received=received.clone();let calls=calls.clone();move|axum::Json(body):axum::Json<Value>|{
        received.lock().unwrap().push(body);
        let index=calls.fetch_add(1,Ordering::SeqCst);
        async move{
            let delta = if index % 2 == 0 {
                let messages = [
                    json!({"intent":"回复用户","type":"text","text":"普通回复"}),
                    json!({"intent":"发送进度","type":"text","text":"普通进度","notify":false}),
                    json!({"intent":"提醒用户","type":"text","text":"重要提醒 😀","notify":true}),
                ];
                let mut calls = messages.iter().enumerate().map(|(position, args)| json!({
                    "index":position,"id":format!("send-{index}-{position}"),"type":"function",
                    "function":{"name":"send_message_to_user","arguments":args.to_string()}
                })).collect::<Vec<_>>();
                let args = json!({"intent":"Rename Asta","action":"update","field":"self_identify","value":"Renamed Asta"});
                calls.push(json!({"index":calls.len(),"id":"rename-asta","type":"function",
                    "function":{"name":"manage_personalization","arguments":args.to_string()}}));
                json!({"tool_calls":calls})
            } else {
                json!({"content":"INTERNAL FINAL MUST STAY HIDDEN"})
            };
            let part=json!({"choices":[{"index":0,"delta":delta,"finish_reason":null}]});let end=json!({"choices":[{"index":0,"delta":{},"finish_reason":if index%2==0{"tool_calls"}else{"stop"}}],"usage":{"prompt_tokens":100,"completion_tokens":10,"total_tokens":110}});
            ([("content-type","text/event-stream")],format!("data: {part}\n\ndata: {end}\n\ndata: [DONE]\n\n"))
        }
    }}));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let base=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move{axum::serve(listener,app).await.unwrap();});
    state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[{"model_name":"fixture","model_id":"fixture","url":base,"apikey":"synthetic"}]})).unwrap();
    state::save(&fixture.data.join("personalization.json"),&json!({"default_model":"fixture","enabled":true,"self_identify":"Regular agent","ui_locale":"en-US"})).unwrap();
    let preferences = crate::web_assets::personalization::Personalization::new(fixture.catalog(), fixture.root.join("global-skills"), fixture.root.join("private-skills"));
    let runtime=Runtime::open(&fixture.data).unwrap().with_personalization(preferences.clone());let service=fixture.service(runtime.clone());
    service.configure(&json!({"enabled":true,"model":"fixture","name":"Test Asta"})).unwrap();
    // Welcome is exercised separately: this test starts with a real human turn.
    {let mut state=service.state().unwrap();state.welcomed=true;service.persist(&state).unwrap();}
    let human="  original\nline 😀  ";
    service.accept_user(&json!({"message_id":"human-one","message":human})).unwrap();
    service.flush().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10),async{
        loop{if calls.load(Ordering::SeqCst)>=2 && service.snapshot().unwrap()["running"]==false{break;}tokio::time::sleep(std::time::Duration::from_millis(10)).await;}
    }).await.unwrap();
    let snapshot=service.snapshot().unwrap();let conversation=snapshot["conversation_id"].as_str().unwrap();
    let history=runtime.session_history("asta",conversation).unwrap();
    assert!(history["conversation"]["messages"].as_array().unwrap().iter().any(|row|row["message_id"]=="human-one"&&row["content"]==human));
    let visible=service.history(None,20).unwrap();let rows=visible["messages"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["text"], human);
    assert!(rows[1..].iter().all(|row| row["status"] == "sent"));
    assert!(!visible.to_string().contains("INTERNAL FINAL"));
    let notifications = service.claim_notifications().unwrap();
    let notices = notifications["data"].as_array().unwrap();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["body"], "重要提醒 😀");
    assert_eq!(notices[0]["title"], "Renamed Asta");
    assert_eq!(snapshot["name"], "Renamed Asta");
    assert_eq!(service.manage_personalization(&json!({"action":"read"})).unwrap()["data"]["self_identify"], "Renamed Asta");
    assert_eq!(preferences.apply_model_tool(&json!({"action":"read"})).unwrap()["data"]["self_identify"], "Regular agent");
    preferences.apply_model_tool(&json!({"action":"update","field":"self_identify","value":"Renamed regular"})).unwrap();
    assert_eq!(service.snapshot().unwrap()["name"], "Renamed Asta");
    drop(service);
    drop(runtime);
    let reopened = fixture.service(Runtime::open(&fixture.data).unwrap());
    assert_eq!(reopened.snapshot().unwrap()["name"], "Renamed Asta");
    let requests=received.lock().unwrap();let tools=requests[0]["tools"].as_array().unwrap();
    let send = tools.iter().find(|tool| tool["function"]["name"] == "send_message_to_user").unwrap();
    assert_eq!(send["function"]["parameters"]["properties"]["notify"]["default"], false);
    assert!(!tools.iter().any(|tool|matches!(tool["function"]["name"].as_str(),Some("ask_user"|"write_file"|"create_skill"|"todo_create"|"enter_worktree"))));
    assert!(requests[0]["messages"][0]["content"].as_str().unwrap().contains("Test Asta"));
    let second = requests[1]["messages"].as_array().unwrap();
    let rename = second.iter().find(|row| row["tool_call_id"] == "rename-asta").unwrap();
    let result: Value = serde_json::from_str(rename["content"].as_str().unwrap()).unwrap();
    assert_eq!(result["success"], true);
    assert_eq!(result["updated_value"], "Renamed Asta");
    server.abort();
}

#[test]
fn asta_migrates_the_legacy_name_once() {
    let fixture = Fixture::new();
    let prefs = fixture.data.join("personalization.json");
    state::save(&prefs, &json!({"self_identify":"Legacy name"})).unwrap();
    let path = fixture.data.join("asta/state.json");
    state::save(&path, &json!({"settings":{"model":"fixture"}})).unwrap();
    let service = fixture.service(Runtime::open(&fixture.data).unwrap());
    assert_eq!(service.snapshot().unwrap()["name"], "Legacy name");
    state::save(&prefs, &json!({"self_identify":"Regular agent"})).unwrap();
    drop(service);
    let reopened = fixture.service(Runtime::open(&fixture.data).unwrap());
    assert_eq!(reopened.snapshot().unwrap()["name"], "Legacy name");
}

#[path = "welcome.rs"]
mod welcome;

#[path = "failed_loop.rs"]
mod failed_loop;

#[path = "card_batch.rs"]
mod card_batch;

#[path = "empty_final.rs"]
mod empty_final;

#[path = "../2026-12-09_Asta_end_turn/end_turn.rs"]
mod end_turn;

#[path = "streaming.rs"]
mod streaming;

#[path = "reset.rs"]
mod reset;

#[path = "../2026-12-10_Asta个性化通知/personalization.rs"]
mod personalization;

#[path = "../2026-12-10_Asta戳形象/avatar_poke.rs"]
mod avatar_poke;
#[path = "../2026-12-14_Asta随便戳/avatar_poke_settings.rs"]
mod avatar_poke_settings;
