//! PromptService 与 live 提示词文件（~/.claude/CLAUDE.md）交互的集成测试
//!
//! support.rs 已把 HOME 指向临时目录，读写 CLAUDE.md 是安全的。

use std::fs;
use std::path::PathBuf;

use cc_switch_lib::{AppState, AppType, Prompt, PromptService};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

fn live_path() -> PathBuf {
    ensure_test_home().join(".claude").join("CLAUDE.md")
}

fn write_live(content: &str) {
    let path = live_path();
    fs::create_dir_all(path.parent().expect("live parent dir")).expect("create .claude dir");
    fs::write(&path, content).expect("write CLAUDE.md");
}

fn read_live() -> String {
    fs::read_to_string(live_path()).expect("read CLAUDE.md")
}

fn prompt(id: &str, content: &str, enabled: bool) -> Prompt {
    Prompt {
        id: id.to_string(),
        name: id.to_uppercase(),
        content: content.to_string(),
        description: None,
        enabled,
        created_at: Some(1),
        updated_at: Some(1),
    }
}

fn get(state: &AppState, id: &str) -> Prompt {
    state
        .db
        .get_prompts(AppType::Claude.as_str())
        .expect("get prompts")
        .get(id)
        .cloned()
        .unwrap_or_else(|| panic!("prompt {id} exists"))
}

fn backups(state: &AppState) -> Vec<Prompt> {
    state
        .db
        .get_prompts(AppType::Claude.as_str())
        .expect("get prompts")
        .into_values()
        .filter(|p| p.id.starts_with("backup-"))
        .collect()
}

fn enabled_ids(state: &AppState) -> Vec<String> {
    state
        .db
        .get_prompts(AppType::Claude.as_str())
        .expect("get prompts")
        .into_values()
        .filter(|p| p.enabled)
        .map(|p| p.id)
        .collect()
}

/// 种子：A 已启用，live 文件内容为 `live`
fn seed_enabled(state: &AppState, content: &str, live: &str) {
    state
        .db
        .save_prompt(AppType::Claude.as_str(), &prompt("a", content, true))
        .expect("save prompt a");
    write_live(live);
}

#[test]
fn saving_disabled_prompt_never_touches_unmanaged_live_file() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let state = create_test_state().expect("create test state");
    write_live("mine\n");

    PromptService::upsert_prompt(&state, AppType::Claude, "x", prompt("x", "new", false))
        .expect("create disabled prompt");
    assert_eq!(read_live(), "mine\n", "create must not clear the live file");

    PromptService::upsert_prompt(&state, AppType::Claude, "x", prompt("x", "edited", false))
        .expect("edit disabled prompt");
    assert_eq!(read_live(), "mine\n", "edit must not clear the live file");
    assert_eq!(get(&state, "x").content, "edited");
    assert!(backups(&state).is_empty());
}

#[test]
fn import_from_file_keeps_live_file_content() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let state = create_test_state().expect("create test state");
    write_live("imported body\n");

    let id = PromptService::import_from_file(&state, AppType::Claude).expect("import from file");

    assert_eq!(read_live(), "imported body\n");
    let imported = get(&state, &id);
    assert_eq!(imported.content, "imported body\n");
    assert!(!imported.enabled);
}

#[test]
fn deeplink_style_import_then_enable_backs_up_unmanaged_live_file() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let state = create_test_state().expect("create test state");
    write_live("mine\n");

    // deeplink/prompt.rs：先以禁用状态 upsert，再 enable_prompt
    PromptService::upsert_prompt(
        &state,
        AppType::Claude,
        "x",
        prompt("x", "from link", false),
    )
    .expect("upsert deeplink prompt");
    PromptService::enable_prompt(&state, AppType::Claude, "x").expect("enable deeplink prompt");

    let backups = backups(&state);
    assert_eq!(backups.len(), 1, "original live content is backed up");
    assert_eq!(backups[0].content, "mine\n");
    assert!(!backups[0].enabled);
    assert_eq!(read_live(), "from link");
    assert_eq!(enabled_ids(&state), vec!["x".to_string()]);
}

#[test]
fn enabling_via_upsert_with_nothing_enabled_backs_up_unmanaged_live_file() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let state = create_test_state().expect("create test state");
    write_live("mine\n");

    PromptService::upsert_prompt(&state, AppType::Claude, "x", prompt("x", "xx", true))
        .expect("enable x via upsert");

    let backups = backups(&state);
    assert_eq!(backups.len(), 1, "unmanaged live content is backed up");
    assert_eq!(backups[0].content, "mine\n");
    assert!(!backups[0].enabled);
    assert_eq!(read_live(), "xx");
    assert_eq!(enabled_ids(&state), vec!["x".to_string()]);
}

#[test]
fn disabling_enabled_prompt_backfills_external_live_edits() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let state = create_test_state().expect("create test state");
    seed_enabled(&state, "base", "base\nextra\n");

    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "base", false))
        .expect("disable a");

    let a = get(&state, "a");
    assert!(!a.enabled);
    assert_eq!(
        a.content, "base\nextra\n",
        "live edits are kept in the prompt"
    );
    assert_ne!(a.updated_at, Some(1), "backfill bumps updated_at");
    assert_eq!(
        read_live(),
        "",
        "live file is cleared once nothing is enabled"
    );
    assert!(backups(&state).is_empty());
}

#[test]
fn disabling_with_edited_content_backs_up_live_content() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let state = create_test_state().expect("create test state");
    seed_enabled(&state, "base", "base\nextra\n");

    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "edited", false))
        .expect("edit and disable a");

    let a = get(&state, "a");
    assert!(!a.enabled);
    assert_eq!(a.content, "edited");
    let backups = backups(&state);
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].content, "base\nextra\n");
    assert_eq!(read_live(), "");
}

#[test]
fn enabling_another_prompt_via_upsert_backfills_previous_and_keeps_single_enabled() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let state = create_test_state().expect("create test state");
    seed_enabled(&state, "base", "base\nextra\n");
    state
        .db
        .save_prompt(AppType::Claude.as_str(), &prompt("b", "bee", false))
        .expect("save prompt b");

    PromptService::upsert_prompt(&state, AppType::Claude, "b", prompt("b", "bee", true))
        .expect("enable b via upsert");

    let a = get(&state, "a");
    assert!(!a.enabled);
    assert_eq!(
        a.content, "base\nextra\n",
        "previous enabled prompt got the live content"
    );
    assert_eq!(enabled_ids(&state), vec!["b".to_string()]);
    assert_eq!(read_live(), "bee");
    assert!(backups(&state).is_empty());
}

#[test]
fn editing_enabled_prompt_backs_up_external_live_edits() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let state = create_test_state().expect("create test state");
    seed_enabled(&state, "base", "base\nextra\n");

    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "new", true))
        .expect("edit enabled a");

    let backups = backups(&state);
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].content, "base\nextra\n");
    let a = get(&state, "a");
    assert!(a.enabled);
    assert_eq!(a.content, "new");
    assert_eq!(read_live(), "new");
    assert_eq!(enabled_ids(&state), vec!["a".to_string()]);
}

#[test]
fn live_matching_db_creates_no_backup() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let state = create_test_state().expect("create test state");
    seed_enabled(&state, "base\n", "base\n");

    // 编辑启用项
    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "new\n", true))
        .expect("edit enabled a");
    assert!(backups(&state).is_empty());
    assert_eq!(read_live(), "new\n");
    assert_eq!(get(&state, "a").updated_at, Some(1));

    // 通过 upsert 启用另一个提示词
    state
        .db
        .save_prompt(AppType::Claude.as_str(), &prompt("b", "bee\n", false))
        .expect("save prompt b");
    PromptService::upsert_prompt(&state, AppType::Claude, "b", prompt("b", "bee\n", true))
        .expect("enable b via upsert");
    let a = get(&state, "a");
    assert!(!a.enabled);
    assert_eq!(a.content, "new\n");
    assert_eq!(a.updated_at, Some(1), "no backfill when live equals DB");
    assert_eq!(read_live(), "bee\n");

    // enable_prompt 切回 A
    PromptService::enable_prompt(&state, AppType::Claude, "a").expect("enable a");
    assert_eq!(get(&state, "b").content, "bee\n");
    assert_eq!(read_live(), "new\n");

    // 纯禁用
    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "new\n", false))
        .expect("disable a");
    let a = get(&state, "a");
    assert!(!a.enabled);
    assert_eq!(a.content, "new\n");
    assert_eq!(read_live(), "");

    assert!(backups(&state).is_empty());
    assert!(enabled_ids(&state).is_empty());
}

#[test]
fn backup_ids_are_unique_within_the_same_second() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let state = create_test_state().expect("create test state");
    seed_enabled(&state, "base", "first live\n");

    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "second", true))
        .expect("first edit");
    write_live("second live\n");
    PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "third", true))
        .expect("second edit");

    let mut contents: Vec<String> = backups(&state).into_iter().map(|p| p.content).collect();
    contents.sort();
    assert_eq!(contents, vec!["first live\n", "second live\n"]);
}
