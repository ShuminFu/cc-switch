
use super::*;
use tempfile::tempdir;

fn write_skill(dir: &Path, name: &str) {
    fs::create_dir_all(dir).expect("create skill dir");
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Test skill\n---\n"),
    )
    .expect("write SKILL.md");
}

#[test]
// serial：与 backup/s3_sync/deeplink 等同样读写进程级 CC_SWITCH_TEST_HOME 的测试互斥，
// EnvGuard 只负责恢复不提供互斥。
#[serial_test::serial]
fn get_app_skills_dir_honors_test_home_override() {
    // 回归：曾直呼 dirs::home_dir() 绕过 CC_SWITCH_TEST_HOME——Unix 上碰巧跟 $HOME
    // 一致所以测试能过，Windows 上 dirs 走 Known Folder API，测试隔离整体失效
    // （tests/skill_sync.rs 扫到 runner 真实用户目录）。
    struct EnvGuard(Option<std::ffi::OsString>);
    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match self.0.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }
    let temp = tempdir().expect("tempdir");
    let _guard = EnvGuard(std::env::var_os("CC_SWITCH_TEST_HOME"));
    std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());

    let dir =
        SkillService::get_app_skills_dir(&AppType::Claude).expect("resolve claude skills dir");
    assert!(
        dir.starts_with(temp.path()),
        "skills dir must live under the overridden test home, got {}",
        dir.display()
    );
}

/// FIX-36: a directory symlink back to an ancestor (a loop) and a link
/// that escapes the skill root are skipped: hashing terminates, the
/// outside file is neither hashed nor copied, and links that stay inside
/// the skill are materialised.
#[cfg(unix)]
#[test]
fn symlink_loops_and_escaping_links_are_skipped() {
    use std::os::unix::fs::symlink;
    let temp = tempdir().expect("tempdir");
    let outside = temp.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("id_rsa"), "PRIVATE KEY").unwrap();

    let skill = temp.path().join("skill");
    write_skill(&skill, "Linky");
    std::fs::create_dir_all(skill.join("docs")).unwrap();
    std::fs::write(skill.join("docs/guide.md"), "guide").unwrap();
    symlink(&skill, skill.join("docs/loop")).unwrap(); // loop to the root
    symlink("..", skill.join("docs/up")).unwrap(); // loop to the parent
    symlink(&outside, skill.join("ssh")).unwrap(); // escapes as a dir
    symlink(outside.join("id_rsa"), skill.join("key")).unwrap(); // escapes as a file
    symlink("docs/guide.md", skill.join("guide-link.md")).unwrap(); // stays inside

    let hash = SkillService::compute_dir_hash(&skill).expect("hash terminates");

    // The escaping file does not influence the hash.
    std::fs::write(outside.join("id_rsa"), "ROTATED KEY").unwrap();
    assert_eq!(SkillService::compute_dir_hash(&skill).unwrap(), hash);

    let copy = temp.path().join("copy");
    SkillService::copy_dir_recursive(&skill, &copy).expect("copy terminates");
    assert!(copy.join("SKILL.md").is_file());
    assert_eq!(
        std::fs::read_to_string(copy.join("guide-link.md")).unwrap(),
        "guide"
    );
    assert!(!copy.join("guide-link.md").is_symlink());
    assert!(!copy.join("ssh").exists());
    assert!(!copy.join("key").exists());
    assert!(!copy.join("docs/loop").exists());
    assert!(!copy.join("docs/up").exists());
    let mut copied = String::new();
    for e in walkdir_files(&copy) {
        copied.push_str(&std::fs::read_to_string(e).unwrap_or_default());
    }
    assert!(!copied.contains("PRIVATE KEY") && !copied.contains("ROTATED"));
}

#[cfg(unix)]
fn walkdir_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walkdir_files(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[test]
fn resolve_skill_source_dir_returns_repo_root_for_root_level_skill() {
    let temp = tempdir().expect("tempdir");
    write_skill(temp.path(), "Root Skill");

    let resolved = SkillService::resolve_skill_source_dir(temp.path(), "last30days-skill-cn")
        .expect("root-level skill should resolve to the extracted repo root");

    assert_eq!(resolved, temp.path());
}

#[test]
fn resolve_skill_source_dir_returns_direct_nested_directory_when_present() {
    let temp = tempdir().expect("tempdir");
    let nested = temp.path().join("skills").join("nested-skill");
    write_skill(&nested, "Nested Skill");

    let resolved = SkillService::resolve_skill_source_dir(temp.path(), "skills/nested-skill")
        .expect("nested skill should resolve from its relative source path");

    assert_eq!(resolved, nested);
}

#[test]
fn resolve_skill_source_dir_falls_back_to_matching_install_name() {
    let temp = tempdir().expect("tempdir");
    let nested = temp.path().join("skills").join("nested-skill");
    write_skill(&nested, "Nested Skill");

    let resolved = SkillService::resolve_skill_source_dir(temp.path(), "nested-skill")
        .expect("install name should fall back to the matching discovered skill directory");

    assert_eq!(resolved, nested);
}

/// FIX-08：备份目录不可写时卸载必须失败，且不能删除任何东西。
#[cfg(unix)]
#[test]
#[serial_test::serial]
fn uninstall_with_read_only_backup_dir_fails_safely() {
    use std::os::unix::fs::PermissionsExt;
    struct EnvGuard(Option<std::ffi::OsString>);
    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match self.0.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }
    let temp = tempdir().expect("tempdir");
    let _guard = EnvGuard(std::env::var_os("CC_SWITCH_TEST_HOME"));
    std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());

    let db = Arc::new(Database::memory().expect("memory db"));
    let ssot = SkillService::get_ssot_dir().expect("ssot");
    assert!(ssot.starts_with(temp.path()));
    let skill_dir = ssot.join("ro-skill");
    write_skill(&skill_dir, "RO Skill");
    let skill = InstalledSkill {
        id: "local:ro-skill".to_string(),
        name: "RO Skill".to_string(),
        description: None,
        directory: "ro-skill".to_string(),
        repo_owner: None,
        repo_name: None,
        repo_branch: None,
        readme_url: None,
        apps: SkillApps::default(),
        installed_at: 0,
        content_hash: None,
        updated_at: 0,
    };
    db.save_skill(&skill).expect("save skill");

    let backup_dir = SkillService::get_backup_dir().expect("backup dir");
    fs::set_permissions(&backup_dir, fs::Permissions::from_mode(0o555)).unwrap();
    // root ignores directory permissions: if the probe write succeeds,
    // replace the directory with a read-only file so it is unusable all the same.
    let probe = backup_dir.join(".probe");
    if fs::write(&probe, b"x").is_ok() {
        fs::remove_file(&probe).unwrap();
        fs::set_permissions(&backup_dir, fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_dir_all(&backup_dir).unwrap();
        fs::write(&backup_dir, b"not a directory").unwrap();
        fs::set_permissions(&backup_dir, fs::Permissions::from_mode(0o444)).unwrap();
    }

    let result = SkillService::uninstall(&db, &skill.id);

    // Restore permissions so the tempdir can be cleaned up.
    if backup_dir.is_dir() {
        fs::set_permissions(&backup_dir, fs::Permissions::from_mode(0o755)).unwrap();
    }

    assert!(result.is_err(), "uninstall must abort without a backup");
    assert!(
        skill_dir.join("SKILL.md").exists(),
        "skill files must not be deleted"
    );
    assert!(
        db.get_installed_skill(&skill.id).unwrap().is_some(),
        "DB record must survive"
    );
}

#[test]
fn uninstall_and_update_results_carry_warnings_to_the_ui() {
    let result = SkillUninstallResult {
        backup_path: None,
        warnings: vec!["Failed to remove x from codex".to_string()],
    };
    let v = serde_json::to_value(&result).unwrap();
    assert_eq!(v["warnings"][0], "Failed to remove x from codex");
    let empty = serde_json::to_value(SkillUninstallResult {
        backup_path: None,
        warnings: vec![],
    })
    .unwrap();
    assert!(empty.get("warnings").is_none());

    let update = SkillUpdateResult {
        skill: InstalledSkill {
            id: "o/r:s".to_string(),
            name: "S".to_string(),
            description: None,
            directory: "s".to_string(),
            repo_owner: Some("o".to_string()),
            repo_name: Some("r".to_string()),
            repo_branch: None,
            readme_url: None,
            apps: SkillApps::default(),
            installed_at: 1,
            content_hash: None,
            updated_at: 2,
        },
        warnings: vec!["Failed to sync s to claude".to_string()],
    };
    let v = serde_json::to_value(&update).unwrap();
    // Flattened: existing frontend fields stay where they were.
    assert_eq!(v["id"], "o/r:s");
    assert_eq!(v["directory"], "s");
    assert_eq!(v["warnings"][0], "Failed to sync s to claude");
}

#[test]
fn local_zip_extraction_does_not_leak_temp_dirs() {
    use std::io::Write;
    let temp = tempdir().expect("tempdir");
    let zip_path = temp.path().join("skill.zip");
    {
        let f = fs::File::create(&zip_path).unwrap();
        let mut w = zip::ZipWriter::new(f);
        let opts: zip::write::SimpleFileOptions = Default::default();
        w.start_file("my-skill/SKILL.md", opts).unwrap();
        w.write_all(b"---\nname: my-skill\n---\n").unwrap();
        w.finish().unwrap();
    }
    let guard = SkillService::extract_local_zip(&zip_path).expect("extract");
    let extracted = guard.path().to_path_buf();
    assert!(extracted.join("my-skill/SKILL.md").exists());
    drop(guard);
    assert!(
        !extracted.exists(),
        "temp dir must be removed with its guard"
    );
}

#[test]
fn replace_dest_with_copy_rejects_empty_source_without_touching_existing_dest() {
    let temp = tempdir().expect("tempdir");
    let source = temp.path().join("source-skill");
    let dest = temp.path().join("app-skills").join("source-skill");
    fs::create_dir_all(&source).expect("create empty source");
    write_skill(&dest, "Existing Skill");

    let err = SkillService::replace_dest_with_copy(&source, &dest, "source-skill")
        .expect_err("empty source should not replace existing app skill");

    assert!(
        err.to_string().contains("SKILL.md"),
        "unexpected error: {err:#}"
    );
    assert!(
        dest.join("SKILL.md").is_file(),
        "existing destination skill should be preserved"
    );
}
