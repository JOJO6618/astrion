use super::*;

/// Workflow reviewer Unavailable must park a retryable review, not consume a
/// rejection. Retrying through report_stage(any summary) must reuse the first
/// review payload and the first StageReport; a later pass must record that
/// original report and advance normally.
#[test]
fn unavailable_review_retries_without_rejecting_and_keeps_the_original_report() {
    let temp = Temp::new();
    let cid = "conv_review_retry";
    let registry = registry(&temp.0);
    registry
        .put_response(
            "case",
            serde_json::json!({"workflow": test_definition("active")}),
        )
        .unwrap();
    let states = WorkflowStates::new(&temp.0);
    states
        .activate(&registry, cid, "case", 0, |_| Ok(()))
        .unwrap();

    // Make the first StageReport carry a non-zero round count. The retry path
    // must restore this value instead of using the reset stage_rounds.
    assert!(states.tick_stage_round(cid).unwrap().is_none());

    let first_history = vec![
        serde_json::json!({
            "role": "assistant",
            "tool_calls": [{"function": {
                "name": "read_file",
                "arguments": "{\"path\":\"notes.md\"}"
            }}]
        }),
        serde_json::json!({"role": "tool", "content": "first evidence"}),
    ];
    let Advance::Review(first) = states
        .report_stage(cid, "首次阶段报告", &first_history)
        .unwrap()
    else {
        panic!("review required");
    };
    let first_payload = first.payload.clone();
    assert!(first_payload.contains("首次阶段报告"));

    let Advance::Progress(unavailable) = states
        .resolve_review(*first, ReviewDecision::Unavailable("上游超时".into()))
        .unwrap()
    else {
        panic!("unavailable review must return retryable progress");
    };
    assert_eq!(unavailable.event["event"], "workflow_review_unavailable");
    assert_eq!(unavailable.event["review_node"], "审核材料");
    assert_eq!(unavailable.snapshot["active"], true);
    assert_eq!(unavailable.snapshot["current"]["name"], "审核材料");
    assert!(unavailable.message.contains("阶段报告已保留"));

    let parked = state(&temp.0, cid);
    assert_eq!(parked["current_node_id"], "check");
    assert_eq!(parked["history"], serde_json::json!([]));
    assert_eq!(parked["reject_counts"], serde_json::json!({}));
    assert_eq!(
        parked["pending_review"]["payload"].as_str(),
        Some(first_payload.as_str())
    );
    assert_eq!(parked["pending_review"]["stage"]["summary"], "首次阶段报告");
    assert_eq!(parked["pending_review"]["stage"]["node_id"], "draft");
    assert_eq!(parked["pending_review"]["stage"]["rounds"], 1);
    let parked_snapshot = states.snapshot(cid).unwrap();
    assert!(parked_snapshot["footnote"].is_object());
    assert_eq!(parked_snapshot["history"], serde_json::json!([]));

    // Several Unavailable results exceed maxRejects=2 in the fixture but must
    // remain retryable and keep the rejection budget untouched. Every
    // report_stage summary is intentionally ignored in favour of the parked
    // payload and StageReport.
    let retry_history = vec![
        serde_json::json!({
            "role": "assistant",
            "tool_calls": [{"function": {
                "name": "read_file",
                "arguments": "{\"path\":\"other.md\"}"
            }}]
        }),
        serde_json::json!({"role": "tool", "content": "retry evidence"}),
    ];
    for (index, summary) in ["完全不同的重试摘要", "", "第三次任意文本"]
        .into_iter()
        .enumerate()
    {
        let Advance::Review(request) = states.report_stage(cid, summary, &retry_history).unwrap()
        else {
            panic!("parked review must be retryable");
        };
        assert_eq!(
            request.payload, first_payload,
            "retry {index} must reuse the first review payload"
        );
        assert!(!request.payload.contains("完全不同的重试摘要"));
        assert!(!request.payload.contains("第三次任意文本"));

        let Advance::Progress(progress) = states
            .resolve_review(
                *request,
                ReviewDecision::Unavailable(format!("上游超时 {index}")),
            )
            .unwrap()
        else {
            panic!("unavailable review must stay retryable");
        };
        assert_eq!(progress.event["event"], "workflow_review_unavailable");
        assert_eq!(progress.snapshot["active"], true);
        assert_eq!(progress.snapshot["current"]["name"], "审核材料");
        assert_eq!(progress.snapshot["history"], serde_json::json!([]));

        let persisted = state(&temp.0, cid);
        assert_eq!(persisted["current_node_id"], "check");
        assert_eq!(persisted["history"], serde_json::json!([]));
        assert_eq!(persisted["reject_counts"], serde_json::json!({}));
        assert_eq!(
            persisted["pending_review"]["payload"].as_str(),
            Some(first_payload.as_str())
        );
        assert_eq!(
            persisted["pending_review"]["stage"]["summary"],
            "首次阶段报告"
        );
        assert_eq!(persisted["pending_review"]["stage"]["rounds"], 1);
        assert!(persisted["exit_reason"].is_null());
    }

    let Advance::Review(retry) = states
        .report_stage(cid, "最终重试摘要", &retry_history)
        .unwrap()
    else {
        panic!("parked review must be retryable before pass");
    };
    assert_eq!(retry.payload, first_payload);

    let Advance::Progress(advanced) = states
        .resolve_review(*retry, ReviewDecision::Pass("审核通过".into()))
        .unwrap()
    else {
        panic!("pass must advance to the next node");
    };
    assert_eq!(advanced.snapshot["active"], true);
    assert_eq!(advanced.snapshot["current"]["name"], "决策");
    assert_eq!(advanced.snapshot["history"][0]["name"], "撰写");
    assert_eq!(advanced.snapshot["history"][0]["rounds"], 1);
    assert!(advanced.snapshot["footnote"].is_null());

    let completed_review = state(&temp.0, cid);
    assert!(completed_review.get("pending_review").is_none());
    assert_eq!(completed_review["reject_counts"], serde_json::json!({}));
    assert!(completed_review["exit_reason"].is_null());
    let history = completed_review["history"].as_array().unwrap();
    assert_eq!(history[0]["kind"], "review");
    assert_eq!(history[0]["decision"], "pass");
    assert_eq!(history[1]["kind"], "stage");
    assert_eq!(history[1]["summary"], "首次阶段报告");
    assert_eq!(history[1]["rounds"], 1);
}
