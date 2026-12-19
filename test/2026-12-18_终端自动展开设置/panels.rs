use super::{CatalogSource, Fixture, Method, Personalization, Server, StatusCode, Value, fs, json};

const API: &str = "/api/personalization";
const TERMINAL: &str = "auto_open_terminal_panel";

#[tokio::test]
async fn terminal_auto_open_survives_reload_and_unrelated_updates() {
    let fixture = Fixture::new();
    let root = &fixture.directory;
    let data = root.join("data");
    fs::create_dir_all(&data).unwrap();
    let preferences = Personalization::new(
        CatalogSource::with_paths(root, root, &data),
        root.join("global"),
        root.join("private"),
    );
    let server = Server::start(preferences.router()).await;
    let read = || async { server.get(API, false).await.json::<Value>().await.unwrap() };
    let initial = read().await;
    for (patch, enabled) in [
        (json!({(TERMINAL): false}), false),
        (json!({"quick_dock_auto_expand": false}), false),
        (json!({(TERMINAL): true}), true),
    ] {
        let response = server
            .request(Method::POST, API)
            .json(&patch)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let saved: Value = response.json().await.unwrap();
        assert_eq!(saved["success"], true);
        let reloaded = read().await;
        assert_eq!(reloaded["data"][TERMINAL], enabled);
        assert_eq!(saved["data"][TERMINAL], enabled);
        let disk: Value =
            serde_json::from_slice(&fs::read(data.join("personalization.json")).unwrap()).unwrap();
        assert_eq!(disk[TERMINAL], enabled);
    }
    assert_eq!(initial["data"][TERMINAL], true);
    assert_eq!(read().await["data"]["quick_dock_auto_expand"], false);
}
