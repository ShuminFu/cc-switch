//! Skill versions: changelog from GitHub and the optional scheduled update
//! check (SKILL-F1).

#[allow(unused_imports)]
use super::*;

/// DB setting that turns the scheduled update check on.
pub const AUTO_CHECK_KEY: &str = "skill_auto_check_updates";
/// Event emitted with the `Vec<SkillUpdateInfo>` found by a scheduled check.
pub const UPDATES_EVENT: &str = "skill-updates-available";
const FIRST_CHECK_DELAY: std::time::Duration = std::time::Duration::from_secs(5 * 60);
const CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);
const MAX_COMMITS: usize = 30;

/// Source directory of an installed skill inside its repo, from the recorded
/// `readme_url` (`…/blob/<ref>/<dir>/SKILL.md`).
fn skill_source_dir(skill: &InstalledSkill) -> Option<String> {
    let doc = skill
        .readme_url
        .as_deref()
        .and_then(SkillService::extract_doc_path_from_url)?;
    let dir = doc.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    Some(dir.trim_matches('/').to_string())
}

/// Turns a GitHub `GET /repos/{o}/{r}/commits` response into the commits after
/// `installed` (exclusive). `truncated` is set when `installed` was not found.
pub(crate) fn parse_commits(
    raw: &serde_json::Value,
    installed: Option<&str>,
) -> (Vec<SkillCommit>, bool) {
    let mut commits = Vec::new();
    let mut found = false;
    for item in raw.as_array().into_iter().flatten() {
        let Some(sha) = item.get("sha").and_then(|v| v.as_str()) else {
            continue;
        };
        if installed.is_some_and(|i| sha.eq_ignore_ascii_case(i)) {
            found = true;
            break;
        }
        let commit = item.get("commit");
        let message = commit
            .and_then(|c| c.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(200)
            .collect();
        let author = commit
            .and_then(|c| c.get("author"))
            .and_then(|a| a.get("name"))
            .and_then(|n| n.as_str())
            .map(str::to_string);
        let date = commit
            .and_then(|c| c.get("author"))
            .and_then(|a| a.get("date"))
            .and_then(|n| n.as_str())
            .map(str::to_string);
        let url = item
            .get("html_url")
            .and_then(|u| u.as_str())
            .filter(|u| u.starts_with("https://github.com/"))
            .map(str::to_string);
        commits.push(SkillCommit {
            sha: sha.to_string(),
            message,
            author,
            date,
            url,
        });
        if commits.len() >= MAX_COMMITS {
            break;
        }
    }
    (commits, !found)
}

impl SkillService {
    /// Commits that touched the skill's folder since the installed commit.
    pub async fn changelog(&self, db: &Arc<Database>, skill_id: &str) -> Result<SkillChangelog> {
        let skill = db
            .get_installed_skill(skill_id)?
            .ok_or_else(|| anyhow!("Skill not found: {skill_id}"))?;
        let (Some(owner), Some(name)) = (skill.repo_owner.clone(), skill.repo_name.clone()) else {
            return Err(anyhow!("Cannot show changes for a local skill: {skill_id}"));
        };
        let branch = skill.repo_branch.clone().unwrap_or_else(|| "main".into());
        validate_skill_repo_identifiers(&owner, &name, &branch).map_err(|e| anyhow!(e))?;

        let mut url = url::Url::parse(&format!(
            "https://api.github.com/repos/{owner}/{name}/commits"
        ))?;
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("sha", &branch);
            q.append_pair("per_page", &MAX_COMMITS.to_string());
            if let Some(dir) = skill_source_dir(&skill).filter(|d| !d.is_empty()) {
                q.append_pair("path", &dir);
            }
        }
        let resp = self.github_api_get(db, url).await.map_err(|e| anyhow!(e))?;
        let rate_limit_remaining = rate_limit_remaining(resp.headers());
        let status = resp.status();
        if !status.is_success() {
            return Err(anyhow!(github_status_error(status, resp.headers())));
        }
        let raw: serde_json::Value = resp.json().await?;
        let (commits, truncated) = parse_commits(&raw, skill.commit_sha.as_deref());
        Ok(SkillChangelog {
            commits,
            truncated,
            rate_limit_remaining,
        })
    }

    /// GET on api.github.com with the GitHub token when one is configured.
    pub(crate) async fn github_api_get(
        &self,
        db: &Arc<Database>,
        url: url::Url,
    ) -> std::result::Result<reqwest::Response, String> {
        let client = crate::proxy::http_client::get();
        let mut req = client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header(reqwest::header::USER_AGENT, "cc-switch")
            .timeout(std::time::Duration::from_secs(20));
        if let Some(token) = github_token(db) {
            req = req.bearer_auth(token);
        }
        req.send().await.map_err(|e| e.without_url().to_string())
    }
}

/// In-memory copy of the GitHub token for archive downloads, which run
/// without a database handle (discovery). Loaded at startup and whenever the
/// token is changed through [`set_github_token`].
static GITHUB_TOKEN: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

/// The GitHub token for private skill repos (SKILL-F2), if configured.
pub(crate) fn github_token(db: &Database) -> Option<String> {
    db.get_skill_github_token().ok().flatten()
}

/// Token used for archive downloads.
pub(crate) fn cached_github_token() -> Option<String> {
    GITHUB_TOKEN.read().ok().and_then(|t| t.clone())
}

/// Reload the cached token from the database.
pub fn refresh_github_token(db: &Database) {
    if let Ok(mut slot) = GITHUB_TOKEN.write() {
        *slot = github_token(db);
    }
}

/// Characters allowed in a GitHub token (classic `ghp_…`, fine-grained
/// `github_pat_…`, OAuth / app tokens).
pub fn validate_github_token(token: &str) -> std::result::Result<(), String> {
    if token.is_empty() || token.len() > 255 {
        return Err("Token must be 1-255 characters".into());
    }
    if !token
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
    {
        return Err("Token contains unsupported characters".into());
    }
    Ok(())
}

/// Save or remove the token (keychain when enabled) and refresh the cache.
pub fn set_github_token(
    db: &Database,
    token: Option<&str>,
) -> std::result::Result<(), crate::error::AppError> {
    let token = token.map(str::trim).filter(|t| !t.is_empty());
    if let Some(t) = token {
        validate_github_token(t).map_err(crate::error::AppError::InvalidInput)?;
    }
    db.set_skill_github_token(token)?;
    refresh_github_token(db);
    log::info!(
        "[SKILL-F2] GitHub token for skill repositories {}",
        if token.is_some() { "saved" } else { "removed" }
    );
    Ok(())
}

pub(crate) fn rate_limit_remaining(headers: &reqwest::header::HeaderMap) -> Option<u32> {
    headers
        .get("x-ratelimit-remaining")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse().ok())
}

/// `DOWNLOAD_FAILED` with the rate limit details GitHub sends on 403 / 429.
pub(crate) fn github_status_error(
    status: reqwest::StatusCode,
    headers: &reqwest::header::HeaderMap,
) -> crate::error::SkillError {
    let code = status.as_u16().to_string();
    let remaining = rate_limit_remaining(headers).map(|n| n.to_string());
    let reset = headers
        .get("x-ratelimit-reset")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<i64>().ok())
        .and_then(|ts| chrono::DateTime::<chrono::Utc>::from_timestamp(ts, 0))
        .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string());
    let mut context: Vec<(&str, &str)> = vec![("status", &code)];
    if let Some(r) = &remaining {
        context.push(("rateLimitRemaining", r));
    }
    if let Some(r) = &reset {
        context.push(("rateLimitReset", r));
    }
    let limited = remaining.as_deref() == Some("0") || code == "429";
    format_skill_error(
        "DOWNLOAD_FAILED",
        &context,
        Some(match code.as_str() {
            _ if limited => "rateLimited",
            "401" => "checkToken",
            "403" => "http403",
            "404" => "http404",
            _ => "checkNetwork",
        }),
    )
}

/// Starts the scheduled update check (runs only while the setting is on).
pub fn start_auto_check(db: Arc<Database>, app: tauri::AppHandle) {
    use tauri::Emitter;
    tauri::async_runtime::spawn(async move {
        // Off the setup path: reading the keychain can block or prompt.
        {
            let db = db.clone();
            let _ = tokio::task::spawn_blocking(move || refresh_github_token(&db)).await;
        }
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        let service = SkillService::new();
        loop {
            if db.get_bool_flag(AUTO_CHECK_KEY).unwrap_or(false) {
                match service.check_updates(&db).await {
                    Ok(updates) if !updates.is_empty() => {
                        log::info!("[SKILL-F1] scheduled check: {} update(s)", updates.len());
                        let _ = app.emit(UPDATES_EVENT, &updates);
                    }
                    Ok(_) => {}
                    Err(e) => log::warn!("[SKILL-F1] scheduled update check failed: {e}"),
                }
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn commits_stop_at_the_installed_commit() {
        let raw = json!([
            { "sha": "c3", "html_url": "https://github.com/o/r/commit/c3",
              "commit": { "message": "fix: third\n\nbody", "author": { "name": "A", "date": "2026-01-03T00:00:00Z" } } },
            { "sha": "c2", "commit": { "message": "feat: second" } },
            { "sha": "C1", "commit": { "message": "installed" } },
            { "sha": "c0", "commit": { "message": "older" } }
        ]);
        let (commits, truncated) = parse_commits(&raw, Some("c1"));
        assert!(!truncated);
        assert_eq!(
            commits.iter().map(|c| c.sha.as_str()).collect::<Vec<_>>(),
            vec!["c3", "c2"]
        );
        assert_eq!(commits[0].message, "fix: third");
        assert_eq!(commits[0].author.as_deref(), Some("A"));

        let (all, truncated) = parse_commits(&raw, None);
        assert!(truncated);
        assert_eq!(all.len(), 4);
    }

    #[test]
    fn rate_limit_error_carries_remaining_and_reset() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-ratelimit-remaining", "0".parse().unwrap());
        headers.insert("x-ratelimit-reset", "1767225600".parse().unwrap());
        let err = github_status_error(reqwest::StatusCode::FORBIDDEN, &headers);
        assert_eq!(err.code, "DOWNLOAD_FAILED");
        let ctx = |k: &str| {
            err.context
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(ctx("rateLimitRemaining").as_deref(), Some("0"));
        assert!(ctx("rateLimitReset").is_some());
        assert_eq!(err.suggestion.as_deref(), Some("rateLimited"));

        let plain = github_status_error(reqwest::StatusCode::NOT_FOUND, &Default::default());
        assert_eq!(plain.suggestion.as_deref(), Some("http404"));
    }

    #[test]
    fn archive_comment_yields_the_commit() {
        let sha = "0123456789ABCDEF0123456789abcdef01234567";
        assert_eq!(
            archive_commit(format!("{sha}\n").as_bytes()).as_deref(),
            Some(sha.to_ascii_lowercase().as_str())
        );
        assert_eq!(archive_commit(b"not a sha"), None);
        assert_eq!(archive_commit(b""), None);

        // A zip with the commit as archive comment, as GitHub serves it.
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            w.start_file(
                "repo-main/s/SKILL.md",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            std::io::Write::write_all(&mut w, b"---\nname: s\n---\n").unwrap();
            w.set_comment(sha).unwrap();
            w.finish().unwrap();
        }
        let dest = tempfile::tempdir().unwrap();
        let commit = SkillService::extract_repo_archive(buf.into_inner(), dest.path()).unwrap();
        assert_eq!(commit.as_deref(), Some(sha.to_ascii_lowercase().as_str()));
        assert!(dest.path().join("s/SKILL.md").exists());
    }

    #[test]
    fn diff_lists_added_removed_and_modified_files() {
        let local = tempfile::tempdir().unwrap();
        let remote = tempfile::tempdir().unwrap();
        fs::write(local.path().join("SKILL.md"), "old").unwrap();
        fs::write(local.path().join("gone.txt"), "x").unwrap();
        fs::write(local.path().join("same.txt"), "s").unwrap();
        fs::create_dir_all(remote.path().join("lib")).unwrap();
        fs::write(remote.path().join("SKILL.md"), "new").unwrap();
        fs::write(remote.path().join("same.txt"), "s").unwrap();
        fs::write(remote.path().join("lib/new.py"), "n").unwrap();
        let changes = diff_skill_dirs(local.path(), remote.path());
        let got: Vec<(&str, &str)> = changes
            .iter()
            .map(|c| (c.path.as_str(), c.change.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("SKILL.md", "modified"),
                ("gone.txt", "removed"),
                ("lib/new.py", "added")
            ]
        );
    }

    #[test]
    fn archive_urls_use_the_api_only_with_a_token() {
        assert_eq!(
            archive_url("o", "r", "main", true, false),
            "https://github.com/o/r/archive/refs/heads/main.zip"
        );
        assert_eq!(
            archive_url("o", "r", "v1", false, false),
            "https://github.com/o/r/archive/v1.zip"
        );
        assert_eq!(
            archive_url("o", "r", "main", true, true),
            "https://api.github.com/repos/o/r/zipball/main"
        );
    }

    #[test]
    fn github_tokens_are_validated() {
        assert!(validate_github_token("ghp_abcDEF123").is_ok());
        assert!(validate_github_token("github_pat_11AA_bb").is_ok());
        assert!(validate_github_token("").is_err());
        assert!(validate_github_token("abc def").is_err());
        assert!(validate_github_token("abc\nX-Evil: 1").is_err());
    }

    #[test]
    fn pin_refs_are_validated() {
        assert!(validate_pin_ref("v1.2.0").is_ok());
        assert!(validate_pin_ref("0123456789abcdef0123456789abcdef01234567").is_ok());
        assert!(validate_pin_ref("../x").is_err());
        assert!(validate_pin_ref("a b").is_err());
        assert!(validate_pin_ref("x?y").is_err());
    }

    #[test]
    fn source_dir_from_readme_url() {
        let skill = InstalledSkill {
            id: "o/r:a/b".into(),
            name: "b".into(),
            description: None,
            directory: "b".into(),
            repo_owner: Some("o".into()),
            repo_name: Some("r".into()),
            repo_branch: Some("main".into()),
            readme_url: Some("https://github.com/o/r/blob/main/a/b/SKILL.md".into()),
            apps: Default::default(),
            installed_at: 0,
            content_hash: None,
            updated_at: 0,
            pinned_ref: None,
            commit_sha: None,
        };
        assert_eq!(skill_source_dir(&skill).as_deref(), Some("a/b"));
    }
}
