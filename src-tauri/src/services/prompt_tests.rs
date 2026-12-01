//! PL-14 prompt history; AG-13 composition, AG-14 shared prompts, CA-13 variables.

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
        ..Default::default()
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

// ---- AG-13: composed prompts ----------------------------------------------

fn live(app: AppType) -> String {
    std::fs::read_to_string(prompt_file_path(&app).unwrap()).unwrap_or_default()
}

fn write_live(app: AppType, text: &str) {
    let path = prompt_file_path(&app).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
#[serial]
fn single_prompt_users_see_no_change() {
    with_test_home(|state, _| {
        // Exactly the pre-AG-13 behaviour: the enabled prompt is the file,
        // enabling another replaces it, disabling the last clears it.
        PromptService::upsert_prompt(state, AppType::Claude, "a", prompt("a", "Alpha", false))
            .unwrap();
        PromptService::upsert_prompt(state, AppType::Claude, "b", prompt("b", "Beta", false))
            .unwrap();
        PromptService::enable_prompt(state, AppType::Claude, "a").unwrap();
        assert_eq!(live(AppType::Claude), "Alpha");
        PromptService::enable_prompt(state, AppType::Claude, "b").unwrap();
        assert_eq!(live(AppType::Claude), "Beta");
        let prompts = state.db.get_prompts("claude").unwrap();
        assert!(!prompts["a"].enabled && prompts["b"].enabled);
        PromptService::upsert_prompt(state, AppType::Claude, "b", prompt("b", "Beta", false))
            .unwrap();
        assert_eq!(live(AppType::Claude), "");
        assert!(
            !PromptService::settings(state, AppType::Claude)
                .unwrap()
                .compose
        );
    });
}

#[test]
#[serial]
fn hand_written_text_outside_markers_survives_enable_and_disable() {
    with_test_home(|state, _| {
        let notes = "# My own notes\n\nKeep tests green.\n";
        write_live(AppType::Claude, notes);
        PromptService::set_compose(state, AppType::Claude, true).unwrap();
        assert_eq!(
            live(AppType::Claude),
            notes,
            "turning composition on changes nothing"
        );

        let mut a = prompt("a", "Use British spelling.", false);
        a.sort_index = Some(1);
        let mut b = prompt("b", "Prefer small commits.", false);
        b.sort_index = Some(0);
        PromptService::upsert_prompt(state, AppType::Claude, "a", a).unwrap();
        PromptService::upsert_prompt(state, AppType::Claude, "b", b).unwrap();
        PromptService::set_enabled(state, AppType::Claude, "a", true).unwrap();
        PromptService::set_enabled(state, AppType::Claude, "b", true).unwrap();
        let text = live(AppType::Claude);
        let pos_a = text.find("Use British spelling.").unwrap();
        let pos_b = text.find("Prefer small commits.").unwrap();
        assert!(pos_b < pos_a, "sort order: {text}");
        assert!(text.ends_with(notes), "{text}");

        PromptService::reorder(state, AppType::Claude, &["a".into(), "b".into()]).unwrap();
        let text = live(AppType::Claude);
        assert!(text.find("Use British").unwrap() < text.find("Prefer small").unwrap());

        PromptService::set_enabled(state, AppType::Claude, "a", false).unwrap();
        assert!(!live(AppType::Claude).contains("British"));
        assert!(live(AppType::Claude).ends_with(notes));
        PromptService::set_enabled(state, AppType::Claude, "b", false).unwrap();
        assert_eq!(live(AppType::Claude), notes);
    });
}

#[test]
#[serial]
fn turning_composition_on_keeps_the_single_prompt() {
    with_test_home(|state, _| {
        PromptService::upsert_prompt(state, AppType::Codex, "a", prompt("a", "Alpha", true))
            .unwrap();
        assert_eq!(live(AppType::Codex), "Alpha");
        PromptService::set_compose(state, AppType::Codex, true).unwrap();
        let text = live(AppType::Codex);
        assert_eq!(text.matches("Alpha").count(), 1, "{text}");
        assert!(text.contains("<!-- cc-switch:begin a -->"));
        // Off again: back to the plain single-prompt file.
        PromptService::set_compose(state, AppType::Codex, false).unwrap();
        assert_eq!(live(AppType::Codex), "Alpha");
    });
}

// ---- AG-14: one prompt for several apps -----------------------------------

#[test]
#[serial]
fn editing_a_shared_prompt_updates_every_target_in_one_staged_apply() {
    with_test_home(|state, _| {
        write_live(AppType::Gemini, "gemini notes\n");
        let mut shared = prompt("s", "Shared v1", true);
        shared.target_apps = Some(vec!["codex".into(), "gemini".into(), "claude".into()]);
        PromptService::upsert_prompt(state, AppType::Claude, "s", shared.clone()).unwrap();
        let stored = state.db.get_prompts("claude").unwrap()["s"].clone();
        assert_eq!(
            stored.target_apps,
            Some(vec!["codex".into(), "gemini".into()])
        );
        for app in [AppType::Claude, AppType::Codex, AppType::Gemini] {
            assert!(live(app.clone()).contains("Shared v1"), "{app:?}");
        }
        assert!(live(AppType::Gemini).ends_with("gemini notes\n"));

        // The other apps list it as shared from Claude.
        let codex_list = PromptService::list_for_app(state, AppType::Codex).unwrap();
        assert_eq!(codex_list["s"].owner_app.as_deref(), Some("claude"));

        shared.content = "Shared v2".into();
        let (result, writes) = crate::config::capture_writes(|| {
            PromptService::upsert_prompt(state, AppType::Claude, "s", shared.clone())
        });
        result.unwrap();
        let paths: Vec<_> = writes.iter().map(|w| w.path.clone()).collect();
        for app in [AppType::Claude, AppType::Codex, AppType::Gemini] {
            assert!(paths.contains(&prompt_file_path(&app).unwrap()), "{app:?}");
        }
        PromptService::upsert_prompt(state, AppType::Claude, "s", shared.clone()).unwrap();
        for app in [AppType::Claude, AppType::Codex, AppType::Gemini] {
            assert!(live(app.clone()).contains("Shared v2"), "{app:?}");
        }

        // Dropping a target removes the block from that app only.
        shared.target_apps = Some(vec!["codex".into()]);
        PromptService::upsert_prompt(state, AppType::Claude, "s", shared.clone()).unwrap();
        assert_eq!(live(AppType::Gemini), "gemini notes\n");
        assert!(live(AppType::Codex).contains("Shared v2"));
    });
}

#[test]
#[serial]
fn a_failed_target_write_rolls_back_every_file() {
    with_test_home(|state, _| {
        let mut shared = prompt("s", "v1", true);
        shared.target_apps = Some(vec!["codex".into()]);
        PromptService::upsert_prompt(state, AppType::Claude, "s", shared.clone()).unwrap();
        let before = (live(AppType::Claude), live(AppType::Codex));
        crate::config::inject_staged_commit_failure(Some(1));
        shared.content = "v2".into();
        let result = PromptService::upsert_prompt(state, AppType::Claude, "s", shared);
        crate::config::inject_staged_commit_failure(None);
        assert!(result.is_err());
        assert_eq!((live(AppType::Claude), live(AppType::Codex)), before);
    });
}

// ---- CA-13: prompt variables ----------------------------------------------

#[test]
#[serial]
fn unknown_variables_block_the_write_and_history_keeps_templates() {
    with_test_home(|state, _| {
        let mut p = prompt("t", "Team {{team}}, project {{project_name}}", true);
        p.templated = true;
        let err = PromptService::upsert_prompt(state, AppType::Claude, "t", p.clone()).unwrap_err();
        assert_eq!(err.code(), "prompt.unknown_variables");
        assert!(err.to_string().contains("team, project_name"), "{err}");
        assert!(!prompt_file_path(&AppType::Claude).unwrap().exists());

        let mut vars = BTreeMap::new();
        vars.insert("team".to_string(), "Core".to_string());
        PromptService::set_variables(state, vars).unwrap();
        PromptService::set_project_context(
            state,
            &prompt_vars::ProjectContext {
                name: "Shop".into(),
                ..Default::default()
            },
        )
        .unwrap();
        PromptService::upsert_prompt(state, AppType::Claude, "t", p.clone()).unwrap();
        assert_eq!(live(AppType::Claude), "Team Core, project Shop");
        let versions = PromptService::list_versions(state, AppType::Claude, "t").unwrap();
        assert_eq!(
            versions[0].content,
            "Team {{team}}, project {{project_name}}"
        );
        assert_eq!(
            state.db.get_prompts("claude").unwrap()["t"].content,
            "Team {{team}}, project {{project_name}}"
        );

        // Changing a variable re-renders the file.
        let mut vars = BTreeMap::new();
        vars.insert("team".to_string(), "Payments".to_string());
        PromptService::set_variables(state, vars).unwrap();
        assert_eq!(live(AppType::Claude), "Team Payments, project Shop");

        // Prompts that are not templates are written verbatim.
        let raw = prompt("r", "Literal {{team}}", true);
        PromptService::upsert_prompt(state, AppType::Codex, "r", raw).unwrap();
        assert_eq!(live(AppType::Codex), "Literal {{team}}");
    });
}

// ---- CA-21: declarative apps with a prompt file ----------------------------

fn qwen_md(home: &Path) -> std::path::PathBuf {
    home.join(".qwen").join("QWEN.md")
}

#[test]
#[serial]
fn qwen_code_prompt_file_receives_the_enabled_prompt() {
    with_test_home(|state, home| {
        // The user's own text in QWEN.md is kept (ADR-0014).
        std::fs::create_dir_all(home.join(".qwen")).unwrap();
        std::fs::write(qwen_md(home), "# My notes\n").unwrap();

        let mut shared = prompt("team", "Use British spelling.", true);
        shared.target_apps = Some(vec!["qwen-code".into()]);
        PromptService::upsert_prompt(state, AppType::Claude, "team", shared).unwrap();

        let text = std::fs::read_to_string(qwen_md(home)).unwrap();
        assert!(text.contains("Use British spelling."), "{text}");
        assert!(text.contains("# My notes"), "{text}");
        assert!(live(AppType::Claude).contains("Use British spelling."));

        // Disabling removes only CC Switch's block.
        PromptService::set_enabled(state, AppType::Claude, "team", false).unwrap();
        let text = std::fs::read_to_string(qwen_md(home)).unwrap();
        assert!(!text.contains("British"), "{text}");
        assert!(text.contains("# My notes"), "{text}");
    });
}

#[test]
#[serial]
fn templated_prompts_render_for_the_declarative_app() {
    with_test_home(|state, home| {
        let mut p = prompt("t", "Written for {{app}}", true);
        p.templated = true;
        p.target_apps = Some(vec!["qwen-code".into()]);
        PromptService::upsert_prompt(state, AppType::Claude, "t", p).unwrap();
        let text = std::fs::read_to_string(qwen_md(home)).unwrap();
        assert!(text.contains("Written for qwen-code"), "{text}");
        assert!(live(AppType::Claude).contains("Written for claude"));
    });
}

#[test]
#[serial]
fn apps_without_a_prompt_file_are_not_valid_targets() {
    with_test_home(|state, home| {
        let mut p = prompt("x", "text", true);
        p.target_apps = Some(vec!["crush".into()]);
        assert!(PromptService::upsert_prompt(state, AppType::Claude, "x", p).is_err());
        assert!(!qwen_md(home).exists());
    });
}
