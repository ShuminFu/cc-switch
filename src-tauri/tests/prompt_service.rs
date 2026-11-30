//! QA-06: PromptService integration tests (DB + live prompt file).
// Test fixtures write scratch files directly; the std::fs::write ban (clippy.toml) is for shipped code.
#![allow(clippy::disallowed_methods)]

use std::fs;

use cc_switch_lib::{AppType, Prompt, PromptService};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

fn prompt(id: &str, content: &str, enabled: bool) -> Prompt {
    Prompt {
        id: id.to_string(),
        name: id.to_string(),
        content: content.to_string(),
        description: None,
        enabled,
        created_at: Some(1),
        updated_at: Some(1),
    }
}

#[test]
fn enabled_prompt_is_written_to_live_file_and_disabling_all_clears_it() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    reset_test_fs();
    let home = ensure_test_home();
    let state = create_test_state().expect("state");
    let live = home.join(".claude").join("CLAUDE.md");

    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "# Hello", true))
        .expect("upsert enabled");
    assert_eq!(fs::read_to_string(&live).expect("live written"), "# Hello");

    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "# Hello", false))
        .expect("disable");
    assert_eq!(fs::read_to_string(&live).expect("live exists"), "");

    let prompts = PromptService::get_prompts(&state, AppType::Claude).expect("list");
    assert_eq!(prompts.len(), 1);
}

#[test]
fn enable_prompt_backfills_live_edits_into_the_previously_enabled_prompt() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    reset_test_fs();
    let home = ensure_test_home();
    let state = create_test_state().expect("state");
    let live = home.join(".claude").join("CLAUDE.md");

    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "A", true)).unwrap();
    PromptService::upsert_prompt(&state, AppType::Claude, "b", prompt("b", "B", false)).unwrap();
    // The user edits the live file by hand
    fs::write(&live, "A edited").unwrap();

    PromptService::enable_prompt(&state, AppType::Claude, "b").expect("enable b");
    assert_eq!(fs::read_to_string(&live).unwrap(), "B");
    let prompts = PromptService::get_prompts(&state, AppType::Claude).unwrap();
    assert_eq!(
        prompts["a"].content, "A edited",
        "live edits are backfilled"
    );
    assert!(prompts["b"].enabled);
    assert!(!prompts["a"].enabled);
}

#[test]
fn delete_prompt_removes_it() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    reset_test_fs();
    ensure_test_home();
    let state = create_test_state().expect("state");
    PromptService::upsert_prompt(&state, AppType::Claude, "x", prompt("x", "X", false)).unwrap();
    PromptService::delete_prompt(&state, AppType::Claude, "x").expect("delete");
    assert!(PromptService::get_prompts(&state, AppType::Claude)
        .unwrap()
        .is_empty());
}
