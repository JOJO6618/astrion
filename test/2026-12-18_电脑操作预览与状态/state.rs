use super::*;

#[test]
fn initial_state_is_explicit_and_runtime_changes_are_compact() {
    for enabled in [false, true] {
        let mut meta = Map::new();
        let text = initial_text(&mut meta, Some(enabled));
        assert!(text.contains(if enabled {
            "当前已开启"
        } else {
            "当前已关闭"
        }));
        let mut saved = Value::Object(meta);
        saved["frozen_system_prompt"] = json!(text);
        assert!(change(&saved, enabled).is_none());
        let notice = change(&saved, !enabled).unwrap();
        assert_eq!(notice["role"], "user");
        assert_eq!(notice["metadata"]["starts_work"], false);
        assert_eq!(notice["metadata"]["visibility"], "compact");
        assert_eq!(
            notice["metadata"]["mode"],
            if enabled { "off" } else { "on" }
        );
        saved[BASELINE] = json!(!enabled);
        assert!(change(&saved, !enabled).is_none());
        assert_eq!(saved["frozen_system_prompt"], text);
        assert!(change(&saved, enabled).is_some());
    }
}

#[test]
fn unknown_and_legacy_need_a_notice_without_rewriting_the_frozen_prompt() {
    let saved = json!({"frozen_system_prompt":"old"});
    assert!(change(&saved, false).is_some());
    assert_eq!(saved["frozen_system_prompt"], "old");
    let mut meta = Map::new();
    assert!(initial_text(&mut meta, None).contains("状态未确认"));
    assert!(change(&Value::Object(meta), true).is_some());
}

#[test]
fn never_declare_for_chat_or_quick_entry() {
    assert!(!supported(
        json!({"conversation_kind":"chat"}).as_object().unwrap()
    ));
    assert!(!supported(json!({"quick_entry":true}).as_object().unwrap()));
    assert!(supported(json!({"asta":true}).as_object().unwrap()));
    assert!(supported(&Map::new()));
}
