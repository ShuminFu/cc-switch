//! The switch pipeline from every entry point (CCS-1201, CCS-1016), revert
//! through the pipeline (CCS-1015) and grouped undo (CCS-1304).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;
use serial_test::serial;

use super::post_switch::{observed, PostSwitchEffects, SwitchContext};
use super::ProviderService;
use crate::app_config::AppType;
use crate::database::Database;
use crate::provider::Provider;
use crate::services::switch_history::{self, RevertTarget, SwitchHistory, SwitchSource};
use crate::store::AppState;

/// An isolated home directory for one test.
pub(crate) struct TestHome {
    dir: tempfile::TempDir,
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
}

impl TestHome {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp home");
        let mut saved = Vec::new();
        for key in ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"] {
            saved.push((key, std::env::var_os(key)));
            std::env::set_var(key, dir.path());
        }
        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");
        observed::take();
        Self { dir, saved }
    }

    pub(crate) fn path(&self) -> &Path {
        self.dir.path()
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        for (key, value) in self.saved.drain(..) {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }
}

pub(crate) fn claude(id: &str, url: &str) -> Provider {
    Provider::with_id(
        id.into(),
        id.to_uppercase(),
        json!({ "env": { "ANTHROPIC_BASE_URL": url, "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}") } }),
        None,
    )
}

pub(crate) fn codex(id: &str) -> Provider {
    let mut provider = Provider::with_id(
        id.into(),
        id.to_uppercase(),
        json!({
            "auth": { "OPENAI_API_KEY": format!("sk-{id}") },
            "config": format!("model_provider = \"{id}\"\nmodel = \"m\"\n\n[model_providers.{id}]\nname = \"{id}\"\nbase_url = \"https://{id}.test/v1\"\nwire_api = \"responses\"\n"),
        }),
        None,
    );
    provider.category = Some("custom".into());
    provider
}

pub(crate) fn gemini(id: &str) -> Provider {
    Provider::with_id(
        id.into(),
        id.to_uppercase(),
        json!({ "env": { "GEMINI_API_KEY": format!("key-{id}"), "GOOGLE_GEMINI_BASE_URL": format!("https://{id}.test") } }),
        None,
    )
}

pub(crate) fn state_with_claude(ids: &[&str]) -> AppState {
    let state = AppState::new(Arc::new(Database::memory().expect("db")));
    for id in ids {
        state
            .db
            .save_provider("claude", &claude(id, &format!("https://{id}.test")))
            .unwrap();
    }
    state
}

fn history() -> SwitchHistory {
    SwitchHistory::default_store()
}

fn settings_path() -> PathBuf {
    crate::config::get_claude_settings_path()
}

/// Runs `entry_point`, then checks it left exactly one history entry with
/// `source` and exactly one run of the post-switch hook for it.
fn assert_one_entry(name: &str, source: SwitchSource, entry_point: impl FnOnce()) {
    let before = history().list(None).len();
    observed::take();
    entry_point();
    let entries = history().list(None);
    assert_eq!(entries.len(), before + 1, "{name}: {entries:#?}");
    assert_eq!(entries[0].source, Some(source), "{name}");
    let effects: Vec<PostSwitchEffects> = observed::take();
    assert_eq!(effects.len(), 1, "{name}: {effects:#?}");
    assert_eq!(effects[0].source, source, "{name}");
    assert_eq!(
        effects[0].history_entry.as_deref(),
        Some(entries[0].id.as_str())
    );
    assert_eq!(effects[0].event["appType"], entries[0].app, "{name}");
    assert_eq!(
        effects[0].event["source"],
        serde_json::to_value(source).unwrap(),
        "{name}"
    );
    for key in ["providerId", "proxyEnabled", "autoFailoverEnabled"] {
        assert!(effects[0].event.get(key).is_some(), "{name}: {key}");
    }
    // A pointer change also updates the recent providers.
    let pointer_changed = entries[0].from_id != entries[0].to_id;
    assert_eq!(effects[0].recent_recorded, pointer_changed, "{name}");
}

/// CCS-1016 / CCS-1201: every entry point leaves exactly one entry with the
/// right source and runs the same post-switch hook.
#[test]
#[serial]
fn every_entry_point_records_one_entry_with_its_source() {
    let home = TestHome::new();
    let state = state_with_claude(&["a", "b", "c"]);

    assert_one_entry("manual", SwitchSource::Manual, || {
        crate::commands::switch_provider_test_hook(&state, AppType::Claude, "a").unwrap();
    });
    assert_eq!(
        crate::services::quick_switch::recent(&state.db, &AppType::Claude).unwrap()[0],
        "a"
    );

    assert_one_entry("tray", SwitchSource::Tray, || {
        crate::tray::switch_provider_from_tray(&state, &AppType::Claude, "b", SwitchSource::Tray)
            .unwrap();
    });

    assert_one_entry("cli", SwitchSource::Cli, || {
        let handler = crate::cli::ops::StateHandler {
            state: state.shared_handle(),
            notifier: Arc::new(crate::cli::ops::NoNotifier),
            runner: crate::cli::ops::AsyncRunner::Tauri,
        };
        handler
            .handle(crate::cli::ops::Request::Use {
                app: "claude".into(),
                provider: "c".into(),
            })
            .unwrap();
    });

    assert_one_entry("auto-switch", SwitchSource::AutoSwitch, || {
        let project = home.path().join("work");
        crate::settings::set_project_bindings(vec![crate::settings::ProjectBinding {
            path: project.to_string_lossy().into_owned(),
            app: "claude".into(),
            provider_id: "a".into(),
            mode: crate::settings::ProjectBindingMode::AutoSwitch,
            managed_keys: Vec::new(),
        }])
        .unwrap();
        let session = crate::session_manager::SessionMeta {
            provider_id: "claude".into(),
            session_id: "s1".into(),
            title: None,
            summary: None,
            project_dir: Some(project.join("src").to_string_lossy().into_owned()),
            created_at: Some(2_000),
            last_active_at: None,
            source_path: None,
            resume_command: None,
        };
        let (_, switched) =
            crate::services::project_providers::auto_switch_pass(&state, &[session], 1_000);
        assert_eq!(switched.len(), 1);
        crate::settings::set_project_bindings(Vec::new()).unwrap();
    });

    assert_one_entry("failover", SwitchSource::Failover, || {
        let switched = futures::executor::block_on(
            crate::proxy::failover_switch::FailoverSwitchManager::switch_and_record(
                &state, "claude", "b",
            ),
        )
        .unwrap();
        assert!(switched);
    });
    let failover = history().list(None)[0].clone();
    assert!(failover.files.is_empty(), "hot switch: pointer-only entry");

    // Profile: snapshot "a" as the profile, move away, apply it.
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    let profile = crate::services::profile::ProfileService::create(
        &state,
        "work",
        crate::services::profile::ProfileScope::Claude,
    )
    .unwrap();
    ProviderService::switch(&state, AppType::Claude, "c").unwrap();
    assert_one_entry("profile", SwitchSource::Profile, || {
        crate::services::profile::ProfileService::apply(
            &state,
            &profile.id,
            crate::services::profile::ProfileScope::Claude,
        )
        .unwrap();
    });
    let profile_entry = history().list(None)[0].clone();
    assert!(profile_entry.group_id.is_some());

    assert_one_entry("revert", SwitchSource::Revert, || {
        switch_history::revert(&state, &profile_entry.id, RevertTarget::Before).unwrap();
    });

    assert_one_entry("edit", SwitchSource::Edit, || {
        let mut edited = state.db.get_provider_by_id("c", "claude").unwrap().unwrap();
        edited.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!("sk-rotated");
        ProviderService::update(&state, AppType::Claude, None, edited).unwrap();
    });

    assert_one_entry("sync apply", SwitchSource::SyncApply, || {
        // A download changed the current provider's row.
        let mut synced = state.db.get_provider_by_id("c", "claude").unwrap().unwrap();
        synced.settings_config["env"]["ANTHROPIC_BASE_URL"] = json!("https://synced.test");
        state.db.save_provider("claude", &synced).unwrap();
        ProviderService::sync_current_to_live(&state).unwrap();
    });

    assert_one_entry("import (deep link)", SwitchSource::Import, || {
        let request = crate::deeplink::parse_deeplink_url(
            "ccswitch://v1/import?resource=provider&app=claude&name=Linked&endpoint=https%3A%2F%2Flinked.test&apiKey=sk-linked&enabled=true",
        )
        .unwrap();
        crate::deeplink::import_provider_from_deeplink(&state, request).unwrap();
    });
}

/// CCS-1015: undoing the latest switch, with nothing changed since, gives
/// byte-identical files; a later change makes the revert restore the
/// provider instead, with a warning.
#[test]
#[serial]
fn revert_is_byte_identical_only_when_nothing_changed() {
    let _home = TestHome::new();
    let state = state_with_claude(&["a", "b"]);
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    // A hand-made quirk the provider-level write would not reproduce.
    std::fs::write(settings_path(), b"{\"env\":{\"HAND\":\"x\"}}\r\n").unwrap();
    let hand = std::fs::read(settings_path()).unwrap();
    ProviderService::switch(&state, AppType::Claude, "b").unwrap();
    let to_b = history().list(None)[0].clone();

    let result = switch_history::revert(&state, &to_b.id, RevertTarget::Before).unwrap();
    assert!(result.byte_identical);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    assert_eq!(std::fs::read(settings_path()).unwrap(), hand);
    assert_eq!(
        crate::settings::get_effective_current_provider(&state.db, &AppType::Claude)
            .unwrap()
            .as_deref(),
        Some("a")
    );

    // Something changes after the entry: provider-level restore.
    ProviderService::switch(&state, AppType::Claude, "b").unwrap();
    let to_b = history().list(None)[0].clone();
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    let result = switch_history::revert(&state, &to_b.id, RevertTarget::After).unwrap();
    assert!(!result.byte_identical);
    assert_eq!(
        result.warnings,
        vec!["filesChangedSince:claude".to_string()]
    );
    let live: serde_json::Value =
        serde_json::from_slice(&std::fs::read(settings_path()).unwrap()).unwrap();
    assert_eq!(live["env"]["ANTHROPIC_BASE_URL"], "https://b.test");
}

/// CCS-1015: live edits made since the switch are backfilled into the
/// outgoing provider before the revert overwrites the file.
#[test]
#[serial]
fn revert_backfills_live_edits_into_the_outgoing_provider() {
    let _home = TestHome::new();
    let state = state_with_claude(&["a", "b"]);
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    ProviderService::switch(&state, AppType::Claude, "b").unwrap();
    let to_b = history().list(None)[0].clone();
    // The user edits b's token in the live file.
    let mut live: serde_json::Value =
        serde_json::from_slice(&std::fs::read(settings_path()).unwrap()).unwrap();
    live["env"]["ANTHROPIC_AUTH_TOKEN"] = json!("sk-edited");
    std::fs::write(settings_path(), serde_json::to_vec_pretty(&live).unwrap()).unwrap();

    switch_history::revert(&state, &to_b.id, RevertTarget::Before).unwrap();
    let b = state.db.get_provider_by_id("b", "claude").unwrap().unwrap();
    assert_eq!(
        b.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
        "sk-edited"
    );
}

/// CCS-1015: a Codex revert keeps an MCP server enabled after the entry in
/// config.toml.
#[test]
#[serial]
fn codex_revert_keeps_mcp_servers_enabled_since() {
    let _home = TestHome::new();
    let state = AppState::new(Arc::new(Database::memory().unwrap()));
    for id in ["x", "y"] {
        state.db.save_provider("codex", &codex(id)).unwrap();
    }
    ProviderService::switch(&state, AppType::Codex, "x").unwrap();
    ProviderService::switch(&state, AppType::Codex, "y").unwrap();
    let to_y = history().list(Some("codex"))[0].clone();

    let server: crate::app_config::McpServer = serde_json::from_value(json!({
        "id": "later",
        "name": "later",
        "server": { "type": "stdio", "command": "later-mcp" },
        "apps": { "claude": false, "codex": true, "gemini": false, "opencode": false },
    }))
    .unwrap();
    crate::services::McpService::upsert_server(&state, server).unwrap();
    let config = crate::codex_config::get_codex_config_path();
    assert!(std::fs::read_to_string(&config).unwrap().contains("later"));

    let result = switch_history::revert(&state, &to_y.id, RevertTarget::Before).unwrap();
    assert!(
        !result.byte_identical,
        "config.toml changed since the entry"
    );
    let text = std::fs::read_to_string(&config).unwrap();
    assert!(text.contains("later-mcp"), "{text}");
    assert!(text.contains("x.test"), "{text}");
}

/// CCS-1304: a three-app operation is undone in one action with
/// byte-identical files.
#[test]
#[serial]
fn group_revert_undoes_three_apps_byte_identically() {
    let _home = TestHome::new();
    let state = state_with_claude(&["a", "b"]);
    for id in ["x", "y"] {
        state.db.save_provider("codex", &codex(id)).unwrap();
        state.db.save_provider("gemini", &gemini(id)).unwrap();
    }
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    ProviderService::switch(&state, AppType::Codex, "x").unwrap();
    ProviderService::switch(&state, AppType::Gemini, "x").unwrap();
    let paths: Vec<PathBuf> = [AppType::Claude, AppType::Codex, AppType::Gemini]
        .iter()
        .flat_map(switch_history::tracked_paths)
        .collect();
    let read_all = || {
        paths
            .iter()
            .map(|p| std::fs::read(p).ok())
            .collect::<Vec<_>>()
    };
    let before = read_all();

    let group = super::post_switch::new_group_id();
    let ctx = SwitchContext::grouped(SwitchSource::Profile, &group);
    ProviderService::switch_with(&state, AppType::Claude, "b", &ctx).unwrap();
    ProviderService::switch_with(&state, AppType::Codex, "y", &ctx).unwrap();
    ProviderService::switch_with(&state, AppType::Gemini, "y", &ctx).unwrap();
    assert_ne!(read_all(), before);
    assert_eq!(history().group(&group).len(), 3);

    let result = switch_history::revert_group(&state, &group, RevertTarget::Before).unwrap();
    assert!(result.byte_identical, "{:?}", result.warnings);
    assert_eq!(result.entries.len(), 3);
    assert_eq!(read_all(), before);
    for (app, id) in [
        (AppType::Claude, "a"),
        (AppType::Codex, "x"),
        (AppType::Gemini, "x"),
    ] {
        assert_eq!(
            crate::settings::get_effective_current_provider(&state.db, &app)
                .unwrap()
                .as_deref(),
            Some(id)
        );
    }
    // The undo is one group itself.
    let undo_group = result.entries[0].group_id.clone().unwrap();
    assert!(result
        .entries
        .iter()
        .all(|e| e.group_id.as_deref() == Some(undo_group.as_str())));
}

/// CCS-1304: applying a profile to every app group records one group.
#[test]
#[serial]
fn profile_apply_to_all_apps_is_one_group() {
    let _home = TestHome::new();
    let state = state_with_claude(&["a", "b"]);
    for id in ["x", "y"] {
        state.db.save_provider("codex", &codex(id)).unwrap();
    }
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    ProviderService::switch(&state, AppType::Codex, "x").unwrap();
    let profile = crate::services::profile::ProfileService::create(
        &state,
        "p",
        crate::services::profile::ProfileScope::Claude,
    )
    .unwrap();
    crate::services::profile::ProfileService::update(
        &state,
        &profile.id,
        None,
        true,
        Some(crate::services::profile::ProfileScope::Codex),
    )
    .unwrap();
    ProviderService::switch(&state, AppType::Claude, "b").unwrap();
    ProviderService::switch(&state, AppType::Codex, "y").unwrap();
    crate::services::profile::ProfileService::apply_to_all(&state, &profile.id).unwrap();
    let latest = history().list(None);
    let group = latest[0].group_id.clone().expect("grouped");
    assert_eq!(history().group(&group).len(), 2);
}

/// CCS-1020: editing a provider rewrites its project-local bindings;
/// deleting it removes them with the keys they wrote.
#[test]
#[serial]
fn project_bindings_follow_provider_edits_and_deletes() {
    let home = TestHome::new();
    let state = state_with_claude(&["a", "b"]);
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    let project = home.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    crate::services::project_providers::bind(
        &state,
        &project.to_string_lossy(),
        AppType::Claude,
        "b",
        crate::settings::ProjectBindingMode::ProjectLocal,
        false,
    )
    .unwrap();
    let local = project.join(".claude").join("settings.local.json");
    let read_env = || -> serde_json::Value {
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&local).unwrap()).unwrap()["env"]
            .clone()
    };
    assert_eq!(read_env()["ANTHROPIC_AUTH_TOKEN"], "sk-b");

    let mut b = state.db.get_provider_by_id("b", "claude").unwrap().unwrap();
    b.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!("sk-rotated");
    ProviderService::update(&state, AppType::Claude, None, b).unwrap();
    assert_eq!(read_env()["ANTHROPIC_AUTH_TOKEN"], "sk-rotated");

    ProviderService::delete(&state, AppType::Claude, "b").unwrap();
    assert!(crate::services::project_providers::list().is_empty());
    assert!(read_env().get("ANTHROPIC_AUTH_TOKEN").is_none());
}

/// CCS-1201: the hook is the only place that emits `provider-switched`.
#[test]
fn provider_switched_is_emitted_only_by_the_hook() {
    fn visit(dir: &Path, hits: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                visit(&path, hits);
            } else if path.extension().is_some_and(|e| e == "rs")
                && std::fs::read_to_string(&path)
                    .unwrap()
                    .contains(concat!("\"provider", "-switched\""))
            {
                hits.push(path);
            }
        }
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut hits = Vec::new();
    visit(&src, &mut hits);
    assert_eq!(
        hits,
        vec![src.join("services").join("provider").join("post_switch.rs")]
    );
}

/// CCS-1016: an OMO switch (which returns early) is recorded too.
#[test]
#[serial]
fn omo_switch_is_recorded() {
    let _home = TestHome::new();
    let state = AppState::new(Arc::new(Database::memory().unwrap()));
    let mut omo = Provider::with_id(
        "omo1".into(),
        "OMO".into(),
        json!({ "agents": { "build": { "model": "m" } } }),
        None,
    );
    omo.category = Some("omo".into());
    state.db.save_provider("opencode", &omo).unwrap();
    ProviderService::switch(&state, AppType::OpenCode, "omo1").unwrap();
    let entry = history().list(Some("opencode"))[0].clone();
    assert_eq!(entry.to_id.as_deref(), Some("omo1"));
    assert!(
        entry.files.iter().any(|f| f.path.contains("oh-my-")),
        "{entry:#?}"
    );
}
