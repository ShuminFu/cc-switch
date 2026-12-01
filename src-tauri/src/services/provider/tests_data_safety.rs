//! Phase 3 data-safety tests for provider rows (FIX-21, FIX-27).

use super::*;
use crate::database::Database;
use crate::store::AppState;
use serde_json::json;
use serial_test::serial;
use std::sync::Arc;

struct Home {
    dir: tempfile::TempDir,
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut saved = Vec::new();
        for key in ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"] {
            saved.push((key, std::env::var_os(key)));
            std::env::set_var(key, dir.path());
        }
        let _ = crate::settings::reload_settings();
        crate::secret_vault::reset_caches_for_tests();
        Self { dir, saved }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        crate::secret_vault::set_thread_test_key(None);
        crate::secret_vault::reset_caches_for_tests();
        for (key, value) in self.saved.drain(..) {
            match value {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
        }
        let _ = crate::settings::reload_settings();
    }
}

fn state() -> AppState {
    AppState::new(Arc::new(Database::memory().expect("memory db")))
}

fn claude(id: &str, key: &str) -> Provider {
    Provider::with_id(
        id.into(),
        id.to_uppercase(),
        json!({"env": {"ANTHROPIC_AUTH_TOKEN": key, "ANTHROPIC_BASE_URL": format!("https://{id}.example")}}),
        None,
    )
}

fn raw_row(db: &Database, id: &str) -> (String, String) {
    let conn = db.conn.lock().expect("conn");
    conn.query_row(
        "SELECT settings_config, meta FROM providers WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .expect("row")
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
        .block_on(f)
}

/// FIX-21: a corrupt row is marked, survives a switch away from it byte for byte,
/// refuses saves and cannot be switched to.
#[test]
#[serial]
fn fix21_corrupt_row_survives_switch_unchanged_and_is_read_only() {
    let home = Home::new();
    let state = state();
    for id in ["a", "b"] {
        state
            .db
            .save_provider("claude", &claude(id, "sk-x"))
            .expect("save");
    }
    block_on(ProviderService::switch(&state, AppType::Claude, "a")).expect("switch a");
    assert!(home
        .dir
        .path()
        .join(".claude")
        .join("settings.json")
        .exists());
    {
        let conn = state.db.conn.lock().expect("conn");
        conn.execute(
            "UPDATE providers SET settings_config = '{\"env\": {broken' WHERE id = 'a'",
            [],
        )
        .expect("corrupt row");
    }
    let before = raw_row(&state.db, "a");

    let providers = state.db.get_all_providers("claude").expect("list");
    let a = &providers["a"];
    assert_eq!(a.load_error(), Some("settings_config"));
    let shown = serde_json::to_value(a).expect("serialize");
    assert_eq!(
        shown["meta"]["loadError"], "settings_config",
        "UI sees the marker"
    );

    // switching away does not backfill into the corrupt row
    block_on(ProviderService::switch(&state, AppType::Claude, "b")).expect("switch b");
    assert_eq!(raw_row(&state.db, "a"), before);

    // a parse-fallback value is never written back
    let err = state.db.save_provider("claude", a).expect_err("read-only");
    assert!(
        matches!(
            err,
            AppError::Localized {
                key: "provider.corruptReadOnly",
                ..
            }
        ),
        "{err:?}"
    );
    assert_eq!(raw_row(&state.db, "a"), before);

    // and never written to live
    let err = block_on(ProviderService::switch(&state, AppType::Claude, "a")).expect_err("corrupt");
    assert!(
        matches!(
            err,
            AppError::Localized {
                key: "provider.corruptReadOnly",
                ..
            }
        ),
        "{err:?}"
    );
    assert_eq!(raw_row(&state.db, "a"), before);
}

/// FIX-21: corrupt meta is marked too (previously it silently became the default).
#[test]
#[serial]
fn fix21_corrupt_meta_is_marked_not_defaulted() {
    let _home = Home::new();
    let state = state();
    state
        .db
        .save_provider("claude", &claude("a", "sk-x"))
        .expect("save");
    {
        let conn = state.db.conn.lock().expect("conn");
        conn.execute("UPDATE providers SET meta = '{nope' WHERE id = 'a'", [])
            .expect("corrupt meta");
    }
    let a = state
        .db
        .get_provider_by_id("a", "claude")
        .expect("get")
        .expect("exists");
    assert_eq!(a.load_error(), Some("meta"));
    assert_eq!(a.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-x");
    assert!(state.db.save_provider("claude", &a).is_err());
    assert_eq!(raw_row(&state.db, "a").1, "{nope");
}

/// FIX-27: deleting a provider removes its vault entries, but not ones another
/// provider still references (references are deterministic per secret).
#[test]
#[serial]
fn fix27_deleting_provider_removes_its_vault_entries() {
    let _home = Home::new();
    crate::secret_vault::set_thread_test_key(Some([21u8; 32]));
    let state = state();
    state
        .db
        .save_provider("claude", &claude("p1", "sk-shared"))
        .expect("p1");
    state
        .db
        .save_provider("claude", &claude("p2", "sk-only-p2"))
        .expect("p2");
    state
        .db
        .save_provider(
            "codex",
            &Provider::with_id(
                "p3".into(),
                "P3".into(),
                json!({"auth": {"OPENAI_API_KEY": "sk-shared"}, "config": ""}),
                None,
            ),
        )
        .expect("p3");
    let ref_of = |id: &str| {
        let refs = crate::secret_vault::references_in(&raw_row(&state.db, id).0);
        assert_eq!(refs.len(), 1, "{refs:?}");
        refs.into_iter().next().expect("ref")
    };
    let shared = ref_of("p1");
    let only_p2 = ref_of("p2");
    assert_eq!(shared, ref_of("p3"));
    assert!(crate::secret_vault::contains_reference(&shared));
    assert!(crate::secret_vault::contains_reference(&only_p2));

    ProviderService::delete(&state, AppType::Claude, "p2").expect("delete p2");
    assert!(
        !crate::secret_vault::contains_reference(&only_p2),
        "forgotten"
    );
    assert!(crate::secret_vault::contains_reference(&shared));

    ProviderService::delete(&state, AppType::Claude, "p1").expect("delete p1");
    assert!(
        crate::secret_vault::contains_reference(&shared),
        "still used by p3"
    );
    state.db.delete_provider("codex", "p3").expect("delete p3");
    assert!(!crate::secret_vault::contains_reference(&shared));
}

/// FIX-27: the startup sweep drops orphans, keeps referenced entries.
#[test]
#[serial]
fn fix27_startup_sweep_removes_orphans_only() {
    let _home = Home::new();
    crate::secret_vault::set_thread_test_key(Some([22u8; 32]));
    let state = state();
    state
        .db
        .save_provider("claude", &claude("keep", "sk-keep"))
        .expect("keep");
    state
        .db
        .save_provider("claude", &claude("gone", "sk-gone"))
        .expect("gone");
    let keep = crate::secret_vault::references_in(&raw_row(&state.db, "keep").0);
    let gone = crate::secret_vault::references_in(&raw_row(&state.db, "gone").0);
    // a row removed behind the app's back (e.g. an older build) leaves an orphan
    {
        let conn = state.db.conn.lock().expect("conn");
        conn.execute("DELETE FROM providers WHERE id = 'gone'", [])
            .expect("delete");
    }
    // sealed this run → protected from the sweep
    assert_eq!(state.db.gc_orphan_secrets().expect("gc"), 0);
    // a fresh process start
    crate::secret_vault::reset_caches_for_tests();
    assert_eq!(state.db.gc_orphan_secrets().expect("gc"), 1);
    for r in &keep {
        assert!(crate::secret_vault::contains_reference(r));
    }
    for r in &gone {
        assert!(!crate::secret_vault::contains_reference(r));
    }
    // the kept provider still resolves
    let p = state
        .db
        .get_provider_by_id("keep", "claude")
        .expect("get")
        .expect("row");
    assert_eq!(p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-keep");
}

/// FIX-27: on a machine without the vault key (restored DB), references stay intact,
/// the provider is marked "key unavailable", a save keeps the reference instead of an
/// empty key, and switching to it is refused.
#[test]
#[serial]
fn fix27_unresolved_references_are_kept_and_marked() {
    let home = Home::new();
    crate::secret_vault::set_thread_test_key(Some([23u8; 32]));
    let state = state();
    state
        .db
        .save_provider("claude", &claude("a", "sk-a"))
        .expect("a");
    state
        .db
        .save_provider("claude", &claude("b", "sk-b"))
        .expect("b");
    block_on(ProviderService::switch(&state, AppType::Claude, "b")).expect("switch b");
    let stored = raw_row(&state.db, "a").0;
    let reference = crate::secret_vault::references_in(&stored)
        .into_iter()
        .next()
        .expect("sealed");

    // "another machine": a different vault key, the vault file is gone
    crate::secret_vault::set_thread_test_key(Some([99u8; 32]));
    std::fs::remove_file(home.dir.path().join(".cc-switch").join("secrets.vault"))
        .expect("remove vault");
    crate::secret_vault::reset_caches_for_tests();

    let mut a = state
        .db
        .get_provider_by_id("a", "claude")
        .expect("get")
        .expect("row");
    assert!(a.key_unavailable());
    assert_eq!(a.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"], reference);
    let shown = serde_json::to_value(&a).expect("serialize");
    assert_eq!(shown["meta"]["keyUnavailable"], true);

    a.name = "renamed".into();
    state
        .db
        .save_provider("claude", &a)
        .expect("save keeps reference");
    let (settings, meta) = raw_row(&state.db, "a");
    assert!(settings.contains(&reference), "{settings}");
    assert!(!settings.contains("\"\""), "no blank key: {settings}");
    assert!(
        !meta.contains("keyUnavailable"),
        "marker is not persisted: {meta}"
    );

    let err = block_on(ProviderService::switch(&state, AppType::Claude, "a")).expect_err("no key");
    assert!(
        matches!(
            err,
            AppError::Localized {
                key: "provider.keyUnavailable",
                ..
            }
        ),
        "{err:?}"
    );
    let live = std::fs::read_to_string(home.dir.path().join(".claude").join("settings.json"))
        .expect("live");
    assert!(live.contains("sk-b"), "live untouched: {live}");
}

fn opencode(id: &str) -> Provider {
    Provider::with_id(
        id.into(),
        format!("Provider {id}"),
        json!({
            "npm": "@ai-sdk/openai-compatible",
            "name": format!("Provider {id}"),
            "options": {"baseURL": "https://api.example.com/v1", "apiKey": "test-key"},
            "models": {"gpt-4o": {"name": "GPT-4o"}}
        }),
        None,
    )
}

/// FIX-25: concurrent switches for an app without proxy takeover (OpenCode)
/// are serialized by the per-app lock.
#[test]
#[serial]
fn fix25_concurrent_switches_for_non_takeover_app_serialize() {
    use super::switch::test_hooks::{DELAY_MS, MAX_IN_FLIGHT};
    use std::sync::atomic::Ordering;
    let _home = Home::new();
    let state = Arc::new(state());
    for id in ["fix25-o1", "fix25-o2", "fix25-o3", "fix25-o4"] {
        state
            .db
            .save_provider("opencode", &opencode(id))
            .expect("save");
    }
    assert!(crate::services::app_registry::get(&AppType::OpenCode)
        .takeover()
        .is_none());
    DELAY_MS.store(50, Ordering::SeqCst);
    MAX_IN_FLIGHT.store(0, Ordering::SeqCst);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .expect("runtime");
    let results = rt.block_on(async {
        let mut handles = Vec::new();
        for id in ["fix25-o1", "fix25-o2", "fix25-o3", "fix25-o4"] {
            let state = state.clone();
            handles.push(tokio::spawn(async move {
                ProviderService::switch(&state, AppType::OpenCode, id).await
            }));
        }
        let mut out = Vec::new();
        for h in handles {
            out.push(h.await.expect("join"));
        }
        out
    });
    DELAY_MS.store(0, Ordering::SeqCst);
    for r in results {
        r.expect("switch");
    }
    assert_eq!(
        MAX_IN_FLIGHT.load(Ordering::SeqCst),
        1,
        "switches overlapped"
    );
}

/// FIX-25: when the live write fails, the backfill, the device setting, the DB
/// current flag and the live file are all rolled back.
#[test]
#[serial]
fn fix25_failing_live_write_leaves_db_settings_and_live_unchanged() {
    use super::switch::test_hooks::FAIL_AFTER_LIVE_WRITE;
    let home = Home::new();
    let state = state();
    state
        .db
        .save_provider("claude", &claude("a", "sk-a"))
        .expect("a");
    state
        .db
        .save_provider("claude", &claude("b", "sk-b"))
        .expect("b");
    block_on(ProviderService::switch(&state, AppType::Claude, "a")).expect("switch a");

    // The user edits live, so the backfill would change provider a's row.
    let live_path = home.dir.path().join(".claude").join("settings.json");
    let mut live: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&live_path).expect("live")).expect("json");
    live["env"]["ANTHROPIC_MODEL"] = json!("edited-in-live");
    crate::config::write_json_file(&live_path, &live).expect("edit live");

    let live_before = std::fs::read(&live_path).expect("live bytes");
    let row_before: serde_json::Value =
        serde_json::from_str(&raw_row(&state.db, "a").0).expect("row json");
    let local_before = crate::settings::get_current_provider(&AppType::Claude);
    let db_before = state.db.get_current_provider("claude").expect("db current");
    assert_eq!(db_before.as_deref(), Some("a"));

    FAIL_AFTER_LIVE_WRITE.with(|f| f.set(true));
    let err = block_on(ProviderService::switch(&state, AppType::Claude, "b"));
    FAIL_AFTER_LIVE_WRITE.with(|f| f.set(false));
    assert!(err.is_err());

    assert_eq!(std::fs::read(&live_path).expect("live"), live_before);
    let row_after: serde_json::Value =
        serde_json::from_str(&raw_row(&state.db, "a").0).expect("row json");
    assert_eq!(row_after, row_before, "backfill rolled back");
    assert_eq!(
        crate::settings::get_current_provider(&AppType::Claude),
        local_before
    );
    assert_eq!(
        state.db.get_current_provider("claude").expect("db"),
        db_before
    );

    // and without the fault the same switch goes through
    block_on(ProviderService::switch(&state, AppType::Claude, "b")).expect("switch b");
    assert_eq!(
        state
            .db
            .get_current_provider("claude")
            .expect("db")
            .as_deref(),
        Some("b")
    );
}

/// FIX-25: with common config enabled, the backfill first syncs the
/// `common_config_<app>` snippet from live; a failed live write restores it.
#[test]
#[serial]
fn fix25_failing_live_write_restores_the_common_config_snippet() {
    use super::switch::test_hooks::FAIL_AFTER_LIVE_WRITE;
    let home = Home::new();
    let state = state();
    let with_common = |id: &str, key: &str| {
        let mut p = claude(id, key);
        p.meta = Some(crate::provider::ProviderMeta {
            common_config_enabled: Some(true),
            ..Default::default()
        });
        p
    };
    state
        .db
        .save_provider("claude", &with_common("a", "sk-a"))
        .expect("a");
    state
        .db
        .save_provider("claude", &with_common("b", "sk-b"))
        .expect("b");
    let snippet = r#"{"includeCoAuthoredBy":false}"#.to_string();
    state
        .db
        .set_config_snippet("claude", Some(snippet.clone()))
        .expect("snippet");
    block_on(ProviderService::switch(&state, AppType::Claude, "a")).expect("switch a");
    let before = state.db.get_config_snippet("claude").expect("snippet");

    // A shareable live edit makes the backfill rewrite the snippet.
    let live_path = home.dir.path().join(".claude").join("settings.json");
    let mut live: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&live_path).expect("live")).expect("json");
    live["alwaysThinkingEnabled"] = json!(true);
    crate::config::write_json_file(&live_path, &live).expect("edit live");

    FAIL_AFTER_LIVE_WRITE.with(|f| f.set(true));
    let err = block_on(ProviderService::switch(&state, AppType::Claude, "b"));
    FAIL_AFTER_LIVE_WRITE.with(|f| f.set(false));
    assert!(err.is_err());
    assert_eq!(
        state.db.get_config_snippet("claude").expect("snippet"),
        before,
        "common config snippet rolled back"
    );

    // Without the fault the same switch syncs the edit into the snippet.
    block_on(ProviderService::switch(&state, AppType::Claude, "b")).expect("switch b");
    let after = state
        .db
        .get_config_snippet("claude")
        .expect("snippet")
        .unwrap_or_default();
    assert!(after.contains("alwaysThinkingEnabled"), "{after}");
}

/// FIX-25: a DB error while checking for takeover aborts the switch instead of
/// being read as "not taken over".
#[test]
#[serial]
fn fix25_db_error_aborts_the_switch() {
    let home = Home::new();
    let state = state();
    state
        .db
        .save_provider("claude", &claude("a", "sk-a"))
        .expect("a");
    state
        .db
        .save_provider("claude", &claude("b", "sk-b"))
        .expect("b");
    block_on(ProviderService::switch(&state, AppType::Claude, "a")).expect("switch a");
    let live_path = home.dir.path().join(".claude").join("settings.json");
    let live_before = std::fs::read(&live_path).expect("live");
    {
        let conn = state.db.conn.lock().expect("conn");
        conn.execute("DROP TABLE proxy_live_backup", [])
            .expect("break the backup table");
    }
    let err = block_on(ProviderService::switch(&state, AppType::Claude, "b"));
    assert!(err.is_err(), "{err:?}");
    assert_eq!(std::fs::read(&live_path).expect("live"), live_before);
    assert_eq!(
        state
            .db
            .get_current_provider("claude")
            .expect("db")
            .as_deref(),
        Some("a")
    );
}

/// FIX-38: deleting a provider drops its health row.
#[test]
#[serial]
fn fix38_delete_drops_provider_health() {
    let _home = Home::new();
    let state = state();
    state
        .db
        .save_provider("claude", &claude("a", "sk-a"))
        .expect("a");
    state
        .db
        .save_provider("claude", &claude("b", "sk-b"))
        .expect("b");
    block_on(async {
        for id in ["a", "b"] {
            crate::commands::run_blocking(|| {
                state
                    .db
                    .update_provider_health(id, "claude", false, Some("boom".into()))
            })
            .expect("health");
        }
    });
    let count = |id: &str| -> i64 {
        let conn = state.db.conn.lock().expect("conn");
        conn.query_row(
            "SELECT COUNT(*) FROM provider_health WHERE provider_id = ?1",
            [id],
            |r| r.get(0),
        )
        .expect("count")
    };
    assert_eq!(count("b"), 1);
    ProviderService::delete(&state, AppType::Claude, "b").expect("delete");
    assert_eq!(count("b"), 0);
    assert_eq!(count("a"), 1, "other providers keep their health");
}

/// FIX-38: reordering touches only sort_index, in one transaction: rows are not
/// rewritten (no re-seal), rows already in place are not touched.
#[test]
#[serial]
fn fix38_sort_order_updates_only_sort_index() {
    let _home = Home::new();
    let state = state();
    for (i, id) in ["a", "b", "c"].iter().enumerate() {
        let mut p = claude(id, "sk-x");
        p.sort_index = Some(i);
        state.db.save_provider("claude", &p).expect("save");
    }
    let rows_before: Vec<_> = ["a", "b", "c"]
        .iter()
        .map(|id| raw_row(&state.db, id))
        .collect();
    let generation = state.db.routing_generation();

    ProviderService::update_sort_order(
        &state,
        AppType::Claude,
        vec![
            ProviderSortUpdate {
                id: "a".into(),
                sort_index: 2,
            },
            ProviderSortUpdate {
                id: "b".into(),
                sort_index: 1,
            },
            ProviderSortUpdate {
                id: "c".into(),
                sort_index: 0,
            },
            ProviderSortUpdate {
                id: "missing".into(),
                sort_index: 9,
            },
        ],
    )
    .expect("sort");

    let order: Vec<String> = state
        .db
        .get_all_providers("claude")
        .expect("list")
        .keys()
        .cloned()
        .collect();
    assert_eq!(order, ["c", "b", "a"]);
    let rows_after: Vec<_> = ["a", "b", "c"]
        .iter()
        .map(|id| raw_row(&state.db, id))
        .collect();
    assert_eq!(rows_after, rows_before, "settings/meta columns untouched");
    assert_eq!(
        state.db.routing_generation() - generation,
        2,
        "only the two rows whose index changed were written"
    );
}
