//! Skills update checker (PL-13).
//!
//! Installed skills from a GitHub repository are compared with the repo's
//! latest commit:
//!
//! 1. A cheap request asks GitHub for the branch's head commit
//!    (`Accept: application/vnd.github.sha`, no download).
//! 2. Only when that commit differs from the one checked last time is the
//!    repository downloaded and each skill's content hash compared
//!    ([`SkillService::check_repo_updates`], also used by the manual check).
//!
//! The background run happens at most once a day, only while the catalog
//! auto-update setting (`catalogAutoUpdate`) is on, and is silent on network
//! errors (a repo that cannot be reached keeps its previous result). Newly
//! found updates are recorded in the activity center and announced with the
//! `skill-updates-available` event. Nothing is ever updated automatically:
//! the user clicks *Update* per skill.

use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::time::timeout;

use super::{DiscoverableSkill, SkillRepo, SkillService, SkillUpdateInfo};
use crate::app_config::InstalledSkill;
use crate::database::Database;

/// `settings` key of the persisted [`UpdateState`].
const STATE_KEY: &str = "skill_update_state";
/// Background checks run at most this often.
pub const CHECK_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;
/// First background check after startup.
const STARTUP_DELAY: Duration = Duration::from_secs(120);
/// How often the background loop wakes up to see whether a check is due.
const TICK: Duration = Duration::from_secs(60 * 60);

/// What the last check found for one repository.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoState {
    /// Head commit the skills were compared against.
    pub head: String,
    pub updates: Vec<SkillUpdateInfo>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    /// Unix ms of the last background / manual run.
    #[serde(default)]
    pub last_run: i64,
    /// `owner/name@branch` -> state.
    #[serde(default)]
    pub repos: BTreeMap<String, RepoState>,
    /// Skill ids already announced (so each update is announced once).
    #[serde(default)]
    pub notified: Vec<String>,
}

/// Result of one run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CheckSummary {
    pub updates: Vec<SkillUpdateInfo>,
    /// Updates that were not announced before.
    pub newly_available: Vec<SkillUpdateInfo>,
}

fn repo_key(repo: &SkillRepo) -> String {
    format!("{}/{}@{}", repo.owner, repo.name, repo.branch)
}

/// Installed skills grouped by source repository (local skills skipped).
pub(crate) fn repo_groups(
    skills: impl IntoIterator<Item = InstalledSkill>,
) -> Vec<(SkillRepo, Vec<InstalledSkill>)> {
    let mut groups: BTreeMap<(String, String, String), Vec<InstalledSkill>> = BTreeMap::new();
    for skill in skills {
        let (Some(owner), Some(name)) = (&skill.repo_owner, &skill.repo_name) else {
            continue;
        };
        let branch = skill.repo_branch.clone().unwrap_or_else(|| "main".into());
        groups
            .entry((owner.clone(), name.clone(), branch))
            .or_default()
            .push(skill);
    }
    groups
        .into_iter()
        .map(|((owner, name, branch), skills)| {
            (
                SkillRepo {
                    owner,
                    name,
                    branch,
                    enabled: true,
                },
                skills,
            )
        })
        .collect()
}

pub fn load_state(db: &Database) -> UpdateState {
    db.get_setting(STATE_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_state(db: &Database, state: &UpdateState) {
    match serde_json::to_string(state) {
        Ok(text) => {
            if let Err(e) = db.set_setting(STATE_KEY, &text) {
                log::warn!("[skills] update state not saved: {e}");
            }
        }
        Err(e) => log::warn!("[skills] update state not serialized: {e}"),
    }
}

/// Updates known from the last check, limited to skills that are still
/// installed and not updated since (their hash is not the remote one yet).
pub fn cached_updates(db: &Database) -> Vec<SkillUpdateInfo> {
    let installed = db.get_all_installed_skills().unwrap_or_default();
    load_state(db)
        .repos
        .into_values()
        .flat_map(|r| r.updates)
        .filter(|u| {
            installed
                .get(&u.id)
                .is_some_and(|s| s.content_hash.as_deref() != Some(u.remote_hash.as_str()))
        })
        .collect()
}

/// Whether a background run is due (`catalogAutoUpdate` off = never).
pub fn is_due(auto_update: Option<bool>, last_run: i64, now_ms: i64) -> bool {
    auto_update != Some(false) && now_ms - last_run >= CHECK_INTERVAL_MS
}

/// One check over `groups`. `head` returns a repo's head commit (errors are
/// ignored: the repo keeps its previous result); `compare` downloads and
/// compares a repo whose head changed (`None` = download failed).
pub async fn run_with<H, HF, C, CF>(
    db: &Database,
    groups: Vec<(SkillRepo, Vec<InstalledSkill>)>,
    now_ms: i64,
    head: H,
    compare: C,
) -> CheckSummary
where
    H: Fn(SkillRepo) -> HF,
    HF: Future<Output = Result<String, String>>,
    C: Fn(SkillRepo, Vec<InstalledSkill>) -> CF,
    CF: Future<Output = Option<Vec<SkillUpdateInfo>>>,
{
    let mut state = load_state(db);
    let mut repos = BTreeMap::new();
    for (repo, skills) in groups {
        let key = repo_key(&repo);
        let ids: HashSet<&str> = skills.iter().map(|s| s.id.as_str()).collect();
        let previous = state.repos.get(&key).cloned();
        let next = match head(repo.clone()).await {
            Err(e) => {
                log::debug!("[skills] update check skipped for {key}: {e}");
                previous
            }
            Ok(sha) if previous.as_ref().is_some_and(|p| p.head == sha) => previous,
            Ok(sha) => match compare(repo.clone(), skills.clone()).await {
                Some(updates) => Some(RepoState { head: sha, updates }),
                None => previous,
            },
        };
        if let Some(mut next) = next {
            next.updates.retain(|u| ids.contains(u.id.as_str()));
            repos.insert(key, next);
        }
    }
    state.repos = repos;
    state.last_run = now_ms;
    let updates: Vec<SkillUpdateInfo> = state
        .repos
        .values()
        .flat_map(|r| r.updates.iter().cloned())
        .collect();
    let notified: HashSet<&str> = state.notified.iter().map(String::as_str).collect();
    let newly_available: Vec<SkillUpdateInfo> = updates
        .iter()
        .filter(|u| !notified.contains(u.id.as_str()))
        .cloned()
        .collect();
    state.notified = updates.iter().map(|u| u.id.clone()).collect();
    save_state(db, &state);
    CheckSummary {
        updates,
        newly_available,
    }
}

/// Head commit of `repo`'s branch from the GitHub API (no download).
pub async fn fetch_head(repo: &SkillRepo) -> Result<String, String> {
    let url = format!(
        "https://api.github.com/repos/{}/{}/commits/{}",
        repo.owner, repo.name, repo.branch
    );
    let resp = crate::proxy::http_client::get()
        .get(&url)
        .header("Accept", "application/vnd.github.sha")
        .header("User-Agent", "cc-switch")
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let sha = resp.text().await.map_err(|e| e.without_url().to_string())?;
    let sha = sha.trim().to_string();
    if sha.len() < 7 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("unexpected response".into());
    }
    Ok(sha)
}

impl SkillService {
    /// Download `repo` and compare each installed skill's content hash with
    /// the downloaded copy. `None` when the download failed.
    pub(crate) async fn check_repo_updates(
        &self,
        db: &Arc<Database>,
        repo: &SkillRepo,
        group_skills: &[InstalledSkill],
        ssot_dir: &Path,
    ) -> Option<Vec<SkillUpdateInfo>> {
        let (temp_dir, _used_branch) =
            match timeout(Duration::from_secs(60), self.download_repo(repo)).await {
                Ok(Ok(result)) => result,
                Ok(Err(e)) => {
                    log::warn!("检查更新时下载 {}/{} 失败: {e}", repo.owner, repo.name);
                    return None;
                }
                Err(_) => {
                    log::warn!("检查更新时下载 {}/{} 超时", repo.owner, repo.name);
                    return None;
                }
            };

        let mut remote_skills: Vec<DiscoverableSkill> = Vec::new();
        let _ = self.scan_dir_recursive(&temp_dir, &temp_dir, repo, &mut remote_skills);
        let mut updates = Vec::new();
        for skill in group_skills {
            // Match on the last segment of the remote directory.
            let remote_match = remote_skills.iter().find(|rs| {
                let remote_install_name = rs.directory.rsplit('/').next().unwrap_or(&rs.directory);
                remote_install_name.eq_ignore_ascii_case(&skill.directory)
            });
            let Some(remote_skill_dir) = remote_match
                .and_then(|rs| Self::resolve_skill_source_dir(&temp_dir, &rs.directory))
            else {
                continue;
            };
            let remote_hash = match Self::compute_dir_hash(&remote_skill_dir) {
                Ok(h) => h,
                Err(e) => {
                    log::warn!("计算远程哈希失败 {}: {e}", skill.id);
                    continue;
                }
            };
            // Local hash: from the database, else computed (and stored) now.
            let local_hash = match &skill.content_hash {
                Some(h) => Some(h.clone()),
                None => {
                    let local_dir = ssot_dir.join(&skill.directory);
                    if local_dir.exists() {
                        Self::compute_dir_hash(&local_dir).ok().inspect(|h| {
                            let _ = db.update_skill_hash(&skill.id, h, 0);
                        })
                    } else {
                        None
                    }
                }
            };
            if local_hash.as_deref() != Some(&remote_hash) {
                updates.push(SkillUpdateInfo {
                    id: skill.id.clone(),
                    name: skill.name.clone(),
                    current_hash: local_hash,
                    remote_hash,
                });
            }
        }
        let _ = std::fs::remove_dir_all(&temp_dir);
        Some(updates)
    }

    /// One update check with the real network (head commit, then download
    /// only for repos whose head changed).
    pub async fn check_updates_incremental(
        self: &Arc<Self>,
        db: &Arc<Database>,
    ) -> anyhow::Result<CheckSummary> {
        let skills = db.get_all_installed_skills()?;
        let ssot_dir = Self::get_ssot_dir()?;
        let groups = repo_groups(skills.into_values());
        let now = chrono::Utc::now().timestamp_millis();
        let summary = run_with(
            db,
            groups,
            now,
            |repo| async move { fetch_head(&repo).await },
            |repo, skills| {
                let service = Arc::clone(self);
                let db = Arc::clone(db);
                let ssot_dir = ssot_dir.clone();
                async move {
                    service
                        .check_repo_updates(&db, &repo, &skills, &ssot_dir)
                        .await
                }
            },
        )
        .await;
        Ok(summary)
    }
}

/// Announce newly found updates (activity center + UI event).
fn announce(db: &Database, handle: &tauri::AppHandle, summary: &CheckSummary) {
    use tauri::Emitter;
    if summary.newly_available.is_empty() {
        return;
    }
    let names: Vec<&str> = summary
        .newly_available
        .iter()
        .map(|u| u.name.as_str())
        .collect();
    crate::services::activity::record(
        db,
        crate::services::activity::ActivityKind::SkillUpdatesAvailable,
        None,
        serde_json::json!({ "count": names.len(), "skills": names.join(", ") }),
    );
    let _ = handle.emit("skill-updates-available", &summary.updates);
}

/// Background loop: first check shortly after startup, then daily. Skipped
/// while `catalogAutoUpdate` is off; never updates anything itself.
pub fn spawn_periodic(handle: tauri::AppHandle, service: Arc<SkillService>, db: Arc<Database>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(STARTUP_DELAY).await;
        loop {
            let auto = crate::settings::get_settings().catalog_auto_update;
            let now = chrono::Utc::now().timestamp_millis();
            if is_due(auto, load_state(&db).last_run, now) {
                match service.check_updates_incremental(&db).await {
                    Ok(summary) => announce(&db, &handle, &summary),
                    Err(e) => log::debug!("[skills] update check skipped: {e}"),
                }
            }
            tokio::time::sleep(TICK).await;
        }
    });
}

#[cfg(test)]
#[path = "update_check_tests.rs"]
mod tests;
