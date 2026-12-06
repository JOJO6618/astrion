use serde_json::{Value, json};

pub(crate) const ENTER: &str = "enter_worktree";
pub(crate) const EXIT: &str = "exit_worktree";

pub(crate) fn supports(name: &str) -> bool {
    matches!(name, ENTER | EXIT)
}

pub(crate) fn definitions(child: bool) -> [Value; 2] {
    let intent = json!({"type":"string","description":"用不超过 15 个字说明操作目的。"});
    let enter_action = json!({"type":"string","enum":["enter"]});
    let branch_name = json!({"type":"string","description":"工作树的分支名。"});
    let directory = json!({"type":"string","description":"工作树的绝对路径。"});
    let enter_by_branch = json!({"type":"object","properties":{"action":enter_action,
        "branch_name":branch_name},"required":["action","branch_name"],"additionalProperties":false});
    let enter_by_directory = json!({"type":"object","properties":{"action":enter_action,
        "directory":directory},"required":["action","directory"],"additionalProperties":false});
    let enter_by_both = json!({"type":"object","properties":{"action":enter_action,
        "branch_name":branch_name,"directory":directory},
        "required":["action","branch_name","directory"],"additionalProperties":false});
    let exit = if child {
        "恢复跟随父对话当前工作树，保留独立工作树与修改。请在单独的工具批次调用。"
    } else {
        "返回工作区主目录，保留工作树与修改。请在单独的工具批次调用。"
    };
    [
        json!({"type":"function","function":{"name":ENTER,
            "description":"创建并进入工作树，或进入已注册工作树。进入时提供分支名或绝对路径即可。同时提供时两者必须对应。请在单独的工具批次调用。",
            "parameters":{"type":"object","properties":{"intent":intent,"target":{
                "anyOf":[create_target(),enter_by_branch,enter_by_directory,enter_by_both]}},
            "required":["intent","target"],"additionalProperties":false}}}),
        json!({"type":"function","function":{"name":EXIT,"description":exit,
            "parameters":{"type":"object","properties":{"intent":intent},"required":["intent"],"additionalProperties":false}}}),
    ]
}

pub(crate) fn create_target() -> Value {
    json!({"type":"object","properties":{
        "action":{"type":"string","enum":["create"]},"branch_name":{"type":"string"},
        "start_ref":{"type":"string"},"include_uncommitted":{"type":"boolean"}},
        "required":["action","branch_name","start_ref","include_uncommitted"],"additionalProperties":false})
}
