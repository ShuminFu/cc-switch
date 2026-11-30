//! PL-14: prompt version history.

use std::path::Path;
use std::sync::Arc;

use serial_test::serial;

use super::*;
use crate::database::Database;

fn with_test_home<T>(test: impl FnOnce(&AppState, &Path) -> T) -> T {
    let temp = tempfile::tempdir().expect("tempdir");
    let old_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
    let old_home = std::env::var_os("HOME");
    std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());
    std::env::set_var("HOME", temp.path());
    let state = AppState::new(Arc::new(Database::memory().expect("in-memory database")));
    let result = test(&state, temp.path());
    match old_test_home {
        Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    }
    match old_home {
        Some(value) => std::env::set_var("HOME", value),
        None => std::env::remove_var("HOME"),
    }
    result
}

fn prompt(id: &str, content: &str, enabled: bool) -> Prompt {
    Prompt {
        id: id.into(),
        name: format!("{id} name"),
        content: content.into(),
        description: None,
        enabled,
        created_at: Some(1),
        updated_at: Some(1),
    }
}

#[test]
#[serial]
fn edits_are_recorded_and_identical_saves_collapse() {
    with_test_home(|state, _| {
        for content in ["v1", "v2", "v2", "v3"] {
            PromptService::upsert_prompt(state, AppType::Claude, "p", prompt("p", content, false))
                .unwrap();
        }
        let versions = PromptService::list_versions(state, AppType::Claude, "p").unwrap();
        let contents: Vec<_> = versions.iter().map(|v| v.content.as_str()).collect();
        assert_eq!(contents, ["v3", "v2", "v1"], "newest first, no duplicate");
        assert!(PromptService::list_versions(state, AppType::Codex, "p")
            .unwrap()
            .is_empty());
    });
}

#[test]
#[serial]
fn history_is_capped_per_prompt() {
    with_test_home(|state, _| {
        let cap = crate::database::dao::prompt_versions::MAX_VERSIONS_PER_PROMPT;
        for i in 0..cap + 5 {
            PromptService::upsert_prompt(
                state,
                AppType::Claude,
                "p",
                prompt("p", &format!("v{i}"), false),
            )
            .unwrap();
        }
        let versions = PromptService::list_versions(state, AppType::Claude, "p").unwrap();
        assert_eq!(versions.len() as i64, cap);
        assert_eq!(versions[0].content, format!("v{}", cap + 4));
    });
}

#[test]
#[serial]
fn restoring_the_active_prompt_rewrites_the_live_file_atomically() {
    with_test_home(|state, _| {
        PromptService::upsert_prompt(state, AppType::Claude, "p", prompt("p", "old", true))
            .unwrap();
        PromptService::upsert_prompt(state, AppType::Claude, "p", prompt("p", "new", true))
            .unwrap();
        let live = prompt_file_path(&AppType::Claude).unwrap();
        assert_eq!(std::fs::read_to_string(&live).unwrap(), "new");
        let old = PromptService::list_versions(state, AppType::Claude, "p")
            .unwrap()
            .into_iter()
            .find(|v| v.content == "old")
            .unwrap();

        // The live write goes through `atomic_write` (the only writer the
        // capture sees): exactly one whole-file write of the restored text.
        let (dry, writes) = crate::config::capture_writes(|| {
            PromptService::restore_version(state, AppType::Claude, "p", old.id)
        });
        dry.unwrap();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].path, live);
        assert_eq!(writes[0].after.as_deref(), Some(&b"old"[..]));

        let restored = PromptService::restore_version(state, AppType::Claude, "p", old.id).unwrap();
        assert_eq!(restored.content, "old");
        assert_eq!(std::fs::read_to_string(&live).unwrap(), "old");
        let leftovers: Vec<_> = std::fs::read_dir(live.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "no temp files left behind");
        let db_prompt = state.db.get_prompts("claude").unwrap()["p"].clone();
        assert_eq!(db_prompt.content, "old");
        assert_eq!(
            PromptService::list_versions(state, AppType::Claude, "p").unwrap()[0].source,
            "restore"
        );
    });
}

#[test]
#[serial]
fn restoring_an_inactive_prompt_leaves_the_live_file_alone() {
    with_test_home(|state, _| {
        PromptService::upsert_prompt(state, AppType::Claude, "a", prompt("a", "active", true))
            .unwrap();
        PromptService::upsert_prompt(state, AppType::Claude, "b", prompt("b", "b1", false))
            .unwrap();
        PromptService::upsert_prompt(state, AppType::Claude, "b", prompt("b", "b2", false))
            .unwrap();
        let b1 = PromptService::list_versions(state, AppType::Claude, "b").unwrap()[1].clone();
        PromptService::restore_version(state, AppType::Claude, "b", b1.id).unwrap();
        let live = prompt_file_path(&AppType::Claude).unwrap();
        assert_eq!(std::fs::read_to_string(live).unwrap(), "active");
        assert_eq!(state.db.get_prompts("claude").unwrap()["b"].content, "b1");
    });
}

#[test]
#[serial]
fn restoring_a_version_of_another_prompt_is_rejected() {
    with_test_home(|state, _| {
        PromptService::upsert_prompt(state, AppType::Claude, "a", prompt("a", "x", false)).unwrap();
        PromptService::upsert_prompt(state, AppType::Claude, "b", prompt("b", "y", false)).unwrap();
        let a = PromptService::list_versions(state, AppType::Claude, "a").unwrap()[0].clone();
        let err = PromptService::restore_version(state, AppType::Claude, "b", a.id).unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)));
        assert_eq!(state.db.get_prompts("claude").unwrap()["b"].content, "y");
    });
}
