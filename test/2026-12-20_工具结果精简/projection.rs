use super::*;
use serde_json::json;

fn render(name: &str, result: Value) -> String {
    format_result(name, &result.to_string()).expect("structured result")
}

#[test]
fn history_and_live_calls_produce_identical_text_without_mutating_evidence() {
    let call = json!({"type":"function","id":"a","function":{"name":"call_loaded_tool","arguments":r#"{"tool_name":"write_file","arguments":{}}"#}});
    let raw = json!({"success":true,"original_file":"a".repeat(30000),"new_file":"b".repeat(30000),"path":"book.txt","history_error":"archive failed"}).to_string();
    let messages = vec![
        json!({"role":"user","content":raw}),
        json!({"role":"assistant","tool_calls":[call,{"id":"b","type":"function","function":{"name":"read_file","arguments":"{}"}}]}),
        json!({"role":"tool","tool_call_id":"b","content":json!({"success":true,"content":"fn f<T>() {\n}\n","path":"x","line_start":1,"line_end":2,"total_lines":4,"truncated":true}).to_string()}),
        json!({"role":"tool","tool_call_id":"a","content":raw}),
    ];
    let view = for_request(&messages);
    assert_eq!(view[..2], messages[..2]);
    assert_eq!(messages[3]["content"], raw);
    assert_eq!(for_request(&view).as_ref(), view.as_ref());
    let mut live = messages.clone();
    live[3]["name"] = json!("write_file");
    assert_eq!(for_request(&live)[3]["content"], view[3]["content"]);
    let text = view[3]["content"].as_str().unwrap();
    assert!(text.len() < 100 && text.contains("book.txt") && text.contains("archive failed"));
    let input = crate::responses::chat_request_to_input(&view);
    let result = input.last().unwrap();
    assert_eq!(
        result,
        &json!({"type":"function_call_output","call_id":"a","output":text})
    );
    let read = view[2]["content"].as_str().unwrap();
    assert!(read.ends_with("L1-2/4\nfn f<T>() {\n}\n") && read.contains("truncated: true"));
    assert!(crate::model::RoundBudget::estimate(&messages[1..], &[]) < 256);
    eprintln!("write_file bytes {} -> {}", raw.len(), text.len());
}

#[test]
fn extracts_and_searches_preserve_citations_without_duplicate_prose() {
    let page = "a".repeat(30000);
    let raw = json!({"success":true,"content":page,"summary":page,"url":"https://example.org","citation_id":"src_test","citations":[{"id":"src_test","snippet":"a".repeat(200)}]}).to_string();
    let result = format_result("extract_webpage", &raw).unwrap();
    assert!(result.ends_with(&page) && result.contains("src_test") && result.len() < 30100);
    eprintln!("extract_webpage bytes {} -> {}", raw.len(), result.len());
    let result = render(
        "web_search",
        json!({"success":true,"summary":"body","results":[{"title":"T","citation_id":"src_x","content":"body","url":"https://example.org","published_date":"2026-12-10"}],"answer":"answer text","filters":{"provider_dropped":["country"]},"citations":[{"snippet":"body"}]}),
    );
    assert_eq!(result.matches("body").count(), 1);
    for key in [
        "src_x",
        "https://example.org",
        "2026-12-10",
        "country",
        "answer text",
    ] {
        assert!(result.contains(key));
    }
}

#[test]
fn process_state_and_exact_output_survive() {
    let stdout = "  {\"success\":false}\n\tline\n";
    let command = json!({"success":false,"command":"do not echo","output":stdout,"return_code":17,"truncated":true,"status":"timeout","versioning_error":"no archive","remote_source":{"device":"Mac"}});
    for text in [
        render("run_command", command.clone()),
        render(
            "sleep",
            json!({"success":false,"command_id":"b1","result":command}),
        ),
    ] {
        assert!(
            text.starts_with("ERROR") && text.ends_with(stdout) && !text.contains("do not echo")
        );
        for key in ["17", "truncated", "timeout", "no archive", "Mac"] {
            assert!(text.contains(key));
        }
    }
    let result = render(
        "run_command",
        json!({"success":true,"command_id":"job-id","output":"","status":"running_background","full_access_granted":true}),
    );
    assert!(
        result.contains("job-id")
            && result.contains("running_background")
            && result.contains("full_access_granted")
    );
}

#[test]
fn preserves_search_windows_edit_feedback_and_diagnostics() {
    let out = render(
        "read_file",
        json!({"success":true,"matches":[{"line_start":9,"line_end":10,"hits":[10],"snippet":"a\nb"}],"actual_matches":6,"returned_matches":1}),
    );
    assert!(out.contains("L9-10 hits=[10]\na\nb") && out.contains("actual_matches: 6"));
    let out = render(
        "read_file",
        json!({"success":true,"segments":[{"line_start":4,"line_end":4,"label":"target","content":"keep"}]}),
    );
    assert!(out.contains("L4-4 target\nkeep"));
    let out = render(
        "edit_file",
        json!({"success":true,"path":"a.rs","details":[{"status":"success","old_string":"omit","new_string":"omit","contexts":["omit"],"matched_lines":[7]}],"new_file":"omit","write_performed":true}),
    );
    assert!(out.contains("matched_lines=[\n  7\n]") && !out.contains("omit"));
    let out = render(
        "edit_file",
        json!({"success":false,"write_performed":false,"error":"missing line","failed_replacement_index":2}),
    );
    assert!(
        out.contains("missing line")
            && out.contains("write_performed: false")
            && out.contains("index: 2")
    );
}

#[test]
fn mcp_and_browser_preserve_the_actual_payload() {
    let output = render(
        "mcp__server__tool",
        json!({"success":true,"message":"duplicate","preview":"duplicate","raw_result":{"content":"duplicate","structuredContent":"duplicate"},"content":[{"type":"text","text":"content once"},{"type":"image","data":"bytes"}],"structured_content":{"answer":42},"media_storage_error":"unavailable"}),
    );
    assert!(!output.contains("duplicate") && !output.contains("bytes"));
    assert!(
        output.contains("content once") && output.contains("42") && output.contains("unavailable")
    );
    let snapshot = render(
        "browser_click",
        json!({"success":true,"tab":{"id":"t1"},"snapshot":{"kind":"diff","text":"button [ref=e3]\nnext","truncated":true},"notes":["download"]}),
    );
    for value in [
        "t1",
        "diff",
        "button [ref=e3]\nnext",
        "truncated",
        "download",
    ] {
        assert!(snapshot.contains(value));
    }
}

#[test]
fn plain_text_and_malformed_history_are_preserved() {
    for text in ["legacy", "{bad", "[1,2]", "{\"note\":1}"] {
        assert!(format_result("read_file", text).is_none());
    }
    let item = json!({"role":"tool","name":"read_file","content":"{bad"});
    assert_eq!(for_request(std::slice::from_ref(&item))[0], item);
    let out = render(
        "get_sub_agent_status",
        json!({"success":true,"results":[{"name":"one","found":false,"error":"missing"},{"name":"two","final_result":"done\nsecond"}]}),
    );
    assert!(out.contains("missing") && out.contains("done\nsecond"));
}

#[test]
fn new_tools_retain_targets_receipts_and_dream_state() {
    let devices = render(
        "list_remote_workspaces",
        json!({"success":true,"devices":[{"device_name":"Mac","online":true,"workspaces":[{"name":"work","target":"opaque-123","remembered":false}]},{"device_name":"PC","online":false,"workspaces":[]}]}),
    );
    for key in [
        "target=opaque-123",
        "remembered=false",
        "PC",
        "online=false",
    ] {
        assert!(devices.contains(key));
    }
    for (tool, payload, expected) in [
        (
            "connect_remote_workspace",
            json!({"success":true,"agents_md":"rules\nkeep","workspace_name":"work"}),
            "rules\nkeep",
        ),
        (
            "send_message_to_user",
            json!({"success":true,"message_id":"msg-id"}),
            "msg-id",
        ),
        (
            "list_workspaces",
            json!({"success":true,"workspaces":[{"workspace_id":"ws-id","name":"dev"}]}),
            "ws-id",
        ),
        (
            "manage_dream_settings",
            json!({"success":true,"progress":{"error":"read failed"}}),
            "read failed",
        ),
        (
            "create_workspace_conversation",
            json!({"success":true,"accepted":true}),
            "accepted: true",
        ),
        (
            "send_to_conversation",
            json!({"success":true,"duplicate":true}),
            "duplicate: true",
        ),
        (
            "get_conversation_status",
            json!({"success":true,"last_task":{"status":"failed"}}),
            "failed",
        ),
        (
            "stop_conversation_task",
            json!({"success":true,"stopped":false}),
            "stopped: false",
        ),
        ("finish_task", json!({"success":true}), "OK"),
    ] {
        let text = render(tool, payload);
        assert!(
            text.starts_with("OK") && text.contains(expected),
            "{tool} {text}"
        );
    }
}

#[test]
fn saved_media_is_resolved_before_compaction_and_never_repeated_in_text() {
    let raw = json!({"success":true,"path":"local.png","media_ref":{"media_id":"blob"}});
    let history = vec![
        json!({"role":"tool","tool_call_id":"c","name":"view_image","media_refs":[raw["media_ref"]],"metadata":{"media_refs":[raw["media_ref"]]},"content":raw.to_string()}),
        json!({"role":"user","content":[{"type":"image_url","image_url":{"url":"data:image/png;base64,QQ=="}}]}),
    ];
    let projected = for_request(&history);
    assert_eq!(projected[1], history[1]);
    assert!(!projected[0].to_string().contains("blob"));
    assert!(
        projected[0]["content"]
            .as_str()
            .unwrap()
            .contains("local.png")
    );
    assert_eq!(history[0]["media_refs"][0]["media_id"], "blob");
}

#[test]
fn skill_search_answer_and_todo_keep_actionable_text_once() {
    let result = render(
        "search_skills",
        json!({"success":true,"summary":"repeated","results":[{"snippet":"repeated"}],"content":"exact-key\nrepeated"}),
    );
    assert_eq!(result, "OK\nexact-key\nrepeated");
    let result = render(
        "ask_user",
        json!({"success":true,"question_id":"q1","message":"回答正文","answer_text":"回答正文","status":"answered","answer_status":"answered"}),
    );
    assert_eq!(result.matches("回答正文").count(), 1);
    assert!(result.contains("q1"));
    let result = render(
        "todo_update_task",
        json!({"success":true,"todo_list":{"tasks":[{"index":2,"title":"check","status":"done"}],"forced_finish":true,"forced_reason":"reason"}}),
    );
    assert!(result.contains("2 [x] check") && result.contains("reason"));
}

#[path = "load_tools.rs"]
mod load_tools;
