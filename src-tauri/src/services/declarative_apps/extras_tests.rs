//! CA-21 (skills, prompt file) and CA-22 (sessions) of declarative apps.

use std::path::Path;

use serde_json::json;
use serial_test::serial;

use super::*;
use crate::app_config::{InstalledSkill, SkillApps};
use crate::session_manager::providers::declarative as sessions;

fn with_home<T>(test: impl FnOnce(&Path) -> T) -> T {
    let temp = tempfile::tempdir().unwrap();
    let old_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
    let old_home = std::env::var_os("HOME");
    std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());
    std::env::set_var("HOME", temp.path());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(temp.path())));
    match old_test_home {
        Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    }
    match old_home {
        Some(v) => std::env::set_var("HOME", v),
        None => std::env::remove_var("HOME"),
    }
    result.unwrap_or_else(|e| std::panic::resume_unwind(e))
}

fn spec_with(extra: serde_json::Value) -> Result<AppSpec, AppError> {
    let mut v = json!({
        "id": "fixture-cli", "name": "Fixture CLI",
        "files": [{ "id": "f", "path": "~/.fixture/config.json", "format": "json" }],
        "provider": { "fields": [{ "key": "apiKey" }],
                      "writes": [{ "file": "f", "path": "key", "value": "{{apiKey}}" }] }
    });
    for (k, val) in extra.as_object().unwrap() {
        v[k] = val.clone();
    }
    let spec: AppSpec =
        serde_json::from_value(v).map_err(|e| AppError::InvalidInput(e.to_string()))?;
    spec.validate().map(|()| spec)
}

// ---------------------------------------------------------------------------
// validation
// ---------------------------------------------------------------------------

#[test]
fn prompt_file_and_skills_dir_are_sandboxed() {
    assert!(spec_with(json!({ "promptFile": "~/.fixture/AGENTS.md" })).is_ok());
    assert!(spec_with(json!({ "skillsDir": "~/.fixture/skills" })).is_ok());
    for bad in [
        "/etc/motd.md",
        "~/../x.md",
        "~/.ssh/x.md",
        "~/.fixture/x.txt",
    ] {
        assert!(
            spec_with(json!({ "promptFile": bad })).is_err(),
            "{bad} accepted"
        );
    }
    for bad in ["~/.ssh", "~/.fixture/*", "~/../skills", "/tmp/skills"] {
        assert!(
            spec_with(json!({ "skillsDir": bad })).is_err(),
            "{bad} accepted"
        );
    }
}

#[test]
fn sessions_globs_are_validated() {
    let ok = |glob: &str| {
        spec_with(json!({ "sessions": { "glob": glob, "role": "role", "text": "text" } }))
    };
    assert!(ok("~/.fixture/sessions/*.jsonl").is_ok());
    assert!(ok("~/.fixture/**/chats/*.jsonl").is_ok());
    for bad in [
        "~/*/sessions/*.jsonl",
        "~/x.jsonl",
        "~/.fixture/**",
        "~/.fixture/s?.jsonl",
        "~/.ssh/*.jsonl",
        "/var/log/*.jsonl",
    ] {
        assert!(ok(bad).is_err(), "{bad} accepted");
    }
    assert!(spec_with(json!({
        "sessions": { "glob": "~/.fixture/*.jsonl", "role": "a..b", "text": "text" }
    }))
    .is_err());
}

// ---------------------------------------------------------------------------
// CA-21: skills
// ---------------------------------------------------------------------------

fn install_skill(db: &Database, directory: &str) {
    let ssot = crate::services::skill::SkillService::get_ssot_dir().unwrap();
    let dir = ssot.join(directory);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("SKILL.md"), format!("# {directory}\n")).unwrap();
    db.save_skill(&InstalledSkill {
        id: format!("local:{directory}"),
        name: directory.into(),
        description: None,
        directory: directory.into(),
        repo_owner: None,
        repo_name: None,
        repo_branch: None,
        readme_url: None,
        apps: SkillApps::default(),
        installed_at: 0,
        content_hash: None,
        updated_at: 0,
    })
    .unwrap();
}

#[test]
#[serial]
fn qwen_code_skills_are_synced_and_removed() {
    with_home(|home| {
        let db = Database::memory().unwrap();
        install_skill(&db, "review");
        install_skill(&db, "deploy");
        let skills = home.join(".qwen").join("skills");

        let state =
            skills::set_skills(&db, "qwen-code", vec!["review".into(), "x".into()]).unwrap();
        assert_eq!(state.skills, ["review"], "unknown skills are dropped");
        assert!(skills.join("review").join("SKILL.md").exists());

        skills::set_skills(&db, "qwen-code", vec!["deploy".into()]).unwrap();
        assert!(!skills.join("review").exists());
        assert!(skills.join("deploy").join("SKILL.md").exists());
        assert_eq!(load_state(&db, "qwen-code").skills, ["deploy"]);
    });
}

#[test]
#[serial]
fn a_skill_folder_the_user_wrote_is_never_replaced() {
    with_home(|home| {
        let db = Database::memory().unwrap();
        install_skill(&db, "review");
        let own = home.join(".qwen").join("skills").join("review");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("SKILL.md"), "my own").unwrap();

        assert!(skills::set_skills(&db, "qwen-code", vec!["review".into()]).is_err());
        assert_eq!(
            std::fs::read_to_string(own.join("SKILL.md")).unwrap(),
            "my own"
        );
        // Crush declares no skills folder.
        assert!(skills::set_skills(&db, "crush", vec!["review".into()]).is_err());
    });
}

// ---------------------------------------------------------------------------
// CA-22: sessions
// ---------------------------------------------------------------------------

const FIXTURE_SESSION: &str = r#"{"type":"meta","session":"s-42","cwd":"/work"}
{"type":"msg","session":"s-42","message":{"role":"user","content":"Find the flaky test"},"at":"2026-11-30T10:00:00Z"}
this line is not JSON
{"type":"msg","message":{"role":"assistant","content":[{"type":"text","text":"It is test_cache_ttl"}]},"at":1796032860}
[1, 2, 3]

{"type":"msg","message":{"role":"assistant","content":""},"at":1796032870}
"#;

fn fixture_spec() -> AppSpec {
    spec_with(json!({
        "sessions": {
            "glob": "~/.fixture/sessions/**/*.jsonl",
            "role": "message.role",
            "text": "message.content",
            "timestamp": "at",
            "sessionId": "session"
        }
    }))
    .unwrap()
}

fn write_fixture(home: &Path) -> std::path::PathBuf {
    let dir = home
        .join(".fixture")
        .join("sessions")
        .join("2026")
        .join("11");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chat.jsonl");
    std::fs::write(&path, FIXTURE_SESSION).unwrap();
    std::fs::write(dir.join("notes.txt"), "not a session").unwrap();
    path
}

#[test]
#[serial]
fn fixture_sessions_are_listed_with_skipped_lines_counted() {
    with_home(|home| {
        let path = write_fixture(home);
        let spec = fixture_spec();
        let list = sessions::scan(std::slice::from_ref(&spec));
        assert_eq!(list.len(), 1, "{list:?}");
        let meta = &list[0];
        assert_eq!(meta.provider_id, "fixture-cli");
        assert_eq!(meta.session_id, "s-42");
        assert_eq!(meta.title.as_deref(), Some("Find the flaky test"));
        assert_eq!(meta.skipped_lines, Some(2), "non-JSON and non-object lines");
        assert_eq!(meta.created_at, Some(1_796_032_800_000));
        assert_eq!(meta.last_active_at, Some(1_796_032_860_000));
        assert_eq!(meta.source_path.as_deref(), path.to_str());

        let messages = sessions::load_messages(
            spec.sessions.as_ref().unwrap(),
            &path.canonicalize().unwrap(),
        )
        .unwrap();
        let roles: Vec<_> = messages.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant"]);
        assert_eq!(messages[1].content, "It is test_cache_ttl");
    });
}

#[test]
#[serial]
fn fixture_sessions_are_searched_and_exported() {
    with_home(|home| {
        let path = write_fixture(home);
        let spec = fixture_spec();
        let list = sessions::scan(std::slice::from_ref(&spec));
        let db = Database::memory().unwrap();
        let sessions_spec = spec.sessions.clone().unwrap();
        let report = crate::session_manager::search::sync(&db, &list, |_, source| {
            sessions::load_messages(&sessions_spec, &Path::new(source).canonicalize().unwrap())
        })
        .unwrap();
        assert_eq!(report.indexed, 1);
        let found = crate::session_manager::search::search(&db, "flaky", 10).unwrap();
        assert_eq!(found.hits.len(), 1, "{found:?}");
        assert_eq!(found.hits[0].provider_id, "fixture-cli");

        let messages =
            sessions::load_messages(&sessions_spec, &path.canonicalize().unwrap()).unwrap();
        let header = crate::session_manager::export::ExportHeader {
            provider_id: "fixture-cli".into(),
            session_id: "s-42".into(),
            title: "Find the flaky test".into(),
            project_dir: None,
            exported_at: "2026-12-01 10:00".into(),
        };
        let md = crate::session_manager::export::render(
            crate::session_manager::export::ExportFormat::Markdown,
            &header,
            &messages,
            false,
        );
        assert!(md.contains("It is test_cache_ttl"), "{md}");
    });
}

#[test]
#[serial]
fn files_outside_the_glob_are_not_read() {
    with_home(|home| {
        write_fixture(home);
        let spec = fixture_spec();
        let other = home.join(".fixture").join("other.jsonl");
        std::fs::write(&other, FIXTURE_SESSION).unwrap();
        let err = sessions::load_messages(
            spec.sessions.as_ref().unwrap(),
            &other.canonicalize().unwrap(),
        )
        .unwrap_err();
        assert!(err.contains("does not match"), "{err}");
    });
}

#[cfg(unix)]
#[test]
#[serial]
fn symlinked_session_files_are_ignored() {
    with_home(|home| {
        let dir = home.join(".fixture").join("sessions");
        std::fs::create_dir_all(&dir).unwrap();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("secret.jsonl");
        std::fs::write(&target, FIXTURE_SESSION).unwrap();
        std::os::unix::fs::symlink(&target, dir.join("link.jsonl")).unwrap();
        assert!(sessions::scan(&[fixture_spec()]).is_empty());
    });
}
