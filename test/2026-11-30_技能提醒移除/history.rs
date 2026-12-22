use super::{LegacyDocument, Scratch, agent, fs, json};

#[test]
fn retired_hints_are_skipped_without_moving_media_or_rewriting_history() {
    let root = Scratch::new();
    let workspace = root.0.join("workspace");
    let data = root.0.join("data");
    fs::create_dir(&workspace).unwrap();
    fs::create_dir(&data).unwrap();
    fs::write(workspace.join("fixture.png"), b"A").unwrap();
    let mut raw = agent();
    let rows = raw["messages"].as_array_mut().unwrap();
    rows.splice(0..0, [
        json!({"role":"user","content":"Earlier context"}),
        json!({"role":"system","content":"[系统自动插入的提示信息] Python hint"}),
        json!({"role":"system","content":"Rust hint","metadata":{
            "visibility":"hidden","message_source":"skill_hints","starts_work":false
        }}),
    ]);
    rows[3]["images"] = json!(["fixture.png"]);
    rows.insert(4, json!({
        "role":"user","content":"[系统自动插入的提示信息] Quoted in an attached skill",
        "metadata":{"visibility":"hidden","message_source":"skill"}
    }));
    rows.insert(5, json!({"role":"system","content":"A regular system message"}));
    let document = LegacyDocument::from_value(raw.clone()).unwrap();
    let plain = document.agent_history().unwrap();
    let ordinary = document.agent_history_with_media(&data, &workspace, &workspace).unwrap();
    let after_clear = document.agent_history_after_clear(1, &data, &workspace, &workspace).unwrap();

    assert_eq!(ordinary.len(), raw["messages"].as_array().unwrap().len() - 1);
    assert_eq!(ordinary[0]["content"], raw["metadata"]["frozen_system_prompt"]);
    assert_eq!(ordinary[1]["content"], "Earlier context");
    assert_eq!(ordinary[2]["content"][0]["text"], raw["messages"][3]["content"]);
    assert_eq!(ordinary[2]["content"][1]["image_url"]["url"], "data:image/png;base64,QQ==");
    assert_eq!(ordinary[3]["role"], "user");
    assert_eq!(ordinary[3]["content"], format!("<astrion_notice source=\"skill\">\n{}\n</astrion_notice>", raw["messages"][4]["content"].as_str().unwrap()));
    assert_eq!(ordinary[4]["content"], "A regular system message");
    assert_eq!(ordinary[5]["tool_calls"][0]["id"], ordinary[6]["tool_call_id"]);
    assert_eq!(plain[2]["content"], ordinary[2]["content"][0]["text"]);
    assert_eq!(&plain[3..], &ordinary[3..]);
    assert_eq!(after_clear[0], ordinary[0]);
    assert_eq!(&after_clear[1..], &ordinary[2..]);
    assert_eq!(document.raw(), &raw);

    raw["messages"][0]["metadata"]["deep_compacted"] = json!(true);
    raw["metadata"]["last_deep_compression_record"] = json!({"summary":"Earlier summary"});
    let compressed = LegacyDocument::from_value(raw.clone()).unwrap();
    let restored = compressed.agent_history_with_media(&data, &workspace, &workspace).unwrap();
    assert_eq!(restored[1]["role"], "user");
    assert_eq!(restored[1]["content"], "<conversation_summary>\nEarlier summary\n</conversation_summary>");
    assert_eq!(restored[0], ordinary[0]);
    assert_eq!(&restored[2..], &ordinary[2..]);
    assert_eq!(compressed.raw(), &raw);
}
