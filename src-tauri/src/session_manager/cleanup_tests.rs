//! AG-11 / AG-12: annotations survive re-indexing and moves; the cleanup dry
//! run lists exactly the files that are moved, and the trash restores them.

use std::path::{Path, PathBuf};

use serial_test::serial;

use super::*;
use crate::session_manager::providers::{claude, codex};
use crate::test_support::TestHome;

fn claude_session(dir: &Path, id: &str, cwd: &str, ts: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("{id}.jsonl"));
    std::fs::write(
        &path,
        format!(
            "{{\"sessionId\":\"{id}\",\"cwd\":\"{cwd}\",\"timestamp\":\"{ts}\",\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":\"hello {id}\"}}}}\n"
        ),
    )
    .unwrap();
    path
}

fn codex_session(dir: &Path, id: &str, ts: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("rollout-{id}.jsonl"));
    std::fs::write(
        &path,
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"cwd\":\"/work/b\"}}}}\n\
             {{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"payload\":{{\"type\":\"message\",\"role\":\"user\",\"content\":\"hi\"}}}}\n"
        ),
    )
    .unwrap();
    path
}

fn scan() -> Vec<SessionMeta> {
    let mut v = claude::scan_sessions();
    v.extend(codex::scan_sessions());
    v
}

fn now_ms() -> i64 {
    chrono::DateTime::parse_from_rfc3339("2026-12-01T00:00:00Z")
        .unwrap()
        .timestamp_millis()
}

fn annotation(provider: &str, id: &str, pinned: bool, tags: &[&str]) -> SessionAnnotation {
    SessionAnnotation {
        provider_id: provider.into(),
        session_id: id.into(),
        pinned,
        note: None,
        tags: tags.iter().map(|t| t.to_string()).collect(),
    }
}

#[test]
#[serial]
fn annotations_survive_reindex_and_moved_session_files() {
    let home = TestHome::new();
    let projects = home.path().join(".claude/projects");
    let original = claude_session(
        &projects.join("-work-a"),
        "s-1",
        "/work/a",
        "2026-01-01T00:00:00Z",
    );

    let db = crate::database::Database::memory().unwrap();
    db.save_session_annotation(&annotation("claude", "s-1", true, &["keep"]))
        .unwrap();

    // Move the file elsewhere under the root and drop the index entirely.
    let moved_dir = projects.join("-work-renamed");
    std::fs::create_dir_all(&moved_dir).unwrap();
    let moved = moved_dir.join("s-1.jsonl");
    std::fs::rename(&original, &moved).unwrap();
    crate::session_manager::index::reset_for_tests(home.path().join("idx.json"));

    let sessions = scan();
    let s = sessions.iter().find(|s| s.session_id == "s-1").unwrap();
    assert_eq!(s.source_path.as_deref(), Some(moved.to_str().unwrap()));
    let annotations = db.list_session_annotations().unwrap();
    let pinned = pinned_set(&annotations);
    assert!(pinned.contains(&("claude".to_string(), "s-1".to_string())));
    assert_eq!(annotations[0].tags, vec!["keep".to_string()]);
}

#[test]
#[serial]
fn dry_run_lists_exactly_the_moved_files_and_restore_brings_them_back() {
    let home = TestHome::new();
    crate::session_manager::index::reset_for_tests(home.path().join("idx.json"));
    let projects = home.path().join(".claude/projects/-work-a");
    let old = claude_session(&projects, "old", "/work/a", "2026-01-01T00:00:00Z");
    // Sidecar folder of the old session (sub-agent logs).
    let sidecar = projects.join("old");
    std::fs::create_dir_all(sidecar.join("subagents")).unwrap();
    std::fs::write(sidecar.join("subagents/agent-1.jsonl"), "{}\n").unwrap();
    let pinned = claude_session(&projects, "pinned", "/work/a", "2026-01-02T00:00:00Z");
    let recent = claude_session(&projects, "recent", "/work/a", "2026-11-30T00:00:00Z");
    let codex_old = codex_session(
        &home.path().join(".codex/sessions/2026/01/01"),
        "cx-old",
        "2026-01-03T00:00:00Z",
    );
    let before_old = std::fs::read(&old).unwrap();

    let sessions = scan();
    let annotations = vec![annotation("claude", "pinned", true, &[])];
    let filter = CleanupFilter {
        older_than_days: Some(30),
        ..Default::default()
    };
    let plan = plan(&sessions, &annotations, &filter, now_ms());
    assert_eq!(plan.skipped_pinned, 1);
    let ids: Vec<&str> = plan
        .candidates
        .iter()
        .map(|c| c.session_id.as_str())
        .collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert!(ids.contains(&"old") && ids.contains(&"cx-old"));
    let old_plan = plan
        .candidates
        .iter()
        .find(|c| c.session_id == "old")
        .unwrap();
    let canon = |p: &Path| p.canonicalize().unwrap().display().to_string();
    assert_eq!(old_plan.files, vec![canon(&old), canon(&sidecar)]);
    assert_eq!(
        plan.total_bytes,
        plan.candidates.iter().map(|c| c.size_bytes).sum::<u64>()
    );

    // Provider and project filters narrow the plan.
    let only_codex = super::plan(
        &sessions,
        &annotations,
        &CleanupFilter {
            providers: vec!["codex".into()],
            ..Default::default()
        },
        now_ms(),
    );
    assert_eq!(only_codex.candidates.len(), 1);
    let by_project = super::plan(
        &sessions,
        &annotations,
        &CleanupFilter {
            project: Some("WORK/A".into()),
            min_size_bytes: Some(1),
            ..Default::default()
        },
        now_ms(),
    );
    assert_eq!(by_project.candidates.len(), 2, "old + recent, not pinned");

    // Execute moves exactly the planned files.
    let trash = home.path().join("trash");
    let targets: Vec<CleanupTarget> = plan
        .candidates
        .iter()
        .map(|c| CleanupTarget {
            provider_id: c.provider_id.clone(),
            session_id: c.session_id.clone(),
            source_path: c.source_path.clone(),
        })
        .collect();
    let result = execute_in(&trash, &sessions, &annotations, &targets);
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(result.trash_ids.len(), 2);
    assert_eq!(result.moved_bytes, plan.total_bytes);
    for c in &plan.candidates {
        for f in &c.files {
            assert!(!Path::new(f).exists(), "{f} moved");
        }
    }
    assert!(pinned.exists() && recent.exists(), "others untouched");
    assert!(!codex_old.exists());

    // A pinned session is refused even when requested directly.
    let refused = execute_in(
        &trash,
        &sessions,
        &annotations,
        &[CleanupTarget {
            provider_id: "claude".into(),
            session_id: "pinned".into(),
            source_path: pinned.display().to_string(),
        }],
    );
    assert_eq!(refused.failed.len(), 1);
    assert!(pinned.exists());

    // Restore from the trash.
    let entries = trash::list_in(&trash);
    assert_eq!(entries.len(), 2);
    for e in &entries {
        assert_eq!(e.kind, TrashKind::Session);
        restore_entry(&trash, e).unwrap();
        trash::remove_in(&trash, &e.id).unwrap();
    }
    assert_eq!(std::fs::read(&old).unwrap(), before_old);
    assert!(sidecar.join("subagents/agent-1.jsonl").exists());
    assert!(codex_old.exists());
    assert!(trash::list_in(&trash).is_empty());
}

#[test]
#[serial]
fn restore_refuses_to_overwrite() {
    let home = TestHome::new();
    crate::session_manager::index::reset_for_tests(home.path().join("idx.json"));
    let projects = home.path().join(".claude/projects/-p");
    let path = claude_session(&projects, "x", "/p", "2026-01-01T00:00:00Z");
    let sessions = scan();
    let trash = home.path().join("trash");
    let result = execute_in(
        &trash,
        &sessions,
        &[],
        &[CleanupTarget {
            provider_id: "claude".into(),
            session_id: "x".into(),
            source_path: sessions[0].source_path.clone().unwrap(),
        }],
    );
    assert_eq!(result.trash_ids.len(), 1);
    std::fs::write(&path, "new").unwrap();
    let entry = trash::get_in(&trash, &result.trash_ids[0]).unwrap();
    assert!(restore_entry(&trash, &entry).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
}
