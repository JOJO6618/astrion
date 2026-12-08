use super::*;

#[test]
fn edited_text_preserves_interleaving_and_phase() {
    let mut message = json!({"role":"assistant","message_id":"response","content":"你好世界尾部",
        "display_blocks":[{"id":"r1","type":"thinking","content":"first"},
            {"id":"t1","type":"text","content":"你好世界"},
            {"id":"r2","type":"thinking","content":"second"},
            {"id":"t2","type":"text","content":"尾部"}],
        "metadata":{"responses_output_items":[{"type":"reasoning","encrypted_content":"opaque"},
            {"type":"message","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"你好世界"}]},
            {"type":"reasoning","encrypted_content":"opaque2"},
            {"type":"message","role":"assistant","phase":"final_answer","content":[{"type":"output_text","text":"尾部"}]}]}});
    synchronize(&mut message, "你好新世界尾部");
    assert_eq!(message["display_blocks"][1]["content"], "你好新世界");
    assert_eq!(message["display_blocks"][3]["content"], "尾部");
    assert_eq!(
        message["metadata"]["responses_output_items"][1]["content"][0]["text"],
        "你好新世界"
    );
    assert_eq!(
        message["metadata"]["responses_output_items"][3]["phase"],
        "final_answer"
    );
    assert_eq!(message["display_blocks"][2]["id"], "r2");
}

#[test]
fn replacements_deletions_insertions_and_unicode_round_trip() {
    for parts in [
        vec!["abc", "def", "ghi"],
        vec!["", "你好", "🌏"],
        vec!["", "", ""],
    ] {
        let parts: Vec<_> = parts.into_iter().map(str::to_owned).collect();
        for replacement in [
            "",
            "abc",
            "abcdefghi",
            "abc+++defghi",
            "abcghi",
            "abXYhi",
            "新🌏内容",
            "你好🌏后缀",
        ] {
            let output = redistribute(&parts, replacement);
            assert_eq!(output.len(), parts.len());
            assert_eq!(output.concat(), replacement, "{parts:?} -> {replacement}");
        }
    }
}
