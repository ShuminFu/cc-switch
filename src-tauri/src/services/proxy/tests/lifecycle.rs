// ==================== CCS-223: serialized start/stop and startup restore ====================

use super::*;
use std::time::Duration;

fn seed_codex(db: &Database) {
    let config = r#"model_provider = "rightcode"
model = "gpt-5.4"

[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
"#;
    let provider = Provider::with_id(
        "rightcode".to_string(),
        "RightCode".to_string(),
        json!({ "auth": { "OPENAI_API_KEY": "sk-rightcode" }, "config": config }),
        None,
    );
    save_current(db, AppType::Codex, &provider);
    crate::codex_config::write_codex_live_atomic(
        &json!({ "OPENAI_API_KEY": "sk-rightcode" }),
        Some(config),
    )
    .expect("seed codex live");
}

fn codex_live_config_text() -> String {
    std::fs::read_to_string(crate::codex_config::get_codex_config_path()).expect("read codex live")
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .expect("bind a free port")
        .local_addr()
        .expect("local addr")
        .port()
}

async fn takeover_flag(db: &Database, app: &str) -> bool {
    db.get_proxy_config_for_app(app).await.unwrap().enabled
}

/// Two takeovers that race on a stopped service must share one server: the
/// second one may not bind the port again or replace the first server.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn concurrent_takeovers_on_a_stopped_service_share_one_server() {
    let (_home, db, service) = takeover_fixture().await;
    let claude_original = seed_claude(&db);
    seed_codex(&db);
    // A fixed port: a second server could not bind it.
    let port = free_port();
    db.set_listen_port(port).await.expect("set listen port");

    for round in 0..4 {
        assert!(!service.is_running().await, "round {round} starts stopped");
        let claude = {
            let service = service.clone();
            tokio::spawn(async move { service.set_takeover_for_app("claude", true).await })
        };
        let codex = {
            let service = service.clone();
            tokio::spawn(async move { service.set_takeover_for_app("codex", true).await })
        };
        claude
            .await
            .expect("join")
            .unwrap_or_else(|e| panic!("round {round}: claude takeover: {e}"));
        codex
            .await
            .expect("join")
            .unwrap_or_else(|e| panic!("round {round}: codex takeover: {e}"));

        let status = service.get_status().await.expect("status");
        assert!(status.running);
        assert_eq!(
            status.port, port,
            "round {round}: the one server is tracked"
        );
        assert_eq!(
            read_claude_live_file()["env"]["ANTHROPIC_BASE_URL"],
            json!(format!("http://127.0.0.1:{port}"))
        );
        assert!(
            codex_live_config_text().contains(&format!("http://127.0.0.1:{port}/v1")),
            "round {round}: codex points at the same server"
        );

        // Turning both off stops the server again for the next round.
        service
            .set_takeover_for_app("claude", false)
            .await
            .expect("disable claude");
        service
            .set_takeover_for_app("codex", false)
            .await
            .expect("disable codex");
        assert_eq!(read_claude_live_file(), claude_original);
    }
    assert!(!service.is_running().await);
}

/// A takeover that started the server and then failed must not leave the
/// listener running when nothing else uses it.
#[tokio::test]
#[serial]
async fn a_failed_takeover_stops_the_server_it_started() {
    let (_home, db, service) = takeover_fixture().await;
    // The provider exists, but Claude's live settings.json does not.
    let provider = Provider::with_id(
        "claude-a".to_string(),
        "Claude A".to_string(),
        json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "sk-claude-real" } }),
        None,
    );
    save_current(&db, AppType::Claude, &provider);

    service
        .set_takeover_for_app("claude", true)
        .await
        .expect_err("no live config to take over");
    assert!(
        !service.is_running().await,
        "the auto-started server is stopped again"
    );
    assert!(!takeover_flag(&db, "claude").await);

    // A server that was already running (the Claude Desktop route) stays up.
    service.start().await.expect("start proxy");
    service
        .set_takeover_for_app("claude", true)
        .await
        .expect_err("still no live config");
    assert!(
        service.is_running().await,
        "a server it did not start is kept"
    );
    service.stop().await.expect("stop proxy");
}

/// A port that is still taken at launch keeps every takeover flag (the next
/// launch tries again) and tells the UI, after one retry.
#[tokio::test]
#[serial]
async fn startup_restore_keeps_flags_and_reports_when_the_port_is_taken() {
    let (_home, db, service) = takeover_fixture().await;
    let claude_original = seed_claude(&db);
    seed_codex(&db);
    let codex_original = codex_live_config_text();
    db.set_takeover_enabled("claude", true).unwrap();
    db.set_takeover_enabled("codex", true).unwrap();
    let blocker = std::net::TcpListener::bind("127.0.0.1:0").expect("hold a port");
    let port = blocker.local_addr().unwrap().port();
    db.set_listen_port(port).await.expect("set listen port");

    let failures = service
        .restore_takeover_with_retry_delay(&["claude", "codex"], Duration::from_millis(20))
        .await;

    assert!(!service.is_running().await);
    assert!(takeover_flag(&db, "claude").await, "claude flag kept");
    assert!(takeover_flag(&db, "codex").await, "codex flag kept");
    assert_eq!(read_claude_live_file(), claude_original, "live left alone");
    assert_eq!(codex_live_config_text(), codex_original, "live left alone");

    assert_eq!(
        failures
            .iter()
            .map(|f| f.app_type.as_str())
            .collect::<Vec<_>>(),
        ["claude", "codex"]
    );
    assert!(failures.iter().all(|f| f.enabled_kept));
    let events = service.emitted_events();
    assert_eq!(
        events.len(),
        1,
        "one event for the whole launch: {events:?}"
    );
    assert_eq!(events[0].0, EVENT_TAKEOVER_RESTORE_FAILED);
    let reported = events[0].1["failures"].as_array().expect("failures");
    assert_eq!(reported.len(), 2);
    for failure in reported {
        assert_eq!(failure["enabledKept"], json!(true));
        assert_eq!(failure["code"], json!("server_start_failed"));
        assert!(
            failure["error"]
                .as_str()
                .is_some_and(|e| e.contains("启动代理服务器失败")),
            "{failure}"
        );
    }
    drop(blocker);
}

/// Run the launch restore of `apps` with its start retry held at a gate
/// instead of a timer (CCS-223 follow-up): returns once the first start has
/// failed and the restore waits, with the restore and the gate that lets the
/// retry run. What a test does inside the window may take as long as it takes.
async fn restore_paused_before_its_retry(
    service: &ProxyService,
    apps: &'static [&'static str],
) -> (
    tokio::task::JoinHandle<Vec<TakeoverRestoreFailure>>,
    Arc<tokio::sync::Notify>,
) {
    let paused = Arc::new(tokio::sync::Notify::new());
    let retry = Arc::new(tokio::sync::Notify::new());
    let restore = {
        let service = service.clone();
        let (paused, retry) = (paused.clone(), retry.clone());
        tokio::spawn(async move {
            service
                .restore_takeover_with_retry_wait(apps, move || async move {
                    paused.notify_one();
                    retry.notified().await;
                })
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(30), paused.notified())
        .await
        .expect("the first start failed and the restore waits for its retry");
    (restore, retry)
}

/// The retry succeeds once the old instance lets the port go.
/// The port is released only after the first start failed, so the retry is
/// what succeeds (CCS-223 follow-up).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn startup_restore_retries_once_after_the_port_is_released() {
    let (_home, db, service) = takeover_fixture().await;
    seed_claude(&db);
    db.set_takeover_enabled("claude", true).unwrap();
    let blocker = std::net::TcpListener::bind("127.0.0.1:0").expect("hold a port");
    let port = blocker.local_addr().unwrap().port();
    db.set_listen_port(port).await.expect("set listen port");

    let (restore, retry) = restore_paused_before_its_retry(&service, &["claude"]).await;
    drop(blocker);
    retry.notify_one();
    let failures = restore.await.expect("join");

    assert_eq!(
        service.failed_starts(),
        1,
        "one failed start, then the retry"
    );
    assert!(failures.is_empty(), "{failures:?}");
    assert!(service.emitted_events().is_empty());
    assert_eq!(service.get_status().await.unwrap().port, port);
    assert_eq!(
        read_claude_live_file()["env"]["ANTHROPIC_BASE_URL"],
        json!(format!("http://127.0.0.1:{port}"))
    );
    assert!(takeover_flag(&db, "claude").await);
    service.stop_with_restore().await.expect("stop");
}

/// An app whose own live config is missing has its flag cleared (retrying it
/// every launch cannot help); the others are restored, and the UI is told.
#[tokio::test]
#[serial]
async fn startup_restore_clears_only_the_app_whose_config_fails() {
    let (_home, db, service) = takeover_fixture().await;
    seed_codex(&db);
    let provider = Provider::with_id(
        "claude-a".to_string(),
        "Claude A".to_string(),
        json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "sk-claude-real" } }),
        None,
    );
    save_current(&db, AppType::Claude, &provider);
    db.set_takeover_enabled("claude", true).unwrap();
    db.set_takeover_enabled("codex", true).unwrap();

    let failures = service
        .restore_takeover_with_retry_delay(&["claude", "codex"], Duration::from_millis(20))
        .await;

    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0].app_type, "claude");
    assert!(!failures[0].enabled_kept);
    assert!(!takeover_flag(&db, "claude").await, "claude flag cleared");
    assert!(takeover_flag(&db, "codex").await, "codex restored");
    assert!(service.is_running().await);
    assert!(
        codex_live_config_text().contains(&running_codex_base_url(&service).await),
        "codex is taken over"
    );
    let events = service.emitted_events();
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].1["failures"],
        json!([{
            "appType": "claude",
            "code": "live_config_invalid",
            "error": failures[0].error,
            "enabledKept": false,
        }])
    );
    // The UI takes them once, also when the event came before it listened.
    assert_eq!(service.take_restore_failures(), failures);
    assert!(service.take_restore_failures().is_empty(), "taken once");
    service.stop_with_restore().await.expect("stop");
}

/// CCS-223 follow-up: a profile apply decides the proxy is unused and stops it
/// later. The stop still happens when nothing uses the proxy, but a takeover
/// enabled in between keeps its server.
#[tokio::test]
#[serial]
async fn a_stop_decided_before_a_takeover_keeps_its_server() {
    let (_home, db, service) = takeover_fixture().await;
    seed_codex(&db);
    db.set_listen_port(free_port())
        .await
        .expect("set listen port");

    service.start().await.expect("start");
    assert!(service.stop_unless_taken_over().await.expect("stop"));
    assert!(!service.is_running().await, "an unused proxy is stopped");

    // The apply decided "unused" while the proxy ran without takeovers...
    service.start().await.expect("start again");
    assert!(!db.is_live_takeover_active_sync());
    // ...and Codex was taken over before the stop ran.
    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("codex takeover");

    assert!(!service.stop_unless_taken_over().await.expect("stop"));
    assert!(service.is_running().await, "the takeover keeps its server");
    assert!(takeover_flag(&db, "codex").await);
    assert!(codex_live_config_text().contains("127.0.0.1"));

    service
        .set_takeover_for_app("codex", false)
        .await
        .expect("disable codex");
}

/// CCS-223 follow-up: the stop command checks the takeover flags and stops
/// under the lifecycle lock, so a takeover enabled while the command waited
/// for the lock (held here as a takeover change holds it) keeps its server, and
/// the command is refused with its usual message.
#[tokio::test]
#[serial]
async fn the_stop_command_keeps_a_server_a_takeover_enabled_while_it_waited() {
    let (_home, db, service) = takeover_fixture().await;
    db.set_listen_port(free_port())
        .await
        .expect("set listen port");
    service.start().await.expect("start");
    let service = Arc::new(service);

    let change = service.lifecycle.lock().await;
    let command = tokio::spawn({
        let service = Arc::clone(&service);
        async move { service.stop_server_unless_taken_over().await }
    });
    // Let the command run up to the lock. A check before the lock would read
    // the flags now; the fixed command reads them once it holds the lock, so
    // the outcome does not depend on this pause.
    tokio::time::sleep(Duration::from_millis(100)).await;
    db.set_takeover_enabled("codex", true)
        .expect("the change commits its takeover flag");
    drop(change);

    let refused = command
        .await
        .expect("join the command")
        .expect_err("refused while a takeover is on");
    assert!(service.is_running().await, "the takeover keeps its server");
    assert!(refused.contains("仍有应用处于代理接管状态"), "{refused}");

    db.set_takeover_enabled("codex", false).unwrap();
    service.stop().await.expect("stop");
}

/// CCS-223 follow-up: a stop that cannot read the takeover flags keeps the
/// server running, since a takeover may still need it, and reports why.
#[tokio::test]
#[serial]
async fn a_stop_that_cannot_read_the_takeover_flags_keeps_the_server() {
    let (_home, db, service) = takeover_fixture().await;
    db.set_listen_port(free_port())
        .await
        .expect("set listen port");
    service.start().await.expect("start");

    let rename = |from: &str, to: &str| {
        db.conn
            .lock()
            .unwrap()
            .execute_batch(&format!("ALTER TABLE {from} RENAME TO {to}"))
            .expect("rename the flags table");
    };
    rename("proxy_config", "proxy_config_unreadable");
    let error = service
        .stop_unless_taken_over()
        .await
        .expect_err("the flags cannot be read");
    rename("proxy_config_unreadable", "proxy_config");

    assert!(service.is_running().await, "the server keeps running");
    assert!(error.contains("代理服务保持运行"), "{error}");
    service.stop().await.expect("stop");
}

/// CCS-223 follow-up: a live file that is there but cannot be read is an IO
/// error, not a broken config, so launch keeps the takeover flag for the next
/// launch. (A directory stands in for the unreadable file: the tests run as
/// root, which reads files whatever their permission bits.)
#[tokio::test]
#[serial]
async fn startup_restore_keeps_the_flag_after_an_io_error_reading_the_live_file() {
    let (_home, db, service) = takeover_fixture().await;
    seed_claude(&db);
    db.set_takeover_enabled("claude", true).unwrap();
    let live = crate::config::get_claude_settings_path();
    std::fs::remove_file(&live).expect("remove claude live");
    std::fs::create_dir(&live).expect("put a directory in its place");

    let failures = service
        .restore_takeover_with_retry_delay(&["claude"], Duration::from_millis(20))
        .await;

    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].enabled_kept, "{failures:?}");
    assert!(takeover_flag(&db, "claude").await, "claude flag kept");
    assert_eq!(failures[0].code, RESTORE_FAILED_TAKEOVER);
    let events = service.emitted_events();
    assert_eq!(events[0].1["failures"][0]["enabledKept"], json!(true));
    std::fs::remove_dir(&live).expect("remove the directory");
    service.stop().await.expect("stop");
}

/// A live file that does not parse is a broken config: its flag is cleared,
/// as for a missing file.
#[tokio::test]
#[serial]
async fn startup_restore_clears_the_flag_of_an_unparsable_live_file() {
    let (_home, db, service) = takeover_fixture().await;
    seed_claude(&db);
    db.set_takeover_enabled("claude", true).unwrap();
    std::fs::write(crate::config::get_claude_settings_path(), "{ not json")
        .expect("break claude live");

    let failures = service
        .restore_takeover_with_retry_delay(&["claude"], Duration::from_millis(20))
        .await;

    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(!failures[0].enabled_kept, "{failures:?}");
    assert_eq!(failures[0].code, RESTORE_FAILED_LIVE_CONFIG);
    assert!(!takeover_flag(&db, "claude").await, "claude flag cleared");
}

/// The reviewer's case: a live directory the app cannot write to. Writing the
/// takeover fails while the live file still reads fine, so the flag is kept.
/// Root writes regardless of permission bits, so this only runs unprivileged.
#[cfg(unix)]
#[tokio::test]
#[serial]
async fn startup_restore_keeps_the_flag_when_the_live_directory_is_read_only() {
    use std::os::unix::fs::PermissionsExt;

    let (_home, db, service) = takeover_fixture().await;
    let original = seed_claude(&db);
    db.set_takeover_enabled("claude", true).unwrap();
    let live = crate::config::get_claude_settings_path();
    let dir = live.parent().expect("claude dir").to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let probe = dir.join("write-probe");
    if std::fs::write(&probe, "").is_ok() {
        let _ = std::fs::remove_file(&probe);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        eprintln!("skipped: permission bits do not stop this (root) user from writing");
        return;
    }

    let failures = service
        .restore_takeover_with_retry_delay(&["claude"], Duration::from_millis(20))
        .await;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();

    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].enabled_kept, "{failures:?}");
    assert!(takeover_flag(&db, "claude").await, "claude flag kept");
    assert_eq!(read_claude_live_file(), original, "live left alone");
    service.stop().await.expect("stop");
}

/// CCS-223 follow-up: launch read the takeover flags before it waited to retry
/// the server. An app turned off in that window stays off; the others are
/// taken over.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn startup_restore_skips_an_app_turned_off_during_the_retry() {
    let (_home, db, service) = takeover_fixture().await;
    seed_claude(&db);
    seed_codex(&db);
    let codex_original = codex_live_config_text();
    db.set_takeover_enabled("claude", true).unwrap();
    db.set_takeover_enabled("codex", true).unwrap();
    let blocker = std::net::TcpListener::bind("127.0.0.1:0").expect("hold a port");
    let port = blocker.local_addr().unwrap().port();
    db.set_listen_port(port).await.expect("set listen port");

    let (restore, retry) = restore_paused_before_its_retry(&service, &["claude", "codex"]).await;
    service
        .set_takeover_for_app("codex", false)
        .await
        .expect("turn codex off");
    drop(blocker);
    retry.notify_one();
    let failures = restore.await.expect("join");

    assert!(failures.is_empty(), "{failures:?}");
    assert!(takeover_flag(&db, "claude").await, "claude restored");
    assert!(!takeover_flag(&db, "codex").await, "codex stays off");
    assert_eq!(codex_live_config_text(), codex_original, "codex left alone");
    service.stop_with_restore().await.expect("stop");
}

/// A manual stop in the retry window turns every takeover off: the retry does
/// not start the server again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn startup_restore_does_not_restart_after_a_manual_stop_during_the_retry() {
    let (_home, db, service) = takeover_fixture().await;
    let claude_original = seed_claude(&db);
    db.set_takeover_enabled("claude", true).unwrap();
    let blocker = std::net::TcpListener::bind("127.0.0.1:0").expect("hold a port");
    let port = blocker.local_addr().unwrap().port();
    db.set_listen_port(port).await.expect("set listen port");

    let (restore, retry) = restore_paused_before_its_retry(&service, &["claude"]).await;
    service.stop_with_restore().await.expect("manual stop");
    drop(blocker);
    retry.notify_one();
    let failures = restore.await.expect("join");

    assert!(failures.is_empty(), "{failures:?}");
    assert!(!service.is_running().await, "the stop holds");
    assert!(!takeover_flag(&db, "claude").await);
    assert_eq!(read_claude_live_file(), claude_original);
}

/// CCS-223 follow-up: launch reads the flags, then starts the server. A
/// takeover turned off in between (the list passed here is that stale read)
/// does not get a server started for nothing: the first start re-checks the
/// flags under the lifecycle lock, as the retry does.
#[tokio::test]
#[serial]
async fn startup_restore_starts_no_server_for_takeovers_turned_off_since_the_flags_were_read() {
    let (_home, db, service) = takeover_fixture().await;
    let claude_original = seed_claude(&db);
    db.set_listen_port(free_port())
        .await
        .expect("set listen port");

    let failures = service
        .restore_takeover_with_retry_delay(&["claude"], Duration::from_millis(20))
        .await;

    assert!(failures.is_empty(), "{failures:?}");
    assert!(!service.is_running().await, "no server without a takeover");
    assert_eq!(read_claude_live_file(), claude_original, "live left alone");
}
