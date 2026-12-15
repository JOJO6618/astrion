use super::*;

#[tokio::test]
async fn assistant_filters_reuse_historical_ledgers_and_preserve_dispatched_work() {
    let fixture = Fixture::new();
    let catalog = fixture.path("workspaces.json");
    put(
        &catalog,
        json!({"workspaces":[{"workspace_id":"alpha","path":"/fixture"}]}),
    );
    let first = "conv_asta_0123456789abcdef0123456789abcdef";
    let reset = "conv_asta_abcdef1234567890abcdef1234567890";
    let dispatched = "conv_asta_dispatch_0123456789abcdef0123456789abcdef";
    let at = "2026-12-13T02:00:00Z";
    put(
        &fixture.path(&format!("conversations/alpha/{dispatched}.json")),
        json!({}),
    );
    for (id, actor) in [
        (first, "main"),
        (reset, "compact"),
        ("asta_dream", "worker"),
        (dispatched, "main"),
        ("conv_asta_unrelated", "main"),
    ] {
        let mut data = legacy(json!({"r":request(at,actor,"provider/model","0.25")}));
        if actor != "main" {
            data["actors"][actor] = json!({"kind":"sub_agent"});
        }
        if id == "asta_dream" {
            data["actors"]["summary"] = json!({"kind":"sub_agent"});
            data["requests"]["s"] = request(at, "summary", "provider/model", "0.5");
        }
        put(&fixture.path(&format!("api_costs/{id}.json")), data);
    }
    let config = UsageConfig::from_host_catalog(&fixture.0, &catalog).unwrap();
    let report = |id: &str| {
        config
            .report(
                &ReportQuery {
                    source: Some(id.into()),
                    tz: Some("UTC".into()),
                    ..Default::default()
                },
                "2026-12-13T08:00:00Z".parse().unwrap(),
            )
            .unwrap()
    };
    let all = report("all");
    assert_eq!(all["overview"]["total_tokens"], 660);
    assert_eq!(all["overview"]["cost_usd"], "1.75");
    for period in ["7", "30", "all"] {
        let range = &all["ranges"][period];
        assert_eq!(range["kinds"], json!({"asta":220,"dream":220,"main":220}));
        assert_eq!(range["modes"], json!({"agent":660}));
        assert_eq!(range["models"][0]["ttft_n"], 3);
    }
    let cached = read(&fixture.path("usage_stats_rollup.json"));
    for (id, tokens) in [
        ("asta", 220),
        ("dream", 220),
        ("ws:alpha", 110),
        ("ws:__unassigned__", 110),
    ] {
        let filtered = report(id);
        assert_eq!(filtered["overview"]["total_tokens"], tokens, "{id}");
        assert_eq!(
            filtered["ranges"]["all"]["sources"],
            json!([{"id":id,"tokens":tokens}])
        );
    }
    assert_eq!(report("asta")["overview"]["cost_usd"], "0.5");
    assert_eq!(report("dream")["overview"]["cost_usd"], "0.75");
    assert_eq!(read(&fixture.path("usage_stats_rollup.json")), cached);
    let app = host_router(&fixture.0, &catalog);
    for source in ["asta", "dream"] {
        let request = Request::builder()
            .uri(format!("/api/usage-stats?source={source}"))
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
}
