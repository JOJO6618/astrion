use super::*;

#[tokio::test]
async fn free_pokes_persist_and_suppress_both_events_from_stale_tabs() {
    let fixture = Fixture::new();
    let service = fixture.service(Runtime::open(&fixture.data).unwrap());
    let legacy: Settings = serde_json::from_value(json!({"notifications":false})).unwrap();
    assert!(!legacy.free_pokes);
    state::save(&fixture.root.join("config/custom_models.json"),
        &json!({"models":[{"model_name":"fixture","model_id":"fixture","url":"http://127.0.0.1:1","apikey":"synthetic"}]})).unwrap();
    let snapshot = service
        .configure(&json!({"enabled":true,"model":"fixture","free_pokes":true}))
        .unwrap();
    assert_eq!(snapshot["settings"]["notifications"], true);
    let saved: State = state::load(&service.0.root.join("state.json")).unwrap();
    assert!(saved.settings.free_pokes);
    let streak = uuid::Uuid::new_v4();
    let poke = |count| {
        service
            .accept_avatar_poke(&saved.conversation_id, 0.0, streak, count)
            .unwrap()
    };
    for count in [10, 11] {
        assert_eq!(poke(count)["ignored"], true);
    }
    for phase in ["start", "final"] {
        assert!(
            !service
                .inbox_path(&format!("avatar-poke-{streak}-{phase}"))
                .exists()
        );
    }
    service.configure(&json!({"free_pokes":false})).unwrap();
    for count in [10, 11] {
        assert_eq!(poke(count)["success"], true);
    }
    let total: Value =
        state::load(&service.inbox_path(&format!("avatar-poke-{streak}-final"))).unwrap();
    assert!(
        total["content"]
            .as_str()
            .unwrap()
            .contains("累计戳了 11 次")
    );
}
