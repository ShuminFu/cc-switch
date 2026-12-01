//! Skills 数据访问对象
//!
//! 提供 Skills 和 Skill Repos 的 CRUD 操作。
//!
//! v3.10.0+ 统一管理架构：
//! - Skills 使用统一的 id 主键，支持四应用启用标志
//! - 实际文件存储在 ~/.cc-switch/skills/，同步到各应用目录

use crate::app_config::{InstalledSkill, SkillApps};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::skill::SkillRepo;
use indexmap::IndexMap;
use rusqlite::params;

/// `settings` row holding the GitHub token for private skill repos (SKILL-F2):
/// `{"githubToken": "..."}`, stored as a keychain reference when keychain
/// storage is on. Device-local: never applied from a sync download and
/// stripped from unencrypted uploads.
pub(crate) const SKILL_GITHUB_AUTH_KEY: &str = "skill_github_auth";

/// Where the GitHub token is kept (never the token itself).
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SkillTokenStatus {
    pub configured: bool,
    /// Stored in the OS keychain (otherwise in the local database).
    pub in_keychain: bool,
}

impl Database {
    // ========== GitHub token (SKILL-F2) ==========

    fn skill_auth_raw(&self) -> Result<Option<String>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [SKILL_GITHUB_AUTH_KEY],
            |r| r.get::<_, String>(0),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            e => Err(AppError::Database(e.to_string())),
        })
    }

    /// The GitHub token for private skill repositories, resolved from the
    /// keychain when needed. `None` when not configured or unreadable.
    pub fn get_skill_github_token(&self) -> Result<Option<String>, AppError> {
        let Some(raw) = self.skill_auth_raw()? else {
            return Ok(None);
        };
        let resolved = self.resolve_secret_json(raw);
        let token = serde_json::from_str::<serde_json::Value>(&resolved)
            .ok()
            .and_then(|v| {
                v.get("githubToken")
                    .and_then(|t| t.as_str())
                    .map(str::to_string)
            })
            .filter(|t| !t.is_empty() && !crate::services::secret_store::is_reference(t));
        Ok(token)
    }

    pub fn skill_github_token_status(&self) -> Result<SkillTokenStatus, AppError> {
        let raw = self.skill_auth_raw()?;
        Ok(SkillTokenStatus {
            configured: self.get_skill_github_token()?.is_some(),
            in_keychain: raw.is_some_and(|r| r.contains(crate::services::secret_store::REF_PREFIX)),
        })
    }

    /// Save (`Some`) or remove (`None`) the token. Goes to the keychain when
    /// keychain storage is on; the old keychain entry is deleted when dropped.
    pub fn set_skill_github_token(&self, token: Option<&str>) -> Result<(), AppError> {
        use crate::services::secret_store::{ref_base, KIND_SKILL_AUTH};
        let base = ref_base(KIND_SKILL_AUTH, &[]);
        let old = self.skill_auth_raw()?;
        let new = match token {
            Some(t) => {
                let value = serde_json::json!({ "githubToken": t });
                let json = self.encode_secret_json(&base, &value)?;
                self.set_setting(SKILL_GITHUB_AUTH_KEY, &json)?;
                Some(json)
            }
            None => {
                let conn = lock_conn!(self.conn);
                conn.execute(
                    "DELETE FROM settings WHERE key = ?1",
                    [SKILL_GITHUB_AUTH_KEY],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
                drop(conn);
                self.invalidate_settings_cache();
                None
            }
        };
        self.forget_dropped_secrets(&base, old.as_deref(), new.as_deref());
        Ok(())
    }

    // ========== InstalledSkill CRUD ==========

    /// 获取所有已安装的 Skills
    pub fn get_all_installed_skills(&self) -> Result<IndexMap<String, InstalledSkill>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT id, name, description, directory, repo_owner, repo_name, repo_branch,
                        readme_url, enabled_claude, enabled_codex, enabled_gemini, enabled_grokbuild,
                        enabled_opencode, enabled_hermes, installed_at, content_hash, updated_at,
                        pinned_ref, commit_sha
                 FROM skills ORDER BY name ASC",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        let skill_iter = stmt
            .query_map([], |row| {
                Ok(InstalledSkill {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    description: row.get(2)?,
                    directory: row.get(3)?,
                    repo_owner: row.get(4)?,
                    repo_name: row.get(5)?,
                    repo_branch: row.get(6)?,
                    readme_url: row.get(7)?,
                    apps: SkillApps {
                        claude: row.get(8)?,
                        codex: row.get(9)?,
                        gemini: row.get(10)?,
                        grokbuild: row.get(11)?,
                        opencode: row.get(12)?,
                        hermes: row.get(13)?,
                    },
                    installed_at: row.get(14)?,
                    content_hash: row.get(15)?,
                    updated_at: row.get::<_, i64>(16).unwrap_or(0),
                    pinned_ref: row.get(17)?,
                    commit_sha: row.get(18)?,
                })
            })
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut skills = IndexMap::new();
        for skill_res in skill_iter {
            let skill = skill_res.map_err(|e| AppError::Database(e.to_string()))?;
            skills.insert(skill.id.clone(), skill);
        }
        Ok(skills)
    }

    /// 获取单个已安装的 Skill
    pub fn get_installed_skill(&self, id: &str) -> Result<Option<InstalledSkill>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT id, name, description, directory, repo_owner, repo_name, repo_branch,
                        readme_url, enabled_claude, enabled_codex, enabled_gemini, enabled_grokbuild,
                        enabled_opencode, enabled_hermes, installed_at, content_hash, updated_at,
                        pinned_ref, commit_sha
                 FROM skills WHERE id = ?1",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        let result = stmt.query_row([id], |row| {
            Ok(InstalledSkill {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                directory: row.get(3)?,
                repo_owner: row.get(4)?,
                repo_name: row.get(5)?,
                repo_branch: row.get(6)?,
                readme_url: row.get(7)?,
                apps: SkillApps {
                    claude: row.get(8)?,
                    codex: row.get(9)?,
                    gemini: row.get(10)?,
                    grokbuild: row.get(11)?,
                    opencode: row.get(12)?,
                    hermes: row.get(13)?,
                },
                installed_at: row.get(14)?,
                content_hash: row.get(15)?,
                updated_at: row.get::<_, i64>(16).unwrap_or(0),
                pinned_ref: row.get(17)?,
                commit_sha: row.get(18)?,
            })
        });

        match result {
            Ok(skill) => Ok(Some(skill)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(AppError::Database(e.to_string())),
        }
    }

    /// 保存 Skill（添加或更新）
    pub fn save_skill(&self, skill: &InstalledSkill) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT OR REPLACE INTO skills
             (id, name, description, directory, repo_owner, repo_name, repo_branch,
              readme_url, enabled_claude, enabled_codex, enabled_gemini, enabled_grokbuild, enabled_opencode, enabled_hermes,
              installed_at, content_hash, updated_at, pinned_ref, commit_sha)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
            params![
                skill.id,
                skill.name,
                skill.description,
                skill.directory,
                skill.repo_owner,
                skill.repo_name,
                skill.repo_branch,
                skill.readme_url,
                skill.apps.claude,
                skill.apps.codex,
                skill.apps.gemini,
                skill.apps.grokbuild,
                skill.apps.opencode,
                skill.apps.hermes,
                skill.installed_at,
                skill.content_hash,
                skill.updated_at,
                skill.pinned_ref,
                skill.commit_sha,
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 删除 Skill
    pub fn delete_skill(&self, id: &str) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let affected = conn
            .execute("DELETE FROM skills WHERE id = ?1", params![id])
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(affected > 0)
    }

    /// 清空所有 Skills（用于迁移）
    pub fn clear_skills(&self) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute("DELETE FROM skills", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 更新 Skill 的应用启用状态
    pub fn update_skill_apps(&self, id: &str, apps: &SkillApps) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let affected = conn
            .execute(
                "UPDATE skills SET enabled_claude = ?1, enabled_codex = ?2, enabled_gemini = ?3, enabled_grokbuild = ?4, enabled_opencode = ?5, enabled_hermes = ?6 WHERE id = ?7",
                params![apps.claude, apps.codex, apps.gemini, apps.grokbuild, apps.opencode, apps.hermes, id],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(affected > 0)
    }

    /// 更新 Skill 的内容哈希和更新时间
    pub fn update_skill_hash(
        &self,
        id: &str,
        content_hash: &str,
        updated_at: i64,
    ) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let affected = conn
            .execute(
                "UPDATE skills SET content_hash = ?1, updated_at = ?2 WHERE id = ?3",
                params![content_hash, updated_at, id],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(affected > 0)
    }

    // ========== SkillRepo CRUD（保持原有） ==========

    /// 获取所有 Skill 仓库
    pub fn get_skill_repos(&self) -> Result<Vec<SkillRepo>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT owner, name, branch, enabled FROM skill_repos ORDER BY owner ASC, name ASC",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        let repo_iter = stmt
            .query_map([], |row| {
                Ok(SkillRepo {
                    owner: row.get(0)?,
                    name: row.get(1)?,
                    branch: row.get(2)?,
                    enabled: row.get(3)?,
                })
            })
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut repos = Vec::new();
        for repo_res in repo_iter {
            repos.push(repo_res.map_err(|e| AppError::Database(e.to_string()))?);
        }
        Ok(repos)
    }

    /// 保存 Skill 仓库
    pub fn save_skill_repo(&self, repo: &SkillRepo) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT OR REPLACE INTO skill_repos (owner, name, branch, enabled) VALUES (?1, ?2, ?3, ?4)",
            params![repo.owner, repo.name, repo.branch, repo.enabled],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 删除 Skill 仓库
    pub fn delete_skill_repo(&self, owner: &str, name: &str) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "DELETE FROM skill_repos WHERE owner = ?1 AND name = ?2",
            params![owner, name],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 初始化默认的 Skill 仓库（启动时调用，每个数据库仅执行一次）
    pub fn init_default_skill_repos(&self) -> Result<usize, AppError> {
        const INITIALIZED_KEY: &str = "default_skill_repos_initialized";

        if self.get_bool_flag(INITIALIZED_KEY)? {
            return Ok(0);
        }

        // 兼容升级前已经存在的用户选择，并记录初始化状态，避免以后删空后恢复默认值。
        if !self.get_skill_repos()?.is_empty() {
            self.set_setting(INITIALIZED_KEY, "true")?;
            return Ok(0);
        }

        let default_store = crate::services::skill::SkillStore::default();
        let mut count = 0;

        for repo in &default_store.repos {
            self.save_skill_repo(repo)?;
            count += 1;
            log::info!("初始化默认 Skill 仓库: {}/{}", repo.owner, repo.name);
        }

        self.set_setting(INITIALIZED_KEY, "true")?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(id: &str) -> InstalledSkill {
        InstalledSkill {
            id: id.to_string(),
            name: id.to_uppercase(),
            description: None,
            directory: id.replace(':', "_"),
            repo_owner: Some("acme".into()),
            repo_name: Some("skills".into()),
            repo_branch: Some("main".into()),
            readme_url: None,
            apps: SkillApps {
                claude: true,
                ..Default::default()
            },
            installed_at: 1,
            content_hash: None,
            updated_at: 0,
            pinned_ref: None,
            commit_sha: None,
        }
    }

    #[test]
    fn skill_crud_round_trip() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.save_skill(&skill("acme/skills:a"))?;
        assert!(db.get_installed_skill("acme/skills:a")?.is_some());
        assert_eq!(db.get_all_installed_skills()?.len(), 1);

        let apps = SkillApps {
            codex: true,
            ..Default::default()
        };
        assert!(db.update_skill_apps("acme/skills:a", &apps)?);
        let loaded = db.get_installed_skill("acme/skills:a")?.unwrap();
        assert!(loaded.apps.codex && !loaded.apps.claude);

        assert!(db.update_skill_hash("acme/skills:a", "abc", 42)?);
        let loaded = db.get_installed_skill("acme/skills:a")?.unwrap();
        assert_eq!(loaded.content_hash.as_deref(), Some("abc"));
        assert_eq!(loaded.updated_at, 42);

        // 不存在的 id：更新返回 false，删除返回 false
        assert!(!db.update_skill_apps("missing", &apps)?);
        assert!(db.delete_skill("acme/skills:a")?);
        assert!(!db.delete_skill("acme/skills:a")?);
        Ok(())
    }

    #[test]
    fn github_token_plain_keychain_and_removal() -> Result<(), AppError> {
        let store = std::sync::Arc::new(crate::services::secret_store::MemoryStore::default());
        let db = Database::memory_with_secret_store(store.clone())?;
        assert!(!db.skill_github_token_status()?.configured);

        // Without keychain storage the token sits in the DB.
        db.set_skill_github_token(Some("ghp_plain_1234"))?;
        assert_eq!(
            db.get_skill_github_token()?.as_deref(),
            Some("ghp_plain_1234")
        );
        let status = db.skill_github_token_status()?;
        assert!(status.configured && !status.in_keychain);

        // Moving secrets to the keychain covers the token row too.
        let report = db.migrate_secrets_to_keychain()?;
        assert_eq!(report.skill_auth, 1);
        assert!(!db.export_sql_string()?.contains("ghp_plain_1234"));
        db.secrets.clear_cache();
        assert_eq!(
            db.get_skill_github_token()?.as_deref(),
            Some("ghp_plain_1234")
        );
        assert!(db.skill_github_token_status()?.in_keychain);

        // Replacing writes a new reference; removing drops the keychain entry.
        db.set_skill_github_token(Some("ghp_new_5678"))?;
        assert_eq!(
            db.get_skill_github_token()?.as_deref(),
            Some("ghp_new_5678")
        );
        assert!(store.len() >= 1);
        db.set_skill_github_token(None)?;
        assert_eq!(db.get_skill_github_token()?, None);
        assert_eq!(store.len(), 0);
        Ok(())
    }

    #[test]
    fn github_token_is_stripped_from_unencrypted_sync() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.set_skill_github_token(Some("ghp_sync_9999"))?;
        let stripped = db.export_sql_string_for_sync_stripped()?;
        assert!(!stripped.contains("ghp_sync_9999"));
        Ok(())
    }

    #[test]
    fn pin_and_commit_round_trip() -> Result<(), AppError> {
        let db = Database::memory()?;
        let mut s = skill("acme/skills:p");
        s.pinned_ref = Some("v1.0.0".into());
        s.commit_sha = Some("0123456789abcdef0123456789abcdef01234567".into());
        db.save_skill(&s)?;
        let loaded = db.get_installed_skill("acme/skills:p")?.unwrap();
        assert_eq!(loaded.pinned_ref.as_deref(), Some("v1.0.0"));
        assert_eq!(loaded.commit_sha, s.commit_sha);
        let all = db.get_all_installed_skills()?;
        assert_eq!(all["acme/skills:p"].pinned_ref.as_deref(), Some("v1.0.0"));
        Ok(())
    }

    #[test]
    fn default_repos_are_seeded_once() -> Result<(), AppError> {
        let db = Database::memory()?;
        // Database::memory 可能已在建表时初始化；清空后重新验证"只执行一次"语义
        for repo in db.get_skill_repos()? {
            db.delete_skill_repo(&repo.owner, &repo.name)?;
        }
        db.set_setting("default_skill_repos_initialized", "false")?;
        let first = db.init_default_skill_repos()?;
        assert!(first > 0);
        assert_eq!(db.get_skill_repos()?.len(), first);
        // 用户删空后不会被重新填充
        for repo in db.get_skill_repos()? {
            db.delete_skill_repo(&repo.owner, &repo.name)?;
        }
        assert_eq!(db.init_default_skill_repos()?, 0);
        assert!(db.get_skill_repos()?.is_empty());
        Ok(())
    }
}
