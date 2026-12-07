use serde_json::{Value, json};
use crate::responses::{flatten_tools, sanitize_tool_arguments, tool_required_map};

#[test]
fn optional_worktree_union_can_be_omitted_by_responses() {
    let schemas = crate::sub_agents::protocol::main_schemas(true);
    let flat = flatten_tools(&schemas);
    let spec = &flat[0]["parameters"]["properties"]["worktree"];
    assert!(spec["anyOf"].as_array().unwrap().iter().any(|branch| branch["type"] == "null"));
    let required = tool_required_map(&schemas);
    let raw = json!({"name":"reader","summary":"test","task":"read","intelligence":"low",
        "access_level":"working_dir_write","worktree":null});
    let cleaned: Value = serde_json::from_str(&sanitize_tool_arguments(
        Some("create_sub_agent"), &raw, &required)).unwrap();
    assert!(cleaned.get("worktree").is_none());
    assert_eq!(cleaned["access_level"], "working_dir_write");
}

#[test]
fn union_requiredness_and_existing_null_branches_are_preserved() {
    let tool = json!({"type":"function","function":{"name":"union","parameters":{
        "type":"object","required":["mandatory"],"properties":{
            "mandatory":{"anyOf":[{"type":"object"}]},
            "optional":{"oneOf":[{"type":"string"},{"type":"null"}]}
        }}}});
    let flat = flatten_tools(&[tool]);
    assert_eq!(flat[0]["parameters"]["properties"]["mandatory"]["anyOf"].as_array().unwrap().len(), 1);
    assert_eq!(flat[0]["parameters"]["properties"]["optional"]["oneOf"].as_array().unwrap().len(), 2);
}
