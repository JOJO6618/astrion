use super::{LegacyDocument, Scratch, agent, fs, json};

#[test]
fn ordinary_path_mentions_preserve_agent_history() {
    let root = Scratch::new();
    let mut raw = agent();
    raw["metadata"]["compression_count"] = json!(0);
    raw["metadata"]["deep_compression_records"] = json!([]);
    raw["metadata"]["compression_error"] =
        json!("Compressed history or handoff artifacts require the original environment");
    raw["messages"][0]["content"] = json!("请检查 .astrion/handoff/ 下的历史。");
    raw["messages"][2]["content"] =
        json!(r#"{"original_file":"format!(\".astrion/compact_result/{name}\")"}"#);
    raw["messages"][3]["content"] = json!(r"代码包含 .astrion\handoff\ 路径。");
    let document = LegacyDocument::from_value(raw.clone()).unwrap();

    assert!(document.inspect().runnable);
    let path = &root.0;
    let history = document.agent_history_with_media(path, path, path).unwrap();
    assert_eq!(history[3]["content"], raw["messages"][2]["content"]);
    assert_eq!(
        document.agent_history_after_clear(0, path, path, path).unwrap(),
        history
    );
    assert_eq!(document.raw(), &raw);
}

#[test]
fn tagged_handoff_checks_the_real_artifact_without_a_counter() {
    let root = Scratch::new();
    let path = &root.0;
    let relative = ".astrion/compact_result/summary.md";
    let guide = format!("压缩记录文件：{relative}\n\n本次压缩摘要：\n真实摘要");
    let mut raw = agent();
    raw["messages"].as_array_mut().unwrap().extend([
        json!({
            "role":"user",
            "content":guide,
            "metadata":{"message_source":"compression_handoff"}
        }),
        json!({
            "role":"user",
            "content":"压缩记录文件：.astrion/compact_result/quoted.md\n\n本次压缩摘要：\n用户引用"
        }),
    ]);
    let document = LegacyDocument::from_value(raw).unwrap();

    assert_eq!(document.agent_history().unwrap_err().status, 422);
    let error = document.agent_history_with_media(path, path, path).unwrap_err();
    assert!(error.message.contains("saved compression record is unavailable"));

    fs::create_dir_all(path.join(".astrion/compact_result")).unwrap();
    fs::write(path.join(relative), "真实压缩记录").unwrap();
    let history = document.agent_history_with_media(path, path, path).unwrap();
    assert_eq!(history[5]["role"], "user");
    assert_eq!(history[5]["content"], format!("<conversation_summary>\n{guide}\n</conversation_summary>"));
}

#[test]
fn legacy_guide_can_restore_a_recorded_compression() {
    let root = Scratch::new();
    let path = &root.0;
    let mut raw = agent();
    raw["metadata"]["compression_count"] = json!(1);
    let document = LegacyDocument::from_value(raw.clone()).unwrap();
    assert_eq!(
        document.agent_history_with_media(path, path, path).unwrap_err().status,
        422
    );

    let relative = ".astrion/compact_result/old-summary.md";
    let guide = format!("旧版交接\n\n压缩记录文件：{relative}\n\n本次压缩摘要：\n旧摘要");
    raw["messages"].as_array_mut().unwrap().push(json!({"role":"user", "content":guide}));
    fs::create_dir_all(path.join(".astrion/compact_result")).unwrap();
    fs::write(path.join(relative), "旧压缩记录").unwrap();

    let document = LegacyDocument::from_value(raw).unwrap();
    let history = document.agent_history_with_media(path, path, path).unwrap();
    assert_eq!(history.last().unwrap()["content"], guide);
}
