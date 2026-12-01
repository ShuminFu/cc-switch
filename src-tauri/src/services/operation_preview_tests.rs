//! CCS-1303: dry run for every writer.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serial_test::serial;

use super::*;
use crate::database::row_diff::RowChangeKind;
use crate::provider::Provider;
use crate::services::provider::pipeline_tests::{codex, TestHome};
use crate::services::switch_history::SwitchHistory;

/// A realistic key: long enough for the secret-field masking.
fn key(id: &str) -> String {
    format!("sk-test-{id}-0123456789abcdef")
}

fn state_with_claude(ids: &[&str]) -> AppState {
    let state = AppState::new(std::sync::Arc::new(
        crate::database::Database::memory().unwrap(),
    ));
    for id in ids {
        let provider = Provider::with_id(
            (*id).into(),
            id.to_uppercase(),
            serde_json::json!({ "env": {
                "ANTHROPIC_BASE_URL": format!("https://{id}.test"),
                "ANTHROPIC_AUTH_TOKEN": key(id),
            } }),
            None,
        );
        state.db.save_provider("claude", &provider).unwrap();
    }
    state
}

fn codex_with_key(id: &str) -> Provider {
    let mut provider = codex(id);
    provider.settings_config["auth"]["OPENAI_API_KEY"] = serde_json::json!(key(id));
    provider
}

/// Every file under `dir` with its bytes.
fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                out.insert(path, bytes);
            }
        }
    }
    out
}

/// Files that differ between two trees, outside cc-switch's own directory.
fn changed(
    before: &BTreeMap<PathBuf, Vec<u8>>,
    after: &BTreeMap<PathBuf, Vec<u8>>,
) -> Vec<PathBuf> {
    let own = crate::config::get_app_config_dir();
    let mut paths: Vec<PathBuf> = before
        .keys()
        .chain(after.keys())
        .filter(|p| !p.starts_with(&own))
        .filter(|p| before.get(*p) != after.get(*p))
        .cloned()
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

/// A profile that puts Claude on `a` and Codex on `x`, applied while the
/// apps are on `b` / `y`.
fn profile_fixture(state: &AppState) -> String {
    for id in ["x", "y"] {
        state
            .db
            .save_provider("codex", &codex_with_key(id))
            .unwrap();
    }
    ProviderService::switch(state, AppType::Claude, "a").unwrap();
    ProviderService::switch(state, AppType::Codex, "x").unwrap();
    let profile = ProfileService::create(state, "p", ProfileScope::Claude).unwrap();
    ProfileService::update(state, &profile.id, None, true, Some(ProfileScope::Codex)).unwrap();
    ProviderService::switch(state, AppType::Claude, "b").unwrap();
    ProviderService::switch(state, AppType::Codex, "y").unwrap();
    profile.id
}

/// AC: a profile-apply preview lists every file it would write and writes
/// nothing.
#[test]
#[serial]
fn profile_apply_preview_lists_every_file_and_writes_nothing() {
    let home = TestHome::new();
    let state = state_with_claude(&["a", "b"]);
    let profile_id = profile_fixture(&state);

    let files_before = tree(home.path());
    let rows_before = state.db.row_fingerprints().unwrap();
    let history_before = SwitchHistory::default_store().list(None).len();
    let settings_before = crate::settings::get_settings();

    let op = PreviewOp::ProfileApply(ProfileApplyOp {
        profile_id: profile_id.clone(),
        scope: None,
    });
    let result = preview(&state, &op, false).unwrap();

    // Nothing was written: files, database, history, device settings.
    assert_eq!(tree(home.path()), files_before, "the preview wrote files");
    assert_eq!(state.db.row_fingerprints().unwrap(), rows_before);
    assert_eq!(
        SwitchHistory::default_store().list(None).len(),
        history_before
    );
    assert_eq!(
        crate::settings::get_current_provider(&AppType::Claude),
        settings_before.current_provider_claude
    );
    assert_eq!(
        crate::settings::get_current_provider(&AppType::Codex),
        settings_before.current_provider_codex
    );

    // The current-provider rows change in the database.
    assert!(
        result
            .rows
            .iter()
            .any(|r| r.table == "providers" && r.change == RowChangeKind::Changed),
        "{:?}",
        result.rows
    );
    // Secrets are masked.
    for file in &result.files {
        let text = file.after.clone().unwrap_or_default() + &file.diff;
        assert!(!text.contains(&key("a")), "{}: {text}", file.path);
        assert!(!text.contains(&key("x")), "{}: {text}", file.path);
    }

    // Applying for real writes exactly the files the preview listed.
    ProfileService::apply_to_all(&state, &profile_id).unwrap();
    let really_changed = changed(&files_before, &tree(home.path()));
    let mut listed: Vec<PathBuf> = result
        .files
        .iter()
        .filter(|f| f.changed)
        .map(|f| PathBuf::from(&f.path))
        .collect();
    listed.sort();
    listed.dedup();
    assert!(!listed.is_empty());
    assert_eq!(listed, really_changed);
    assert!(listed.contains(&crate::config::get_claude_settings_path()));
}

/// `reveal` shows the real values.
#[test]
#[serial]
fn reveal_shows_the_values() {
    let _home = TestHome::new();
    let state = state_with_claude(&["a", "b"]);
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    let op = PreviewOp::Switch(SwitchOp {
        app: AppType::Claude,
        provider_id: "b".into(),
    });
    let masked = preview(&state, &op, false).unwrap();
    let revealed = preview(&state, &op, true).unwrap();
    let after = |p: &OperationPreview| {
        p.files
            .iter()
            .filter_map(|f| f.after.clone())
            .collect::<String>()
    };
    assert!(!after(&masked).contains(&key("b")));
    assert!(after(&revealed).contains(&key("b")));
    assert_eq!(
        ProviderService::current(&state, AppType::Claude).unwrap(),
        "a"
    );
}

/// A project binding preview lists the project file, creates nothing and
/// leaves the bindings alone.
#[test]
#[serial]
fn project_bind_preview_writes_nothing() {
    let home = TestHome::new();
    let state = state_with_claude(&["a"]);
    let project = home.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let op = PreviewOp::ProjectBind(ProjectBindOp {
        path: project.to_string_lossy().into_owned(),
        app: AppType::Claude,
        provider_id: "a".into(),
        mode: ProjectBindingMode::ProjectLocal,
        exclude_from_git: None,
    });
    let result = preview(&state, &op, false).unwrap();
    let file = project.join(".claude").join("settings.local.json");
    assert_eq!(result.files.len(), 1, "{:?}", result.files);
    assert_eq!(PathBuf::from(&result.files[0].path), file);
    assert!(!project.join(".claude").exists());
    assert!(crate::services::project_providers::list().is_empty());
}
