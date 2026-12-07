use std::fs;

use cc_switch_lib::{
    migrate_skills_to_ssot, update_settings, AppSettings, AppType, ImportSkillSelection,
    InstalledSkill, SkillApps, SkillService,
};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, lock_test_mutex, reset_test_fs};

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
    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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
fn sync_to_app_removes_disabled_and_orphaned_ssot_symlinks() {
    let _guard = lock_test_mutex();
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

#[test]
fn uninstall_skill_creates_backup_before_removing_ssot() {
    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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

fn traversal_skill_row(id: &str) -> InstalledSkill {
    InstalledSkill {
        id: id.to_string(),
        name: "Victim".to_string(),
        description: None,
        directory: "../../victim".to_string(),
        repo_owner: None,
        repo_name: None,
        repo_branch: None,
        readme_url: None,
        apps: SkillApps {
            claude: true,
            ..Default::default()
        },
        installed_at: 0,
        content_hash: None,
        updated_at: 0,
    }
}

#[test]
fn uninstall_rejects_traversal_directory_and_keeps_outside_dir() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();

    // `<home>/.cc-switch/skills/../../victim` 和 `<home>/.claude/skills/../../victim`
    // 都指向 `<home>/victim`，即 skills 根目录之外的目录。
    let victim = home.join("victim");
    let _ = fs::remove_dir_all(&victim);
    fs::create_dir_all(&victim).expect("create victim dir");
    fs::write(victim.join("file.txt"), "keep me").expect("write victim file");
    fs::write(victim.join("SKILL.md"), "---\nname: Victim\n---\n").expect("write victim SKILL.md");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&traversal_skill_row("local:victim"))
        .expect("save traversal row");

    let err = SkillService::uninstall(&state.db, "local:victim")
        .expect_err("uninstall must reject a traversal directory");
    assert!(
        err.to_string().contains("../../victim"),
        "error should name the offending directory: {err}"
    );

    let err = SkillService::toggle_app(&state.db, "local:victim", &AppType::Claude, false)
        .expect_err("toggle off must reject a traversal directory");
    assert!(err.to_string().contains("../../victim"), "{err}");
    let err = SkillService::toggle_app(&state.db, "local:victim", &AppType::Codex, true)
        .expect_err("toggle on must reject a traversal directory");
    assert!(err.to_string().contains("../../victim"), "{err}");

    assert_eq!(
        fs::read_to_string(victim.join("file.txt")).expect("victim file must survive"),
        "keep me"
    );
    let backups = home.join(".cc-switch").join("skill-backups");
    let backup_count = fs::read_dir(&backups)
        .map(|entries| entries.count())
        .unwrap_or(0);
    assert_eq!(
        backup_count, 0,
        "no backup of the outside dir may be created"
    );
    assert!(
        !fs::symlink_metadata(&victim)
            .expect("victim metadata")
            .file_type()
            .is_symlink(),
        "the outside dir must not be replaced by a link"
    );
    assert!(
        state
            .db
            .get_installed_skill("local:victim")
            .expect("query row")
            .is_some(),
        "the rejected row must stay in the DB so the user can inspect it"
    );

    let _ = fs::remove_dir_all(&victim);
}

#[test]
fn sync_to_app_skips_invalid_directory_rows() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();

    let ssot_dir = home.join(".cc-switch").join("skills");
    write_skill(&ssot_dir.join("good-skill"), "Good");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&traversal_skill_row("local:victim"))
        .expect("save traversal row");
    state
        .db
        .save_skill(&InstalledSkill {
            id: "local:good-skill".to_string(),
            name: "Good".to_string(),
            description: None,
            directory: "good-skill".to_string(),
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps: SkillApps {
                claude: true,
                ..Default::default()
            },
            installed_at: 0,
            content_hash: None,
            updated_at: 0,
        })
        .expect("save good row");

    SkillService::sync_to_app(&state.db, &AppType::Claude)
        .expect("an invalid row must not abort the whole sync");

    assert!(
        home.join(".claude")
            .join("skills")
            .join("good-skill")
            .join("SKILL.md")
            .exists(),
        "valid rows must still be synced"
    );
}

// ---------- 应用目录中用户自己的同名目录（SYNC-21） ----------

type TreeSnapshot = std::collections::BTreeMap<String, Option<Vec<u8>>>;

/// 读取目录树（相对路径 -> 文件内容；目录为 `None`），用于逐字节比较
fn snapshot_tree(dir: &std::path::Path) -> TreeSnapshot {
    fn walk(base: &std::path::Path, current: &std::path::Path, out: &mut TreeSnapshot) {
        for entry in fs::read_dir(current).expect("read dir").flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(base)
                .expect("relative path")
                .to_string_lossy()
                .replace('\\', "/");
            if entry.file_type().expect("file type").is_dir() {
                out.insert(rel, None);
                walk(base, &path, out);
            } else {
                out.insert(rel, Some(fs::read(&path).expect("read file")));
            }
        }
    }
    let mut out = TreeSnapshot::new();
    walk(dir, dir, &mut out);
    out
}

/// 去掉复制标记后的目录树快照（标记是隐藏文件，不属于 skill 内容）
fn snapshot_without_marker(dir: &std::path::Path) -> TreeSnapshot {
    let mut snapshot = snapshot_tree(dir);
    snapshot.remove(".cc-switch-copy");
    snapshot
}

fn set_skill_sync_method(method: &str) {
    let mut value = serde_json::to_value(AppSettings::default()).expect("serialize settings");
    value["skillSyncMethod"] = serde_json::Value::String(method.to_string());
    update_settings(serde_json::from_value(value).expect("deserialize settings"))
        .expect("update settings");
}

fn backup_entries(home: &std::path::Path) -> Vec<std::path::PathBuf> {
    let dir = home.join(".cc-switch").join("skill-backups");
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    entries.sort();
    entries
}

fn backup_source_path(backup: &std::path::Path) -> String {
    let metadata: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(backup.join("meta.json")).expect("read backup metadata"),
    )
    .expect("parse backup metadata");
    metadata["sourcePath"]
        .as_str()
        .expect("sourcePath")
        .to_string()
}

fn managed_skill_row(directory: &str, apps: SkillApps) -> InstalledSkill {
    InstalledSkill {
        id: format!("local:{directory}"),
        name: "Managed".to_string(),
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

/// SSOT 中的托管 skill `foo` 与 Claude 目录中用户手写的同名目录（内容不同、无标记）
fn seed_managed_and_hand_written(
    home: &std::path::Path,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let ssot_skill = home.join(".cc-switch").join("skills").join("foo");
    write_skill(&ssot_skill, "Managed");
    fs::write(ssot_skill.join("prompt.md"), "managed content").expect("write ssot prompt");

    let claude_dir = home.join(".claude").join("skills").join("foo");
    write_skill(&claude_dir, "Mine");
    fs::write(claude_dir.join("notes.md"), "hand-written").expect("write notes");
    fs::create_dir_all(claude_dir.join("nested")).expect("create nested");
    fs::write(claude_dir.join("nested").join("deep.txt"), "deep").expect("write deep");
    (ssot_skill, claude_dir)
}

#[test]
fn sync_to_app_leaves_foreign_dir_of_disabled_skill() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    let (_ssot_skill, claude_dir) = seed_managed_and_hand_written(home);
    let before = snapshot_tree(&claude_dir);

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&managed_skill_row(
            "foo",
            SkillApps {
                codex: true,
                ..Default::default()
            },
        ))
        .expect("save skill");

    SkillService::sync_to_app(&state.db, &AppType::Claude).expect("sync claude");

    assert_eq!(
        snapshot_tree(&claude_dir),
        before,
        "the user's own dir must be byte-identical"
    );
    assert!(
        backup_entries(home).is_empty(),
        "no backup is needed for an entry that is left alone"
    );
}

#[test]
fn uninstall_leaves_foreign_dir_in_disabled_app() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    let (ssot_skill, claude_dir) = seed_managed_and_hand_written(home);
    let before = snapshot_tree(&claude_dir);

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&managed_skill_row(
            "foo",
            SkillApps {
                codex: true,
                ..Default::default()
            },
        ))
        .expect("save skill");
    SkillService::sync_to_app(&state.db, &AppType::Codex).expect("sync codex");
    let codex_entry = home.join(".codex").join("skills").join("foo");
    assert!(codex_entry.join("SKILL.md").exists(), "codex entry synced");

    SkillService::uninstall(&state.db, "local:foo").expect("uninstall");

    assert_eq!(
        snapshot_tree(&claude_dir),
        before,
        "the user's own dir in a disabled app must be byte-identical"
    );
    assert!(
        !codex_entry.exists() && fs::symlink_metadata(&codex_entry).is_err(),
        "the managed entry in the enabled app is removed"
    );
    assert!(!ssot_skill.exists(), "the SSOT dir is removed");

    // 只有卸载前的 SSOT 备份，没有为 Claude 中的用户目录创建备份
    let backups = backup_entries(home);
    assert_eq!(backups.len(), 1, "only the uninstall backup: {backups:?}");
    assert_eq!(
        std::path::PathBuf::from(backup_source_path(&backups[0])),
        ssot_skill,
        "the uninstall backup is taken from the SSOT"
    );
}

#[test]
fn install_from_zip_skips_unregistered_ssot_dir() {
    use std::io::Write;

    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();

    // 其他工具放在 SSOT 中的同名目录（未登记到 CC Switch）
    let ssot_dir = home.join(".cc-switch").join("skills");
    let other = ssot_dir.join("zipped-skill");
    write_skill(&other, "Other Tool");
    fs::write(other.join("data.txt"), "belongs to another tool").expect("write data");
    let before = snapshot_tree(&other);

    let zip_path = home.join("zipped-skill.zip");
    {
        let file = fs::File::create(&zip_path).expect("create zip");
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        writer
            .start_file("zipped-skill/SKILL.md", options)
            .expect("start file");
        writer
            .write_all(b"---\nname: From Zip\ndescription: zip\n---\n")
            .expect("write SKILL.md");
        writer.finish().expect("finish zip");
    }

    let state = create_test_state().expect("create test state");
    let installed = SkillService::install_from_zip(&state.db, &zip_path, &AppType::Claude)
        .expect("install from zip");

    assert!(
        installed.is_empty(),
        "nothing may be installed over the unregistered dir: {installed:?}"
    );
    assert_eq!(snapshot_tree(&other), before, "SSOT dir must be untouched");
    assert!(
        state
            .db
            .get_all_installed_skills()
            .expect("query skills")
            .is_empty(),
        "no DB row is created"
    );
    assert!(
        !home
            .join(".claude")
            .join("skills")
            .join("zipped-skill")
            .exists(),
        "nothing is synced to the app"
    );

    let _ = fs::remove_file(&zip_path);
}

fn is_symlink(path: &std::path::Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

fn assert_marked_copy_of(app_entry: &std::path::Path, ssot_skill: &std::path::Path) {
    assert!(
        app_entry.is_dir() && !is_symlink(app_entry),
        "{} must be a real copy",
        app_entry.display()
    );
    assert_eq!(
        snapshot_without_marker(app_entry),
        snapshot_tree(ssot_skill),
        "the copy must match the SSOT"
    );
    assert_eq!(
        fs::read_to_string(app_entry.join(".cc-switch-copy")).expect("copy marker"),
        SkillService::compute_dir_hash(ssot_skill).expect("hash ssot"),
        "the copy must carry a marker with its hash"
    );
}

#[test]
fn enable_backs_up_foreign_dir_before_replacing() {
    let _guard = lock_test_mutex();
    let home = ensure_test_home();

    for method in ["copy", "auto"] {
        reset_test_fs();
        set_skill_sync_method(method);
        let (ssot_skill, claude_dir) = seed_managed_and_hand_written(home);
        let before = snapshot_tree(&claude_dir);

        let state = create_test_state().expect("create test state");
        state
            .db
            .save_skill(&managed_skill_row(
                "foo",
                SkillApps {
                    codex: true,
                    ..Default::default()
                },
            ))
            .expect("save skill");

        SkillService::toggle_app(&state.db, "local:foo", &AppType::Claude, true)
            .unwrap_or_else(|e| panic!("[{method}] enable: {e:#}"));

        let backups = backup_entries(home);
        assert_eq!(backups.len(), 1, "[{method}] one backup: {backups:?}");
        assert_eq!(
            snapshot_tree(&backups[0].join("skill")),
            before,
            "[{method}] the backup must hold the hand-written dir byte for byte"
        );
        assert_eq!(
            std::path::PathBuf::from(backup_source_path(&backups[0])),
            claude_dir,
            "[{method}] sourcePath is the app path"
        );

        if method == "copy" {
            assert_marked_copy_of(&claude_dir, &ssot_skill);
        } else {
            assert!(
                is_symlink(&claude_dir),
                "[auto] the app entry must now be a symlink"
            );
            assert_eq!(
                fs::canonicalize(&claude_dir).expect("resolve link"),
                fs::canonicalize(&ssot_skill).expect("resolve ssot")
            );
        }

        let row = state
            .db
            .get_installed_skill("local:foo")
            .expect("query")
            .expect("row");
        assert!(row.apps.claude && row.apps.codex, "[{method}] DB updated");
    }
}

#[test]
fn toggle_disable_backs_up_edited_copy() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    set_skill_sync_method("copy");

    let ssot_skill = home.join(".cc-switch").join("skills").join("foo");
    write_skill(&ssot_skill, "Managed");
    fs::write(ssot_skill.join("prompt.md"), "managed").expect("write prompt");
    let claude_dir = home.join(".claude").join("skills").join("foo");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&managed_skill_row(
            "foo",
            SkillApps {
                claude: true,
                ..Default::default()
            },
        ))
        .expect("save skill");
    SkillService::sync_to_app(&state.db, &AppType::Claude).expect("sync claude");
    assert_marked_copy_of(&claude_dir, &ssot_skill);

    // 用户编辑了复制出的副本：标记中的哈希不再匹配
    fs::write(claude_dir.join("prompt.md"), "user edit").expect("edit copy");
    let edited = snapshot_tree(&claude_dir);

    SkillService::toggle_app(&state.db, "local:foo", &AppType::Claude, false).expect("disable");

    assert!(
        !claude_dir.exists(),
        "the entry is removed after the backup"
    );
    let backups = backup_entries(home);
    assert_eq!(backups.len(), 1, "one backup: {backups:?}");
    assert_eq!(snapshot_tree(&backups[0].join("skill")), edited);
    assert_eq!(
        std::path::PathBuf::from(backup_source_path(&backups[0])),
        claude_dir
    );
    assert!(
        !state
            .db
            .get_installed_skill("local:foo")
            .expect("query")
            .expect("row")
            .apps
            .claude,
        "DB apps updated"
    );

    // 卸载时启用应用中被编辑过的副本同样先备份
    SkillService::toggle_app(&state.db, "local:foo", &AppType::Claude, true).expect("enable");
    assert_eq!(
        backup_entries(home).len(),
        1,
        "a missing entry needs no backup"
    );
    fs::write(claude_dir.join("prompt.md"), "second edit").expect("edit copy");
    let edited_again = snapshot_tree(&claude_dir);

    SkillService::uninstall(&state.db, "local:foo").expect("uninstall");

    assert!(
        !claude_dir.exists(),
        "the entry is removed after the backup"
    );
    let app_backups: Vec<_> = backup_entries(home)
        .into_iter()
        .filter(|backup| std::path::Path::new(&backup_source_path(backup)) == claude_dir.as_path())
        .collect();
    assert_eq!(app_backups.len(), 2, "a second app backup: {app_backups:?}");
    assert!(
        app_backups
            .iter()
            .any(|backup| snapshot_tree(&backup.join("skill")) == edited_again),
        "the edited copy is backed up before uninstall removes it"
    );
}

#[test]
fn unmodified_marked_copy_is_replaced_without_backup() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    set_skill_sync_method("copy");

    let ssot_skill = home.join(".cc-switch").join("skills").join("foo");
    write_skill(&ssot_skill, "Managed");
    fs::write(ssot_skill.join("prompt.md"), "v1").expect("write prompt");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_skill(&managed_skill_row(
            "foo",
            SkillApps {
                claude: true,
                codex: true,
                ..Default::default()
            },
        ))
        .expect("save skill");
    SkillService::sync_to_app(&state.db, &AppType::Claude).expect("sync claude");
    SkillService::sync_to_app(&state.db, &AppType::Codex).expect("sync codex");
    let claude_dir = home.join(".claude").join("skills").join("foo");
    let codex_dir = home.join(".codex").join("skills").join("foo");
    assert_marked_copy_of(&claude_dir, &ssot_skill);
    assert_marked_copy_of(&codex_dir, &ssot_skill);

    // SSOT 变更（例如云同步下载）后，未修改的副本仍属于我们
    fs::write(ssot_skill.join("prompt.md"), "v2").expect("update ssot");

    SkillService::sync_to_app(&state.db, &AppType::Claude).expect("resync claude");
    assert_marked_copy_of(&claude_dir, &ssot_skill);
    assert_eq!(
        fs::read_to_string(claude_dir.join("prompt.md")).expect("read"),
        "v2"
    );

    SkillService::toggle_app(&state.db, "local:foo", &AppType::Codex, false).expect("disable");
    assert!(
        !codex_dir.exists(),
        "the stale but unmodified copy is removed"
    );

    assert!(
        backup_entries(home).is_empty(),
        "unmodified copies are ours: no backup"
    );
}
