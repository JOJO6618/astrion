use super::*;

fn plan()->Value {json!({"executor":"asta","message":"Inspect once\nReport only changes","schedule":{"type":"daily","timezone":"UTC","times":["09:00"]}})}

#[test]
fn asta_personal_plan_defaults_roundtrip_and_explicit_enabled(){
    let now="2026-12-09T00:00:00Z".parse().unwrap();
    let (normalized,_)=normalize(&plan(),now,None).unwrap();
    assert_eq!(normalized["name"],"Inspect once");assert_eq!(normalized["enabled"],false);
    assert_eq!(normalized["target"]["workspace_id"],"asta");assert_eq!(normalized["notifications"]["enabled"],false);
    assert_eq!(normalized["notify_on_completion"], false);
    let (again,_)=normalize(&normalized,now,Some(&normalized)).unwrap();assert_eq!(normalized,again);
    for enabled in [true,false] {let mut value=plan();value["enabled"]=json!(enabled);assert_eq!(normalize(&value,now,None).unwrap().0["enabled"],enabled);}
    let mut replacement=plan();replacement["message"]=json!("Changed instructions");
    assert_eq!(normalize(&replacement,now,Some(&normalized)).unwrap().0["name"],"Inspect once");
}

#[test]
fn asta_personal_plan_rejects_conflicting_structure_and_requires_child_scope(){
    let now="2026-12-09T00:00:00Z".parse().unwrap();
    for (key,value) in [("target",json!({"workspace_id":"other"})),("configuration",json!({"mode":"custom"})),("goal",json!({"mode":"start"})),("notifications",json!({"enabled":true})),("schema_version",json!(2)),("unknown",json!(true))]{
        let mut input=plan();input[key]=value;assert!(normalize(&input,now,None).is_err(),"{key}");
    }
    let mut child=plan();child["executor"]=json!("sub_agent");assert!(normalize(&child,now,None).is_err());
    child["sub_agent"]=json!({"workspace_id":"default","access_level":"workspace_readonly","browser_enabled":true});
    child["notify_on_completion"] = json!(true);
    let saved=normalize(&child,now,None).unwrap().0;
    child["sub_agent"]["reuse_policy"] = json!("reuse");
    assert_eq!(saved["sub_agent"],child["sub_agent"]);
    assert_eq!(saved["notify_on_completion"], true);
    assert_eq!(saved["notifications"]["enabled"], false);
    let yaml = super::super::yaml::dump(&saved).unwrap();
    let parsed = super::super::yaml::parse(&yaml).unwrap();
    assert_eq!(normalize(&parsed, now, Some(&saved)).unwrap().0, saved);
    let mut variant = child.clone();
    variant["sub_agent"]["reuse_policy"] = json!("new");
    let fresh = normalize(&variant, now, None).unwrap().0;
    let exported = super::super::yaml::dump(&fresh).unwrap();
    let restored = super::super::yaml::parse(&exported).unwrap();
    assert_eq!(restored["sub_agent"]["reuse_policy"], "new");
    for invalid in [json!("always"), json!(true), Value::Null] {
        variant["sub_agent"]["reuse_policy"] = invalid;
        assert!(normalize(&variant, now, None).is_err());
    }
    for value in [json!("true"), Value::Null] {
        let mut invalid = child.clone();
        invalid["notify_on_completion"] = value;
        assert!(normalize(&invalid, now, None).is_err());
    }
    for key in ["workspace_id","access_level","browser_enabled"] {let mut input=child.clone();input["sub_agent"].as_object_mut().unwrap().remove(key);assert!(normalize(&input,now,None).is_err());}
}

#[test]
fn asta_personal_plan_keeps_optional_description(){
    let now="2026-12-09T00:00:00Z".parse().unwrap();
    let mut value=plan();value["description"]=json!("  官网评审提醒  ");
    assert_eq!(normalize(&value,now,None).unwrap().0["description"],"官网评审提醒");
    let mut blank=plan();blank["description"]=json!("   ");
    assert!(normalize(&blank,now,None).unwrap().0.get("description").is_none());
    let mut wrong=plan();wrong["description"]=json!(3);
    assert!(normalize(&wrong,now,None).is_err());
}
