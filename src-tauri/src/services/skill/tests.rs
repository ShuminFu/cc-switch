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

fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut buf);
        let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default();
        for (name, data) in entries {
            zw.start_file(*name, opts).expect("start file");
            zw.write_all(data).expect("write entry");
        }
        zw.finish().expect("finish zip");
    }
    buf.into_inner()
}

#[test]
fn managed_entry_detection_and_ssot_guard() {
    let root = tempdir().expect("tempdir");
    let ssot = root.path().join("ssot");
    let app = root.path().join("app");
    write_skill(&ssot.join("demo"), "demo");
    fs::create_dir_all(&app).unwrap();

    // 与 SSOT 内容一致的复制目录 => 托管
    SkillService::copy_dir_recursive(&ssot.join("demo"), &app.join("demo")).unwrap();
    assert!(SkillService::is_managed_app_entry(
        &app.join("demo"),
        &ssot,
        "demo"
    ));

    // 用户自己写的同名目录 => 非托管
    write_skill(&app.join("mine"), "user-owned");
    write_skill(&ssot.join("mine"), "mine");
    assert!(!SkillService::is_managed_app_entry(
        &app.join("mine"),
        &ssot,
        "mine"
    ));

    // 应用目录 == SSOT => 拒绝
    assert!(SkillService::ensure_app_dir_distinct_from_ssot(&ssot, &ssot).is_err());
    assert!(SkillService::ensure_app_dir_distinct_from_ssot(&app, &ssot).is_ok());
}

#[test]
fn pinned_branch_never_falls_back() {
    assert_eq!(super::candidate_branches("v2"), vec!["v2"]);
    assert_eq!(super::candidate_branches(""), vec!["main", "master"]);
    assert_eq!(super::candidate_branches("HEAD"), vec!["main", "master"]);
    assert_eq!(super::candidate_branches("master"), vec!["master", "main"]);
}

#[test]
fn validate_skill_repo_identifiers_rules() {
    assert!(validate_skill_repo_identifiers("vercel", "next.js", "main").is_ok());
    assert!(validate_skill_repo_identifiers("a-b", "c_d", "feature/x-1").is_ok());
    assert!(validate_skill_repo_identifiers("..", "x", "main").is_err());
    assert!(validate_skill_repo_identifiers("o", "a/b", "main").is_err());
    assert!(validate_skill_repo_identifiers("o", "n", "../../etc").is_err());
    assert!(validate_skill_repo_identifiers("o", "n", "a//b").is_err());
    assert!(validate_skill_repo_identifiers("o", "n", "x.lock").is_err());
    assert!(validate_skill_repo_identifiers("o", "n", "a?b=c").is_err());
    assert!(validate_skill_repo_identifiers("o", "n", "").is_err());
}

#[test]
fn safe_archive_join_rejects_traversal() {
    let base = Path::new("/tmp/skills-dest");
    assert!(safe_archive_join(base, "../evil").is_none());
    assert!(safe_archive_join(base, "a/../../evil").is_none());
    assert!(safe_archive_join(base, "/etc/passwd").is_none());
    assert!(safe_archive_join(base, "..\\evil").is_none());
    assert!(safe_archive_join(base, "").is_none());
    assert!(safe_archive_join(base, "./").is_none());
    assert_eq!(
        safe_archive_join(base, "skill/SKILL.md"),
        Some(base.join("skill").join("SKILL.md"))
    );
    assert_eq!(
        safe_archive_join(base, "./skill/./x"),
        Some(base.join("skill").join("x"))
    );
}

#[test]
fn extract_repo_archive_rejects_zip_slip_entry() {
    let root = tempdir().expect("tempdir");
    let dest = root.path().join("dest");
    fs::create_dir_all(&dest).expect("mkdir");
    let zip_bytes = build_zip(&[
        ("repo-main/ok.txt", b"ok"),
        ("repo-main/../../escaped.txt", b"pwned"),
    ]);
    let err = SkillService::extract_repo_archive(zip_bytes, &dest)
        .expect_err("zip-slip entry must be rejected");
    assert!(err.to_string().contains("Unsafe path"), "{err}");
    assert!(!root.path().join("escaped.txt").exists());
}

#[test]
fn extract_repo_archive_extracts_normal_entries() {
    let root = tempdir().expect("tempdir");
    let dest = root.path().join("dest");
    fs::create_dir_all(&dest).expect("mkdir");
    let zip_bytes = build_zip(&[
        ("repo-main/skills/a/SKILL.md", b"---\nname: a\n---\n"),
        ("repo-main/README.md", b"hi"),
    ]);
    SkillService::extract_repo_archive(zip_bytes, &dest).expect("extract");
    assert!(dest.join("skills/a/SKILL.md").exists());
    assert!(dest.join("README.md").exists());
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
