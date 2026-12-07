use serde_json::{Value, json};

use super::{GoalError, GoalRequest, Goals, Status, policy::user_message, state::new_id};

pub struct GoalUpdate {
    run_id: String,
    goal_version: u64,
    goal: String,
    max_turns: Option<Option<u64>>,
}

impl GoalUpdate {
    pub fn parse(payload: &Value) -> Result<Self, GoalError> {
        let run_id = payload["run_id"].as_str().filter(|id| !id.is_empty())
            .ok_or_else(super::stale_goal)?;
        let goal_version = payload["goal_version"].as_u64()
            .ok_or_else(|| GoalError::bad_request("缺少目标版本，请重新打开目标窗口"))?;
        let goal = payload["goal"].as_str().map(str::trim)
            .filter(|goal| !goal.is_empty() && goal.chars().count() <= 100_000)
            .ok_or_else(|| GoalError::bad_request("目标不能为空且不能超过 100000 字符"))?;
        let limits = GoalRequest::parse(&json!({"goal_options":{"max_turns":payload["max_turns"]}}))?
            .limits.unwrap_or_default();
        Ok(Self { run_id: run_id.into(), goal_version, goal: goal.into(), max_turns: payload.get("max_turns").map(|_| limits.max_turns) })
    }
}

impl Goals {
    /// Runtime holds the writer lock. Publish only after the goal and notice are saved;
    /// a failed conversation write restores the prior goal, as admission does.
    pub fn update<E: From<GoalError>>(
        &self,
        conversation_id: &str,
        update: GoalUpdate,
        persist: impl FnOnce(&Value) -> Result<(), E>,
    ) -> Result<Value, E> {
        self.store.transaction(conversation_id, |transaction| {
            let old = transaction.state.clone();
            if old.run_id.as_deref() != Some(update.run_id.as_str()) {
                return Err(super::stale_goal().into());
            }
            if old.goal_version != update.goal_version {
                return Err(GoalError::conflict("目标已被修改，请重新打开窗口后编辑").into());
            }
            if !old.status.active() && !old.status.resumable() {
                return Err(GoalError::conflict("目标已结束，请开始新目标").into());
            }
            let max_turns = update.max_turns.unwrap_or(old.max_turns);
            if old.goal == update.goal && old.max_turns == max_turns && old.max_tokens.is_none() {
                return Ok(old.progress(conversation_id));
            }
            let mut next = old.clone();
            next.goal = update.goal;
            next.max_turns = max_turns;
            next.max_tokens = None;
            next.goal_version = old.goal_version.checked_add(1)
                .ok_or_else(|| GoalError::storage("goal version overflow"))?;
            next.review_history.clear();
            next.last_review_signature.clear();
            next.no_progress_count = 0;
            next.final_summary = None;
            // An in-flight reviewer must not decide the new goal. Network recovery
            // without an active reviewer retains its existing timer and identity.
            if next.status == Status::Reviewing || next.stopped_reason.as_deref() == Some("review_network_error") {
                next.status = Status::Running;
                next.next_retry_at = None;
                next.stopped_reason = None;
            }
            next.last_message.clear();
            let limit = next.max_turns.map_or_else(|| "不限制推进轮数".into(), |limit| format!("最多推进 {limit} 轮"));
            let mut notice = user_message(format!(
                "【目标已修改】\n请以后续目标为准，结合已完成的工作继续推进，避免重复执行。\n目标：\n{}\n运行限制：{limit}。",
                next.goal,
            ), "goal_update", false);
            notice["metadata"]["visibility"] = json!("chat");
            notice["metadata"]["is_auto_generated"] = json!(true);
            notice["metadata"]["goal_version"] = json!(next.goal_version);
            notice["message_id"] = json!(format!("msg_{}", new_id()));
            transaction.replace(next)?;
            if let Err(error) = persist(&notice) {
                transaction.replace(old)?;
                return Err(error);
            }
            Ok(transaction.state.progress(conversation_id))
        })
    }
}
