use std::fs;

use cc_switch_lib::{
    migrate_skills_to_ssot, AppType, ImportSkillSelection, InstalledSkill, SkillApps, SkillService,
};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, TestEnv};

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
    let _env = TestEnv::new();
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
    let _env = TestEnv::new();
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
fn sync_to_app_removes_disabled_and_orphaned_ssot_symlinks() {
    let _env = TestEnv::new();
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

fn codex_only_skill(directory: &str, content_hash: Option<String>) -> InstalledSkill {
    InstalledSkill {
        id: format!("local:{directory}"),
        name: directory.to_string(),
        description: None,
        directory: directory.to_string(),
        repo_owner: None,
        repo_name: None,
        repo_branch: None,
        readme_url: None,
        apps: SkillApps {
            codex: true,
            ..Default::default()
        },
        installed_at: 0,
        content_hash,
        updated_at: 0,
    }
}

#[test]
fn sync_to_app_keeps_user_directory_that_shares_a_managed_name() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let ssot_skill = home.join(".cc-switch").join("skills").join("foo");
    write_skill(&ssot_skill, "Managed foo");
    let hash = SkillService::compute_dir_hash(&ssot_skill).expect("hash ssot");

    let claude_skills = home.join(".claude").join("skills");
    let user_copy = claude_skills.join("foo");
    write_skill(&user_copy, "My own foo");
    fs::write(user_copy.join("notes.md"), "hand edited").expect("write user file");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&codex_only_skill("foo", Some(hash)))
        .expect("save skill");

    SkillService::sync_to_app(&state.db, &AppType::Claude).expect("reconcile claude");

    assert!(
        user_copy.join("notes.md").exists(),
        "a user-owned directory with a managed name must survive sync_to_app"
    );
    let unmanaged = SkillService::scan_unmanaged(&state.db).expect("scan unmanaged");
    let entry = unmanaged
        .iter()
        .find(|s| s.directory == "foo")
        .expect("conflicting directory is listed");
    assert!(entry.conflict, "listed as a conflict");
    assert!(entry.found_in.iter().any(|f| f == "claude"));
}

#[test]
fn sync_to_app_still_removes_symlink_and_identical_copy_of_disabled_skill() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let ssot = home.join(".cc-switch").join("skills");
    write_skill(&ssot.join("linked"), "Linked");
    write_skill(&ssot.join("copied"), "Copied");
    let copied_hash = SkillService::compute_dir_hash(&ssot.join("copied")).expect("hash");

    let claude_skills = home.join(".claude").join("skills");
    fs::create_dir_all(&claude_skills).expect("create claude skills dir");
    symlink_dir(&ssot.join("linked"), &claude_skills.join("linked"));
    write_skill(&claude_skills.join("copied"), "Copied");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&codex_only_skill("linked", None))
        .expect("save linked");
    state
        .db
        .save_skill(&codex_only_skill("copied", Some(copied_hash)))
        .expect("save copied");

    SkillService::sync_to_app(&state.db, &AppType::Claude).expect("reconcile claude");

    assert!(!claude_skills.join("linked").exists(), "symlink removed");
    assert!(
        !claude_skills.join("copied").exists(),
        "hash-identical copy removed"
    );
}

#[test]
fn install_from_zip_backs_up_ssot_directory_without_db_row() {
    use std::io::Write;

    let _env = TestEnv::new();
    let home = ensure_test_home();

    let ssot_foo = home.join(".cc-switch").join("skills").join("foo");
    write_skill(&ssot_foo, "Old foo");
    fs::write(ssot_foo.join("notes.txt"), "hand placed").expect("write notes");

    let zip_path = home.join("foo.zip");
    {
        let file = fs::File::create(&zip_path).expect("create zip");
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("foo/SKILL.md", options)
            .expect("start entry");
        zip.write_all(b"---\nname: New foo\ndescription: from zip\n---\n")
            .expect("write entry");
        zip.finish().expect("finish zip");
    }

    let state = create_test_state().expect("create test state");
    let installed = SkillService::install_from_zip(&state.db, &zip_path, &AppType::Claude)
        .expect("install from zip");
    assert_eq!(installed.len(), 1);

    let skill_md = fs::read_to_string(ssot_foo.join("SKILL.md")).expect("read SKILL.md");
    assert!(skill_md.contains("New foo"), "zip content installed");
    assert!(!ssot_foo.join("notes.txt").exists());

    let backups = SkillService::list_backups().expect("list backups");
    let backup = backups
        .iter()
        .find(|b| b.skill.directory == "foo")
        .expect("orphan SSOT directory was backed up");
    assert!(
        std::path::Path::new(&backup.backup_path)
            .join("skill")
            .join("notes.txt")
            .exists(),
        "backup keeps the original files"
    );
}

#[test]
fn uninstall_skill_creates_backup_before_removing_ssot() {
    let _env = TestEnv::new();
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
    let _env = TestEnv::new();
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
    let _env = TestEnv::new();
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
    let _env = TestEnv::new();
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

fn skill_row(id: &str, directory: &str) -> InstalledSkill {
    InstalledSkill {
        id: id.to_string(),
        name: "Hostile".to_string(),
        description: None,
        directory: directory.to_string(),
        repo_owner: None,
        repo_name: None,
        repo_branch: None,
        readme_url: None,
        apps: SkillApps {
            claude: true,
            ..Default::default()
        },
        installed_at: 1,
        content_hash: None,
        updated_at: 0,
    }
}

#[test]
fn uninstall_rejects_traversal_directory_from_db_without_touching_fs() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    // A directory outside the skills roots that hostile rows point at.
    let victim = home.join("victim");
    write_skill(&victim, "Victim");
    fs::write(victim.join("keep.txt"), "keep").expect("write victim file");
    let ssot_dir = home.join(".cc-switch").join("skills");
    fs::create_dir_all(&ssot_dir).expect("create ssot");
    fs::create_dir_all(home.join(".claude").join("skills")).expect("create app dir");

    let state = create_test_state().expect("create test state");
    let absolute = victim.to_string_lossy().to_string();
    let hostile = [
        ("hostile:dotdot", "../../victim"),
        ("hostile:abs", absolute.as_str()),
        ("hostile:mixed", "a/../../victim"),
        ("hostile:parent", ".."),
        ("hostile:backslash", "..\\..\\victim"),
    ];

    for (id, directory) in hostile {
        state
            .db
            .save_skill(&skill_row(id, directory))
            .expect("save hostile skill row");
        // Upstream design: an invalid directory skips every filesystem operation
        // but still deletes the DB row, so a poisoned row can always be removed
        // from the UI without touching paths outside the skills root.
        let result = SkillService::uninstall(&state.db, id)
            .expect("uninstall drops a traversal row without touching the filesystem");
        assert!(
            result.backup_path.is_none(),
            "no backup for a traversal directory"
        );
        assert!(
            state.db.get_installed_skill(id).expect("query").is_none(),
            "row is deleted even though file cleanup was skipped"
        );
        assert!(
            victim.join("keep.txt").exists(),
            "uninstall of {directory} must not delete outside the skills root"
        );

        let err = SkillService::remove_from_app(directory, &AppType::Claude)
            .expect_err("remove_from_app must reject a traversal directory");
        assert!(
            err.to_string().contains("Invalid skill directory"),
            "unexpected error for {directory}: {err}"
        );
        assert!(victim.join("keep.txt").exists());

        assert!(
            SkillService::sync_to_app_dir(directory, &AppType::Claude).is_err(),
            "sync_to_app_dir must reject {directory}"
        );
    }

    assert!(
        fs::read_dir(&ssot_dir).expect("read ssot").next().is_none(),
        "nothing should be copied into the SSOT for hostile rows"
    );
    let backup_dir = home.join(".cc-switch").join("skill-backups");
    assert!(
        !backup_dir.exists()
            || fs::read_dir(&backup_dir)
                .expect("read backups")
                .next()
                .is_none(),
        "no backup should be taken of a path outside the skills root"
    );

    // Bulk sync skips hostile rows instead of failing or escaping.
    for (id, directory) in hostile {
        state
            .db
            .save_skill(&skill_row(id, directory))
            .expect("re-save hostile skill row");
    }
    SkillService::sync_to_app(&state.db, &AppType::Claude).expect("bulk sync skips hostile rows");
    assert!(victim.join("keep.txt").exists());
}

#[test]
fn uninstall_still_removes_valid_skill_after_directory_validation() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let ssot_skill_dir = home.join(".cc-switch").join("skills").join("valid-skill");
    write_skill(&ssot_skill_dir, "Valid");
    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&skill_row("local:valid-skill", "valid-skill"))
        .expect("save skill");
    SkillService::sync_to_app_dir("valid-skill", &AppType::Claude).expect("sync to claude");
    let app_skill = home.join(".claude").join("skills").join("valid-skill");
    assert!(app_skill.join("SKILL.md").exists());

    SkillService::uninstall(&state.db, "local:valid-skill").expect("uninstall valid skill");
    assert!(!ssot_skill_dir.exists());
    assert!(!app_skill.exists() && !app_skill.is_symlink());
}

#[test]
fn restore_from_backup_rejects_traversal_directory_in_metadata() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let ssot_skill_dir = home.join(".cc-switch").join("skills").join("meta-skill");
    write_skill(&ssot_skill_dir, "Meta");
    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&skill_row("local:meta-skill", "meta-skill"))
        .expect("save skill");

    let backup_path = SkillService::uninstall(&state.db, "local:meta-skill")
        .expect("uninstall skill")
        .backup_path
        .expect("backup path");
    let backup_dir = std::path::PathBuf::from(&backup_path);
    let backup_id = backup_dir
        .file_name()
        .expect("backup id")
        .to_string_lossy()
        .to_string();

    // Tamper with the metadata so restore would copy outside the SSOT root.
    let meta_path = backup_dir.join("meta.json");
    let mut metadata: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&meta_path).expect("read meta"))
            .expect("parse meta");
    metadata["skill"]["directory"] = serde_json::Value::String("../../escaped".to_string());
    fs::write(
        &meta_path,
        serde_json::to_string(&metadata).expect("serialize meta"),
    )
    .expect("write meta");

    let err = SkillService::restore_from_backup(&state.db, &backup_id, &AppType::Claude)
        .expect_err("restore must reject a traversal directory");
    assert!(err.to_string().contains("Invalid skill directory"), "{err}");
    assert!(!home.join("escaped").exists());
    assert!(!home.join(".cc-switch").join("escaped").exists());
    assert!(
        state
            .db
            .get_all_installed_skills()
            .expect("list skills")
            .is_empty(),
        "no row should be written"
    );
}

// ---------- CCS-064: ownership before delete / replace ----------

fn claude_only_skill(directory: &str, content_hash: Option<String>) -> InstalledSkill {
    InstalledSkill {
        apps: SkillApps {
            claude: true,
            ..Default::default()
        },
        ..codex_only_skill(directory, content_hash)
    }
}

fn conflict_backups(home: &std::path::Path) -> Vec<std::path::PathBuf> {
    let root = home.join(".cc-switch").join("skill-conflict-backups");
    match fs::read_dir(&root) {
        Ok(entries) => entries.map(|e| e.expect("entry").path()).collect(),
        Err(_) => Vec::new(),
    }
}

#[test]
fn uninstall_keeps_unmanaged_same_name_dirs_and_reports_them() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let ssot = home.join(".cc-switch").join("skills").join("pdf");
    write_skill(&ssot, "Managed pdf");
    let hash = SkillService::compute_dir_hash(&ssot).expect("hash");

    let claude_skills = home.join(".claude").join("skills");
    fs::create_dir_all(&claude_skills).expect("claude skills dir");
    symlink_dir(&ssot, &claude_skills.join("pdf"));

    // Hand-written skills with the same name in Codex and OpenClaw.
    let codex_pdf = home.join(".codex").join("skills").join("pdf");
    write_skill(&codex_pdf, "My own pdf");
    fs::write(codex_pdf.join("notes.md"), "mine").expect("write notes");
    let openclaw_pdf = home.join(".openclaw").join("skills").join("pdf");
    write_skill(&openclaw_pdf, "OpenClaw pdf");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&claude_only_skill("pdf", Some(hash)))
        .expect("save skill");

    let result = SkillService::uninstall(&state.db, "local:pdf").expect("uninstall");

    assert!(
        fs::symlink_metadata(claude_skills.join("pdf")).is_err(),
        "the managed Claude link is removed"
    );
    assert_eq!(
        fs::read_to_string(codex_pdf.join("notes.md")).expect("codex notes"),
        "mine",
        "the user's Codex skill survives uninstall"
    );
    assert!(openclaw_pdf.join("SKILL.md").exists());
    for kept in [&codex_pdf, &openclaw_pdf] {
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.contains(&kept.display().to_string())),
            "{} is reported in warnings: {:?}",
            kept.display(),
            result.warnings
        );
    }
}

#[test]
fn uninstall_still_removes_legacy_and_marked_copies() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let ssot = home.join(".cc-switch").join("skills").join("pdf");
    write_skill(&ssot, "Managed pdf");
    let hash = SkillService::compute_dir_hash(&ssot).expect("hash");

    // Codex: a legacy copy without the marker but with identical content.
    let codex_pdf = home.join(".codex").join("skills").join("pdf");
    write_skill(&codex_pdf, "Managed pdf");
    // Claude: an older managed copy, different content, but marked.
    let claude_pdf = home.join(".claude").join("skills").join("pdf");
    write_skill(&claude_pdf, "Older managed pdf");
    fs::write(claude_pdf.join(".cc-switch-managed"), b"").expect("marker");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&claude_only_skill("pdf", Some(hash)))
        .expect("save skill");

    let result = SkillService::uninstall(&state.db, "local:pdf").expect("uninstall");

    assert!(!codex_pdf.exists(), "legacy identical copy is cleaned up");
    assert!(!claude_pdf.exists(), "marked copy is cleaned up");
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
}

#[test]
fn enabling_over_an_unmanaged_dir_backs_it_up_first() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let ssot = home.join(".cc-switch").join("skills").join("pdf");
    write_skill(&ssot, "Managed pdf");
    let hash = SkillService::compute_dir_hash(&ssot).expect("hash");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&InstalledSkill {
            apps: SkillApps::default(),
            ..codex_only_skill("pdf", Some(hash))
        })
        .expect("save skill");

    for (app, dir) in [
        (AppType::Claude, home.join(".claude").join("skills")),
        (AppType::Codex, home.join(".codex").join("skills")),
    ] {
        let user_pdf = dir.join("pdf");
        write_skill(&user_pdf, "My own pdf");
        fs::write(user_pdf.join("notes.md"), app.as_str()).expect("write notes");

        SkillService::toggle_app(&state.db, "local:pdf", &app, true).expect("enable");

        let backup = conflict_backups(home)
            .into_iter()
            .find(|p| {
                p.file_name().is_some_and(|n| {
                    n.to_string_lossy()
                        .starts_with(&format!("{}-pdf-", app.as_str()))
                })
            })
            .unwrap_or_else(|| panic!("{} dir was backed up", app.as_str()));
        assert_eq!(
            fs::read_to_string(backup.join("notes.md")).expect("backed-up notes"),
            app.as_str(),
            "the backup holds the user's files"
        );
        let synced = fs::read_to_string(user_pdf.join("SKILL.md")).expect("synced SKILL.md");
        assert!(synced.contains("Managed pdf"), "managed skill now in place");
    }
}

/// Review B19: in the default CcSwitch storage mode `~/.agents/skills` is
/// another tool's store (`npx skills`). A link into it with different
/// content is not ours: uninstall keeps and reports it, enable backs it up.
#[test]
fn foreign_link_into_agents_skills_is_not_owned_in_ccswitch_mode() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let ssot = home.join(".cc-switch").join("skills").join("pdf");
    write_skill(&ssot, "Managed pdf");
    let hash = SkillService::compute_dir_hash(&ssot).expect("hash");

    let foreign = home.join(".agents").join("skills").join("pdf");
    write_skill(&foreign, "npx skills pdf");
    let claude_skills = home.join(".claude").join("skills");
    fs::create_dir_all(&claude_skills).expect("claude skills dir");
    let claude_pdf = claude_skills.join("pdf");
    symlink_dir(&foreign, &claude_pdf);

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&InstalledSkill {
            apps: SkillApps::default(),
            ..codex_only_skill("pdf", Some(hash.clone()))
        })
        .expect("save skill");

    // Enable: the foreign link is moved to a conflict backup, not replaced.
    SkillService::toggle_app(&state.db, "local:pdf", &AppType::Claude, true).expect("enable");
    let backup = conflict_backups(home)
        .into_iter()
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("claude-pdf-"))
        })
        .expect("foreign link was backed up");
    assert!(
        fs::read_to_string(backup.join("SKILL.md"))
            .expect("backup resolves to the foreign skill")
            .contains("npx skills pdf"),
        "the backup is the foreign link"
    );
    assert!(fs::read_to_string(foreign.join("SKILL.md"))
        .expect("foreign skill")
        .contains("npx skills pdf"));
    assert!(fs::read_to_string(claude_pdf.join("SKILL.md"))
        .expect("managed skill")
        .contains("Managed pdf"));

    // Uninstall: put a foreign link back; it survives and is reported.
    SkillService::toggle_app(&state.db, "local:pdf", &AppType::Claude, false).expect("disable");
    assert!(
        fs::symlink_metadata(&claude_pdf).is_err(),
        "managed entry removed"
    );
    symlink_dir(&foreign, &claude_pdf);
    let result = SkillService::uninstall(&state.db, "local:pdf").expect("uninstall");
    assert!(
        fs::symlink_metadata(&claude_pdf).is_ok(),
        "the foreign link survives uninstall"
    );
    assert!(foreign.join("SKILL.md").exists(), "foreign store untouched");
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.contains(&claude_pdf.display().to_string())),
        "the foreign link is reported: {:?}",
        result.warnings
    );
}

#[test]
fn disabling_keeps_an_unmanaged_same_name_dir() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let ssot = home.join(".cc-switch").join("skills").join("pdf");
    write_skill(&ssot, "Managed pdf");
    let user_pdf = home.join(".codex").join("skills").join("pdf");
    write_skill(&user_pdf, "My own pdf");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&codex_only_skill("pdf", None))
        .expect("save skill");

    SkillService::toggle_app(&state.db, "local:pdf", &AppType::Codex, false).expect("disable");

    let md = fs::read_to_string(user_pdf.join("SKILL.md")).expect("user SKILL.md");
    assert!(md.contains("My own pdf"), "disable must not delete it");
    let row = state
        .db
        .get_installed_skill("local:pdf")
        .expect("query")
        .expect("row");
    assert!(!row.apps.codex, "the DB still records the disable");
}

#[test]
fn real_openclaw_skill_survives_sync_to_app_for_every_app() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let ssot = home.join(".cc-switch").join("skills").join("pdf");
    write_skill(&ssot, "Managed pdf");
    let hash = SkillService::compute_dir_hash(&ssot).expect("hash");
    let openclaw_pdf = home.join(".openclaw").join("skills").join("pdf");
    write_skill(&openclaw_pdf, "OpenClaw's own pdf");
    fs::write(openclaw_pdf.join("notes.md"), "keep").expect("write notes");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&claude_only_skill("pdf", Some(hash)))
        .expect("save skill");

    for app in AppType::all() {
        SkillService::sync_to_app(&state.db, &app)
            .unwrap_or_else(|e| panic!("sync {}: {e:#}", app.as_str()));
    }

    assert_eq!(
        fs::read_to_string(openclaw_pdf.join("notes.md")).expect("notes"),
        "keep"
    );
    let md = fs::read_to_string(openclaw_pdf.join("SKILL.md")).expect("SKILL.md");
    assert!(md.contains("OpenClaw's own pdf"));
}
