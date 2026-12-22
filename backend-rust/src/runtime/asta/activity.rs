use serde::Serialize;
use serde_json::Value;
use tokio::sync::broadcast;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(in crate::runtime) enum Activity {
    Wait,
    Think,
    Reply { message_id: String },
    Tool {
        tool: String,
        activity: Option<String>,
        intent: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
    },
}

#[derive(Clone, Debug, Default, Serialize)]
pub(in crate::runtime) struct Frame {
    pub task_id: Option<String>,
    pub activity: Option<Activity>,
}

pub(in crate::runtime) struct Tracker {
    sender: broadcast::Sender<Frame>,
    phase: Option<Activity>,
    tools: Vec<(String, Activity)>,
    accepts_summary: bool,
}

impl Tracker {
    pub fn new(sender: broadcast::Sender<Frame>) -> Self {
        Self { sender, phase: None, tools: Vec::new(), accepts_summary: false }
    }

    pub fn current(&self) -> Option<&Activity> {
        self.tools.first().map(|(_, activity)| activity).or(self.phase.as_ref())
    }

    pub fn apply(&mut self, task_id: &str, kind: &str, data: &Value) {
        let previous = self.current().cloned();
        let replying = matches!(self.phase, Some(Activity::Reply { .. }));
        match kind {
            "api_request_start" => {
                self.accepts_summary = true;
                self.phase = Some(Activity::Wait);
            }
            "thinking_start" if data["streaming"] != false && !replying
                && (data["native_summary"] != true || self.accepts_summary) => {
                self.phase = Some(Activity::Think);
            }
            "asta_native_thinking" if self.accepts_summary => self.phase = Some(Activity::Think),
            "thinking_end" if self.phase == Some(Activity::Think) && data["streaming"] != false => {
                self.phase = None;
            }
            "tool_preparing" | "text_start" if !replying => {
                self.accepts_summary = false;
                self.phase = None;
            }
            "stream_reset" => {
                self.accepts_summary = false;
                self.phase = None;
            }
            "asta_message" if data["status"] == "streaming" => {
                let Some(message_id) = data["id"].as_str() else { return; };
                self.accepts_summary = false;
                self.phase = Some(Activity::Reply { message_id: message_id.to_owned() });
            }
            "tool_start" => {
                let (Some(id), Some(tool)) = (data["id"].as_str(), data["name"].as_str()) else {
                    return;
                };
                // A silent finish has no user-facing action or message.
                if tool == super::tools::END_TURN || self.tools.iter().any(|(active, _)| active == id) {
                    return;
                }
                self.accepts_summary = false;
                self.phase = None;
                let args = &data["arguments"];
                let activity = Activity::Tool {
                    tool: tool.to_owned(),
                    activity: args["activity"].as_str().map(str::to_owned),
                    intent: args["intent"].as_str().map(str::trim)
                        .filter(|intent| !intent.is_empty()).map(str::to_owned),
                    message_id: (tool == "send_message_to_user")
                        .then(|| super::messages::message_id(task_id, id)),
                };
                self.tools.push((id.to_owned(), activity));
            }
            "asta_tool_end" => {
                self.tools.retain(|(id, _)| data["id"].as_str() != Some(id.as_str()));
            }
            _ => return,
        }
        if self.current() != previous.as_ref() {
            let _ = self.sender.send(Frame {
                task_id: Some(task_id.to_owned()),
                activity: self.current().cloned(),
            });
        }
    }

    pub fn finish(self) {
        let _ = self.sender.send(Frame::default());
    }
}
