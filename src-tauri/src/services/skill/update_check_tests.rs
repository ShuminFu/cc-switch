//! PL-13: update checker logic with fake network.

use std::cell::RefCell;

use super::*;
use crate::app_config::SkillApps;

fn skill(id: &str, owner: Option<&str>) -> InstalledSkill {
    InstalledSkill {
        id: id.into(),
        name: format!("{id} name"),
        description: None,
        directory: id.into(),
        repo_owner: owner.map(str::to_string),
        repo_name: owner.map(|_| "skills".to_string()),
        repo_branch: None,
        readme_url: None,
        apps: SkillApps::default(),
        installed_at: 0,
        content_hash: Some("old".into()),
        updated_at: 0,
    }
}

fn update(id: &str) -> SkillUpdateInfo {
    SkillUpdateInfo {
        id: id.into(),
        name: format!("{id} name"),
        current_hash: Some("old".into()),
        remote_hash: "new".into(),
    }
}

#[test]
fn groups_by_repo_and_skips_local_skills() {
    let groups = repo_groups(vec![
        skill("a", Some("acme")),
        skill("local", None),
        skill("b", Some("acme")),
        skill("c", Some("other")),
    ]);
    let keys: Vec<_> = groups.iter().map(|(r, s)| (repo_key(r), s.len())).collect();
    assert_eq!(
        keys,
        [
            ("acme/skills@main".to_string(), 2),
            ("other/skills@main".to_string(), 1)
        ]
    );
}

#[test]
fn respects_the_catalog_auto_update_setting_and_interval() {
    assert!(is_due(None, 0, CHECK_INTERVAL_MS));
    assert!(is_due(Some(true), 0, CHECK_INTERVAL_MS));
    assert!(!is_due(Some(false), 0, CHECK_INTERVAL_MS * 10));
    assert!(!is_due(None, 1_000, 1_000 + CHECK_INTERVAL_MS - 1));
}

#[tokio::test]
async fn downloads_only_when_the_head_commit_changed_and_announces_once() {
    let db = Database::memory().unwrap();
    let groups = || repo_groups(vec![skill("a", Some("acme")), skill("b", Some("acme"))]);
    let downloads = RefCell::new(0);
    let head = RefCell::new("sha1".to_string());

    let run = |now| {
        run_with(
            &db,
            groups(),
            now,
            |_| {
                let h = head.borrow().clone();
                async move { Ok(h) }
            },
            |_, _| {
                *downloads.borrow_mut() += 1;
                async { Some(vec![update("a")]) }
            },
        )
    };

    let first = run(1).await;
    assert_eq!(first.updates, [update("a")]);
    assert_eq!(first.newly_available, [update("a")]);
    assert_eq!(*downloads.borrow(), 1);

    // Same head: cached result, no download, not announced again.
    let second = run(2).await;
    assert_eq!(second.updates, [update("a")]);
    assert!(second.newly_available.is_empty());
    assert_eq!(*downloads.borrow(), 1);
    assert_eq!(load_state(&db).last_run, 2);

    // New head: downloaded again.
    *head.borrow_mut() = "sha2".into();
    run(3).await;
    assert_eq!(*downloads.borrow(), 2);
}

#[tokio::test]
async fn network_failures_are_silent_and_keep_the_previous_result() {
    let db = Database::memory().unwrap();
    let groups = || repo_groups(vec![skill("a", Some("acme"))]);
    run_with(
        &db,
        groups(),
        1,
        |_| async { Ok("sha1".to_string()) },
        |_, _| async { Some(vec![update("a")]) },
    )
    .await;

    // Head request fails: previous result kept, nothing announced.
    let offline = run_with(
        &db,
        groups(),
        2,
        |_| async { Err("offline".to_string()) },
        |_, _| async { panic!("no download without a head") },
    )
    .await;
    assert_eq!(offline.updates, [update("a")]);
    assert!(offline.newly_available.is_empty());

    // Head changed but the download fails: previous result kept and the
    // head is not advanced (so the next run tries again).
    let failed = run_with(
        &db,
        groups(),
        3,
        |_| async { Ok("sha2".to_string()) },
        |_, _| async { None },
    )
    .await;
    assert_eq!(failed.updates, [update("a")]);
    assert_eq!(load_state(&db).repos["acme/skills@main"].head, "sha1");
}

#[tokio::test]
async fn uninstalled_skills_and_repos_drop_out() {
    let db = Database::memory().unwrap();
    run_with(
        &db,
        repo_groups(vec![skill("a", Some("acme")), skill("b", Some("acme"))]),
        1,
        |_| async { Ok("sha1".to_string()) },
        |_, _| async { Some(vec![update("a"), update("b")]) },
    )
    .await;
    // "a" was uninstalled; the head is unchanged, so the cache is reused.
    let summary = run_with(
        &db,
        repo_groups(vec![skill("b", Some("acme"))]),
        2,
        |_| async { Ok("sha1".to_string()) },
        |_, _| async { panic!("cached") },
    )
    .await;
    assert_eq!(summary.updates, [update("b")]);
    let summary = run_with(
        &db,
        vec![],
        3,
        |_| async { Ok(String::new()) },
        |_, _| async { None },
    )
    .await;
    assert!(summary.updates.is_empty());
    assert!(load_state(&db).repos.is_empty());
}

#[tokio::test]
async fn cached_updates_hide_skills_updated_or_removed_since() {
    let db = Database::memory().unwrap();
    db.save_skill(&skill("a", Some("acme"))).unwrap();
    db.save_skill(&skill("b", Some("acme"))).unwrap();
    run_with(
        &db,
        repo_groups(vec![skill("a", Some("acme")), skill("b", Some("acme"))]),
        1,
        |_| async { Ok("sha1".to_string()) },
        |_, _| async { Some(vec![update("a"), update("b")]) },
    )
    .await;
    assert_eq!(cached_updates(&db).len(), 2);
    // "a" was updated (its hash is now the remote one), "b" uninstalled.
    db.update_skill_hash("a", "new", 5).unwrap();
    db.delete_skill("b").unwrap();
    assert!(cached_updates(&db).is_empty());
}
