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

// ---------- CCS-065: backfill external edits before overwrite or clear ----------

fn live_path(app: &AppType) -> std::path::PathBuf {
    let home = ensure_test_home();
    match app {
        AppType::Claude => home.join(".claude").join("CLAUDE.md"),
        AppType::Codex => home.join(".codex").join("AGENTS.md"),
        AppType::Gemini => home.join(".gemini").join("GEMINI.md"),
        other => panic!("no live path for {}", other.as_str()),
    }
}

fn backups(state: &cc_switch_lib::AppState, app: &AppType) -> Vec<Prompt> {
    PromptService::get_prompts(state, app.clone())
        .expect("list")
        .into_values()
        .filter(|p| p.id.starts_with("backup-"))
        .collect()
}

/// Enable P, edit the live file by hand, then switch P off (the toggle sends
/// the cached prompt unchanged with enabled:false).
#[test]
fn toggling_off_after_an_external_edit_keeps_the_edit_in_the_prompt() {
    for app in [AppType::Claude, AppType::Codex, AppType::Gemini] {
        let _env = TestEnv::new();
        let path = live_path(&app);
        fs::create_dir_all(path.parent().expect("parent")).expect("create app dir");
        let state = create_test_state().expect("create test state");

        PromptService::upsert_prompt(&state, app.clone(), "p", prompt("p", "P", true))
            .expect("enable P");
        fs::write(&path, "P\nuser memo").expect("external edit");
        PromptService::upsert_prompt(&state, app.clone(), "p", prompt("p", "P", false))
            .expect("toggle P off");

        let prompts = PromptService::get_prompts(&state, app.clone()).expect("list");
        assert_eq!(
            prompts["p"].content,
            "P\nuser memo",
            "{}: the edit is backfilled into P",
            app.as_str()
        );
        assert!(!prompts["p"].enabled);
        assert!(
            backups(&state, &app).is_empty(),
            "{}: no backup",
            app.as_str()
        );
        assert_eq!(fs::read_to_string(&path).expect("read live"), "");
    }
}

/// Edit the content in the UI and switch it off in the same save: the UI
/// edit wins for P, the external edit is kept as a backup prompt.
#[test]
fn edit_and_disable_in_one_save_keeps_the_external_edit_as_a_backup() {
    let _env = TestEnv::new();
    let path = live_path(&AppType::Claude);
    fs::create_dir_all(path.parent().expect("parent")).expect("create ~/.claude");
    let state = create_test_state().expect("create test state");

    PromptService::upsert_prompt(&state, AppType::Claude, "p", prompt("p", "P", true))
        .expect("enable P");
    fs::write(&path, "P\n# remembered by Claude").expect("external edit");
    PromptService::upsert_prompt(&state, AppType::Claude, "p", prompt("p", "P v2", false))
        .expect("edit + disable");

    let prompts = PromptService::get_prompts(&state, AppType::Claude).expect("list");
    assert_eq!(prompts["p"].content, "P v2", "the UI edit is saved");
    let backups = backups(&state, &AppType::Claude);
    assert_eq!(backups.len(), 1, "one backup prompt");
    assert_eq!(backups[0].content, "P\n# remembered by Claude");
    assert!(!backups[0].enabled);
    assert_eq!(fs::read_to_string(&path).expect("read live"), "");
}

/// Editing the enabled prompt rewrites the live file; an external edit made
/// since the last write is kept as a backup first.
#[test]
fn editing_the_enabled_prompt_keeps_an_external_edit_as_a_backup() {
    let _env = TestEnv::new();
    let path = live_path(&AppType::Codex);
    fs::create_dir_all(path.parent().expect("parent")).expect("create ~/.codex");
    let state = create_test_state().expect("create test state");

    PromptService::upsert_prompt(&state, AppType::Codex, "p", prompt("p", "P", true))
        .expect("enable P");
    fs::write(&path, "hand edit").expect("external edit");
    PromptService::upsert_prompt(&state, AppType::Codex, "p", prompt("p", "P v2", true))
        .expect("edit P");

    assert_eq!(fs::read_to_string(&path).expect("read live"), "P v2");
    let backups = backups(&state, &AppType::Codex);
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].content, "hand edit");
}

#[test]
fn toggling_off_without_an_external_edit_backfills_nothing() {
    let _env = TestEnv::new();
    let path = live_path(&AppType::Claude);
    fs::create_dir_all(path.parent().expect("parent")).expect("create ~/.claude");
    let state = create_test_state().expect("create test state");

    PromptService::upsert_prompt(&state, AppType::Claude, "p", prompt("p", "P", true))
        .expect("enable P");
    PromptService::upsert_prompt(&state, AppType::Claude, "p", prompt("p", "P", false))
        .expect("toggle P off");

    let prompts = PromptService::get_prompts(&state, AppType::Claude).expect("list");
    assert_eq!(prompts.len(), 1, "no backup prompt");
    assert_eq!(prompts["p"].content, "P");
    assert_eq!(prompts["p"].updated_at, Some(1_000), "P is not rewritten");
}

#[test]
fn toggling_off_with_a_missing_live_file_succeeds_without_backfill() {
    let _env = TestEnv::new();
    let path = live_path(&AppType::Gemini);
    fs::create_dir_all(path.parent().expect("parent")).expect("create ~/.gemini");
    let state = create_test_state().expect("create test state");

    PromptService::upsert_prompt(&state, AppType::Gemini, "p", prompt("p", "P", true))
        .expect("enable P");
    fs::remove_file(&path).expect("user deletes GEMINI.md");
    PromptService::upsert_prompt(&state, AppType::Gemini, "p", prompt("p", "P", false))
        .expect("toggle P off");

    let prompts = PromptService::get_prompts(&state, AppType::Gemini).expect("list");
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts["p"].content, "P");
    assert!(!path.exists(), "a missing file is not recreated");
}

#[test]
fn saving_a_new_disabled_prompt_leaves_an_unowned_live_file_byte_identical() {
    let _env = TestEnv::new();
    let path = live_path(&AppType::Claude);
    fs::create_dir_all(path.parent().expect("parent")).expect("create ~/.claude");
    fs::write(&path, "user memo").expect("seed live");
    let state = create_test_state().expect("create test state");

    PromptService::upsert_prompt(&state, AppType::Claude, "new", prompt("new", "N", false))
        .expect("save disabled prompt");

    assert_eq!(fs::read(&path).expect("read live"), b"user memo");
    let prompts = PromptService::get_prompts(&state, AppType::Claude).expect("list");
    assert_eq!(prompts.len(), 1, "no backup prompt for an untouched file");
}
