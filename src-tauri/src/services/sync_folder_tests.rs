//! CL-06: transport contract suite (memory + folder), folder lock and
//! conflict copies, two devices converging through one folder (QA-02
//! scenarios), and the CA-12 upgrade of a snapshot-mode config.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serial_test::serial;

use super::*;
use crate::database::Database;
use crate::services::sync_merge::{merge_sync, ConflictSide, MergeContext, SyncOutcomeStatus};
use crate::services::sync_props_tests::{fixtures, provider_id, provider_name, Op};
use crate::services::sync_records::tests::add_provider;
use crate::services::sync_transport::MemoryTransport;

// ─── Contract ────────────────────────────────────────────────

/// What every [`SyncTransport`] must do for the merge sync.
async fn contract(t: &dyn SyncTransport) {
    assert!(!t.label().is_empty());
    t.prepare().await.unwrap();
    t.prepare().await.unwrap();
    assert!(t.get(REMOTE_MANIFEST, 1 << 20).await.unwrap().is_none());

    t.put(REMOTE_MANIFEST, b"one".to_vec(), "application/json")
        .await
        .unwrap();
    assert_eq!(
        t.get(REMOTE_MANIFEST, 1 << 20).await.unwrap().unwrap().0,
        b"one"
    );
    // Overwrite replaces the whole file.
    t.put(REMOTE_MANIFEST, b"two!".to_vec(), "application/json")
        .await
        .unwrap();
    assert_eq!(
        t.get(REMOTE_MANIFEST, 1 << 20).await.unwrap().unwrap().0,
        b"two!"
    );
    // Binary content and other names are independent.
    let blob: Vec<u8> = (0..4096u32).map(|i| (i % 251) as u8).collect();
    t.put(REMOTE_DB_SQL, blob.clone(), "application/sql")
        .await
        .unwrap();
    assert_eq!(
        t.get(REMOTE_DB_SQL, 1 << 20).await.unwrap().unwrap().0,
        blob
    );
    assert_eq!(
        t.get(REMOTE_MANIFEST, 1 << 20).await.unwrap().unwrap().0,
        b"two!"
    );
    assert!(t.get(REMOTE_DEVICES, 1 << 20).await.unwrap().is_none());
    // The lock can be taken again once released.
    let lock = t.lock().await.unwrap();
    drop(lock);
    let again = t.lock().await.unwrap();
    drop(again);
}

#[tokio::test]
async fn memory_transport_meets_the_contract() {
    contract(&MemoryTransport::default()).await;
}

#[tokio::test]
async fn folder_transport_meets_the_contract() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("CC Switch Sync");
    std::fs::create_dir_all(&root).unwrap();
    let t = FolderTransport::new(&root, "dev-a");
    contract(&t).await;
    // Atomic writes leave no temp files; the lock file is gone.
    let names: Vec<String> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
    assert!(!names.contains(&LOCK_FILE.to_string()));
}

#[tokio::test]
async fn folder_transport_rejects_odd_names_and_oversized_files() {
    let dir = tempfile::tempdir().unwrap();
    let t = FolderTransport::new(dir.path(), "dev-a");
    for bad in ["../x", "a/b", "", ".hidden", "a\\b"] {
        assert!(t.get(bad, 10).await.is_err(), "{bad}");
        assert!(t.put(bad, vec![1], "x").await.is_err(), "{bad}");
    }
    t.put(REMOTE_DB_SQL, vec![0; 32], "x").await.unwrap();
    let err = t.get(REMOTE_DB_SQL, 8).await.unwrap_err();
    assert_eq!(err.code(), "sync.remote_too_large");
}

#[tokio::test]
async fn folder_lock_needs_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let t = FolderTransport::new(dir.path().join("missing"), "dev-a");
    let err = t.lock().await.err().unwrap();
    assert_eq!(err.code(), "sync.folder_missing");
}

#[test]
fn folder_lock_blocks_another_device_until_released_or_stale() {
    let dir = tempfile::tempdir().unwrap();
    let a = acquire_lock(dir.path(), "dev-a").unwrap();
    let err = acquire_lock(dir.path(), "dev-b").err().unwrap();
    assert_eq!(err.code(), "sync.folder_locked");
    drop(a);
    let b = acquire_lock(dir.path(), "dev-b").unwrap();
    // A lock abandoned long ago (crashed machine) is taken over.
    std::mem::forget(b);
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(LOCK_STALE_SECS + 5);
    std::fs::File::options()
        .write(true)
        .open(dir.path().join(LOCK_FILE))
        .unwrap()
        .set_modified(old)
        .unwrap();
    let a = acquire_lock(dir.path(), "dev-a").unwrap();
    drop(a);
    assert!(!dir.path().join(LOCK_FILE).exists());
}

#[test]
fn conflict_copies_of_cloud_clients_are_detected() {
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "manifest.json",
        "db.sql",
        "manifest (1).json",
        "db (Laptop's conflicted copy 2026-01-02).sql",
        "manifest-DESKTOP-AB12.json",
        "manifest 2.json",
        "changelog.sync-conflict-20260102-101010-ABC.json",
        "notes.txt",
        "dbx.sql",
        "manifest (copy).json",
    ] {
        std::fs::File::create(dir.path().join(name)).unwrap();
    }
    assert_eq!(
        conflict_copies(dir.path()),
        vec![
            "changelog.sync-conflict-20260102-101010-ABC.json",
            "db (Laptop's conflicted copy 2026-01-02).sql",
            "manifest (1).json",
            "manifest 2.json",
            "manifest-DESKTOP-AB12.json",
        ]
    );
    assert!(conflict_copies(&dir.path().join("missing")).is_empty());
}

// ─── Two devices through one folder ─────────────────────────

struct Dev {
    db: Database,
    id: &'static str,
    last_hash: Option<String>,
}

impl Dev {
    fn new(id: &'static str) -> Self {
        Self {
            db: Database::memory().unwrap(),
            id,
            last_hash: None,
        }
    }

    async fn sync(&mut self, t: &dyn SyncTransport, resolve: ConflictSide) {
        let mut picks = HashMap::new();
        for _ in 0..2 {
            let ctx = MergeContext {
                db: &self.db,
                device_id: self.id,
                device_name: self.id,
                // Unencrypted: Argon2 in a debug build would dominate the run.
                passphrase: None,
                known_rotation: None,
                last_remote_hash: self.last_hash.as_deref(),
                resolutions: &picks,
                pull_only: false,
            };
            let out = merge_sync(t, &ctx).await.unwrap();
            if let Some(h) = out.manifest_hash.clone() {
                self.last_hash = Some(h);
            }
            if out.status != SyncOutcomeStatus::Conflicts {
                return;
            }
            picks = out
                .conflicts
                .iter()
                .map(|c| (c.key.clone(), resolve))
                .collect();
        }
        panic!("conflicts were not resolved");
    }

    fn apply(&self, op: Op) {
        match op {
            Op::Edit { item, value, .. } => add_provider(
                &self.db,
                "claude",
                &provider_id(item),
                &provider_name(value),
                "sk-1",
            ),
            Op::Delete { item, .. } => {
                let _ = self.db.delete_provider("claude", &provider_id(item));
            }
            Op::Sync { .. } => {}
        }
    }

    fn names(&self) -> BTreeMap<String, String> {
        crate::services::sync_records::local_records(&self.db)
            .unwrap()
            .into_values()
            .filter(|r| r.kind == "provider")
            .map(|r| (r.key.clone(), r.label()))
            .collect()
    }
}

#[tokio::test]
#[serial]
async fn two_devices_converge_through_one_folder_for_saved_scenarios() {
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    for s in fixtures() {
        let dir = tempfile::tempdir().unwrap();
        let ta = FolderTransport::new(dir.path(), "dev-a");
        let tb = FolderTransport::new(dir.path(), "dev-b");
        let resolve: ConflictSide = s.resolve.into();
        let mut devs = [Dev::new("dev-a"), Dev::new("dev-b")];
        for op in &s.ops {
            let d = match op {
                Op::Edit { dev, .. } | Op::Delete { dev, .. } | Op::Sync { dev } => {
                    *dev as usize % 2
                }
            };
            if matches!(op, Op::Sync { .. }) {
                let t: &dyn SyncTransport = if d == 0 { &ta } else { &tb };
                devs[d].sync(t, resolve).await;
            } else {
                devs[d].apply(*op);
            }
        }
        devs[0].sync(&ta, resolve).await;
        devs[1].sync(&tb, resolve).await;
        devs[0].sync(&ta, resolve).await;
        assert_eq!(devs[0].names(), devs[1].names(), "{}", s.name);
        assert!(conflict_copies(dir.path()).is_empty());
    }
}

// ─── CA-12 ───────────────────────────────────────────────────

fn write_local_config(home: &Path, json: serde_json::Value) {
    let dir = home.join(".cc-switch");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("sync-local.json"), json.to_string()).unwrap();
}

#[tokio::test]
#[serial]
async fn snapshot_mode_config_is_upgraded_and_the_next_sync_merges() {
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    crate::secrets::install_memory_for_tests();
    let folder = home.path().join("Dropbox").join("cc-switch");
    std::fs::create_dir_all(&folder).unwrap();
    write_local_config(
        home.path(),
        serde_json::json!({
            "deviceId": "dev-old",
            "syncMode": "snapshot",
            "backgroundPoll": true,
            "folderSync": { "enabled": true, "path": folder.to_string_lossy() },
        }),
    );

    // Start-up load migrates the preference and keeps everything else.
    let cfg = sync_local::load();
    assert_eq!(cfg.device_id, "dev-old");
    assert!(cfg.legacy_sync_mode.is_none());
    let raw = std::fs::read_to_string(home.path().join(".cc-switch/sync-local.json")).unwrap();
    assert!(!raw.contains("syncMode"), "{raw}");
    assert!(cfg.folder_sync.enabled);

    // The next sync is a record merge: it writes the change log artifact
    // and leaves nothing unsynced.
    let db = std::sync::Arc::new(Database::memory().unwrap());
    add_provider(&db, "claude", "p1", "One", "sk-1");
    let out = crate::services::sync_merge::run_active(&db, &HashMap::new(), "manual", false)
        .await
        .unwrap();
    assert_eq!(out.status, SyncOutcomeStatus::Uploaded);
    assert!(folder.join(REMOTE_MANIFEST).exists());
    assert!(folder.join(REMOTE_CHANGELOG).exists());
    assert_eq!(
        crate::services::sync_records::unsynced_changes(&db, "dev-old").unwrap(),
        0
    );
    assert_eq!(settings().last_error, None);
    assert!(settings().last_sync_at.is_some());

    // The background poll takes the same merge path (nothing new remotely).
    let polled = crate::services::sync_poll::poll_outcome(&db).await.unwrap();
    assert_eq!(polled.status, SyncOutcomeStatus::Unchanged);
}

#[test]
#[serial]
fn folder_settings_validate_and_reset_status_on_a_new_path() {
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    let err = set_settings(true, "relative/path".into(), true).unwrap_err();
    assert_eq!(err.code(), "sync.folder_invalid");
    let path = home.path().join("OneDrive").join("sync");
    let s = set_settings(true, path.to_string_lossy().into(), false).unwrap();
    assert!(s.enabled && !s.auto_sync && path.is_dir());
    update_status(crate::settings::WebDavSyncStatus {
        last_error: Some("boom".into()),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(settings().last_error.as_deref(), Some("boom"));
    let other = home.path().join("iCloud");
    let s = set_settings(true, other.to_string_lossy().into(), true).unwrap();
    assert_eq!(s.last_error, None);
    assert!(configured().is_some());
    set_settings(false, String::new(), true).unwrap();
    assert!(configured().is_none());
}
