//! Compact Asta YAML normalizes into the same durable plan/run store.
use serde_json::{Value,json};
use jiff::Timestamp;
use super::{Result,ScheduleError,clock::Rule,schema};

pub(super) fn normalize(value:&Value,now:Timestamp,previous:Option<&Value>)->Result<(Value,Rule)>{
    let executor=value["executor"].as_str().filter(|executor|matches!(*executor,"asta"|"sub_agent")).ok_or_else(||ScheduleError::invalid("executor must be asta or sub_agent"))?;
    let notify_on_completion = value.get("notify_on_completion")
        .map(|value| schema::boolean(value, "notify_on_completion"))
        .transpose()?.unwrap_or(false);
    let child=if executor=="sub_agent"{
        schema::object(&value["sub_agent"],&["workspace_id","access_level","browser_enabled","reuse_policy"],"sub_agent")?;
        let policy = match value["sub_agent"].get("reuse_policy") {
            None => "reuse",
            Some(value) => value.as_str().filter(|v| matches!(*v, "reuse" | "new"))
                .ok_or_else(|| ScheduleError::invalid("sub_agent.reuse_policy must be reuse or new"))?,
        };
        let workspace=schema::identifier(&value["sub_agent"]["workspace_id"],"sub_agent.workspace_id")?;
        let access=value["sub_agent"]["access_level"].as_str().filter(|access|matches!(*access,"workspace_readonly"|"workspace_write")).ok_or_else(||ScheduleError::invalid("sub_agent.access_level must be workspace_readonly or workspace_write"))?;
        let browser=schema::boolean(&value["sub_agent"]["browser_enabled"],"sub_agent.browser_enabled")?;
        Some(json!({"workspace_id":workspace,"access_level":access,"browser_enabled":browser,"reuse_policy":policy}))
    }else{if !value["sub_agent"].is_null(){return Err(ScheduleError::invalid("executor asta must omit sub_agent"));}None};
    let mut ordinary=value.clone();let fields=ordinary.as_object_mut().ok_or_else(||ScheduleError::invalid("Expected plan object"))?;
    fields.remove("executor");fields.remove("sub_agent");
    fields.remove("notify_on_completion");
    for (key,expected) in [
        ("schema_version",json!(1)),("target",json!({"workspace_id":"asta","conversation":{"mode":"new"}})),
        ("configuration",json!({"mode":"inherit"})),("goal",json!({"mode":"off"})),("notifications",json!({"enabled":false})),
    ] {if let Some(actual)=value.get(key){if *actual!=expected{return Err(ScheduleError::invalid(format!("Personal plan has conflicting {key}")));}}}
    if ordinary.get("name").is_none(){
        ordinary["name"]=previous.and_then(|old|old.get("name")).cloned().unwrap_or_else(||json!(value["message"].as_str().unwrap_or_default().lines().next().unwrap_or_default().trim().chars().take(80).collect::<String>()));
    }
    ordinary["schema_version"]=json!(1);
    ordinary["target"]=json!({"workspace_id":"asta","conversation":{"mode":"new"}});
    ordinary["configuration"]=json!({"mode":"inherit"});ordinary["goal"]=json!({"mode":"off"});
    ordinary["notifications"]=json!({"enabled":false});
    if ordinary["policies"].is_null(){ordinary["policies"]=json!({"busy":"merge","missed":"latest"});}
    let(mut definition,rule)=schema::normalize(&ordinary,&json!("asta"),now,previous)?;
    definition["executor"]=json!(executor);if let Some(child)=child{definition["sub_agent"]=child;}
    definition["notify_on_completion"] = json!(notify_on_completion);
    Ok((definition,rule))
}

#[cfg(test)]
#[path = "../../../test/2026-12-09_Asta/personal_plans.rs"]
mod tests;
