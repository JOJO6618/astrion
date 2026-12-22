use super::*;
use crate::tools::media;
use std::fs;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(uuid::Uuid::new_v4().to_string());
        for d in ["data", "workspace", "config", "deploy"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        Self(root)
    }
    fn json(&self, path: &str, body: Value) {
        fs::write(self.0.join(path), body.to_string()).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn video_model_routes_do_not_depend_on_version() {
    let root = Fixture::new();
    root.json(
        "data/codex_auth.json",
        json!({"tokens":{"access_token":"fixture","refresh_token":"fixture"}}),
    );
    root.json("data/codex_models.json",json!({"models":[
        {"slug":"future","visibility":"list","supported_in_api":true,"input_modalities":["text","image","audio"]},
        {"slug":"image","visibility":"list","supported_in_api":true,"input_modalities":["text","image"]}]}));
    root.json(
        "config/providers_catalog.json",
        json!({"providers":[{"id":"openai-api","modelsdev_key":"openai"}]}),
    );
    root.json("config/modelsdev_snapshot.json",json!({"providers":{"openai":{"models":{"future":{"modalities_input":["image","audio"],"tool_call":true}}}}}));
    root.json("data/providers.json",json!({"providers":{
        "first":{"catalog_id":"openai-api","base_url":"https://api.openai.com/v1","api_key":"fixture","models":[{"id":"future"}]},
        "other":{"catalog_id":"openai-api","base_url":"https://other.invalid/v1","api_key":"fixture","models":[{"id":"future"}]}
    }}));
    root.json("deploy/custom_models.json",json!([{"model_name":"manual","model_id":"custom","url":"https://custom.invalid/v1","apikey":"fixture","supports_gpt_video":true}]));
    let catalog = crate::catalog::CatalogSource::with_paths(
        &root.0,
        &root.0.join("deploy"),
        &root.0.join("data"),
    )
    .load();
    for key in ["openai-codex/future", "first/future", "manual"] {
        let selected = catalog.select(Some(key), false).unwrap();
        assert_eq!(selected.api_protocol, "responses");
        assert_eq!(selected.prompt_multimodal, "image,gpt_video");
    }
    for key in ["openai-codex/image", "other/future"] {
        assert_eq!(
            catalog.select(Some(key), false).unwrap().prompt_multimodal,
            "image"
        );
    }
    assert!(!catalog.models_response().to_string().contains("fixture"));
}

#[test]
fn video_arguments_and_pages() {
    let info = Info {
        width: 1280,
        height: 720,
        duration: 8.,
        fps: Some(24.),
        has_audio: true,
    };
    let parse = |v: Value| request::Request::parse(&v, &info, "fixture");
    let meta = parse(json!({"path":"clip.mp4","intent":"info"})).unwrap();
    assert!(!meta.audio && !meta.frames);
    assert_eq!(meta.size, (640, 360));
    for invalid in [
        json!({"fps":0}),
        json!({"fps":61}),
        json!({"start":2,"end":2}),
        json!({"resolution":0}),
        json!({"modalities":["audio","audio"]}),
        json!({"cursor":"bad"}),
    ] {
        assert!(parse(invalid).is_err());
    }
    let mut args = json!({"path":"clip.mp4","fps":4,"end":4,"modalities":["frames"]});
    let page = parse(args.clone()).unwrap();
    assert_eq!(page.window(true).unwrap(), (0., 3., 12));
    args["cursor"] = json!(format!("{}.1", page.key));
    assert_eq!(
        parse(args.clone()).unwrap().window(true).unwrap(),
        (3., 4., 4)
    );
    args["fps"] = json!(1);
    assert!(parse(args).is_err());
    let defs = crate::responses::flatten_tools(&[definition(media::VIDEO)]);
    assert_eq!(defs[0]["name"], "view_video");
    assert_eq!(
        defs[0]["parameters"]["properties"]["resolution"]["anyOf"][2]["type"],
        "null"
    );
    assert!(
        media::definition(media::VIDEO)["function"]["parameters"]["properties"]
            .get("fps")
            .is_none()
    );
}

#[tokio::test]
#[ignore = "requires local FFmpeg plus a synthetic 8s 1280x720 24fps MP4 with AAC"]
async fn video_decode_and_responses_replay() {
    let fixture = Fixture::new();
    let dir = fixture.0.join("workspace");
    let data = fixture.0.join("data");
    fs::copy(
        std::env::var_os("ASTRION_TEST_VIDEO").expect("set ASTRION_TEST_VIDEO"),
        dir.join("clip.mp4"),
    )
    .unwrap();
    let call = |args: Value| {
        let data = data.clone();
        let dir = dir.clone();
        async move {
            local(
                data,
                dir.clone(),
                dir,
                &Value::Null,
                args["path"].as_str().unwrap(),
                &args,
            )
            .await
        }
    };
    let meta = call(json!({"path":"clip.mp4"})).await;
    assert_eq!(meta["success"], true, "{meta}");
    assert_eq!(meta["width"], 1280);
    assert!(meta.get("media_refs").is_none());
    assert_eq!(call(json!({"path":"../clip.mp4"})).await["success"], false);
    let mut args = json!({"path":"clip.mp4","start":1,"end":5,"fps":4,"resolution":180,"modalities":["frames","audio"]});
    let result = call(args.clone()).await;
    assert_eq!(result["frame_count"], 12, "{result}");
    assert_eq!(result["audio_status"], "present");
    assert!(!result.to_string().contains("base64"));
    args["cursor"] = result["next_cursor"].clone();
    let page = call(args.clone()).await;
    assert_eq!(page["frame_count"], 4, "{page}");
    assert_eq!(page["media_refs"][0]["video_timestamp"], 4.);
    assert!(page["next_cursor"].is_null());
    let mut row =
        json!({"role":"tool","tool_call_id":"c","name":"view_video","content":page.to_string()});
    media::annotate(&mut row, &page);
    let history = vec![
        json!({"role":"assistant","content":"","tool_calls":[{"id":"c","type":"function","function":{"name":"view_video","arguments":args.to_string()}}]}),
        row,
    ];
    let projected = media::project(&history, &data, true, false, true);
    let clean = crate::model::tool_results::for_request(&projected);
    let input = crate::responses::chat_request_to_input(&clean);
    let blocks = &input[1]["output"];
    assert_eq!(input[1]["call_id"], "c");
    assert_eq!(blocks.as_array().unwrap().len(), 11);
    assert_eq!(blocks[2]["type"], "input_image");
    assert_eq!(blocks[10]["type"], "input_audio");
    assert!(!blocks[0].to_string().contains("media_refs"));
    assert!(
        !serde_json::to_string(&media::project(&history, &data, true, false, false))
            .unwrap()
            .contains("base64")
    );
    let audio = call(json!({"path":"clip.mp4","start":0.5,"end":1.5,"modalities":["audio"]})).await;
    assert_eq!(audio["media_refs"][0]["size"], 48044, "{audio}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "real media tools, local HTTP only"]
async fn video_agent_http_path_then_multimodal_result() {
    use crate::{
        catalog::CatalogSource,
        runtime::{ModelConfig, Runtime},
        tools::ToolSet,
    };
    use axum::{Json, Router, routing::post};
    let fixture = Fixture::new();
    let dir = fixture.0.join("workspace");
    let data = fixture.0.join("data");
    let path = ".astrion/user_upload/clip.mp4";
    fs::create_dir_all(dir.join(".astrion/user_upload")).unwrap();
    fs::copy(
        std::env::var_os("ASTRION_TEST_VIDEO").unwrap(),
        dir.join(path),
    )
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let server=Router::new().route("/v1/responses",post(move |Json(body):Json<Value>|{
        let tx=tx.clone();
        async move {
            let done=body["input"].as_array().unwrap().iter().any(|i|i["type"]=="function_call_output");
            tx.send(body).unwrap();
            let mut events=Vec::new();
            if done {events.push(json!({"type":"response.output_text.delta","delta":"done"}));}else{
                let call=json!({"type":"function_call","id":"fc_video","call_id":"call_video","name":"view_video"});
                events.push(json!({"type":"response.output_item.added","item":call,"output_index":0}));
                events.push(json!({"type":"response.function_call_arguments.delta","item_id":"fc_video","delta":json!({"path":path,"start":0,"end":1,"modalities":["frames","audio"],"resolution":180}).to_string()}));
                events.push(json!({"type":"response.output_item.done","item":call,"output_index":0}));
            }
            events.push(json!({"type":"response.completed","response":{"output":[],"usage":{"input_tokens":12,"output_tokens":4,"total_tokens":16}}}));
            ([("content-type","text/event-stream")],events.iter().map(|x|format!("data: {x}\n\n")).collect::<String>())
        }
    }));
    let handle = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    fixture.json("deploy/custom_models.json",json!([{"model_name":"manual","model_id":"custom","url":url,"apikey":"fixture","supports_gpt_video":true}]));
    let catalog = CatalogSource::with_paths(&fixture.0, &fixture.0.join("deploy"), &data).load();
    let model = ModelConfig::from_catalog(catalog.select(Some("manual"), false).unwrap()).unwrap();
    let rt = Runtime::open(&data).unwrap();
    rt.bind_workspace_with_tools("sample", &dir, ToolSet::for_workspace(&dir, &data).unwrap())
        .unwrap();
    let accepted = rt
        .create_task(
            "sample",
            &json!({"message":"Inspect this clip","videos":[path]}),
            model,
        )
        .unwrap();
    let id = accepted["data"]["task_id"].as_str().unwrap();
    let status = tokio::time::timeout(Duration::from_secs(25), async {
        loop {
            let poll = rt.poll_task("sample", id, 0).unwrap();
            if poll["data"]["status"] != "running" {
                break poll["data"]["status"].clone();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(status, "succeeded");
    let first = rx.try_recv().unwrap();
    let second = rx.try_recv().unwrap();
    assert!(first["input"].to_string().contains(path));
    assert!(!first.to_string().contains("data:video/"));
    assert!(
        first["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["name"] == "view_video"
                && tool["parameters"]["properties"]["fps"].is_object())
    );
    let result = second["input"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["type"] == "function_call_output")
        .unwrap();
    assert_eq!(result["call_id"], "call_video");
    assert_eq!(
        result["output"][2]["type"], "input_image",
        "{}",
        result["output"][0]
    );
    assert_eq!(result["output"][4]["type"], "input_audio");
    assert!(!second.to_string().contains("data:video/"));
    handle.abort();
}
