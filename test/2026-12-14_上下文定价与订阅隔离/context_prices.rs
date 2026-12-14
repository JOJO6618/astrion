use super::*;
use crate::usage::{
    calculate_cost,
    test_support::{Scratch, put},
};

#[test]
fn frozen_prices_select_the_highest_strictly_exceeded_input_boundary() {
    let fixture = Scratch::new();
    let source = PricingSource {
        cache_path: fixture.path("modelsdev_cache.json"),
        bundled_snapshot_path: fixture.path("modelsdev_snapshot.json"),
    };
    let model = slim_model(&json!({"cost": {
        "input": 8, "cache_read": 0.4, "output": 40, "cache_write": 10,
        "context_over_200k": {"input": 999},
        "tiers": [
            {"tier":{"type":"context","size":512000},"input":24,"cache_read":1.2,"output":80},
            {"tier":{"type":"context","size":272000},"input":16,"cache_read":0.8,"output":60,"cache_write":20},
            {"tier":{"type":"other","size":200000},"input":99},
            {"tier":{"type":"context","size":0},"input":99},
            {"tier":{"type":"context","size":12.5},"input":99},
            {"tier":{"type":"context","size":300000},"input":-1}
        ]
    }}));
    assert_eq!(model["cost"]["tiers"].as_array().unwrap().len(), 2);
    assert!(model["cost"]["tiers"][1].get("cache_write").is_none());
    put(
        &source.cache_path,
        json!({"providers":{"p":{"models":{"m":model}}}}),
    );
    let snapshot = source.capture("id/m", Some("id"), Some("p"), "m");
    put(&source.cache_path, json!({"providers":{}}));
    for (input, boundary, expected) in [
        (272000, None, "2.576"),
        (272001, Some(272000), "4.952016"),
        (512000, Some(272000), "8.792"),
        (512001, Some(512000), "13.088024"),
    ] {
        let usage = json!({"prompt_tokens":input,"completion_tokens":10000,"current_context_tokens":999999});
        let entry = calculate_cost(Some(&usage), snapshot.clone());
        assert_eq!(entry.price.context_over, boundary);
        assert_eq!(entry.cost_usd.as_deref(), Some(expected));
    }
    let usage = json!({"input_tokens":400000,"input_tokens_details":{"cached_tokens":390000},"output_tokens":10000});
    let entry = calculate_cost(Some(&usage), snapshot);
    assert_eq!(entry.cost_usd.as_deref(), Some("1.072"));
    let price = json!(entry.price);
    assert_eq!(
        price["rates"],
        json!({"input":16,"cache_read":0.8,"output":60})
    );
    assert_eq!(price["context_over"], 272000);
    assert!(price.get("context_tiers").is_none());
}
