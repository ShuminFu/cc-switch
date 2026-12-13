use indexmap::IndexMap;

use crate::app_config::AppType;
use crate::config::write_text_file;
use crate::error::AppError;
use crate::prompt::Prompt;
use crate::prompt_files::prompt_file_path;
use crate::store::AppState;

/// 安全地获取当前 Unix 时间戳
fn get_unix_timestamp() -> Result<i64, AppError> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .map_err(|e| AppError::Message(format!("Failed to get system time: {e}")))
}

/// Read the live prompt file; `None` when it does not exist.
fn read_live_prompt(path: &std::path::Path) -> Result<Option<String>, AppError> {
    if !path.exists() {
        return Ok(None);
    }
    std::fs::read_to_string(path)
        .map(Some)
        .map_err(|e| AppError::io(path, e))
}

/// Save `live_content` as a new disabled `backup-<ts>` prompt, unless some
/// prompt already holds the same text.
fn backup_live_prompt(
    state: &AppState,
    app: &AppType,
    prompts: &IndexMap<String, Prompt>,
    live_content: String,
) -> Result<(), AppError> {
    if prompts
        .values()
        .any(|p| p.content.trim() == live_content.trim())
    {
        return Ok(());
    }
    let timestamp = get_unix_timestamp()?;
    let mut backup_id = format!("backup-{timestamp}");
    let mut suffix = 1;
    while prompts.contains_key(&backup_id) {
        backup_id = format!("backup-{timestamp}-{suffix}");
        suffix += 1;
    }
    let backup_prompt = Prompt {
        id: backup_id.clone(),
        name: format!(
            "原始提示词 {}",
            chrono::Local::now().format("%Y-%m-%d %H:%M")
        ),
        content: live_content,
        description: Some("自动备份的原始提示词".to_string()),
        enabled: false,
        created_at: Some(timestamp),
        updated_at: Some(timestamp),
    };
    log::info!("回填 live 提示词内容，创建备份: {backup_id}");
    state.db.save_prompt(app.as_str(), &backup_prompt)
}

pub struct PromptService;

impl PromptService {
    pub fn get_prompts(
        state: &AppState,
        app: AppType,
    ) -> Result<IndexMap<String, Prompt>, AppError> {
        state.db.get_prompts(app.as_str())
    }

    /// Save a prompt and keep the live prompt file (CLAUDE.md / AGENTS.md ...) in step.
    ///
    /// The live file is only touched when the saved prompt is, or was, the
    /// enabled one; saving any other disabled prompt (new, edited or deep-linked)
    /// never modifies it. External edits to the live file are never dropped:
    /// - disabling the enabled prompt first backfills the live text into it;
    /// - saving the enabled prompt keeps diverged live text as a backup prompt.
    pub fn upsert_prompt(
        state: &AppState,
        app: AppType,
        id: &str,
        mut prompt: Prompt,
    ) -> Result<(), AppError> {
        if id != prompt.id {
            return Err(AppError::InvalidInput(format!(
                "提示词 id 不一致: {id} != {}",
                prompt.id
            )));
        }

        let prompts = state.db.get_prompts(app.as_str())?;
        let previous = prompts.get(id);
        let was_enabled = previous.is_some_and(|p| p.enabled);

        if prompt.enabled && !was_enabled {
            // Becoming the enabled prompt: reuse enable_prompt (backfill + exclusivity).
            prompt.enabled = false;
            state.db.save_prompt(app.as_str(), &prompt)?;
            return Self::enable_prompt(state, app, id);
        }

        if !was_enabled {
            // Disabled before and after: the live file belongs to someone else.
            state.db.save_prompt(app.as_str(), &prompt)?;
            return Ok(());
        }

        let target_path = prompt_file_path(&app)?;
        let stored_content = previous.map(|p| p.content.as_str()).unwrap_or_default();
        let external_edit = read_live_prompt(&target_path)?
            .filter(|live| !live.trim().is_empty() && live.trim() != stored_content.trim());

        if prompt.enabled {
            // Saving the enabled prompt: keep external edits as a backup prompt.
            if let Some(live) = external_edit {
                backup_live_prompt(state, &app, &prompts, live)?;
            }
            state.db.save_prompt(app.as_str(), &prompt)?;
            write_text_file(&target_path, &prompt.content)?;
            return Ok(());
        }

        // Disabling the enabled prompt: backfill external edits before clearing.
        if let Some(live) = external_edit {
            if prompt.content.trim() == stored_content.trim() {
                log::info!("回填 live 提示词内容到即将禁用的提示词: {id}");
                prompt.content = live;
                prompt.updated_at = Some(get_unix_timestamp()?);
            } else {
                backup_live_prompt(state, &app, &prompts, live)?;
            }
        }
        state.db.save_prompt(app.as_str(), &prompt)?;

        let any_enabled = state
            .db
            .get_prompts(app.as_str())?
            .values()
            .any(|p| p.enabled);
        if !any_enabled && target_path.exists() {
            write_text_file(&target_path, "")?;
        }

        Ok(())
    }

    pub fn delete_prompt(state: &AppState, app: AppType, id: &str) -> Result<(), AppError> {
        let prompts = state.db.get_prompts(app.as_str())?;

        if let Some(prompt) = prompts.get(id) {
            if prompt.enabled {
                return Err(AppError::InvalidInput("无法删除已启用的提示词".to_string()));
            }
        }

        state.db.delete_prompt(app.as_str(), id)?;
        Ok(())
    }

    pub fn enable_prompt(state: &AppState, app: AppType, id: &str) -> Result<(), AppError> {
        // 回填当前 live 文件内容到已启用的提示词，或创建备份
        let target_path = prompt_file_path(&app)?;
        if target_path.exists() {
            if let Ok(live_content) = std::fs::read_to_string(&target_path) {
                if !live_content.trim().is_empty() {
                    let mut prompts = state.db.get_prompts(app.as_str())?;

                    // 尝试回填到当前已启用的提示词
                    if let Some((enabled_id, enabled_prompt)) = prompts
                        .iter_mut()
                        .find(|(_, p)| p.enabled)
                        .map(|(id, p)| (id.clone(), p))
                    {
                        let timestamp = get_unix_timestamp()?;
                        enabled_prompt.content = live_content.clone();
                        enabled_prompt.updated_at = Some(timestamp);
                        log::info!("回填 live 提示词内容到已启用项: {enabled_id}");
                        state.db.save_prompt(app.as_str(), enabled_prompt)?;
                    } else {
                        // 没有已启用的提示词，则创建一次备份（避免重复备份）
                        backup_live_prompt(state, &app, &prompts, live_content)?;
                    }
                }
            }
        }

        // 启用目标提示词并写入文件
        let mut prompts = state.db.get_prompts(app.as_str())?;

        for prompt in prompts.values_mut() {
            prompt.enabled = false;
        }

        if let Some(prompt) = prompts.get_mut(id) {
            prompt.enabled = true;
            write_text_file(&target_path, &prompt.content)?; // 原子写入
            state.db.save_prompt(app.as_str(), prompt)?;
        } else {
            return Err(AppError::InvalidInput(format!("提示词 {id} 不存在")));
        }

        // Save all prompts to disable others
        for (_, prompt) in prompts.iter() {
            state.db.save_prompt(app.as_str(), prompt)?;
        }

        Ok(())
    }

    /// Disable the enabled prompt of `app`, if any, through [`Self::upsert_prompt`]
    /// (external live edits are backfilled, the live file is cleared). When no
    /// CC Switch prompt is enabled the live file is left alone.
    pub fn disable_enabled_prompt(state: &AppState, app: AppType) -> Result<(), AppError> {
        let Some(mut prompt) = state
            .db
            .get_prompts(app.as_str())?
            .into_values()
            .find(|p| p.enabled)
        else {
            return Ok(());
        };
        prompt.enabled = false;
        let id = prompt.id.clone();
        Self::upsert_prompt(state, app, &id, prompt)
    }

    pub fn import_from_file(state: &AppState, app: AppType) -> Result<String, AppError> {
        let file_path = prompt_file_path(&app)?;

        if !file_path.exists() {
            return Err(AppError::Message("提示词文件不存在".to_string()));
        }

        let content =
            std::fs::read_to_string(&file_path).map_err(|e| AppError::io(&file_path, e))?;
        let timestamp = get_unix_timestamp()?;

        let id = format!("imported-{timestamp}");
        let prompt = Prompt {
            id: id.clone(),
            name: format!(
                "导入的提示词 {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M")
            ),
            content,
            description: Some("从现有配置文件导入".to_string()),
            enabled: false,
            created_at: Some(timestamp),
            updated_at: Some(timestamp),
        };

        Self::upsert_prompt(state, app, &id, prompt)?;
        Ok(id)
    }

    pub fn get_current_file_content(app: AppType) -> Result<Option<String>, AppError> {
        let file_path = prompt_file_path(&app)?;
        if !file_path.exists() {
            return Ok(None);
        }
        let content =
            std::fs::read_to_string(&file_path).map_err(|e| AppError::io(&file_path, e))?;
        Ok(Some(content))
    }

    /// 首次启动时从现有提示词文件自动导入（如果存在）
    /// 返回导入的数量
    pub fn import_from_file_on_first_launch(
        state: &AppState,
        app: AppType,
    ) -> Result<usize, AppError> {
        // 幂等性保护：该应用已有提示词则跳过
        let existing = state.db.get_prompts(app.as_str())?;
        if !existing.is_empty() {
            return Ok(0);
        }

        let file_path = prompt_file_path(&app)?;

        // 检查文件是否存在
        if !file_path.exists() {
            return Ok(0);
        }

        // 读取文件内容
        let content = match std::fs::read_to_string(&file_path) {
            Ok(c) => c,
            Err(e) => {
                log::warn!("读取提示词文件失败: {file_path:?}, 错误: {e}");
                return Ok(0);
            }
        };

        // 检查内容是否为空
        if content.trim().is_empty() {
            return Ok(0);
        }

        log::info!("发现提示词文件，自动导入: {file_path:?}");

        // 创建提示词对象
        let timestamp = get_unix_timestamp()?;
        let id = format!("auto-imported-{timestamp}");
        let prompt = Prompt {
            id: id.clone(),
            name: format!(
                "Auto-imported Prompt {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M")
            ),
            content,
            description: Some("Automatically imported on first launch".to_string()),
            enabled: true, // 首次导入时自动启用
            created_at: Some(timestamp),
            updated_at: Some(timestamp),
        };

        // 保存到数据库
        state.db.save_prompt(app.as_str(), &prompt)?;

        log::info!("自动导入完成: {}", app.as_str());
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use std::sync::Arc;

    struct Fixture {
        _home: crate::test_support::TestHome,
        state: AppState,
        live: std::path::PathBuf,
    }

    fn fixture(app: AppType) -> Fixture {
        let home = crate::test_support::TestHome::new();
        crate::settings::update_settings(crate::settings::AppSettings::default()).unwrap();
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        let live = prompt_file_path(&app).unwrap();
        std::fs::create_dir_all(live.parent().unwrap()).unwrap();
        Fixture {
            _home: home,
            state,
            live,
        }
    }

    fn prompt(id: &str, content: &str, enabled: bool) -> Prompt {
        Prompt {
            id: id.to_string(),
            name: id.to_string(),
            content: content.to_string(),
            description: None,
            enabled,
            created_at: Some(1),
            updated_at: Some(1),
        }
    }

    fn stored(f: &Fixture, app: &AppType) -> IndexMap<String, Prompt> {
        f.state.db.get_prompts(app.as_str()).unwrap()
    }

    #[test]
    #[serial_test::serial]
    fn saving_disabled_prompts_never_touches_live_file() {
        let f = fixture(AppType::Codex);
        let handwritten = "# my AGENTS.md\n\nhand written\n";
        std::fs::write(&f.live, handwritten).unwrap();

        PromptService::upsert_prompt(&f.state, AppType::Codex, "p1", prompt("p1", "first", false))
            .unwrap();
        PromptService::upsert_prompt(
            &f.state,
            AppType::Codex,
            "p1",
            prompt("p1", "edited", false),
        )
        .unwrap();

        assert_eq!(std::fs::read_to_string(&f.live).unwrap(), handwritten);
    }

    #[test]
    #[serial_test::serial]
    fn disabling_enabled_prompt_backfills_external_edits_then_clears() {
        let f = fixture(AppType::Claude);
        PromptService::upsert_prompt(&f.state, AppType::Claude, "p", prompt("p", "base", false))
            .unwrap();
        PromptService::enable_prompt(&f.state, AppType::Claude, "p").unwrap();
        assert_eq!(std::fs::read_to_string(&f.live).unwrap(), "base");

        // Claude Code's memory feature appends to CLAUDE.md.
        std::fs::write(&f.live, "base\n- remember this\n").unwrap();

        let mut current = stored(&f, &AppType::Claude)["p"].clone();
        current.enabled = false;
        PromptService::upsert_prompt(&f.state, AppType::Claude, "p", current).unwrap();

        let prompts = stored(&f, &AppType::Claude);
        assert_eq!(prompts["p"].content, "base\n- remember this\n");
        assert!(!prompts["p"].enabled);
        assert_eq!(std::fs::read_to_string(&f.live).unwrap(), "");
    }

    #[test]
    #[serial_test::serial]
    fn saving_enabled_prompt_keeps_diverged_live_text_as_backup() {
        let f = fixture(AppType::Claude);
        PromptService::upsert_prompt(&f.state, AppType::Claude, "p", prompt("p", "v1", false))
            .unwrap();
        PromptService::enable_prompt(&f.state, AppType::Claude, "p").unwrap();
        std::fs::write(&f.live, "v1 plus external edit").unwrap();

        PromptService::upsert_prompt(&f.state, AppType::Claude, "p", prompt("p", "v2", true))
            .unwrap();

        assert_eq!(std::fs::read_to_string(&f.live).unwrap(), "v2");
        let prompts = stored(&f, &AppType::Claude);
        let backup = prompts
            .values()
            .find(|p| p.id.starts_with("backup-"))
            .expect("backup prompt for the external edit");
        assert_eq!(backup.content, "v1 plus external edit");
        assert!(!backup.enabled);
        assert!(prompts["p"].enabled);
    }

    #[test]
    #[serial_test::serial]
    fn deep_link_import_without_enable_leaves_live_file_alone() {
        use base64::Engine;

        let f = fixture(AppType::Codex);
        std::fs::write(&f.live, "keep me").unwrap();
        let request = crate::deeplink::DeepLinkImportRequest {
            version: "v1".to_string(),
            resource: "prompt".to_string(),
            app: Some("codex".to_string()),
            name: Some("Linked".to_string()),
            content: Some(base64::engine::general_purpose::STANDARD.encode("from link")),
            enabled: Some(false),
            ..Default::default()
        };
        crate::deeplink::import_prompt_from_deeplink(&f.state, request).unwrap();

        assert_eq!(std::fs::read_to_string(&f.live).unwrap(), "keep me");
        assert!(stored(&f, &AppType::Codex)
            .values()
            .any(|p| p.content == "from link" && !p.enabled));
    }

    #[test]
    #[serial_test::serial]
    fn mismatched_id_is_rejected() {
        let f = fixture(AppType::Claude);
        let err =
            PromptService::upsert_prompt(&f.state, AppType::Claude, "a", prompt("b", "x", false))
                .unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)));
        assert!(stored(&f, &AppType::Claude).is_empty());
    }
}
