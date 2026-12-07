struct CommandEvidence(std::sync::Mutex<Vec<String>>);
impl crate::workflows::ReviewEvidence for CommandEvidence {
    fn run<'a>(&'a self, workspace: &'a std::path::Path, command: &'a str) -> BoxFuture<'a, Value> {
        Box::pin(async move {
            self.0.lock().unwrap().push(command.into());
            json!({"success":true,"output":format!("target cwd: {}",workspace.display())})
        })
    }
}

#[tokio::test]
async fn remote_review_command_evidence_reaches_the_next_model_turn() {
    let snapshot = ReviewSnapshot::capture(&item(), "trigger", &[], &[], None);
    let evidence = CommandEvidence(Default::default());
    let result = run_with_evidence(&snapshot, 2, Some(&evidence), std::path::Path::new("/target-worktree"), |messages, tools, round| {
        Box::pin(async move {
            let tool = tools.iter().find(|v|v["function"]["name"]=="run_command").unwrap();
            let schema = &tool["function"]["parameters"];
            assert_eq!(schema["additionalProperties"],false);
            assert!(schema["properties"].get("request_full_access").is_none());
            assert!(schema["properties"].get("working_dir").is_none());
            if round == 1 { Ok(completion("evidence", COMMAND_TOOL, json!({"command":"pwd"}))) }
            else {
                assert!(messages.last().unwrap()["content"].as_str().unwrap().contains("/target-worktree"));
                Ok(completion("decision", DECISION_TOOL, json!({"decision":"approved","reason":"target verified"})))
            }
        })
    }).await.unwrap();
    assert_eq!(result.0,Decision::Approved);
    assert_eq!(*evidence.0.lock().unwrap(),vec!["pwd"]);
}

#[tokio::test]
async fn remote_review_command_rejects_scope_escalation_parameters() {
    let snapshot = ReviewSnapshot::capture(&item(), "trigger", &[], &[], None);
    for extra in ["request_full_access","working_dir","run_in_background","modified_files","timeout"] {
        let evidence = CommandEvidence(Default::default());
        let mut arguments = json!({"command":"pwd"});
        arguments[extra] = json!(true);
        let error = run_with_evidence(&snapshot, 1, Some(&evidence), std::path::Path::new("."), |_,_,_| {
            let arguments = arguments.clone();
            Box::pin(async move { Ok(completion("evidence",COMMAND_TOOL,arguments)) })
        }).await.unwrap_err();
        assert_eq!(error.code,"review_invalid_decision");
        assert!(evidence.0.lock().unwrap().is_empty());
    }
}
