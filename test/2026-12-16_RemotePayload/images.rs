use super::{Fixture, ID, Uuid, Value, contract_json, json};
use base64::{Engine, engine::general_purpose::STANDARD};

fn picture() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 2)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

fn result(bytes: &[u8]) -> Value {
    let content = json!([{"type":"text","text":"retained"},
        {"type":"image","mimeType":"image/png","data":STANDARD.encode(bytes)}]);
    json!({"tool_alias":"mcp__test__look", "success":true, "content":content,
           "raw_result":{"content":content}, "structured_content":{"important":true}})
}

fn messages(result: &Value) -> Vec<Value> {
    let mut tool = json!({"role":"tool","tool_call_id":"look","name":"mcp__test__look",
        "message_id":"msg_result", "content":result.to_string()});
    crate::tools::media::annotate(&mut tool, result);
    vec![
        json!({"role":"user","message_id":"msg_input","content":"hello"}),
        json!({"role":"assistant","message_id":"msg_tools","content":"","tool_calls":[
            {"id":"look","type":"function","function":{"name":"mcp__test__look","arguments":"{}"}}
        ]}),
        tool,
    ]
}

#[test]
fn remote_payload_storage_replay_and_export_references() {
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    std::fs::create_dir(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let bytes = picture();
    let mut value = result(&bytes);
    let image = value["content"][1].clone();
    value["content"].as_array_mut().unwrap().push(image);
    crate::mcp::images::store(&dir, &mut value).unwrap();
    assert_eq!(
        value["media_refs"][0]["media_id"],
        value["media_refs"][1]["media_id"]
    );
    assert!(!value.to_string().contains(&STANDARD.encode(&bytes)));
    let source = messages(&value);
    assert_eq!(source[2]["media_refs"].as_array().unwrap().len(), 2);
    let prepared = crate::tools::media::model_messages(&source, &dir, true, false);
    let model = crate::mcp::model_messages(&prepared, true);
    assert_eq!(model.len(), 3);
    assert_eq!(model[2]["role"], "tool");
    assert_eq!(model[2]["tool_call_id"], "look");
    assert_eq!(model[2]["_tool_media"].as_array().unwrap().len(), 2);
    assert_eq!(model[2]["content"], source[2]["content"]);
    for i in [0, 1] {
        assert_eq!(
            model[2]["_tool_media"][i]["image_url"]["url"],
            format!("data:image/png;base64,{}", STANDARD.encode(&bytes))
        );
    }
    assert_eq!(
        crate::tools::media::model_messages(&source, &dir, false, false).len(),
        3
    );
    let old = messages(&result(&bytes));
    let old_model = crate::mcp::model_messages(&old, true);
    assert_eq!(old_model.len(), 3);
    assert_eq!(old_model[2]["role"], "tool");
    assert_eq!(old_model[2]["tool_call_id"], "look");
    assert_eq!(old_model[2]["_tool_media"][0]["image_url"]["url"], format!("data:image/png;base64,{}", STANDARD.encode(&bytes)));
    let mut invalid = result(b"<svg>not an image</svg>");
    assert!(crate::mcp::images::store(&dir, &mut invalid).is_err());
    assert!(invalid["content"][1]["data"].is_string());
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn remote_payload_legacy_snapshot_and_scoped_download() {
    use axum::{
        body::{Body, to_bytes},
        http::{Method, StatusCode},
    };
    let mut bytes = picture();
    bytes.resize(7 * 1024 * 1024, 0);
    let rows = messages(&result(&bytes));
    assert!(rows[2]["content"].as_str().unwrap().len() > 16 * 1024 * 1024);
    let fixture = Fixture::new(rows, None);
    let (cookie, _) = fixture.login().await;
    let headers = [("cookie", cookie.as_str())];
    let response = fixture
        .request(
            Method::GET,
            &format!("/api/conversations/{ID}/bootstrap"),
            &headers,
            Body::empty(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let snapshot = contract_json(response).await;
    assert!(snapshot.to_string().len() < 32 * 1024);
    let tool: Value =
        serde_json::from_str(snapshot["data"]["messages"][2]["content"].as_str().unwrap()).unwrap();
    assert_eq!(tool["legacy_images"]["indices"], json!([1]));
    assert_eq!(tool["content"][0]["text"], "retained");
    assert_eq!(tool["structured_content"]["important"], true);
    let path = format!("/api/conversations/{ID}/mcp-images/2/1?call=look");
    let image = fixture
        .request(Method::GET, &path, &headers, Body::empty())
        .await;
    assert_eq!(image.status(), StatusCode::OK);
    assert_eq!(image.headers()["content-type"], "image/png");
    assert!(
        to_bytes(image.into_body(), bytes.len())
            .await
            .unwrap()
            .as_ref()
            == bytes
    );
    for wrong in [
        path.replace("look", "other"),
        path.replace("/2/1", "/2/0"),
        format!("{path}&workspace_id=wrong"),
    ] {
        assert_eq!(
            fixture
                .request(Method::GET, &wrong, &headers, Body::empty())
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        fixture
            .request(Method::GET, &path, &[], Body::empty())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
}
