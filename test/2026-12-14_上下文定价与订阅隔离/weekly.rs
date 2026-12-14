use super::*;
use crate::usage::test_support::{Scratch, put, read};

#[test]
fn legacy_samples_separate_subscriptions_and_exclude_unattributed_and_api_requests() {
    let fixture = Scratch::new();
    let a = "openai-codex";
    let b = "openai-codex-11111111";
    let time = |s| Timestamp::new(s, 0).unwrap().to_string();
    let charge = |provider: &str, model: &str, amount: &str, second| {
        json!({
            "price":{"provider_id":provider,"model_key":format!("{provider}/{model}"),"modelsdev_key":"openai"},
            "cost_usd":amount,"status":"priced","recorded_at":time(second)
        })
    };
    let ledger = json!({"requests":{
        "a":charge(a,"gpt-6","30",100),
        "b":charge(b,"gpt-6","20",100),
        "api":charge("openai-api","gpt-6","300",100),
        "proxy":charge("gateway","gpt-6","400",100),
        "unknown":{"price":{"model_key":"gpt-6"},"cost_usd":"500","recorded_at":time(100)},
        "old-a":charge(a,"o3","4",99),
        "old-b":charge(b,"gpt-6","5",90),
        "after-sample":charge(a,"gpt-6","99",150),
        "conflict":charge("third-party","gpt-6","99",101)
    }});
    let path = fixture.path("api_costs/a.json");
    put(&path, ledger.clone());
    put(
        &fixture.path("chat/api_costs/b.json"),
        json!({"requests":{
            "a":charge(a,"gpt-6","30",100),"conflict":charge(b,"o3","1",101)
        }}),
    );
    let sample = |start, end, sampled, percent| {
        json!({
            "period_start":start,"period_end":end,"sampled_at":time(sampled),"used_percent":percent,
            "api_value_usd":"999","max_value_usd":"9999"
        })
    };
    let state = json!({"version":1,"accounts":{
        (a):{"current":sample(100,200,150,50),"history":[sample(0,100,101,20)]},
        (b):{"current":sample(100,200,150,25),"history":[sample(0,100,101,10)]}
    }});
    put(&fixture.path(FILENAME), state.clone());
    for (account, value, max, old) in [
        (a, "30.000000", "60.000000", "4.000000"),
        (b, "21.000000", "84.000000", "5.000000"),
    ] {
        let response = snapshot(fixture.root(), account);
        assert_eq!(response["current"]["api_value_usd"], value);
        assert_eq!(response["current"]["max_value_usd"], max);
        assert_eq!(response["history"][0]["api_value_usd"], old);
    }
    assert_eq!(read(&path), ledger);
    assert_eq!(read(&fixture.path(FILENAME)), state);
    let migrated = read_state(fixture.root());
    assert_eq!(migrated["version"], 2);
    put(&fixture.path(FILENAME), migrated.clone());
    put(&path, json!({"requests":{}}));
    assert_eq!(read_state(fixture.root()), migrated);
}
