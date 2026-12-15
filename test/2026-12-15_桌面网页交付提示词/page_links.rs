use super::*;

#[test]
fn desktop_links_are_independent_of_browser_tool_access() {
    assert!(STATIC.contains("[报告.md](download://output/report.md)"));
    assert!(STATIC.contains("使用系统默认程序打开文件"));
    assert!(STATIC.contains("完整、可点击的访问地址"));
    for (tools, state) in [(Some(true), "开启"), (Some(false), "关闭"), (None, "不可用")] {
        let prompt = format!("{STATIC}\n{}", feature_prompt(true, tools));
        assert!(prompt.contains(&format!("内置浏览器：{state}")));
        assert!(prompt.contains("优先用内置浏览器打开"));
        for stale in ["预览面板", "预览列表", "预览窗口", "{page_links}", "{preview_state}"] {
            assert!(!prompt.contains(stale), "unexpected desktop text: {stale}");
        }
    }
}

#[test]
fn web_keeps_preview_guidance_without_desktop_link_rules() {
    let prompt = feature_prompt(false, None);
    assert!(prompt.contains("内置浏览器：不可用"));
    assert!(prompt.contains("右侧预览列表"));
    assert!(!prompt.contains("优先用内置浏览器打开"));
    assert!(!prompt.contains("预览面板：可用"));
}

#[test]
fn legacy_preview_text_is_replaced_only_after_compression() {
    let mut metadata = Map::new();
    metadata.insert("frozen_preview_panel_prompt".into(), json!("预览面板：可用"));
    freeze_metadata(&mut metadata, "", |_| panic!("legacy snapshot")).unwrap();
    let frozen = metadata[KEY].clone();
    assert!(frozen.as_str().unwrap().contains("预览面板：可用"));
    freeze_metadata(&mut metadata, "", |_| panic!("frozen snapshot")).unwrap();
    assert_eq!(metadata[KEY], frozen);
    invalidate_after_compression(&mut metadata);
    freeze_metadata(&mut metadata, "", |_| Ok(feature_prompt(true, Some(false)))).unwrap();
    let rebuilt = metadata[KEY].as_str().unwrap();
    assert!(rebuilt.contains("优先用内置浏览器打开"));
    assert!(!rebuilt.contains("预览面板"));
}
