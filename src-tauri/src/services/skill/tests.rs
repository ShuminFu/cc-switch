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

// ---- CCS-412 -----------------------------------------------------------

fn skill_md(dir: &Path) -> String {
    fs::read_to_string(dir.join("SKILL.md")).expect("read SKILL.md")
}

fn assert_no_staging_leftovers(dest: &Path) {
    let parent = dest.parent().unwrap();
    let leftovers: Vec<String> = fs::read_dir(parent)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.contains("cc-switch-update"))
        .collect();
    assert!(leftovers.is_empty(), "leftovers: {leftovers:?}");
}

#[test]
fn staged_replace_crash_at_every_step_leaves_old_or_new() {
    for step in [
        ReplaceStep::Staged,
        ReplaceStep::OldMovedAside,
        ReplaceStep::NewInPlace,
    ] {
        let temp = tempdir().expect("tempdir");
        let source = temp.path().join("remote").join("my-skill");
        write_skill(&source, "New");
        fs::write(source.join("extra.md"), "new extra").unwrap();
        let dest = temp.path().join("ssot").join("my-skill");
        write_skill(&dest, "Old");
        fs::write(dest.join("old-only.md"), "old extra").unwrap();

        SkillService::staged_replace_dir(&source, &dest, Some(step)).expect("replace");
        // Next start / next update runs the recovery.
        SkillService::recover_interrupted_replace(&dest);

        let content = skill_md(&dest);
        if content.contains("name: New") {
            assert!(
                dest.join("extra.md").is_file(),
                "{step:?}: new copy incomplete"
            );
            assert!(
                !dest.join("old-only.md").exists(),
                "{step:?}: mixed old/new"
            );
        } else {
            assert!(content.contains("name: Old"), "{step:?}: {content}");
            assert!(
                dest.join("old-only.md").is_file(),
                "{step:?}: old copy incomplete"
            );
            assert!(!dest.join("extra.md").exists(), "{step:?}: mixed old/new");
        }
        assert_no_staging_leftovers(&dest);
    }
}

#[test]
fn staged_replace_completes_and_cleans_up() {
    let temp = tempdir().expect("tempdir");
    let source = temp.path().join("remote").join("my-skill");
    write_skill(&source, "New");
    let dest = temp.path().join("ssot").join("my-skill");
    write_skill(&dest, "Old");

    SkillService::staged_replace_dir(&source, &dest, None).expect("replace");
    assert!(skill_md(&dest).contains("name: New"));
    assert_no_staging_leftovers(&dest);
}

#[test]
fn staged_replace_rejects_source_without_skill_md_and_keeps_old() {
    let temp = tempdir().expect("tempdir");
    let source = temp.path().join("remote").join("broken");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("README.md"), "no skill").unwrap();
    let dest = temp.path().join("ssot").join("broken");
    write_skill(&dest, "Old");

    assert!(SkillService::staged_replace_dir(&source, &dest, None).is_err());
    assert!(skill_md(&dest).contains("name: Old"));
    assert_no_staging_leftovers(&dest);
}

#[test]
fn local_edits_are_detected_against_recorded_hash() {
    let temp = tempdir().expect("tempdir");
    let dir = temp.path().join("my-skill");
    write_skill(&dir, "Mine");
    let recorded = SkillService::compute_dir_hash(&dir).unwrap();
    let skill = InstalledSkill {
        id: "o/r:my-skill".to_string(),
        name: "Mine".to_string(),
        description: None,
        directory: "my-skill".to_string(),
        repo_owner: Some("o".to_string()),
        repo_name: Some("r".to_string()),
        repo_branch: None,
        readme_url: None,
        apps: SkillApps::default(),
        installed_at: 0,
        content_hash: Some(recorded),
        updated_at: 0,
    };
    assert!(!SkillService::has_local_changes(&skill, &dir));

    fs::write(dir.join("SKILL.md"), "---\nname: Mine\n---\nmy own notes\n").unwrap();
    assert!(SkillService::has_local_changes(&skill, &dir));

    // No recorded hash: nothing to compare against, no prompt.
    let unrecorded = InstalledSkill {
        content_hash: None,
        ..skill
    };
    assert!(!SkillService::has_local_changes(&unrecorded, &dir));
}

#[cfg(unix)]
#[test]
fn dir_hash_terminates_on_symlink_loop() {
    let temp = tempdir().expect("tempdir");
    let dir = temp.path().join("loopy");
    write_skill(&dir, "Loopy");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("sub").join("a.md"), "a").unwrap();
    std::os::unix::fs::symlink(&dir, dir.join("sub").join("back-to-root")).unwrap();
    std::os::unix::fs::symlink(dir.join("sub"), dir.join("sub").join("self")).unwrap();

    let hash = SkillService::compute_dir_hash(&dir).expect("hash terminates");
    assert_eq!(hash, SkillService::compute_dir_hash(&dir).unwrap());
    let mut files = Vec::new();
    SkillService::collect_files_for_hash(&dir, &dir, &mut files).unwrap();
    assert_eq!(files.len(), 2, "{files:?}");
}
