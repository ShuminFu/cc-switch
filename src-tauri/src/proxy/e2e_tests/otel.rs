//! OB-08: OpenTelemetry export of proxy traces against a fake OTLP/HTTP
//! collector.

use super::*;

use crate::proxy::otel::{self, OtelUpdate};

/// An OTLP/HTTP collector that records every `POST /v1/traces` body.
async fn fake_collector() -> (String, Arc<Mutex<Vec<Value>>>) {
    let received = Arc::new(Mutex::new(Vec::<Value>::new()));
    let sink = received.clone();
    let app = axum::Router::new().route(
        "/v1/traces",
        axum::routing::post(move |body: axum::body::Bytes| {
            let sink = sink.clone();
            async move {
                if let Ok(v) = serde_json::from_slice::<Value>(&body) {
                    sink.lock().unwrap().push(v);
                }
                StatusCode::OK
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), received)
}

fn spans_of(requests: &[Value]) -> Vec<Value> {
    requests
        .iter()
        .flat_map(|r| {
            r["resourceSpans"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .flat_map(|rs| {
                    rs["scopeSpans"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .flat_map(|ss| ss["spans"].as_array().cloned().unwrap_or_default())
                })
        })
        .collect()
}

fn attr<'a>(span: &'a Value, key: &str) -> Option<&'a Value> {
    span["attributes"]
        .as_array()?
        .iter()
        .find(|a| a["key"] == key)
        .map(|a| &a["value"])
}

const TRACED_REQUEST: &str = r#"{"model":"claude-test","max_tokens":16,"messages":[{"role":"user","content":"SECRET-PROMPT text"}]}"#;

fn disable(db: &Database) {
    otel::save_settings(
        db,
        &OtelUpdate {
            enabled: false,
            endpoint: String::new(),
            service_name: String::new(),
            token: None,
        },
    )
    .unwrap();
}

/// OB-08 acceptance: a 3-attempt failover reaches the collector as one
/// trace with 3 children; with export off no exporter task runs and nothing
/// is recorded.
#[tokio::test]
#[serial]
async fn failover_is_exported_as_one_trace_with_a_child_per_attempt() {
    let (collector, received) = fake_collector().await;

    // Off (the default): no exporter task, no attempts recorded.
    {
        let upstream = MockUpstream::default();
        upstream.always(MockResponse::Json(200, anthropic_message("ok")));
        let url = upstream.clone().serve().await;
        let h = Harness::claude(&[("p0", &url)], false).await;
        disable(&h.db);
        assert!(!otel::is_enabled());
        let resp = h.post_messages(TRACED_REQUEST).await;
        assert_eq!(resp.status(), 200);
        let _ = resp.bytes().await;
        wait_for(|| {
            (count_rows(&h.db, "SELECT COUNT(*) FROM proxy_request_logs") == 1).then_some(())
        })
        .await;
        assert!(
            !otel::exporter_running(),
            "no exporter task while export is off"
        );
        h.shutdown().await;
    }
    assert!(received.lock().unwrap().is_empty());

    // On: a failover p1 (500) -> p2 (502) -> p3 (200) is exported.
    let down1 = MockUpstream::default();
    down1.always(MockResponse::Json(
        500,
        json!({"error": {"message": "down"}}),
    ));
    let down2 = MockUpstream::default();
    down2.always(MockResponse::Json(
        502,
        json!({"error": {"message": "bad gw"}}),
    ));
    let good = MockUpstream::default();
    let mut ok = anthropic_message("from p3");
    ok["usage"] = json!({"input_tokens": 21, "output_tokens": 4});
    good.always(MockResponse::Json(200, ok));
    let urls = [
        down1.clone().serve().await,
        down2.clone().serve().await,
        good.clone().serve().await,
    ];
    let h = Harness::claude(
        &[("p1", &urls[0]), ("p2", &urls[1]), ("p3", &urls[2])],
        true,
    )
    .await;
    otel::set_flush_interval_for_tests(50);
    otel::save_settings(
        &h.db,
        &OtelUpdate {
            enabled: true,
            endpoint: collector.clone(),
            service_name: "cc-switch-test".into(),
            token: None,
        },
    )
    .unwrap();
    assert!(otel::exporter_running());
    let resp = h.post_messages(TRACED_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let _ = resp.bytes().await;
    assert_eq!((down1.hits(), down2.hits(), good.hits()), (1, 1, 1));

    let spans = wait_for(|| {
        let spans = spans_of(&received.lock().unwrap());
        (spans.len() >= 4).then_some(spans)
    })
    .await;
    assert_eq!(spans.len(), 4, "{spans:#?}");
    let root = spans
        .iter()
        .find(|s| s.get("parentSpanId").is_none())
        .expect("root span");
    let children: Vec<&Value> = spans
        .iter()
        .filter(|s| s.get("parentSpanId").is_some())
        .collect();
    assert_eq!(children.len(), 3);
    for child in &children {
        assert_eq!(child["traceId"], root["traceId"], "one trace");
        assert_eq!(child["parentSpanId"], root["spanId"]);
    }
    let providers: Vec<&str> = children
        .iter()
        .map(|c| {
            attr(c, "cc_switch.provider.id").unwrap()["stringValue"]
                .as_str()
                .unwrap()
        })
        .collect();
    assert_eq!(providers, ["p1", "p2", "p3"]);
    let statuses: Vec<&str> = children
        .iter()
        .map(|c| {
            attr(c, "http.response.status_code").unwrap()["intValue"]
                .as_str()
                .unwrap()
        })
        .collect();
    assert_eq!(statuses, ["500", "502", "200"]);
    assert_eq!(
        attr(root, "cc_switch.provider.id").unwrap()["stringValue"],
        "p3"
    );
    assert_eq!(
        attr(root, "gen_ai.usage.input_tokens").unwrap()["intValue"],
        "21"
    );
    assert_eq!(
        attr(children[2], "gen_ai.usage.output_tokens").unwrap()["intValue"],
        "4"
    );
    let resource = received.lock().unwrap()[0]["resourceSpans"][0]["resource"].clone();
    wait_for(|| (otel::exported_spans() >= 4).then_some(())).await;
    assert_eq!(
        resource["attributes"][0]["value"]["stringValue"],
        "cc-switch-test"
    );
    // Never bodies or headers: the prompt, the upstream error text and the
    // provider keys do not appear anywhere in the export.
    let exported = serde_json::to_string(&*received.lock().unwrap()).unwrap();
    for needle in [
        "SECRET-PROMPT",
        "bad gw",
        "key-p1",
        "x-api-key",
        "authorization",
    ] {
        assert!(!exported.contains(needle), "{needle} leaked: {exported}");
    }

    // Turning export off stops the task again.
    disable(&h.db);
    assert!(!otel::is_enabled());
    wait_for(|| (!otel::exporter_running()).then_some(())).await;
    h.shutdown().await;
}
