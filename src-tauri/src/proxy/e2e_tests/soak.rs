//! QA-06: proxy soak and concurrency.
//!
//! Many streaming clients send uniquely tagged requests for a while against
//! two fake upstreams: `flaky` fails every fifth request with a 503 and has
//! periodic outages (so its breaker opens, half-opens and closes again), and
//! `steady` always answers. Every client checks that its stream carries its
//! own tag to the end; the upstreams count each tag they answered with a 200.
//! Afterwards no request may be lost or answered twice, and (nightly) heap
//! and open file descriptors must be back within 10% of their values after
//! the warm-up.
//!
//! `proxy_soak_short` runs in the normal test suite (seconds, a few clients;
//! heap and FDs are only printed since parallel tests share the process).
//! `proxy_soak_nightly` is `#[ignore]`d and run by `.github/workflows/soak.yml`
//! (`CC_SWITCH_SOAK_SECS`, `CC_SWITCH_SOAK_CLIENTS`; 600 s × 100 clients).

use super::*;

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

#[derive(Default)]
struct SoakUpstream {
    /// Tags answered with a 200, and how often.
    served: Mutex<HashMap<String, u32>>,
    requests: AtomicUsize,
    failures: AtomicUsize,
}

fn sse_for(tag: &str) -> String {
    let mut out = String::new();
    let mut event = |name: &str, data: Value| {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    };
    event(
        "message_start",
        json!({"type": "message_start", "message": {"id": "msg_1", "type": "message", "role": "assistant",
            "model": "claude-test", "content": [], "stop_reason": null, "usage": {"input_tokens": 5, "output_tokens": 0}}}),
    );
    event(
        "content_block_start",
        json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
    );
    for piece in ["reply to ", tag, " done"] {
        event(
            "content_block_delta",
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": piece}}),
        );
    }
    event(
        "content_block_stop",
        json!({"type": "content_block_stop", "index": 0}),
    );
    event(
        "message_delta",
        json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 3}}),
    );
    event("message_stop", json!({"type": "message_stop"}));
    out
}

/// A streaming upstream. With `flaky`, every fifth request and every request
/// during an outage (`outage` flag) is a 503.
async fn soak_upstream(stats: Arc<SoakUpstream>, flaky: bool, outage: Arc<AtomicBool>) -> String {
    let app = axum::Router::new().fallback(move |method: axum::http::Method, body: Bytes| {
        let stats = stats.clone();
        let outage = outage.clone();
        async move {
            if method == axum::http::Method::HEAD {
                return Response::builder().status(200).body(Body::empty()).unwrap();
            }
            let n = stats.requests.fetch_add(1, Ordering::SeqCst);
            if flaky && (n % 5 == 4 || outage.load(Ordering::SeqCst)) {
                stats.failures.fetch_add(1, Ordering::SeqCst);
                return Response::builder()
                    .status(503)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"error":{"message":"overloaded"}}"#))
                    .unwrap();
            }
            let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let tag = request["messages"][0]["content"]
                .as_str()
                .unwrap_or("")
                .to_string();
            *stats.served.lock().unwrap().entry(tag.clone()).or_default() += 1;
            let sse = sse_for(&tag);
            let chunks: Vec<Bytes> = sse
                .as_bytes()
                .chunks(97)
                .map(Bytes::copy_from_slice)
                .collect();
            let stream = async_stream::stream! {
                for chunk in chunks {
                    tokio::task::yield_now().await;
                    yield Ok::<_, std::io::Error>(chunk);
                }
            };
            Response::builder()
                .status(200)
                .header("content-type", "text/event-stream")
                .body(Body::from_stream(stream))
                .unwrap()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

fn open_fds() -> Option<usize> {
    std::fs::read_dir("/proc/self/fd").ok().map(|d| d.count())
}

struct SoakReport {
    sent: usize,
    completed: usize,
    client_errors: Vec<String>,
    lost: Vec<String>,
    duplicated: Vec<(String, u32)>,
    flaky_failures: usize,
    heap_start: isize,
    heap_end: isize,
    fds_start: Option<usize>,
    fds_end: Option<usize>,
}

/// One client round: send `tag`, read the whole stream, check it.
async fn one_request(client: &reqwest::Client, url: &str, tag: &str) -> Result<(), String> {
    let body = json!({
        "model": "claude-test",
        "max_tokens": 16,
        "stream": true,
        "messages": [{"role": "user", "content": tag}],
    })
    .to_string();
    let resp = client
        .post(url)
        .header("content-type", "application/json")
        .header("x-api-key", "PROXY_MANAGED")
        .header("anthropic-version", "2023-06-01")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("{tag}: send: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| format!("{tag}: read: {e}"))?;
    if status != 200 {
        return Err(format!("{tag}: status {status}: {text}"));
    }
    if !text.contains(&format!("\"{tag}\"")) || !text.contains("message_stop") {
        return Err(format!("{tag}: incomplete or foreign stream"));
    }
    Ok(())
}

/// Every client sends tagged requests (`{prefix}-{client}-{n}`) one after the
/// other until `duration` has passed. Returns the tags sent and the errors.
async fn run_load(
    http: &[reqwest::Client],
    url: &str,
    prefix: &'static str,
    duration: Duration,
    pause: Duration,
) -> (Vec<String>, Vec<String>) {
    let deadline = tokio::time::Instant::now() + duration;
    let tasks: Vec<_> = http
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, client)| {
            let url = url.to_string();
            tokio::spawn(async move {
                let mut sent = Vec::new();
                let mut errors = Vec::new();
                let mut n = 0usize;
                while tokio::time::Instant::now() < deadline {
                    let tag = format!("{prefix}-{i}-{n}");
                    n += 1;
                    if let Err(e) = one_request(&client, &url, &tag).await {
                        errors.push(e);
                    }
                    sent.push(tag);
                    if !pause.is_zero() {
                        tokio::time::sleep(pause).await;
                    }
                }
                (sent, errors)
            })
        })
        .collect();
    let mut sent = Vec::new();
    let mut errors = Vec::new();
    for task in tasks {
        let (tags, errs) = task.await.unwrap();
        sent.extend(tags);
        errors.extend(errs);
    }
    (sent, errors)
}

async fn soak(clients: usize, duration: Duration, pause: Duration) -> SoakReport {
    let flaky = Arc::new(SoakUpstream::default());
    let steady = Arc::new(SoakUpstream::default());
    let outage = Arc::new(AtomicBool::new(false));
    let flaky_url = soak_upstream(flaky.clone(), true, outage.clone()).await;
    let steady_url = soak_upstream(steady.clone(), false, outage.clone()).await;
    let h = Harness::claude(&[("flaky", &flaky_url), ("steady", &steady_url)], true).await;
    if let Some(state) = h.service.state_for_tests().await {
        // Short breaker timeouts so the breaker cycles during the run.
        state
            .provider_router
            .update_all_configs(crate::proxy::CircuitBreakerConfig {
                timeout_seconds: 1,
                ..Default::default()
            })
            .await;
    }
    let url = format!("{}/v1/messages", h.base);
    let http: Vec<reqwest::Client> = (0..clients)
        .map(|_| {
            reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(30))
                .build()
                .unwrap()
        })
        .collect();

    // Outage churn for the whole run (warm-up included): 1 s every 4 s.
    let churn = {
        let outage = outage.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(3)).await;
                outage.store(true, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_secs(1)).await;
                outage.store(false, Ordering::SeqCst);
            }
        })
    };
    // Warm-up under the same load, so connection pools, breaker state and
    // runtime buffers reach their steady size before the baseline is taken.
    let warmup = (duration / 10).clamp(Duration::from_secs(1), Duration::from_secs(30));
    let (_, mut client_errors) = run_load(&http, &url, "warm", warmup, pause).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let heap_start = crate::test_alloc::live_bytes();
    let fds_start = open_fds();

    let (sent, errors) = run_load(&http, &url, "req", duration, pause).await;
    client_errors.extend(errors);
    churn.abort();
    outage.store(false, Ordering::SeqCst);
    // Let streams, usage logging and connection drivers settle.
    tokio::time::sleep(Duration::from_secs(2)).await;

    let mut served: HashMap<String, u32> = HashMap::new();
    for upstream in [&flaky, &steady] {
        for (tag, count) in upstream.served.lock().unwrap().iter() {
            *served.entry(tag.clone()).or_default() += count;
        }
    }
    let lost: Vec<String> = sent
        .iter()
        .filter(|tag| !served.contains_key(*tag))
        .cloned()
        .collect();
    // Breaker probes and other proxy-made calls carry no client tag.
    let duplicated: Vec<(String, u32)> = served
        .iter()
        .filter(|(tag, count)| tag.starts_with("req-") && **count > 1)
        .map(|(tag, count)| (tag.clone(), *count))
        .collect();
    let sent_count = sent.len();
    // The test's own bookkeeping grows with every request; free it before
    // the heap is measured so only the proxy's state is compared.
    drop(sent);
    drop(served);
    for upstream in [&flaky, &steady] {
        let mut map = upstream.served.lock().unwrap();
        map.clear();
        map.shrink_to_fit();
    }
    let heap_end = crate::test_alloc::live_bytes();
    let fds_end = open_fds();
    let report = SoakReport {
        completed: sent_count - client_errors.len().min(sent_count),
        sent: sent_count,
        client_errors,
        lost,
        duplicated,
        flaky_failures: flaky.failures.load(Ordering::SeqCst),
        heap_start,
        heap_end,
        fds_start,
        fds_end,
    };
    h.shutdown().await;
    report
}

fn print_report(label: &str, r: &SoakReport) {
    let mb = |b: isize| b as f64 / (1024.0 * 1024.0);
    eprintln!(
        "QA-06 {label}: sent {} completed {} errors {} lost {} duplicated {} \
         flaky 503s {} | heap {:.1} MB -> {:.1} MB | fds {:?} -> {:?}",
        r.sent,
        r.completed,
        r.client_errors.len(),
        r.lost.len(),
        r.duplicated.len(),
        r.flaky_failures,
        mb(r.heap_start),
        mb(r.heap_end),
        r.fds_start,
        r.fds_end
    );
}

fn assert_integrity(r: &SoakReport) {
    for e in r.client_errors.iter().take(5) {
        eprintln!("QA-06 client error: {e}");
    }
    for d in r.duplicated.iter().take(5) {
        eprintln!("QA-06 duplicated: {d:?}");
    }
    assert!(r.sent > 0);
    assert!(
        r.client_errors.is_empty(),
        "client errors: {:?}",
        &r.client_errors[..r.client_errors.len().min(5)]
    );
    assert!(
        r.lost.is_empty(),
        "lost: {:?}",
        &r.lost[..r.lost.len().min(5)]
    );
    assert!(
        r.duplicated.is_empty(),
        "duplicated: {:?}",
        &r.duplicated[..r.duplicated.len().min(5)]
    );
    assert!(
        r.flaky_failures > 0,
        "the flaky upstream must fail sometimes"
    );
}

/// QA-06 in the regular suite: a few seconds of concurrent streaming with
/// failover and breaker churn; no request is lost or duplicated.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn proxy_soak_short() {
    let report = soak(16, Duration::from_secs(5), Duration::from_millis(5)).await;
    print_report("short", &report);
    assert_integrity(&report);
}

/// QA-06 nightly: 100 clients for 10 minutes (see soak.yml). Heap and open
/// file descriptors return within 10% of their post-warm-up values.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[serial]
#[ignore = "long-running soak; run by .github/workflows/soak.yml"]
async fn proxy_soak_nightly() {
    let secs = std::env::var("CC_SWITCH_SOAK_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(600);
    let clients = std::env::var("CC_SWITCH_SOAK_CLIENTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100);
    let report = soak(
        clients,
        Duration::from_secs(secs),
        Duration::from_millis(50),
    )
    .await;
    print_report("nightly", &report);
    assert_integrity(&report);
    let heap_limit = report.heap_start + report.heap_start / 10;
    assert!(
        report.heap_end <= heap_limit,
        "heap grew from {} to {} bytes",
        report.heap_start,
        report.heap_end
    );
    if let (Some(start), Some(end)) = (report.fds_start, report.fds_end) {
        assert!(
            end <= start + start / 10,
            "open file descriptors grew from {start} to {end}"
        );
    }
}
