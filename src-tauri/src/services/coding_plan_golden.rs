//! Golden tests for coding-plan quota queries (FEAT-15).
//!
//! `tests/fixtures/coding_plan/golden.json` lists recorded / hand-made vendor
//! responses for every coding-plan vendor and every branch (tier tables, window
//! resets, business errors, HTTP errors, transient failures, missing
//! credentials). Each case runs the public entry point against a local fixture
//! server: the request hook in the quota service sends every request there and
//! records the URL it would have hit. The test compares the request shapes and
//! the resulting [`SubscriptionQuota`] (minus the wall-clock `queriedAt`) with
//! the recorded expectation.
//!
//! The expectations were produced by the hand-written vendor code that the
//! declarative adapters replaced, so this test is what proves the port returns
//! identical results. Set `CC_SWITCH_UPDATE_GOLDEN=1` to rewrite the
//! expectations from the current implementation (only do that on purpose).

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<Vec<String>>>;

tokio::task_local! {
    static ORIGIN: (String, Log);
}

/// Redirect `url` to the task's fixture server (keeping path and query) and
/// record it. Outside a golden test the URL is returned unchanged.
pub(crate) fn rewrite(url: &str) -> String {
    ORIGIN
        .try_with(|(origin, log)| {
            log.lock().unwrap().push(url.to_string());
            match url::Url::parse(url) {
                Ok(parsed) => {
                    let mut out = format!("{origin}{}", parsed.path());
                    if let Some(q) = parsed.query() {
                        out.push('?');
                        out.push_str(q);
                    }
                    out
                }
                Err(_) => url.to_string(),
            }
        })
        .unwrap_or_else(|_| url.to_string())
}

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/coding_plan/golden.json"
);

fn ensure_no_proxy_for_loopback() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
        std::env::set_var("no_proxy", "127.0.0.1,localhost");
    });
}

fn http_response(status: u64, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// What the fixture server sends for one connection; `None` closes the
/// connection without a response.
fn scripted_response(spec: &Value) -> Option<String> {
    match spec.get("kind").and_then(Value::as_str) {
        Some("close") => None,
        Some("truncate") => Some(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 100\r\nconnection: close\r\n\r\npartial"
                .to_string(),
        ),
        _ => {
            let status = spec.get("status").and_then(Value::as_u64).unwrap_or(200);
            let body = match (spec.get("raw"), spec.get("body")) {
                (Some(Value::String(raw)), _) => raw.clone(),
                (_, Some(body)) => body.to_string(),
                _ => String::new(),
            };
            Some(http_response(status, &body))
        }
    }
}

/// Serve the scripted responses, one per connection, capturing each request's
/// method and headers (lower-cased names, `host` dropped).
fn spawn_server(responses: Vec<Option<String>>) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let origin = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let captured = Arc::new(Mutex::new(Vec::new()));
    let sink = captured.clone();
    std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut served = 0;
        while served < responses.len() && std::time::Instant::now() < deadline {
            let mut stream = match listener.accept() {
                Ok((s, _)) => s,
                Err(_) => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    continue;
                }
            };
            stream.set_nonblocking(false).ok();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut tmp) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buf.extend_from_slice(&tmp[..n]),
                }
            }
            let text = String::from_utf8_lossy(&buf).into_owned();
            let mut lines = text.split("\r\n");
            let method = lines
                .next()
                .and_then(|l| l.split(' ').next())
                .unwrap_or("")
                .to_string();
            let mut headers = serde_json::Map::new();
            for line in lines {
                let Some((name, value)) = line.split_once(':') else {
                    continue;
                };
                let name = name.trim().to_ascii_lowercase();
                if name == "host" {
                    continue;
                }
                headers.insert(
                    name.clone(),
                    Value::String(mask_header(&name, value.trim())),
                );
            }
            sink.lock()
                .unwrap()
                .push(json!({ "method": method, "headers": headers }));
            if let Some(resp) = &responses[served] {
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
            served += 1;
        }
    });
    (origin, captured)
}

/// Mask the time-dependent parts of a signed request (date and signature).
fn mask_header(name: &str, value: &str) -> String {
    match name {
        "x-date" => "<x-date>".to_string(),
        "authorization" if value.starts_with("HMAC-SHA256 ") => {
            let head = value.split(", Signature=").next().unwrap_or(value);
            // Credential=<ak>/<yyyymmdd>/<region>/<service>/request
            let mut parts: Vec<String> = head.split('/').map(str::to_string).collect();
            if parts.len() > 1 {
                parts[1] = "<date>".to_string();
            }
            format!("{}, Signature=<signature>", parts.join("/"))
        }
        _ => value.to_string(),
    }
}

fn opt<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str)
}

async fn run_case(case: &Value) -> Value {
    let input = &case["input"];
    let responses: Vec<Option<String>> = case["responses"]
        .as_array()
        .map(|a| a.iter().map(scripted_response).collect())
        .unwrap_or_default();
    let (origin, captured) = spawn_server(responses);
    let log: Log = Arc::default();
    let result = ORIGIN
        .scope(
            (origin.clone(), log.clone()),
            crate::services::coding_plan::get_coding_plan_quota(
                opt(input, "baseUrl").unwrap_or(""),
                opt(input, "apiKey").unwrap_or(""),
                opt(input, "accessKeyId"),
                opt(input, "secretAccessKey"),
                opt(input, "codingPlanProvider"),
                opt(input, "teamOrganizationId"),
                opt(input, "teamProjectId"),
            ),
        )
        .await;

    let urls = log.lock().unwrap().clone();
    let captured = captured.lock().unwrap().clone();
    let requests: Vec<Value> = urls
        .iter()
        .enumerate()
        .map(|(i, url)| {
            let mut req = captured.get(i).cloned().unwrap_or_else(|| json!({}));
            req["url"] = Value::String(url.clone());
            req
        })
        .collect();

    let result = match result {
        Ok(quota) => {
            let mut v = serde_json::to_value(&quota).unwrap();
            let queried = v
                .as_object_mut()
                .unwrap()
                .remove("queriedAt")
                .is_some_and(|q| !q.is_null());
            v["queriedAtSet"] = Value::Bool(queried);
            json!({ "ok": v })
        }
        Err(e) => json!({ "err": e.replace(&origin, "<origin>") }),
    };
    json!({ "result": result, "requests": requests })
}

#[tokio::test]
async fn coding_plan_golden_cases() {
    ensure_no_proxy_for_loopback();
    let mut fixture: Value =
        serde_json::from_str(&std::fs::read_to_string(FIXTURE).expect("golden fixture"))
            .expect("golden fixture is JSON");
    let update = std::env::var("CC_SWITCH_UPDATE_GOLDEN").is_ok_and(|v| v == "1");
    let mut failures = Vec::new();
    let cases = fixture["cases"].as_array_mut().expect("cases array");
    assert!(cases.len() > 50, "golden fixture lost cases");
    for case in cases.iter_mut() {
        let actual = run_case(case).await;
        let name = case["name"].as_str().unwrap_or("?").to_string();
        if update {
            case["expected"] = actual;
        } else if case["expected"] != actual {
            failures.push(format!(
                "{name}:\n  expected {}\n  actual   {}",
                case["expected"], actual
            ));
        }
    }
    if update {
        std::fs::write(
            FIXTURE,
            serde_json::to_string_pretty(&fixture).unwrap() + "\n",
        )
        .unwrap();
        return;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Exact Volcengine V4 signature vector recorded from the hand-written signer
/// (the golden cases mask the signature because it depends on the clock).
#[test]
fn volcengine_signature_vector() {
    let now = chrono::DateTime::parse_from_rfc3339("2024-06-21T08:09:10Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let query = "Action=GetAFPUsage&Region=cn-beijing&Version=2024-01-01";
    let (auth, x_date, x_content) = crate::services::coding_plan::volcengine_sign(
        "AKLTtest",
        "c2VjcmV0",
        "cn-beijing",
        query,
        b"",
        now,
    );
    assert_eq!(x_date, "20240621T080910Z");
    assert_eq!(
        x_content,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        auth,
        "HMAC-SHA256 Credential=AKLTtest/20240621/cn-beijing/ark/request, SignedHeaders=host;x-date;x-content-sha256;content-type, Signature=602b958f5ff7bee6bc1771e72a5a3f093c108d61d1d06270cae59f8f60d9135f"
    );
}
