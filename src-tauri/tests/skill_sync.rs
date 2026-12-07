use std::fs;

use cc_switch_lib::{
    migrate_skills_to_ssot, update_settings, AppSettings, AppType, ImportSkillSelection,
    InstalledSkill, SkillApps, SkillService, SkillStorageLocation,
};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

fn write_skill(dir: &std::path::Path, name: &str) {
    fs::create_dir_all(dir).expect("create skill dir");
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Test skill\n---\n"),
    )
    .expect("write SKILL.md");
}

#[cfg(unix)]
fn symlink_dir(src: &std::path::Path, dest: &std::path::Path) {
    std::os::unix::fs::symlink(src, dest).expect("create symlink");
}

#[cfg(windows)]
fn symlink_dir(src: &std::path::Path, dest: &std::path::Path) {
    std::os::windows::fs::symlink_dir(src, dest).expect("create symlink");
}

#[test]
fn import_from_apps_respects_explicit_app_selection() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    write_skill(
        &home.join(".claude").join("skills").join("shared-skill"),
        "Shared",
    );
    write_skill(
        &home
            .join(".config")
            .join("opencode")
            .join("skills")
            .join("shared-skill"),
        "Shared",
    );

    let state = create_test_state().expect("create test state");

    let imported = SkillService::import_from_apps(
        &state.db,
        vec![ImportSkillSelection {
            directory: "shared-skill".to_string(),
            apps: SkillApps {
                opencode: true,
                ..Default::default()
            },
        }],
    )
    .expect("import skills");

    assert_eq!(imported.len(), 1, "expected exactly one imported skill");
    let skill = imported.first().expect("imported skill");
    assert!(
        skill.apps.opencode,
        "explicitly selected OpenCode app should remain enabled"
    );
    assert!(
        !skill.apps.claude && !skill.apps.codex && !skill.apps.gemini,
        "import should no longer infer apps from every matching source path"
    );
}

#[test]
fn import_from_apps_does_not_rewrite_selected_app_directory() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let ssot_skill_dir = home.join(".cc-switch").join("skills").join("codex-skill");
    write_skill(&ssot_skill_dir, "Stale SSOT Skill");
    fs::write(ssot_skill_dir.join("prompt.md"), "stale ssot").expect("write stale ssot prompt");

    let codex_skill_dir = home.join(".codex").join("skills").join("codex-skill");
    write_skill(&codex_skill_dir, "Live Codex Skill");
    fs::write(codex_skill_dir.join("prompt.md"), "live codex").expect("write live codex prompt");

    let state = create_test_state().expect("create test state");

    let imported = SkillService::import_from_apps(
        &state.db,
        vec![ImportSkillSelection {
            directory: "codex-skill".to_string(),
            apps: SkillApps {
                codex: true,
                ..Default::default()
            },
        }],
    )
    .expect("import skills");

    assert_eq!(imported.len(), 1, "expected exactly one imported skill");
    assert!(
        imported[0].apps.codex,
        "import should preserve the selected Codex app state"
    );
    assert_eq!(
        fs::read_to_string(codex_skill_dir.join("prompt.md")).expect("read live codex prompt"),
        "live codex",
        "import should not replace the app skill directory with SSOT contents"
    );
    assert!(
        !fs::symlink_metadata(&codex_skill_dir)
            .expect("read codex skill metadata")
            .file_type()
            .is_symlink(),
        "import should not replace the app skill directory with a managed symlink"
    );
}

#[test]
fn import_from_apps_rejects_traversal_directory() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    // `~/.claude/skills/../evil` 解析到 `~/.claude/evil`
    write_skill(&home.join(".claude").join("evil"), "Evil");
    write_skill(
        &home.join(".claude").join("skills").join(".hidden"),
        "Hidden",
    );
    write_skill(
        &home.join(".claude").join("skills").join(" padded"),
        "Padded",
    );
    write_skill(
        &home
            .join(".claude")
            .join("skills")
            .join("nested")
            .join("inner"),
        "Inner",
    );

    let state = create_test_state().expect("create test state");
    let claude_only = SkillApps {
        claude: true,
        ..Default::default()
    };
    let absolute = home.join(".claude").join("evil").display().to_string();
    let selections = [
        "../evil",
        absolute.as_str(),
        "nested/inner",
        ".hidden",
        " padded",
        "",
    ]
    .into_iter()
    .map(|directory| ImportSkillSelection {
        directory: directory.to_string(),
        apps: claude_only.clone(),
    })
    .collect();

    let imported = SkillService::import_from_apps(&state.db, selections).expect("import skills");

    assert!(
        imported.is_empty(),
        "invalid names should be ignored: {imported:?}"
    );
    assert!(
        !home.join(".cc-switch").join("evil").exists(),
        "nothing should be copied outside the SSOT"
    );
    let ssot_entries: Vec<_> = fs::read_dir(home.join(".cc-switch").join("skills"))
        .map(|entries| entries.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(
        ssot_entries.is_empty(),
        "nothing should be copied into the SSOT: {ssot_entries:?}"
    );
    assert!(
        state
            .db
            .get_all_installed_skills()
            .expect("query skills")
            .is_empty(),
        "no database rows should be written"
    );

    reset_test_fs();
}

#[test]
fn import_from_apps_links_into_newly_enabled_apps() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let claude_foo = home.join(".claude").join("skills").join("foo");
    write_skill(&claude_foo, "Foo");
    fs::write(claude_foo.join("prompt.md"), "original").expect("write prompt");

    let state = create_test_state().expect("create test state");
    let imported = SkillService::import_from_apps(
        &state.db,
        vec![ImportSkillSelection {
            directory: "foo".to_string(),
            apps: SkillApps {
                claude: true,
                codex: true,
                ..Default::default()
            },
        }],
    )
    .expect("import skills");

    assert_eq!(imported.len(), 1, "expected exactly one imported skill");
    assert!(
        home.join(".codex")
            .join("skills")
            .join("foo")
            .join("SKILL.md")
            .is_file(),
        "a newly enabled app should receive the imported skill"
    );
    assert!(
        !fs::symlink_metadata(&claude_foo)
            .expect("read claude skill metadata")
            .file_type()
            .is_symlink(),
        "the import source must not be replaced"
    );
    assert_eq!(
        fs::read_to_string(claude_foo.join("prompt.md")).expect("read claude prompt"),
        "original"
    );

    reset_test_fs();
}

#[test]
fn imported_openclaw_original_survives_sync_and_uninstall() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let openclaw_foo = home.join(".openclaw").join("skills").join("foo");
    write_skill(&openclaw_foo, "Foo");

    let state = create_test_state().expect("create test state");
    let imported = SkillService::import_from_apps(
        &state.db,
        vec![ImportSkillSelection {
            directory: "foo".to_string(),
            apps: SkillApps {
                claude: true,
                ..Default::default()
            },
        }],
    )
    .expect("import skills");
    assert_eq!(imported.len(), 1, "expected exactly one imported skill");

    SkillService::sync_to_app(&state.db, &AppType::OpenClaw).expect("reconcile openclaw skills");
    assert!(
        openclaw_foo.join("SKILL.md").is_file(),
        "the OpenClaw original (identical to the SSOT copy) must survive a sync"
    );

    SkillService::uninstall(&state.db, &imported[0].id).expect("uninstall skill");
    assert!(
        openclaw_foo.join("SKILL.md").is_file(),
        "the OpenClaw original must survive uninstalling the imported skill"
    );

    reset_test_fs();
}

#[test]
fn imported_openclaw_symlink_original_survives_sync_and_uninstall() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    // The `skills` CLI layout: the real skill lives elsewhere, OpenClaw only links to it.
    let real_foo = home.join("my-skills").join("foo");
    write_skill(&real_foo, "Foo");
    let openclaw_skills = home.join(".openclaw").join("skills");
    fs::create_dir_all(&openclaw_skills).expect("create openclaw skills dir");
    let openclaw_link = openclaw_skills.join("foo");
    symlink_dir(&real_foo, &openclaw_link);

    let state = create_test_state().expect("create test state");
    let imported = SkillService::import_from_apps(
        &state.db,
        vec![ImportSkillSelection {
            directory: "foo".to_string(),
            apps: SkillApps {
                claude: true,
                ..Default::default()
            },
        }],
    )
    .expect("import skills");
    assert_eq!(imported.len(), 1, "expected exactly one imported skill");

    SkillService::sync_to_app(&state.db, &AppType::OpenClaw).expect("reconcile openclaw skills");
    let metadata = fs::symlink_metadata(&openclaw_link)
        .expect("the OpenClaw link must survive a sync of an app that cannot enable skills");
    assert!(
        metadata.file_type().is_symlink(),
        "the link must stay a link"
    );
    assert!(
        openclaw_link.join("SKILL.md").is_file(),
        "the OpenClaw link must still resolve to the skill"
    );

    SkillService::uninstall(&state.db, &imported[0].id).expect("uninstall skill");
    assert!(
        fs::symlink_metadata(&openclaw_link).is_ok(),
        "the OpenClaw link must survive uninstalling the imported skill"
    );
    assert!(
        real_foo.join("SKILL.md").is_file(),
        "the link target must never be touched"
    );

    reset_test_fs();
}

#[test]
fn sync_to_app_removes_dangling_openclaw_link_of_managed_skill() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let ssot_foo = home.join(".cc-switch").join("skills").join("foo");
    write_skill(&ssot_foo, "Foo");
    let openclaw_skills = home.join(".openclaw").join("skills");
    fs::create_dir_all(&openclaw_skills).expect("create openclaw skills dir");
    let dangling = openclaw_skills.join("foo");
    symlink_dir(&home.join("gone").join("foo"), &dangling);

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&local_skill(
            "foo",
            "Foo",
            SkillApps {
                claude: true,
                ..Default::default()
            },
        ))
        .expect("save managed skill");

    SkillService::sync_to_app(&state.db, &AppType::OpenClaw).expect("reconcile openclaw skills");
    assert!(
        fs::symlink_metadata(&dangling).is_err(),
        "a dangling link in an app that cannot enable skills is still cleaned up"
    );
    assert!(ssot_foo.join("SKILL.md").is_file(), "SSOT copy is kept");

    reset_test_fs();
}

#[test]
fn sync_to_app_removes_disabled_and_orphaned_ssot_symlinks() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let ssot_dir = home.join(".cc-switch").join("skills");
    let disabled_skill = ssot_dir.join("disabled-skill");
    let orphan_skill = ssot_dir.join("orphan-skill");
    write_skill(&disabled_skill, "Disabled");
    write_skill(&orphan_skill, "Orphan");

    let opencode_skills_dir = home.join(".config").join("opencode").join("skills");
    fs::create_dir_all(&opencode_skills_dir).expect("create opencode skills dir");
    symlink_dir(&disabled_skill, &opencode_skills_dir.join("disabled-skill"));
    symlink_dir(&orphan_skill, &opencode_skills_dir.join("orphan-skill"));

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&InstalledSkill {
            id: "local:disabled-skill".to_string(),
            name: "Disabled".to_string(),
            description: None,
            directory: "disabled-skill".to_string(),
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps: SkillApps::default(),
            installed_at: 0,
            content_hash: None,
            updated_at: 0,
        })
        .expect("save disabled skill");

    SkillService::sync_to_app(&state.db, &AppType::OpenCode).expect("reconcile skills");

    assert!(
        !opencode_skills_dir.join("disabled-skill").exists(),
        "DB-known disabled skill should be removed from OpenCode live dir"
    );
    assert!(
        !opencode_skills_dir.join("orphan-skill").exists(),
        "orphaned symlink into SSOT should be cleaned up"
    );
}

fn local_skill(directory: &str, name: &str, apps: SkillApps) -> InstalledSkill {
    InstalledSkill {
        id: format!("local:{directory}"),
        name: name.to_string(),
        description: None,
        directory: directory.to_string(),
        repo_owner: None,
        repo_name: None,
        repo_branch: None,
        readme_url: None,
        apps,
        installed_at: 0,
        content_hash: None,
        updated_at: 0,
    }
}

#[test]
fn sync_to_app_preserves_foreign_symlinks_in_unified_mode() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    update_settings(AppSettings {
        skill_storage_location: SkillStorageLocation::Unified,
        ..Default::default()
    })
    .expect("switch to unified skill storage");

    let ssot_dir = home.join(".agents").join("skills");
    let foreign_skill = ssot_dir.join("foreign");
    let disabled_skill = ssot_dir.join("disabled-skill");
    write_skill(&foreign_skill, "Foreign");
    write_skill(&disabled_skill, "Disabled");

    let opencode_skills_dir = home.join(".config").join("opencode").join("skills");
    fs::create_dir_all(&opencode_skills_dir).expect("create opencode skills dir");
    let foreign_link = opencode_skills_dir.join("foreign");
    let gone_link = opencode_skills_dir.join("gone");
    let disabled_link = opencode_skills_dir.join("disabled-skill");
    symlink_dir(&foreign_skill, &foreign_link);
    symlink_dir(&ssot_dir.join("gone"), &gone_link);
    symlink_dir(&disabled_skill, &disabled_link);

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&local_skill(
            "disabled-skill",
            "Disabled",
            SkillApps::default(),
        ))
        .expect("save disabled skill");

    SkillService::sync_to_app(&state.db, &AppType::OpenCode).expect("reconcile skills");

    assert!(
        foreign_link.join("SKILL.md").is_file(),
        "a link created by another tool into the shared SSOT should survive"
    );
    assert!(
        fs::symlink_metadata(&gone_link).is_err(),
        "a dangling orphan link into the SSOT should be removed"
    );
    assert!(
        fs::symlink_metadata(&disabled_link).is_err(),
        "a DB-known skill disabled for the app should be removed in unified mode too"
    );
    assert!(
        foreign_skill.join("SKILL.md").is_file() && disabled_skill.join("SKILL.md").is_file(),
        "SSOT contents must never be touched"
    );

    reset_test_fs();
}

#[test]
fn sync_to_app_continues_after_missing_ssot_skill() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    write_skill(
        &home.join(".cc-switch").join("skills").join("b-present"),
        "B Present",
    );

    let opencode_only = SkillApps {
        opencode: true,
        ..Default::default()
    };
    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&local_skill(
            "a-missing",
            "A Missing",
            opencode_only.clone(),
        ))
        .expect("save missing skill");
    state
        .db
        .save_skill(&local_skill("b-present", "B Present", opencode_only))
        .expect("save present skill");

    let err = SkillService::sync_to_app(&state.db, &AppType::OpenCode)
        .expect_err("a skill missing from the SSOT should be reported");

    assert!(
        format!("{err:#}").contains("a-missing"),
        "error should name the failing skill: {err:#}"
    );
    assert!(
        home.join(".config")
            .join("opencode")
            .join("skills")
            .join("b-present")
            .join("SKILL.md")
            .is_file(),
        "skills after the failing one should still be synced"
    );

    reset_test_fs();
}

#[test]
fn uninstall_skill_creates_backup_before_removing_ssot() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let ssot_skill_dir = home.join(".cc-switch").join("skills").join("backup-skill");
    write_skill(&ssot_skill_dir, "Backup Skill");
    fs::write(ssot_skill_dir.join("prompt.md"), "backup me").expect("write prompt.md");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&InstalledSkill {
            id: "local:backup-skill".to_string(),
            name: "Backup Skill".to_string(),
            description: Some("Back me up before uninstall".to_string()),
            directory: "backup-skill".to_string(),
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps: SkillApps {
                claude: true,
                ..Default::default()
            },
            installed_at: 123,
            content_hash: None,
            updated_at: 0,
        })
        .expect("save skill");

    let result = SkillService::uninstall(&state.db, "local:backup-skill").expect("uninstall skill");
    let backup_path = result.backup_path.expect("backup path should be returned");
    let backup_dir = std::path::PathBuf::from(&backup_path);

    assert!(backup_dir.exists(), "backup directory should exist");
    assert!(
        backup_dir.join("skill").join("SKILL.md").exists(),
        "backup should include SKILL.md"
    );
    assert_eq!(
        fs::read_to_string(backup_dir.join("skill").join("prompt.md"))
            .expect("read backed up prompt"),
        "backup me"
    );

    let metadata: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(backup_dir.join("meta.json")).expect("read backup metadata"),
    )
    .expect("parse backup metadata");
    assert_eq!(metadata["skill"]["directory"], "backup-skill");
    assert_eq!(metadata["skill"]["name"], "Backup Skill");

    assert!(
        !ssot_skill_dir.exists(),
        "SSOT skill directory should be removed after uninstall"
    );
    assert!(
        state
            .db
            .get_installed_skill("local:backup-skill")
            .expect("query skill")
            .is_none(),
        "database row should be deleted after uninstall"
    );
}

#[test]
fn restore_skill_backup_restores_files_to_ssot_and_current_app() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let ssot_skill_dir = home.join(".cc-switch").join("skills").join("restore-skill");
    write_skill(&ssot_skill_dir, "Restore Skill");
    fs::write(ssot_skill_dir.join("prompt.md"), "restore me").expect("write prompt.md");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&InstalledSkill {
            id: "local:restore-skill".to_string(),
            name: "Restore Skill".to_string(),
            description: Some("Bring the files back".to_string()),
            directory: "restore-skill".to_string(),
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps: SkillApps {
                claude: true,
                ..Default::default()
            },
            installed_at: 456,
            content_hash: None,
            updated_at: 0,
        })
        .expect("save skill");

    let uninstall =
        SkillService::uninstall(&state.db, "local:restore-skill").expect("uninstall skill");
    let backup_id = std::path::Path::new(
        &uninstall
            .backup_path
            .expect("backup path should be returned on uninstall"),
    )
    .file_name()
    .expect("backup dir name")
    .to_string_lossy()
    .to_string();

    let restored = SkillService::restore_from_backup(&state.db, &backup_id, &AppType::Claude)
        .expect("restore from backup");

    assert_eq!(restored.directory, "restore-skill");
    assert!(restored.apps.claude, "restored skill should enable Claude");
    assert!(
        !restored.apps.codex && !restored.apps.gemini && !restored.apps.opencode,
        "restore should only enable the selected app"
    );
    assert!(
        home.join(".cc-switch")
            .join("skills")
            .join("restore-skill")
            .join("prompt.md")
            .exists(),
        "restored skill should exist in SSOT"
    );
    assert!(
        home.join(".claude")
            .join("skills")
            .join("restore-skill")
            .join("prompt.md")
            .exists(),
        "restored skill should sync to the selected app"
    );
    assert!(
        state
            .db
            .get_installed_skill("local:restore-skill")
            .expect("query restored skill")
            .is_some(),
        "restored skill should be written back to the database"
    );
}

#[test]
fn delete_skill_backup_removes_backup_directory() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let ssot_skill_dir = home
        .join(".cc-switch")
        .join("skills")
        .join("delete-backup-skill");
    write_skill(&ssot_skill_dir, "Delete Backup Skill");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&InstalledSkill {
            id: "local:delete-backup-skill".to_string(),
            name: "Delete Backup Skill".to_string(),
            description: Some("Remove my backup".to_string()),
            directory: "delete-backup-skill".to_string(),
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps: SkillApps {
                claude: true,
                ..Default::default()
            },
            installed_at: 789,
            content_hash: None,
            updated_at: 0,
        })
        .expect("save skill");

    let uninstall =
        SkillService::uninstall(&state.db, "local:delete-backup-skill").expect("uninstall skill");
    let backup_path = uninstall
        .backup_path
        .expect("backup path should be returned on uninstall");
    let backup_id = std::path::Path::new(&backup_path)
        .file_name()
        .expect("backup dir name")
        .to_string_lossy()
        .to_string();

    assert!(
        std::path::Path::new(&backup_path).exists(),
        "backup directory should exist before deletion"
    );

    SkillService::delete_backup(&backup_id).expect("delete backup");

    assert!(
        !std::path::Path::new(&backup_path).exists(),
        "backup directory should be removed"
    );
    assert!(
        SkillService::list_backups()
            .expect("list backups")
            .into_iter()
            .all(|entry| entry.backup_id != backup_id),
        "deleted backup should no longer appear in backup list"
    );
}

#[test]
fn migration_snapshot_overrides_multi_source_directory_inference() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    write_skill(
        &home.join(".claude").join("skills").join("demo-skill"),
        "Demo",
    );
    write_skill(
        &home
            .join(".config")
            .join("opencode")
            .join("skills")
            .join("demo-skill"),
        "Demo",
    );

    let state = create_test_state().expect("create test state");
    state
        .db
        .set_setting(
            "skills_ssot_migration_snapshot",
            r#"[{"directory":"demo-skill","app_type":"claude"}]"#,
        )
        .expect("seed migration snapshot");

    let count = migrate_skills_to_ssot(&state.db).expect("migrate skills to ssot");
    assert_eq!(count, 1, "expected one migrated skill");

    let skills = state.db.get_all_installed_skills().expect("get skills");
    let migrated = skills
        .values()
        .find(|skill| skill.directory == "demo-skill")
        .expect("migrated demo-skill");

    assert!(
        migrated.apps.claude,
        "legacy snapshot should preserve Claude enablement"
    );
    assert!(
        !migrated.apps.opencode,
        "migration should no longer infer OpenCode enablement from a duplicate directory alone"
    );
}

#[test]
fn install_from_zip_replaces_existing_ssot_dir() {
    use std::io::Write;

    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let zip_dir = tempfile::tempdir().expect("zip tempdir");
    let zip_path = zip_dir.path().join("foo.zip");
    let mut writer = zip::ZipWriter::new(fs::File::create(&zip_path).expect("create zip"));
    writer
        .start_file("foo/SKILL.md", zip::write::SimpleFileOptions::default())
        .expect("start zip entry");
    writer
        .write_all(b"---\nname: foo\ndescription: v2\n---\n")
        .expect("write zip entry");
    writer.finish().expect("finish zip");

    let ssot_dir = home.join(".cc-switch").join("skills");
    let ssot_skill_dir = ssot_dir.join("foo");
    fs::create_dir_all(&ssot_skill_dir).expect("create stale ssot dir");
    fs::write(
        ssot_skill_dir.join("SKILL.md"),
        "---\nname: foo\ndescription: v1\n---\n",
    )
    .expect("write stale SKILL.md");
    fs::write(ssot_skill_dir.join("stale.md"), "v1 only").expect("write stale file");

    let state = create_test_state().expect("create test state");
    let installed = SkillService::install_from_zip(&state.db, &zip_path, &AppType::OpenCode)
        .expect("install from zip");

    assert_eq!(installed.len(), 1, "expected exactly one installed skill");
    assert_eq!(installed[0].directory, "foo");
    assert_eq!(
        fs::read_to_string(ssot_skill_dir.join("SKILL.md")).expect("read SSOT SKILL.md"),
        "---\nname: foo\ndescription: v2\n---\n",
        "SSOT should hold the ZIP's version"
    );
    assert!(
        !ssot_skill_dir.join("stale.md").exists(),
        "files of the replaced directory should be gone"
    );
    let leftovers: Vec<String> = fs::read_dir(&ssot_dir)
        .expect("read SSOT dir")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .to_string()
        })
        .filter(|name| name.starts_with(".foo.tmp-") || name.starts_with(".foo.old-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "no staging/old siblings should remain, found {leftovers:?}"
    );

    reset_test_fs();
}

/// SSOT 中的 `foo` 仅对 Claude 启用（以符号链接同步），Codex 目录里另有一个
/// 用户自己维护、内容不同的同名真实目录。返回 (SSOT 目录, Claude 链接, Codex 目录)。
fn seed_claude_only_skill_with_foreign_codex_dir(
    home: &std::path::Path,
    state: &cc_switch_lib::AppState,
) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let ssot_skill = home.join(".cc-switch").join("skills").join("foo");
    write_skill(&ssot_skill, "Foo");
    fs::write(ssot_skill.join("prompt.md"), "content A").expect("write SSOT prompt");

    let claude_skills = home.join(".claude").join("skills");
    fs::create_dir_all(&claude_skills).expect("create claude skills dir");
    let claude_link = claude_skills.join("foo");
    symlink_dir(&ssot_skill, &claude_link);

    let codex_foo = home.join(".codex").join("skills").join("foo");
    write_skill(&codex_foo, "Foo");
    fs::write(codex_foo.join("prompt.md"), "content B").expect("write codex prompt");

    state
        .db
        .save_skill(&local_skill(
            "foo",
            "Foo",
            SkillApps {
                claude: true,
                ..Default::default()
            },
        ))
        .expect("save claude-only skill");

    (ssot_skill, claude_link, codex_foo)
}

#[test]
fn uninstall_keeps_foreign_same_named_dir_in_other_apps() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let state = create_test_state().expect("create test state");
    let (ssot_skill, claude_link, codex_foo) =
        seed_claude_only_skill_with_foreign_codex_dir(home, &state);

    SkillService::uninstall(&state.db, "local:foo").expect("uninstall skill");

    assert_eq!(
        fs::read_to_string(codex_foo.join("prompt.md")).expect("read codex prompt"),
        "content B",
        "a same-named directory CC Switch did not create must survive uninstall"
    );
    assert!(
        fs::symlink_metadata(&claude_link).is_err(),
        "the Claude entry placed by CC Switch should be removed"
    );
    assert!(!ssot_skill.exists(), "the SSOT copy should be removed");

    reset_test_fs();
}

#[test]
fn sync_to_app_keeps_foreign_real_dir_for_disabled_skill() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let state = create_test_state().expect("create test state");
    let (ssot_skill, _claude_link, codex_foo) =
        seed_claude_only_skill_with_foreign_codex_dir(home, &state);

    SkillService::sync_to_app(&state.db, &AppType::Codex).expect("reconcile codex skills");

    assert_eq!(
        fs::read_to_string(codex_foo.join("prompt.md")).expect("read codex prompt"),
        "content B",
        "a same-named directory whose content differs from the SSOT copy must be kept"
    );
    assert!(
        ssot_skill.join("prompt.md").is_file(),
        "SSOT contents must never be touched"
    );

    reset_test_fs();
}

#[test]
fn sync_to_app_removes_disabled_identical_copy() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let state = create_test_state().expect("create test state");
    let (ssot_skill, _claude_link, codex_foo) =
        seed_claude_only_skill_with_foreign_codex_dir(home, &state);
    fs::write(codex_foo.join("prompt.md"), "content A").expect("make codex copy identical");

    SkillService::sync_to_app(&state.db, &AppType::Codex).expect("reconcile codex skills");

    assert!(
        fs::symlink_metadata(&codex_foo).is_err(),
        "a disabled copy identical to the SSOT copy was placed by CC Switch and should be removed"
    );
    assert!(
        ssot_skill.join("prompt.md").is_file(),
        "SSOT contents must never be touched"
    );

    reset_test_fs();
}

#[test]
fn toggle_app_off_removes_entry_from_app() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let state = create_test_state().expect("create test state");
    let (ssot_skill, claude_link, _codex_foo) =
        seed_claude_only_skill_with_foreign_codex_dir(home, &state);

    SkillService::toggle_app(&state.db, "local:foo", &AppType::Claude, false)
        .expect("disable skill for claude");

    assert!(
        fs::symlink_metadata(&claude_link).is_err(),
        "disabling a skill should remove its entry from that app"
    );
    assert!(ssot_skill.join("SKILL.md").is_file(), "SSOT copy is kept");

    reset_test_fs();
}

#[test]
fn sync_to_app_keeps_disabled_dir_with_self_referencing_links() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let state = create_test_state().expect("create test state");
    let (ssot_skill, _claude_link, codex_foo) =
        seed_claude_only_skill_with_foreign_codex_dir(home, &state);
    fs::write(codex_foo.join("prompt.md"), "content A").expect("match SSOT content");
    // Following these links while hashing would walk 2^40 paths before ELOOP stops it.
    symlink_dir(std::path::Path::new("."), &codex_foo.join("loop-a"));
    symlink_dir(std::path::Path::new("."), &codex_foo.join("loop-b"));

    SkillService::sync_to_app(&state.db, &AppType::Codex).expect("reconcile codex skills");

    assert_eq!(
        fs::read_to_string(codex_foo.join("prompt.md")).expect("read codex prompt"),
        "content A",
        "a directory with links inside was not copied by CC Switch and must be kept"
    );
    assert!(
        ssot_skill.join("prompt.md").is_file(),
        "SSOT contents must never be touched"
    );

    reset_test_fs();
}

fn use_copy_sync_method() {
    let mut settings = serde_json::to_value(AppSettings::default()).expect("serialize settings");
    settings["skillSyncMethod"] = serde_json::json!("copy");
    update_settings(serde_json::from_value(settings).expect("deserialize settings"))
        .expect("switch to copy sync");
}

/// Copy 模式下 `foo` 先对 Claude 和 Codex 启用并同步出 Codex 的复制副本（内容 v1，
/// `edit_copy` 给出时随后被用户改写），然后 SSOT 内容变为 v2、Codex 被禁用
/// （如同云同步下载了另一台设备的状态）。返回 Codex 中的副本路径。
fn seed_codex_copy_then_disable_with_new_ssot_content(
    home: &std::path::Path,
    state: &cc_switch_lib::AppState,
    edit_copy: Option<&str>,
) -> std::path::PathBuf {
    use_copy_sync_method();
    let ssot_skill = home.join(".cc-switch").join("skills").join("foo");
    write_skill(&ssot_skill, "Foo");
    fs::write(ssot_skill.join("prompt.md"), "v1").expect("write SSOT prompt");
    state
        .db
        .save_skill(&local_skill(
            "foo",
            "Foo",
            SkillApps {
                claude: true,
                codex: true,
                ..Default::default()
            },
        ))
        .expect("save skill enabled for claude and codex");

    SkillService::sync_to_app(&state.db, &AppType::Codex).expect("copy skill into codex");
    let codex_foo = home.join(".codex").join("skills").join("foo");
    let metadata = fs::symlink_metadata(&codex_foo).expect("codex copy exists");
    assert!(
        metadata.is_dir() && !metadata.file_type().is_symlink(),
        "copy mode must place a real directory"
    );
    if let Some(content) = edit_copy {
        fs::write(codex_foo.join("prompt.md"), content).expect("edit codex copy");
    }

    fs::write(ssot_skill.join("prompt.md"), "v2").expect("update SSOT prompt");
    state
        .db
        .save_skill(&local_skill(
            "foo",
            "Foo",
            SkillApps {
                claude: true,
                ..Default::default()
            },
        ))
        .expect("disable skill for codex");

    codex_foo
}

#[test]
fn sync_to_app_removes_disabled_copy_after_ssot_content_changed() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let state = create_test_state().expect("create test state");
    let codex_foo = seed_codex_copy_then_disable_with_new_ssot_content(home, &state, None);

    SkillService::sync_to_app(&state.db, &AppType::Codex).expect("reconcile codex skills");

    assert!(
        fs::symlink_metadata(&codex_foo).is_err(),
        "a stale CC Switch copy of a skill disabled for Codex must be removed"
    );

    reset_test_fs();
}

#[test]
fn uninstall_removes_stale_copy_in_disabled_app() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let state = create_test_state().expect("create test state");
    let codex_foo = seed_codex_copy_then_disable_with_new_ssot_content(home, &state, None);

    SkillService::uninstall(&state.db, "local:foo").expect("uninstall skill");

    assert!(
        fs::symlink_metadata(&codex_foo).is_err(),
        "uninstall must remove a stale CC Switch copy in an app where the skill is disabled"
    );

    reset_test_fs();
}

#[test]
fn sync_to_app_keeps_edited_copy_in_disabled_app() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let state = create_test_state().expect("create test state");
    let codex_foo =
        seed_codex_copy_then_disable_with_new_ssot_content(home, &state, Some("edited"));

    SkillService::sync_to_app(&state.db, &AppType::Codex).expect("reconcile codex skills");

    assert_eq!(
        fs::read_to_string(codex_foo.join("prompt.md")).expect("read codex prompt"),
        "edited",
        "a copy the user edited after CC Switch placed it must be kept"
    );

    reset_test_fs();
}

#[test]
fn import_from_app_copy_does_not_carry_ownership_marker_into_ssot() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let codex_foo = home.join(".codex").join("skills").join("foo");
    write_skill(&codex_foo, "Foo");
    fs::write(codex_foo.join(".cc-switch-managed"), "stale").expect("write marker");

    let state = create_test_state().expect("create test state");
    let imported = SkillService::import_from_apps(
        &state.db,
        vec![ImportSkillSelection {
            directory: "foo".to_string(),
            apps: SkillApps {
                codex: true,
                ..Default::default()
            },
        }],
    )
    .expect("import skills");
    assert_eq!(imported.len(), 1, "expected exactly one imported skill");

    let ssot_foo = home.join(".cc-switch").join("skills").join("foo");
    assert!(
        ssot_foo.join("SKILL.md").is_file(),
        "skill copied into SSOT"
    );
    assert!(
        fs::symlink_metadata(ssot_foo.join(".cc-switch-managed")).is_err(),
        "the ownership marker of an app copy must never reach the SSOT"
    );

    reset_test_fs();
}
