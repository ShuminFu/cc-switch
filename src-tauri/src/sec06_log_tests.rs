//! SEC-06: capture the real log output of a deep-link import and of proxy
//! upstream errors, and check that no raw deep-link URL, API key or
//! unredacted / untruncated body reaches the log.

use serial_test::serial;

use crate::proxy::test_upstream::{
    client, db_with_claude_providers, post_messages, MockUpstream, Reply, TestHome,
};
use crate::test_log_capture::Capture;

const DEEPLINK_KEY: &str = "sk-sec06deeplinkSECRET0123456789";
const BODY_KEY: &str = "sk-sec06bodySECRET0123456789";
const BEARER: &str = "sec06bearerSECRET0123456789";
const TAIL_MARKER: &str = "SEC06-TAIL-MARKER-AFTER-2KB";

fn assert_clean(lines: &[String], forbidden: &[&str]) {
    for line in lines {
        for needle in forbidden {
            assert!(!line.contains(needle), "log line leaks {needle:?}: {line}");
        }
    }
}

#[test]
#[serial]
fn deeplink_import_logs_no_raw_url_or_key() {
    let _home = TestHome::new();
    let capture = Capture::start();

    let url = format!(
        "ccswitch://v1/import?resource=provider&app=claude&name=Sec06&endpoint=https%3A%2F%2Fapi.example.com&apiKey={DEEPLINK_KEY}&model=claude-test"
    );
    let request = crate::bootstrap::deeplink::parse_deeplink_for_handling(&url, "test")
        .expect("ccswitch url")
        .expect("parses");
    let db = std::sync::Arc::new(crate::Database::memory().unwrap());
    let state = crate::store::AppState::new(db.clone());
    let id = tauri::async_runtime::block_on(crate::import_provider_from_deeplink(&state, request))
        .expect("import");
    assert!(db.get_provider_by_id(&id, "claude").unwrap().is_some());

    // A malformed link carrying the same key goes through the error path.
    let bad = format!("ccswitch://v1/import?resource=bogus&apiKey={DEEPLINK_KEY}");
    assert!(
        crate::bootstrap::deeplink::parse_deeplink_for_handling(&bad, "test")
            .unwrap()
            .is_err()
    );

    let lines = capture.lines();
    assert!(
        lines.iter().any(|l| l.contains("Deep link URL detected")),
        "deep-link handling must have logged: {lines:#?}"
    );
    assert_clean(&lines, &[DEEPLINK_KEY, "apiKey=", &url, &bad]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn proxy_upstream_errors_log_only_redacted_truncated_bodies() {
    let _home = TestHome::new();
    let upstream = MockUpstream::spawn("sec06").await;
    let db = db_with_claude_providers(&[upstream.claude_provider("sec06")]).await;
    let token = crate::proxy::access_token::get_or_create_install_token(&db).unwrap();
    let service = crate::services::ProxyService::new(db.clone());
    let info = service.start().await.expect("start");
    let client = client();

    let padding = "x".repeat(3 * 1024);
    let capture = Capture::start();

    // 1. Upstream 5xx error whose body echoes credentials.
    upstream.set_reply(Reply::Raw(
        500,
        format!(
            r#"{{"type":"error","error":{{"type":"api_error","message":"bad key","api_key":"{BODY_KEY}","authorization":"Bearer {BEARER}"}},"pad":"{padding}","tail":"{TAIL_MARKER}"}}"#
        ),
    ));
    let resp = post_messages(&client, info.port, &token).await.unwrap();
    assert!(resp.status().is_server_error() || resp.status().is_client_error());

    // 2. A 200 whose body is not valid JSON (the "failed to parse upstream
    //    response" path logs the body).
    upstream.set_reply(Reply::Raw(
        200,
        format!("not json {BODY_KEY} Bearer {BEARER} {padding} {TAIL_MARKER}"),
    ));
    let _ = post_messages(&client, info.port, &token).await.unwrap();

    // 3. Upstream 401 mentioning the key.
    upstream.set_reply(Reply::Raw(
        401,
        format!(r#"{{"error":{{"message":"invalid x-api-key {BODY_KEY}"}}}}"#),
    ));
    let _ = post_messages(&client, info.port, &token).await.unwrap();

    let lines = capture.lines();
    drop(capture);
    service.stop().await.expect("stop");

    assert!(
        lines.iter().any(|l| l.contains("***")),
        "an upstream body must have been logged (redacted): {lines:#?}"
    );
    assert_clean(
        &lines,
        &[BODY_KEY, BEARER, TAIL_MARKER, &upstream.key(), &token],
    );
}
