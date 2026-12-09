use super::*;
use super::tests::Fixture;
use crate::legacy::LegacyDocument;
use std::{sync::mpsc, time::Duration};

#[test]
fn asta_snapshot_returns_context_usage_and_releases_runtime_for_conversations() {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let fixture = Fixture::new();
        let runtime = Runtime::open(&fixture.data).unwrap();
        let service = fixture.service(runtime.clone());
        service.ensure_workspace().unwrap();
        let state = service.state().unwrap().clone();
        let document = json!({
            "id": state.conversation_id,
            "title": "Asta",
            "metadata": {"asta":true, "project_path":fixture.project},
            "messages": [{"role":"user", "content":"Keep this history"}],
            "token_statistics": {"current_context_tokens":155000}
        });
        runtime.store().unwrap().persist(
            "asta", LegacyDocument::from_value(document).unwrap(), true,
        ).unwrap();

        for _ in 0..2 {
            let snapshot = service.snapshot().unwrap();
            assert_eq!(snapshot["context_tokens"], 155000);
            assert_eq!(snapshot["running"], false);
            assert!(runtime.navigation_session("asta", &state.conversation_id).unwrap().is_some());
            assert_eq!(runtime.store().unwrap().read("asta", &state.conversation_id)
                .unwrap().into_raw()["messages"][0]["content"], "Keep this history");
        }
        sender.send(()).unwrap();
    });
    receiver.recv_timeout(Duration::from_secs(5))
        .expect("Asta snapshot must not acquire the runtime mutex recursively");
}
