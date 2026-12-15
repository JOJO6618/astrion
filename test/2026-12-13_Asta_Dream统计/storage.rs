use super::*;

#[tokio::test]
async fn dedicated_data_and_ledgers_count_once_with_shared_files_kept_separate() {
    let fixture = Fixture::new();
    let mut expected = std::collections::BTreeMap::<&str, (u64, u64)>::new();
    for (category, path) in [
        ("asta", "asta/messages.sqlite3"),
        ("asta", "asta/archives/compact-1/text.md"),
        ("asta", "conversations/asta/conversations.sqlite3-wal"),
        (
            "asta",
            "api_costs/conv_asta_0123456789abcdef0123456789abcdef.json",
        ),
        ("dream", "dream/batches/one/report.md"),
        ("dream", "api_costs/asta_dream.json"),
        (
            "other",
            "api_costs/conv_asta_dispatch_0123456789abcdef0123456789abcdef.json",
        ),
        ("other", "api_costs/asta_dream.json.bak"),
        ("agent_conversations", "conversations/asta2/history.json"),
        ("sub_agents", "sub_agents.sqlite3"),
        ("chat", "chat/memory/entry.md"),
    ] {
        let file = write(&fixture.data, path, path.as_bytes());
        let entry = expected.entry(category).or_default();
        entry.0 += bytes(&file);
        entry.1 += 1;
    }
    let snapshot = wait_for_scan(&fixture.app(), &Value::Null).await;
    let total: u64 = expected.values().map(|entry| entry.0).sum();
    assert_eq!(snapshot["total_bytes"], total);
    for category in snapshot["categories"].as_array().unwrap() {
        let id = category["id"].as_str().unwrap();
        let (size, files) = expected.remove(id).unwrap_or_default();
        assert_eq!(category["bytes"], size, "{id}");
        assert_eq!(category["files"], files, "{id}");
    }
    assert!(expected.is_empty());
}
