#![allow(clippy::disallowed_methods)]
//! Prompt templates and project-level prompt files (PROMPT-F1).

use std::fs;
use support::BlockOnExt;

use serde_json::json;

use cc_switch_lib::{AppType, ProfileScope, ProfileService, Prompt, PromptService, Provider};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

fn prompt(id: &str, name: &str, content: &str, enabled: bool) -> Prompt {
    Prompt {
        id: id.to_string(),
        name: name.to_string(),
        content: content.to_string(),
        description: None,
        enabled,
        created_at: Some(1_000),
        updated_at: Some(1_000),
    }
}

#[test]
fn templates_render_into_live_and_project_files() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let state = create_test_state().expect("create test state");
    let live = home.join(".claude").join("CLAUDE.md");

    state
        .db
        .save_provider(
            AppType::Claude.as_str(),
            &Provider::with_id(
                "p1".into(),
                "P1".into(),
                json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "k", "ANTHROPIC_BASE_URL": "https://api.test" } }),
                None,
            ),
        )
        .expect("save provider");
    state
        .db
        .set_current_provider(AppType::Claude.as_str(), "p1")
        .expect("set current");

    let snippet = prompt("style", "Style", "Use tabs.\n", false);
    let main = prompt(
        "main",
        "Main",
        "# {{project}} ({{app}})\n{{include:Style}}\n{{unknown}}\n",
        false,
    );
    PromptService::upsert_prompt(&state, AppType::Claude, "style", snippet).expect("save style");
    PromptService::upsert_prompt(&state, AppType::Claude, "main", main).expect("save main");

    // Enabling writes the rendered text; no project yet -> empty {{project}}.
    PromptService::enable_prompt(&state, AppType::Claude, "main").expect("enable main");
    assert_eq!(
        fs::read_to_string(&live).unwrap(),
        "#  (claude)\nUse tabs.\n{{unknown}}\n"
    );

    // Enabling again must not back up the rendered file as an "external edit"
    // nor overwrite the template with its rendering.
    PromptService::enable_prompt(&state, AppType::Claude, "main").expect("re-enable main");
    let prompts = state.db.get_prompts("claude").unwrap();
    assert_eq!(prompts.len(), 2, "no backup prompt created: {prompts:?}");
    assert!(prompts["main"].content.contains("{{project}}"));

    // Applying a project re-renders {{project}} with its name.
    let project = ProfileService::create(&state, "Alpha", ProfileScope::Claude).expect("create");
    let (warnings, _) = ProfileService::apply(&state, &project.id, ProfileScope::Claude)
        .wait()
        .expect("apply");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(fs::read_to_string(&live)
        .unwrap()
        .starts_with("# Alpha (claude)"));
    assert_eq!(
        PromptService::rendered_content(&state, &AppType::Claude, "{{project}}").unwrap(),
        "Alpha"
    );

    // Project-level file: written rendered; a different existing file is kept
    // unless overwrite, then backed up.
    let dir = tempfile::tempdir().unwrap();
    let dir_str = dir.path().to_string_lossy().to_string();
    let result = PromptService::export_to_project(&state, AppType::Claude, "main", &dir_str, false)
        .expect("export");
    assert!(result.written && !result.existed);
    let target = dir.path().join("CLAUDE.md");
    assert!(fs::read_to_string(&target).unwrap().starts_with("# Alpha"));

    fs::write(&target, "my own notes").unwrap();
    let result = PromptService::export_to_project(&state, AppType::Claude, "main", &dir_str, false)
        .expect("export without overwrite");
    assert!(!result.written && result.existed);
    assert_eq!(fs::read_to_string(&target).unwrap(), "my own notes");

    let result = PromptService::export_to_project(&state, AppType::Claude, "main", &dir_str, true)
        .expect("export with overwrite");
    assert!(result.written);
    let backup = result.backup_path.expect("backup path");
    assert_eq!(fs::read_to_string(backup).unwrap(), "my own notes");
    assert!(fs::read_to_string(&target).unwrap().starts_with("# Alpha"));

    // Relative or missing folders are refused.
    assert!(
        PromptService::export_to_project(&state, AppType::Claude, "main", "relative", false)
            .is_err()
    );
}
