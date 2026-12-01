//! UX-15: every trash kind restores fully, including live files.

use std::path::Path;
use std::sync::Arc;

use serial_test::serial;

use super::*;
use crate::app_config::SkillApps;
use crate::database::Database;
use crate::services::profile::ProfileService;
use crate::services::skill::SkillService;
use crate::services::PromptService;

fn with_test_home<T>(test: impl FnOnce(&AppState, &Path) -> T) -> T {
    let temp = tempfile::tempdir().expect("tempdir");
    let old_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
    let old_home = std::env::var_os("HOME");
    std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());
    std::env::set_var("HOME", temp.path());

    let db = Arc::new(Database::memory().expect("in-memory database"));
    let state = AppState::new(db);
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

fn only_item(kind: TrashKind, item_id: &str) -> TrashItem {
    let items: Vec<TrashItem> = list()
        .into_iter()
        .filter(|i| i.kind == kind && i.item_id == item_id)
        .collect();
    assert_eq!(items.len(), 1, "one {kind:?} entry for {item_id}");
    items.into_iter().next().unwrap()
}

#[test]
#[serial]
fn prompt_restores_after_delete() {
    with_test_home(|state, _| {
        let prompt = Prompt {
            id: "p1".into(),
            name: "Reviewer".into(),
            content: "Review carefully".into(),
            description: Some("desc".into()),
            enabled: false,
            created_at: Some(1),
            updated_at: Some(2),
            ..Default::default()
        };
        state.db.save_prompt("claude", &prompt).unwrap();
        PromptService::delete_prompt(state, AppType::Claude, "p1").unwrap();
        assert!(!state.db.get_prompts("claude").unwrap().contains_key("p1"));

        let item = only_item(TrashKind::Prompt, "p1");
        assert_eq!(item.app.as_deref(), Some("claude"));
        restore(state, &item.id).unwrap();

        let restored = state.db.get_prompts("claude").unwrap()["p1"].clone();
        assert_eq!(restored.content, "Review carefully");
        assert_eq!(restored.description.as_deref(), Some("desc"));
        assert_eq!(restored.created_at, Some(1));
        assert!(list().is_empty());
    });
}

#[test]
#[serial]
fn skill_restores_files_and_app_links() {
    with_test_home(|state, home| {
        let ssot = SkillService::get_ssot_dir().unwrap();
        let skill_dir = ssot.join("my-skill");
        std::fs::create_dir_all(skill_dir.join("scripts")).unwrap();
        std::fs::write(skill_dir.join("SKILL.md"), "---\nname: my-skill\n---\nbody").unwrap();
        std::fs::write(skill_dir.join("scripts/run.sh"), "echo hi").unwrap();

        let mut apps = SkillApps::default();
        apps.set_enabled_for(&AppType::Claude, true);
        let skill = InstalledSkill {
            id: "local:my-skill".into(),
            name: "My Skill".into(),
            description: None,
            directory: "my-skill".into(),
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps,
            installed_at: 10,
            content_hash: None,
            updated_at: 0,
        };
        state.db.save_skill(&skill).unwrap();
        SkillService::sync_to_app_dir("my-skill", &AppType::Claude).unwrap();
        let live = SkillService::get_app_skills_dir(&AppType::Claude)
            .unwrap()
            .join("my-skill");
        assert!(live.join("SKILL.md").exists());
        assert!(live.starts_with(home));

        SkillService::uninstall(&state.db, "local:my-skill").unwrap();
        assert!(!skill_dir.exists());
        assert!(!live.exists());
        assert!(state
            .db
            .get_installed_skill("local:my-skill")
            .unwrap()
            .is_none());

        let item = only_item(TrashKind::Skill, "local:my-skill");
        restore(state, &item.id).unwrap();

        assert_eq!(
            std::fs::read_to_string(skill_dir.join("scripts/run.sh")).unwrap(),
            "echo hi"
        );
        assert!(live.join("SKILL.md").exists(), "live app link restored");
        let restored = state
            .db
            .get_installed_skill("local:my-skill")
            .unwrap()
            .unwrap();
        assert!(restored.apps.is_enabled_for(&AppType::Claude));
        assert_eq!(restored.installed_at, 10);
        assert!(list().is_empty());
        assert!(!trash_dir().join(format!("{}.files", item.id)).exists());
    });
}

#[test]
#[serial]
fn profile_restores_with_current_marker() {
    with_test_home(|state, _| {
        let profile = Profile {
            id: "prof".into(),
            name: "Work".into(),
            payload: r#"{"claude":null}"#.into(),
            sort_order: Some(3),
            created_at: Some(5),
            updated_at: Some(6),
        };
        state.db.save_profile(&profile).unwrap();
        state
            .db
            .set_current_profile_id("claude", Some("prof"))
            .unwrap();

        ProfileService::delete(state, "prof").unwrap();
        assert!(state.db.get_profile("prof").unwrap().is_none());
        assert!(state.db.get_current_profile_id("claude").unwrap().is_none());

        let item = only_item(TrashKind::Profile, "prof");
        restore(state, &item.id).unwrap();
        let restored = state.db.get_profile("prof").unwrap().unwrap();
        assert_eq!(restored.name, "Work");
        assert_eq!(restored.payload, profile.payload);
        assert_eq!(restored.sort_order, Some(3));
        assert_eq!(
            state
                .db
                .get_current_profile_id("claude")
                .unwrap()
                .as_deref(),
            Some("prof")
        );
    });
}

#[test]
#[serial]
fn universal_provider_restores_with_generated_providers() {
    with_test_home(|state, _| {
        let mut up = UniversalProvider::new(
            "u1".into(),
            "Gateway".into(),
            "custom".into(),
            "https://gw.example.com".into(),
            "sk-universal".into(),
        );
        up.apps.claude = true;
        up.apps.codex = true;
        state.db.save_universal_provider(&up).unwrap();
        ProviderService::sync_universal_to_apps(state, "u1").unwrap();
        assert!(state
            .db
            .get_provider_by_id("universal-claude-u1", "claude")
            .unwrap()
            .is_some());

        ProviderService::delete_universal(state, "u1").unwrap();
        assert!(state.db.get_universal_provider("u1").unwrap().is_none());
        assert!(state
            .db
            .get_provider_by_id("universal-codex-u1", "codex")
            .unwrap()
            .is_none());

        let item = only_item(TrashKind::UniversalProvider, "u1");
        restore(state, &item.id).unwrap();
        let restored = state.db.get_universal_provider("u1").unwrap().unwrap();
        assert_eq!(restored.api_key, "sk-universal");
        assert!(state
            .db
            .get_provider_by_id("universal-claude-u1", "claude")
            .unwrap()
            .is_some());
        assert!(state
            .db
            .get_provider_by_id("universal-codex-u1", "codex")
            .unwrap()
            .is_some());
    });
}

#[test]
#[serial]
fn restore_refuses_to_overwrite_an_existing_item() {
    with_test_home(|state, _| {
        let prompt = Prompt {
            id: "dup".into(),
            name: "A".into(),
            content: "a".into(),
            description: None,
            enabled: false,
            created_at: None,
            updated_at: None,
            ..Default::default()
        };
        state.db.save_prompt("codex", &prompt).unwrap();
        PromptService::delete_prompt(state, AppType::Codex, "dup").unwrap();
        state.db.save_prompt("codex", &prompt).unwrap();
        let item = only_item(TrashKind::Prompt, "dup");
        assert!(restore(state, &item.id).is_err());
        // The entry stays in the trash.
        assert_eq!(list().len(), 1);
    });
}
