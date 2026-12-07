use std::fs;
use std::path::PathBuf;

use cc_switch_lib::{
    prompt_file_path, update_settings, AppError, AppSettings, AppState, AppType, Prompt,
    PromptService,
};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, lock_test_mutex, reset_test_fs};

fn prompt(id: &str, content: &str, enabled: bool) -> Prompt {
    Prompt {
        id: id.to_string(),
        name: format!("Prompt {id}"),
        content: content.to_string(),
        description: None,
        enabled,
        created_at: Some(1),
        updated_at: Some(1),
    }
}

/// Live `CLAUDE.md` path with its parent directory created.
fn claude_live_path() -> PathBuf {
    let path = prompt_file_path(&AppType::Claude).expect("claude prompt path");
    fs::create_dir_all(path.parent().expect("prompt file parent")).expect("create parent dir");
    path
}

fn stored(state: &AppState, id: &str) -> Prompt {
    state
        .db
        .get_prompts(AppType::Claude.as_str())
        .expect("get prompts")
        .get(id)
        .cloned()
        .unwrap_or_else(|| panic!("prompt {id} should exist"))
}

fn backup_prompts(state: &AppState) -> Vec<Prompt> {
    state
        .db
        .get_prompts(AppType::Claude.as_str())
        .expect("get prompts")
        .into_values()
        .filter(|p| p.id.starts_with("backup-"))
        .collect()
}

/// Seed prompt `a` with `content` and enable it through the service, so the
/// live file holds `content`.
fn seed_enabled_prompt(state: &AppState, content: &str) -> PathBuf {
    let live_path = claude_live_path();
    PromptService::upsert_prompt(state, AppType::Claude, "a", prompt("a", content, false))
        .expect("create prompt");
    PromptService::enable_prompt(state, AppType::Claude, "a").expect("enable prompt");
    assert_eq!(fs::read_to_string(&live_path).unwrap(), content);
    live_path
}

#[test]
fn disabling_prompt_backfills_external_edits_before_clearing() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let _home = ensure_test_home();
    let state = create_test_state().expect("create state");

    let live_path = seed_enabled_prompt(&state, "base");
    fs::write(&live_path, "base\nmemo").expect("external edit");

    // The UI sends the stale DB content when toggling a prompt off.
    let toggled = Prompt {
        enabled: false,
        ..stored(&state, "a")
    };
    PromptService::upsert_prompt(&state, AppType::Claude, "a", toggled).expect("disable");

    let saved = stored(&state, "a");
    assert!(!saved.enabled);
    assert!(
        saved.content.contains("memo"),
        "external edit must be back-filled, got {:?}",
        saved.content
    );
    assert_ne!(saved.updated_at, Some(1));
    assert!(backup_prompts(&state).is_empty());
    assert_eq!(fs::read_to_string(&live_path).unwrap(), "");
}

#[test]
fn disabling_with_edited_content_keeps_edit_and_backs_up_live() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let _home = ensure_test_home();
    let state = create_test_state().expect("create state");

    let live_path = seed_enabled_prompt(&state, "base");
    fs::write(&live_path, "base\nmemo").expect("external edit");

    let edited = Prompt {
        content: "edited".to_string(),
        enabled: false,
        ..stored(&state, "a")
    };
    PromptService::upsert_prompt(&state, AppType::Claude, "a", edited).expect("disable");

    let saved = stored(&state, "a");
    assert!(!saved.enabled);
    assert_eq!(saved.content, "edited");

    let backups = backup_prompts(&state);
    assert_eq!(backups.len(), 1, "live content must be backed up once");
    assert!(backups[0].content.contains("memo"));
    assert!(!backups[0].enabled);

    assert_eq!(fs::read_to_string(&live_path).unwrap(), "");
}

#[test]
fn disabling_unchanged_file_keeps_content() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let _home = ensure_test_home();
    let state = create_test_state().expect("create state");

    let live_path = seed_enabled_prompt(&state, "base");

    let toggled = Prompt {
        enabled: false,
        ..stored(&state, "a")
    };
    PromptService::upsert_prompt(&state, AppType::Claude, "a", toggled).expect("disable");

    let saved = stored(&state, "a");
    assert!(!saved.enabled);
    assert_eq!(saved.content, "base");
    assert_eq!(saved.updated_at, Some(1));
    assert!(backup_prompts(&state).is_empty());
    assert_eq!(fs::read_to_string(&live_path).unwrap(), "");
}

#[test]
fn creating_disabled_prompt_does_not_clear_unmanaged_file() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let _home = ensure_test_home();
    let state = create_test_state().expect("create state");

    let live_path = claude_live_path();
    fs::write(&live_path, "user notes").expect("seed unmanaged file");

    PromptService::upsert_prompt(
        &state,
        AppType::Claude,
        "new",
        prompt("new", "draft", false),
    )
    .expect("create disabled prompt");
    assert_eq!(fs::read(&live_path).unwrap(), b"user notes");

    // Editing an already-disabled prompt must not touch the file either.
    PromptService::upsert_prompt(
        &state,
        AppType::Claude,
        "new",
        prompt("new", "draft 2", false),
    )
    .expect("edit disabled prompt");
    assert_eq!(fs::read(&live_path).unwrap(), b"user notes");
    assert_eq!(stored(&state, "new").content, "draft 2");
}

#[test]
fn import_from_file_does_not_clear_live_file() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let _home = ensure_test_home();
    let state = create_test_state().expect("create state");

    let live_path = claude_live_path();
    fs::write(&live_path, "user notes").expect("seed unmanaged file");

    let id = PromptService::import_from_file(&state, AppType::Claude).expect("import");

    assert_eq!(fs::read(&live_path).unwrap(), b"user notes");
    let imported = stored(&state, &id);
    assert_eq!(imported.content, "user notes");
    assert!(!imported.enabled);
}

#[test]
fn disabling_keeps_unreadable_live_file() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let _home = ensure_test_home();
    let state = create_test_state().expect("create state");

    let live_path = seed_enabled_prompt(&state, "base");
    // Not valid UTF-8 (e.g. re-saved in a legacy encoding): it cannot be
    // back-filled, so it must not be cleared either.
    let unreadable: &[u8] = b"\xff\xfebase\nmemo";
    fs::write(&live_path, unreadable).expect("external edit");

    let toggled = Prompt {
        enabled: false,
        ..stored(&state, "a")
    };
    PromptService::upsert_prompt(&state, AppType::Claude, "a", toggled).expect("disable");

    let saved = stored(&state, "a");
    assert!(!saved.enabled);
    assert_eq!(saved.content, "base");
    assert!(backup_prompts(&state).is_empty());
    assert_eq!(fs::read(&live_path).unwrap(), unreadable);
}

fn set_language(language: &str) {
    update_settings(AppSettings {
        language: Some(language.to_string()),
        ..Default::default()
    })
    .expect("set language");
}

fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| c >= '\u{3040}')
}

#[test]
fn import_from_file_rejects_whitespace_only_file() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let _home = ensure_test_home();
    let state = create_test_state().expect("create state");

    let live_path = claude_live_path();
    fs::write(&live_path, "  \n\t\n").expect("seed whitespace file");

    let err = PromptService::import_from_file(&state, AppType::Claude)
        .expect_err("whitespace-only file must be rejected");
    assert!(
        matches!(err, AppError::InvalidInput(_)),
        "expected InvalidInput, got {err:?}"
    );
    assert!(state
        .db
        .get_prompts(AppType::Claude.as_str())
        .expect("get prompts")
        .is_empty());
    assert_eq!(fs::read(&live_path).unwrap(), b"  \n\t\n");
}

#[test]
fn import_from_file_twice_in_same_second_creates_two_ids() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let _home = ensure_test_home();
    let state = create_test_state().expect("create state");
    set_language("en");

    let live_path = claude_live_path();
    fs::write(&live_path, "user notes").expect("seed live file");

    let first = PromptService::import_from_file(&state, AppType::Claude).expect("import 1");
    let second = PromptService::import_from_file(&state, AppType::Claude).expect("import 2");

    assert_ne!(
        first, second,
        "a second import must not overwrite the first"
    );
    for id in [&first, &second] {
        let imported = stored(&state, id);
        assert_eq!(imported.content, "user notes");
        assert!(!imported.enabled);
        assert!(
            imported.name.starts_with("Imported Prompt "),
            "unexpected name {:?}",
            imported.name
        );
        assert!(!has_cjk(&imported.name));
        assert!(!has_cjk(
            imported.description.as_deref().unwrap_or_default()
        ));
    }
    assert_eq!(fs::read(&live_path).unwrap(), b"user notes");
}

#[test]
fn backup_prompt_uses_language_labels_from_settings() {
    let _guard = lock_test_mutex();

    for (language, expected_prefix) in [
        ("en", "Original Prompt "),
        ("ja", "元のプロンプト "),
        ("zh-TW", "原始提示詞 "),
        ("zh", "原始提示词 "),
    ] {
        reset_test_fs();
        let _home = ensure_test_home();
        let state = create_test_state().expect("create state");
        set_language(language);

        // A live file the DB does not know about, and no enabled prompt:
        // enabling a prompt backs the live content up first.
        let live_path = claude_live_path();
        fs::write(&live_path, "hand-written notes").expect("seed live file");
        PromptService::upsert_prompt(&state, AppType::Claude, "a", prompt("a", "new", false))
            .expect("create prompt");
        PromptService::enable_prompt(&state, AppType::Claude, "a").expect("enable prompt");

        let backups = backup_prompts(&state);
        assert_eq!(backups.len(), 1, "{language}: one backup expected");
        let backup = &backups[0];
        assert_eq!(backup.content, "hand-written notes");
        assert!(
            backup.name.starts_with(expected_prefix),
            "{language}: unexpected backup name {:?}",
            backup.name
        );
        if language == "en" {
            assert!(!has_cjk(&backup.name));
            assert!(!has_cjk(backup.description.as_deref().unwrap_or_default()));
        }
        assert_eq!(fs::read_to_string(&live_path).unwrap(), "new");
    }

    // Leave the shared settings cache in its default state for other tests.
    reset_test_fs();
}
