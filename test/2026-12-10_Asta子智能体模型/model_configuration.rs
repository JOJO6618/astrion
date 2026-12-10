use super::{request, state, Fixture, Runtime};
use crate::sub_agents::{SubAgents, protocol};
use serde_json::json;

#[tokio::test]
async fn asta_child_model_configuration_is_required_for_selected_tiers() {
    let fixture = Fixture::new();
    let endpoint = "http://127.0.0.1:1";
    state::save(&fixture.root.join("config/custom_models.json"), &json!({"models": [
        {"model_name": "main", "model_id": "main", "url": endpoint, "apikey": "synthetic"},
        {"model_name": "child", "model_id": "child", "url": endpoint, "apikey": "synthetic"}
    ]})).unwrap();
    state::save(&fixture.data.join("personalization.json"), &json!({
        "default_model": "main",
        "sub_agent_model_low": "main",
        "sub_agent_model_medium": "main",
        "sub_agent_model_high": "main"
    })).unwrap();
    let runtime = Runtime::open(&fixture.data).unwrap();
    let children = SubAgents::new(&fixture.data, runtime.clone()).with_catalog(fixture.catalog(), None);
    let runtime = runtime.with_sub_agents(children.clone());
    let service = fixture.service(runtime.clone());
    service.configure(&json!({"enabled": true, "model": "main"})).unwrap();
    service.state().unwrap().welcomed = true;
    service.accept_user(&json!({"message_id": "model-test", "message": "Test child model selection"})).unwrap();
    service.flush().unwrap();
    let snapshot = service.snapshot().unwrap();
    let task = snapshot["task_id"].as_str().unwrap();
    let model = service.model_for(&service.state().unwrap().settings).unwrap();
    let parent = service.child_parent().unwrap();
    let create = |level: &str, name: &str| {
        service.child_tool(task, &model, protocol::CREATE, &json!({
            "name": name, "summary": "fixture", "task": "read only",
            "intelligence": level, "workspace_id": "default",
            "access_level": "workspace_readonly", "browser_enabled": false
        }))
    };

    for (level, label) in [("low", "低"), ("medium", "中"), ("high", "高")] {
        assert!(create(level, level).unwrap_err().contains(&format!("{label}档子智能体模型未配置")));
    }
    assert_eq!(children.status(&parent, &json!({})).unwrap()["results"], json!([]));
    assert_eq!(create("same", "explicit-same").unwrap()["model_key"], "main");

    let mut plan = request();
    plan.definition["executor"] = json!("sub_agent");
    plan.definition["sub_agent"] = json!({
        "workspace_id": "default", "access_level": "workspace_readonly", "browser_enabled": false
    });
    let receipt = service.plan_run_path(&plan.run_id).unwrap();
    plan.definition["enabled"] = json!(false);
    runtime.validate_asta_schedule(&plan.definition).unwrap();
    assert!(runtime.check_asta_schedule_dispatch(&plan.definition).unwrap_err().contains("低档子智能体模型未配置"));
    plan.definition["enabled"] = json!(true);
    assert!(runtime.validate_asta_schedule(&plan.definition).unwrap_err().contains("低档子智能体模型未配置"));
    assert!(service.start_plan(&plan).err().unwrap().contains("低档子智能体模型未配置"));
    assert!(!receipt.exists());

    service.configure(&json!({"sub_agent_model_low": "child"})).unwrap();
    assert_eq!(create("low", "configured-low").unwrap()["model_key"], "child");
    runtime.validate_asta_schedule(&plan.definition).unwrap();
    service.start_plan(&plan).unwrap();
    let saved: serde_json::Value = state::load(&receipt).unwrap();
    let planned = children.status(&parent, &json!({"names": [saved["child_name"]]})).unwrap();
    assert_eq!(planned["results"][0]["model_key"], "child");

    let settings = service.configure(&json!({"sub_agent_model_low": ""})).unwrap();
    assert_eq!(settings["settings"]["sub_agent_model_low"], "");
    assert!(create("low", "cleared-low").unwrap_err().contains("低档子智能体模型未配置"));
}
