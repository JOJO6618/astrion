use super::*;
use serde_json::json;
use std::{fs, path::PathBuf};

struct Fixture { root: PathBuf, goals: Goals, run: GoalRun }
impl Fixture {
    fn new(status: Status) -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/2026-12-08_目标模式编辑")
            .join(format!("goal-run-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let goals = Goals::new(&root);
        let run = GoalRun { conversation_id: "conv_edit_contract".into(), run_id: "run".into(), task_id: "task".into() };
        goals.store.transaction(&run.conversation_id, |tx| {
            let state = GoalState {
                goal: "old".into(), status, run_id: Some(run.run_id.clone()), task_id: Some(run.task_id.clone()),
                process_id: Some(super::super::state::process_id().into()),
                turn_count: 7, turn_baseline: Some(3), tokens_used: 70, token_limit_baseline: Some(30),
                next_retry_at: Some(12345.0), max_tokens: Some(100), ..Default::default()
            };
            tx.replace(state)
        }).unwrap();
        Self { root, goals, run }
    }
    fn edit(&self) -> Value {
        let update = super::super::GoalUpdate::parse(&json!({"run_id":"run","goal_version":0,"goal":"new","max_turns":9})).unwrap();
        self.goals.update::<GoalError>(&self.run.conversation_id, update, |_| Ok(())).unwrap()
    }
    fn state(&self) -> GoalState {
        self.goals.store.transaction(&self.run.conversation_id, |tx| Ok::<_, GoalError>(tx.state.clone())).unwrap()
    }
}
impl Drop for Fixture { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); } }

#[test]
fn goal_edit_between_checkpoint_and_begin_review_rejects_old_model_output() {
    let f = Fixture::new(Status::Running);
    f.edit();
    let review = f.goals.begin_review(&f.run, 0, "old response", &[]).unwrap();
    assert!(review.is_none());
    assert_eq!(f.state().turn_count, 7);
    assert_eq!(f.state().status, Status::Running);
    assert!(f.goals.begin_review(&f.run, 1, "new response", &[]).unwrap().is_some());
}

#[test]
fn goal_edit_after_review_before_apply_rejects_old_done_result() {
    let f = Fixture::new(Status::Reviewing);
    let reviewed = ReviewedTurn { run: f.run.clone(), turn: 7, goal_version: 0, output: "old".into(), verdict: Verdict::Done("old done".into()) };
    f.edit();
    let result = f.goals.apply_review::<GoalError>(reviewed, |_| panic!("stale review must not persist a continuation")).unwrap();
    assert!(matches!(result, TurnResult::Stop { progress: None, .. }));
    assert_eq!(f.state().status, Status::Running);
    assert_eq!(f.state().goal, "new");
    assert!(f.state().final_summary.is_none());
}

#[test]
fn goal_edit_preserves_main_network_retry_identity_and_all_usage_baselines() {
    let f = Fixture::new(Status::Retrying);
    let before = f.state();
    f.edit();
    let after = f.state();
    assert_eq!(after.status, Status::Retrying);
    assert_eq!(after.run_id, before.run_id);
    assert_eq!(after.task_id, before.task_id);
    assert_eq!(after.next_retry_at, before.next_retry_at);
    assert_eq!(after.turn_count, before.turn_count);
    assert_eq!(after.turn_baseline, before.turn_baseline);
    assert_eq!(after.tokens_used, before.tokens_used);
    assert_eq!(after.token_limit_baseline, before.token_limit_baseline);
    assert_eq!(after.max_tokens, None);
}

#[test]
fn goal_edit_failure_restores_review_state_and_edit_version() {
    let f = Fixture::new(Status::Reviewing);
    let before = f.state();
    let update = super::super::GoalUpdate::parse(&json!({"run_id":"run","goal_version":0,"goal":"new","max_turns":9})).unwrap();
    assert!(f.goals.update::<GoalError>(&f.run.conversation_id, update, |_| Err(GoalError::storage("notice write failed"))).is_err());
    let after = f.state();
    assert_eq!(after.goal, before.goal);
    assert_eq!(after.goal_version, before.goal_version);
    assert_eq!(after.status, before.status);
    assert_eq!(after.max_tokens, before.max_tokens);
    assert!(after.revision > before.revision);
}
