//! EX-09: skill editor, zip export and project skills.

use super::*;

struct HomeGuard(Option<std::ffi::OsString>);
impl Drop for HomeGuard {
    fn drop(&mut self) {
        match self.0.take() {
            Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}

fn home() -> (tempfile::TempDir, HomeGuard) {
    let temp = tempfile::tempdir().unwrap();
    let guard = HomeGuard(std::env::var_os("CC_SWITCH_TEST_HOME"));
    std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());
    (temp, guard)
}

const SKILL: &str = "---
name: release-notes
description: Write release notes from the merged pull requests since the last tag.
---

# Release notes

1. List merged PRs since the last tag.
2. Group them by area.
";

#[test]
fn front_matter_is_validated() {
    assert!(check_skill_md(SKILL).is_valid());
    assert_eq!(check_skill_md(SKILL).name.as_deref(), Some("release-notes"));
    let errors = |s: &str| check_skill_md(s).errors;
    assert_eq!(errors("# no front matter"), ["frontMatterMissing"]);
    assert_eq!(errors("---\nname: x\n"), ["frontMatterMissing"]);
    assert_eq!(errors("---\n- a list\n---\n"), ["frontMatterInvalid"]);
    assert_eq!(errors("---\ndescription: d\n---\n"), ["nameMissing"]);
    assert_eq!(
        errors("---\nname: Release Notes\ndescription: d\n---\n"),
        ["nameInvalid"]
    );
    assert_eq!(
        errors("---\nname: claude-helper\ndescription: d\n---\n"),
        ["nameReserved"]
    );
    assert_eq!(errors("---\nname: ok\n---\n"), ["descriptionMissing"]);
    assert_eq!(
        errors("---\nname: ok\ndescription: use <b>bold</b>\n---\n"),
        ["descriptionXml"]
    );
    let long = format!("---\nname: ok\ndescription: {}\n---\n", "x".repeat(1025));
    assert_eq!(errors(&long), ["descriptionTooLong"]);
    assert!(errors(&format!(
        "---\nname: {}\ndescription: d\n---\n",
        "a".repeat(65)
    ))
    .contains(&"nameInvalid".to_string()));
}

#[test]
#[serial_test::serial]
fn created_skill_installs_syncs_and_round_trips_through_a_zip() {
    let (temp, _guard) = home();
    let db = Arc::new(Database::memory().unwrap());

    let skill = SkillService::create_skill(&db, SKILL, &[AppType::Claude]).unwrap();
    assert_eq!(skill.id, "local:release-notes");
    assert!(skill.apps.claude && !skill.apps.codex);
    // It appears in the target CLI's folder.
    let claude_md = temp.path().join(".claude/skills/release-notes/SKILL.md");
    assert_eq!(std::fs::read_to_string(&claude_md).unwrap(), SKILL);
    // Duplicates and invalid files are refused.
    assert!(SkillService::create_skill(&db, SKILL, &[]).is_err());
    assert!(SkillService::create_skill(&db, "# nope", &[]).is_err());

    // Editing keeps the name and reaches the app folder.
    let edited = SKILL.replace("Group them by area.", "Group them by area and risk.");
    let updated = SkillService::update_skill_md(&db, &skill.id, &edited).unwrap();
    assert_ne!(updated.content_hash, skill.content_hash);
    assert_eq!(SkillService::read_skill_md(&db, &skill.id).unwrap(), edited);
    assert!(std::fs::read_to_string(&claude_md)
        .unwrap()
        .contains("area and risk"));
    let renamed = edited.replace("name: release-notes", "name: other-name");
    assert_eq!(
        SkillService::update_skill_md(&db, &skill.id, &renamed)
            .unwrap_err()
            .code(),
        "skill.rename_not_supported"
    );

    // Export, uninstall, and install the zip again.
    let zip_path = temp.path().join("release-notes.zip");
    SkillService::export_skill_zip(&db, &skill.id, &zip_path).unwrap();
    SkillService::uninstall(&db, &skill.id).unwrap();
    assert!(db.get_all_installed_skills().unwrap().is_empty());
    let installed = SkillService::install_from_zip(&db, &zip_path, &AppType::Codex).unwrap();
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].directory, "release-notes");
    assert_eq!(installed[0].name, "release-notes");
    assert!(installed[0]
        .description
        .as_deref()
        .unwrap()
        .starts_with("Write release notes"));
    let codex_md = temp.path().join(".codex/skills/release-notes/SKILL.md");
    assert!(std::fs::read_to_string(codex_md)
        .unwrap()
        .contains("area and risk"));
}

#[test]
#[serial_test::serial]
fn skills_install_into_a_project_as_copies() {
    let (temp, _guard) = home();
    let db = Arc::new(Database::memory().unwrap());
    let skill = SkillService::create_skill(&db, SKILL, &[]).unwrap();
    let project = temp.path().join("repo");
    std::fs::create_dir_all(&project).unwrap();
    let dir = project.to_string_lossy().to_string();

    let dest =
        SkillService::install_skill_to_project(&db, &skill.id, &dir, &AppType::Claude, false)
            .unwrap();
    let path = project.join(".claude/skills/release-notes");
    assert_eq!(PathBuf::from(&dest), path);
    assert!(
        !SkillService::is_symlink(&path),
        "a real copy for the repository"
    );
    assert_eq!(
        std::fs::read_to_string(path.join("SKILL.md")).unwrap(),
        SKILL
    );
    // Not enabled for the user-level Claude folder.
    assert!(!temp.path().join(".claude/skills/release-notes").exists());

    let err = SkillService::install_skill_to_project(&db, &skill.id, &dir, &AppType::Claude, false)
        .unwrap_err();
    assert_eq!(err.code(), "skill.project_exists");
    SkillService::install_skill_to_project(&db, &skill.id, &dir, &AppType::Claude, true).unwrap();
    SkillService::install_skill_to_project(&db, &skill.id, &dir, &AppType::Gemini, false).unwrap();
    assert!(project
        .join(".gemini/skills/release-notes/SKILL.md")
        .exists());
    assert!(
        SkillService::install_skill_to_project(&db, &skill.id, &dir, &AppType::Hermes, false)
            .is_err()
    );
    assert!(SkillService::install_skill_to_project(
        &db,
        &skill.id,
        "relative",
        &AppType::Claude,
        false
    )
    .is_err());
}
