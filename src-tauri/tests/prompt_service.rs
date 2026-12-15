//! PromptService live-file ownership (SVC-39).

use std::fs;

use cc_switch_lib::{AppType, Prompt, PromptService};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, TestEnv};

fn prompt(id: &str, content: &str, enabled: bool) -> Prompt {
    Prompt {
        id: id.to_string(),
        name: id.to_uppercase(),
        content: content.to_string(),
        description: None,
        enabled,
        created_at: Some(1_000),
        updated_at: Some(1_000),
    }
}

#[test]
fn enabling_another_prompt_keeps_ui_edit_of_the_enabled_one() {
    let _env = TestEnv::new();
    let home = ensure_test_home();
    fs::create_dir_all(home.join(".claude")).expect("create ~/.claude");
    let state = create_test_state().expect("create test state");

    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "A v1", true))
        .expect("save A");
    PromptService::upsert_prompt(&state, AppType::Claude, "b", prompt("b", "B", false))
        .expect("save B");
    // Edit A in the UI (still enabled), then enable B.
    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "A v2", true))
        .expect("edit A");
    PromptService::enable_prompt(&state, AppType::Claude, "b").expect("enable B");

    let prompts = PromptService::get_prompts(&state, AppType::Claude).expect("list");
    assert_eq!(prompts["a"].content, "A v2", "UI edit survives");
    assert!(!prompts["a"].enabled);
    assert!(prompts["b"].enabled);
    assert_eq!(prompts.values().filter(|p| p.enabled).count(), 1);
}

#[test]
fn toggling_prompts_does_not_accumulate_backups() {
    let _env = TestEnv::new();
    let home = ensure_test_home();
    fs::create_dir_all(home.join(".claude")).expect("create ~/.claude");
    let state = create_test_state().expect("create test state");

    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "A", false))
        .expect("save A");
    PromptService::upsert_prompt(&state, AppType::Claude, "b", prompt("b", "B", false))
        .expect("save B");
    for _ in 0..10 {
        PromptService::enable_prompt(&state, AppType::Claude, "a").expect("enable A");
        PromptService::enable_prompt(&state, AppType::Claude, "b").expect("enable B");
    }

    let prompts = PromptService::get_prompts(&state, AppType::Claude).expect("list");
    let backups = prompts
        .keys()
        .filter(|id| id.starts_with("backup-"))
        .count();
    assert!(backups <= 1, "at most one backup prompt, got {backups}");
}

#[test]
fn external_edit_of_the_live_file_is_still_backfilled() {
    let _env = TestEnv::new();
    let home = ensure_test_home();
    fs::create_dir_all(home.join(".claude")).expect("create ~/.claude");
    let state = create_test_state().expect("create test state");

    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "A", true))
        .expect("save A");
    PromptService::upsert_prompt(&state, AppType::Claude, "b", prompt("b", "B", false))
        .expect("save B");
    fs::write(home.join(".claude").join("CLAUDE.md"), "edited by hand").expect("edit live");
    PromptService::enable_prompt(&state, AppType::Claude, "b").expect("enable B");

    let prompts = PromptService::get_prompts(&state, AppType::Claude).expect("list");
    assert_eq!(prompts["a"].content, "edited by hand");
}

/// CCS-023 (cray 67b225ead): two imports in the same second used to get the
/// same `imported-{seconds}` ID, and the second silently replaced the first.
#[test]
fn importing_twice_in_the_same_second_keeps_both_prompts() {
    let _env = TestEnv::new();
    let home = ensure_test_home();
    let state = create_test_state().expect("create test state");

    let live_path = home.join(".claude").join("CLAUDE.md");
    fs::create_dir_all(live_path.parent().expect("parent")).expect("create claude dir");
    fs::write(&live_path, "first").expect("write live");
    let first = PromptService::import_from_file(&state, AppType::Claude).expect("first import");
    fs::write(&live_path, "second").expect("rewrite live");
    let second = PromptService::import_from_file(&state, AppType::Claude).expect("second import");

    assert_ne!(first, second, "import IDs must not collide");
    let prompts = PromptService::get_prompts(&state, AppType::Claude).expect("prompts");
    assert_eq!(prompts[&first].content, "first");
    assert_eq!(prompts[&second].content, "second");
}

/// Existing second-resolution IDs keep loading and enabling.
#[test]
fn legacy_second_resolution_prompt_ids_still_load_and_enable() {
    let _env = TestEnv::new();
    let home = ensure_test_home();
    fs::create_dir_all(home.join(".claude")).expect("create ~/.claude");
    let state = create_test_state().expect("create test state");

    for id in [
        "imported-1700000000",
        "backup-1700000001",
        "auto-imported-1700000002",
    ] {
        PromptService::upsert_prompt(&state, AppType::Claude, id, prompt(id, id, false))
            .expect("save legacy prompt");
    }
    let prompts = PromptService::get_prompts(&state, AppType::Claude).expect("prompts");
    assert_eq!(prompts.len(), 3);

    PromptService::enable_prompt(&state, AppType::Claude, "imported-1700000000")
        .expect("enable legacy prompt");
    assert_eq!(
        fs::read_to_string(home.join(".claude").join("CLAUDE.md")).expect("read live"),
        "imported-1700000000"
    );
}
