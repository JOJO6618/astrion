use serde_json::{Value, json};

pub(crate) const ENTER: &str = "enter_worktree";
pub(crate) const EXIT: &str = "exit_worktree";

pub(crate) fn supports(name: &str) -> bool {
    matches!(name, ENTER | EXIT)
}

pub(crate) fn definitions(child: bool) -> [Value; 2] {
    let intent = json!({"type":"string","description":"用不超过 15 个字说明操作目的。"});
    let enter = json!({"type":"object","properties":{"action":{"type":"string","enum":["enter"]},
        "branch_name":{"type":"string"},"directory":{"type":"string"}},
        "required":["action"],"additionalProperties":false});
    let exit = if child {
        "恢复跟随父对话当前工作树，保留独立工作树与修改。请在单独的工具批次调用。"
    } else {
        "返回工作区主目录，保留工作树与修改。请在单独的工具批次调用。"
    };
    [
        json!({"type":"function","function":{"name":ENTER,"description":"创建并进入工作树，或进入已注册工作树。请在单独的工具批次调用。",
            "parameters":{"type":"object","properties":{"intent":intent,"target":{"anyOf":[create_target(),enter]}},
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
