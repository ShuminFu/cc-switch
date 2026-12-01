//! Seam tests across sync, import, switch and revert (CCS-1405).
//!
//! Two devices share one remote on the in-memory transport of
//! `sync_engine`; device A also owns the live files of the test home.
//! Each test is the regression test of one data-seam bug of the phase-3
//! roadmap (§3): it fails without that fix.

use std::sync::Arc;

use serde_json::json;
use serial_test::serial;

use crate::app_config::AppType;
use crate::database::Database;
use crate::provider::Provider;
use crate::services::provider::pipeline_tests::TestHome;
use crate::services::provider::{lock_all_switches, ProviderService};
use crate::services::switch_history::{self, RevertTarget, SwitchHistory, SwitchSource};
use crate::services::sync_engine::tests::MemoryTransport;
use crate::services::sync_engine::{self, UploadOptions, UploadOutcome};
use crate::services::sync_protocol::RemoteLayout;
use crate::store::AppState;

/// A provider without secrets: provider keys are kept per device, so rows
/// with keys never merge automatically between two devices.
fn claude(id: &str, url: &str) -> Provider {
    Provider::with_id(
        id.into(),
        id.to_uppercase(),
        json!({ "env": { "ANTHROPIC_BASE_URL": url, "ANTHROPIC_MODEL": format!("model-{id}") } }),
        None,
    )
}

/// Device A: a database file in the test home with every migration
/// applied, like a real device (an in-memory database lacks the columns
/// later migrations add, so its rows never match an imported device's).
fn device(ids: &[&str]) -> AppState {
    let state = AppState::new(Arc::new(Database::init().unwrap()));
    for id in ids {
        state
            .db
            .save_provider("claude", &claude(id, &format!("https://{id}.test")))
            .unwrap();
    }
    state
}

async fn upload(
    transport: &MemoryTransport,
    db: &Database,
    last: Option<&str>,
) -> Result<UploadOutcome, crate::error::AppError> {
    sync_engine::upload_with(
        transport,
        db,
        UploadOptions {
            last_known_remote_hash: last,
            force: false,
            reinitialize: false,
        },
    )
    .await
}

/// Downloads the remote into `db`; returns the remote manifest hash.
async fn download(transport: &MemoryTransport, db: &Database) -> String {
    let remote = sync_engine::fetch_manifest(transport)
        .await
        .unwrap()
        .expect("remote");
    sync_engine::download_and_apply(transport, db, &remote, RemoteLayout::Current)
        .await
        .unwrap();
    crate::services::sync_protocol::sha256_hex(&remote.bytes)
}

fn live_env() -> serde_json::Value {
    let text = std::fs::read(crate::config::get_claude_settings_path()).unwrap();
    serde_json::from_slice::<serde_json::Value>(&text).expect("live file is whole JSON")["env"]
        .clone()
}

fn set_model(db: &Database, id: &str, model: &str) {
    let mut provider = db.get_provider_by_id(id, "claude").unwrap().unwrap();
    provider.settings_config["env"]["ANTHROPIC_MODEL"] = json!(model);
    db.save_provider("claude", &provider).unwrap();
}

/// CCS-1018: after A's upload merges B's edit to the current provider, A's
/// live settings.json carries B's value (and A's next switch does not
/// backfill the stale live file over it).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn upload_merge_resyncs_the_live_file() {
    let _home = TestHome::new();
    let a = device(&["p", "q"]);
    ProviderService::switch(&a, AppType::Claude, "p").unwrap();
    let transport_a = MemoryTransport::default();
    let transport_b = transport_a.sharing();
    let first = upload(&transport_a, &a.db, None).await.unwrap();

    let b = AppState::new(Arc::new(Database::memory().unwrap()));
    let seen_b = download(&transport_b, &b.db).await;
    set_model(&b.db, "p", "model-from-b");
    upload(&transport_b, &b.db, Some(&seen_b)).await.unwrap();

    // A edits another provider and uploads: the upload merges B's edit.
    set_model(&a.db, "q", "model-q2");
    let outcome = {
        let _guards = lock_all_switches(&a.proxy_service).await;
        let outcome = upload(&transport_a, &a.db, Some(&first.manifest_hash))
            .await
            .unwrap();
        assert!(outcome.merged_remote);
        crate::services::sync_auto::resync_after_merge(&a)
            .await
            .unwrap();
        outcome
    };
    assert!(outcome.merged_remote);
    assert_eq!(live_env()["ANTHROPIC_MODEL"], "model-from-b");
    let entry = SwitchHistory::default_store().list(Some("claude"))[0].clone();
    assert_eq!(entry.source, Some(SwitchSource::SyncApply));

    // A switches away: the backfill keeps B's value.
    ProviderService::switch(&a, AppType::Claude, "q").unwrap();
    let p = a.db.get_provider_by_id("p", "claude").unwrap().unwrap();
    assert_eq!(p.settings_config["env"]["ANTHROPIC_MODEL"], "model-from-b");
}

fn request_log_count(db: &Database) -> i64 {
    let conn = db.conn.lock().unwrap();
    conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
        .unwrap()
}

fn insert_request_log(db: &Database, id: &str) {
    let conn = db.conn.lock().unwrap();
    conn.execute(
        "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, total_cost_usd, latency_ms, status_code, created_at)
         VALUES (?1, 'p', 'claude', 'm', '0', 1, 200, 1)",
        [id],
    )
    .unwrap();
}

/// CCS-1017: 50 switches concurrent with a merge download lose no
/// `is_current` update, tear no live file and keep every request log.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn switches_concurrent_with_a_download_lose_nothing() {
    let _home = TestHome::new();
    let a = device(&["p", "q"]);
    ProviderService::switch(&a, AppType::Claude, "p").unwrap();
    let transport_a = MemoryTransport::default();
    let transport_b = transport_a.sharing();
    upload(&transport_a, &a.db, None).await.unwrap();
    let b = AppState::new(Arc::new(Database::memory().unwrap()));
    let seen_b = download(&transport_b, &b.db).await;
    b.db.save_provider("claude", &claude("r", "https://r.test"))
        .unwrap();
    upload(&transport_b, &b.db, Some(&seen_b)).await.unwrap();

    // Switches and request logs (the proxy writes those without any switch
    // lock) on worker threads while A downloads.
    let switcher = {
        let a = a.shared_handle();
        std::thread::spawn(move || {
            let mut last = String::new();
            for i in 0..50 {
                last = if i % 2 == 0 { "q" } else { "p" }.to_string();
                ProviderService::switch(&a, AppType::Claude, &last).unwrap();
            }
            last
        })
    };
    let logger = {
        let db = a.db.clone();
        std::thread::spawn(move || {
            for i in 0..200 {
                insert_request_log(&db, &format!("req-{i}"));
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        })
    };
    for _ in 0..5 {
        let _guards = lock_all_switches(&a.proxy_service).await;
        download(&transport_a, &a.db).await;
        let a2 = a.shared_handle();
        tokio::task::spawn_blocking(move || {
            ProviderService::sync_current_to_live_locked(
                &a2,
                &crate::services::provider::SwitchContext::new(SwitchSource::SyncApply),
            )
        })
        .await
        .unwrap()
        .unwrap();
    }
    let last = switcher.join().unwrap();
    logger.join().unwrap();

    assert_eq!(request_log_count(&a.db), 200, "no request log lost");
    assert_eq!(
        a.db.get_current_provider("claude").unwrap().as_deref(),
        Some(last.as_str()),
        "the last switch wins"
    );
    assert_eq!(
        live_env()["ANTHROPIC_BASE_URL"],
        format!("https://{last}.test"),
        "the live file belongs to the current provider"
    );
    assert!(a.db.get_provider_by_id("r", "claude").unwrap().is_some());
}

/// CCS-905: two devices switching to different providers is not a sync
/// conflict: the second upload merges instead of failing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn switches_on_two_devices_do_not_conflict() {
    let _home = TestHome::new();
    let a = device(&["p", "q"]);
    ProviderService::switch(&a, AppType::Claude, "p").unwrap();
    let transport_a = MemoryTransport::default();
    let transport_b = transport_a.sharing();
    let first = upload(&transport_a, &a.db, None).await.unwrap();
    let b = AppState::new(Arc::new(Database::memory().unwrap()));
    let seen_b = download(&transport_b, &b.db).await;

    b.db.set_current_provider("claude", "q").unwrap();
    upload(&transport_b, &b.db, Some(&seen_b)).await.unwrap();
    ProviderService::switch(&a, AppType::Claude, "q").unwrap();
    ProviderService::switch(&a, AppType::Claude, "p").unwrap();
    upload(&transport_a, &a.db, Some(&first.manifest_hash))
        .await
        .expect("a switch on each device merges without a conflict");
    assert_eq!(
        a.db.get_current_provider("claude").unwrap().as_deref(),
        Some("p"),
        "the device's own current provider is kept"
    );
}

/// CCS-1015 across a sync: after a download rewrote the live file, undoing
/// the earlier switch restores the provider (with the synced values), not
/// the stale bytes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn revert_after_a_sync_apply_restores_the_provider() {
    let _home = TestHome::new();
    let a = device(&["p", "q"]);
    ProviderService::switch(&a, AppType::Claude, "p").unwrap();
    ProviderService::switch(&a, AppType::Claude, "q").unwrap();
    let to_q = SwitchHistory::default_store().list(Some("claude"))[0].clone();
    let transport_a = MemoryTransport::default();
    let transport_b = transport_a.sharing();
    upload(&transport_a, &a.db, None).await.unwrap();

    let b = AppState::new(Arc::new(Database::memory().unwrap()));
    let seen_b = download(&transport_b, &b.db).await;
    set_model(&b.db, "p", "model-p-synced");
    set_model(&b.db, "q", "model-q-synced");
    upload(&transport_b, &b.db, Some(&seen_b)).await.unwrap();
    {
        let _guards = lock_all_switches(&a.proxy_service).await;
        download(&transport_a, &a.db).await;
        let a2 = a.shared_handle();
        tokio::task::spawn_blocking(move || {
            ProviderService::sync_current_to_live_locked(
                &a2,
                &crate::services::provider::SwitchContext::new(SwitchSource::SyncApply),
            )
        })
        .await
        .unwrap()
        .unwrap();
    }
    assert_eq!(live_env()["ANTHROPIC_MODEL"], "model-q-synced");

    let a2 = a.shared_handle();
    let result = tokio::task::spawn_blocking(move || {
        switch_history::revert(&a2, &to_q.id, RevertTarget::Before)
    })
    .await
    .unwrap()
    .unwrap();
    assert!(!result.byte_identical);
    assert_eq!(live_env()["ANTHROPIC_MODEL"], "model-p-synced");
}
