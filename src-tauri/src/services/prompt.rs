use std::path::Path;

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

/// 读取 live 提示词文件内容；文件不存在、读取失败或内容为空白时返回 None
fn read_live_content(target_path: &Path) -> Option<String> {
    if !target_path.exists() {
        return None;
    }
    match std::fs::read_to_string(target_path) {
        Ok(content) if !content.trim().is_empty() => Some(content),
        Ok(_) => None,
        Err(e) => {
            log::warn!("读取 live 提示词文件失败: {target_path:?}, 错误: {e}");
            None
        }
    }
}

/// 用 live 文件内容覆盖提示词内容（回填外部编辑）
fn backfill_live_content(prompt: &mut Prompt, live_content: String) -> Result<(), AppError> {
    prompt.content = live_content;
    prompt.updated_at = Some(get_unix_timestamp()?);
    log::info!("回填 live 提示词内容: {}", prompt.id);
    Ok(())
}

/// 将 live 内容保存为一条未启用的备份提示词；已有内容相同（忽略首尾空白）的提示词时跳过
fn save_backup_prompt(state: &AppState, app: &AppType, content: &str) -> Result<(), AppError> {
    let prompts = state.db.get_prompts(app.as_str())?;
    if prompts.values().any(|p| p.content.trim() == content.trim()) {
        return Ok(());
    }

    let timestamp = get_unix_timestamp()?;
    let base_id = format!("backup-{timestamp}");
    let mut backup_id = base_id.clone();
    let mut suffix = 1;
    while prompts.contains_key(&backup_id) {
        backup_id = format!("{base_id}-{suffix}");
        suffix += 1;
    }

    let backup_prompt = Prompt {
        id: backup_id.clone(),
        name: format!(
            "原始提示词 {}",
            chrono::Local::now().format("%Y-%m-%d %H:%M")
        ),
        content: content.to_string(),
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

    /// 保存提示词。
    ///
    /// 新建、编辑或导入未启用的提示词绝不触碰 live 文件；只有禁用唯一的启用项时才清空它。
    /// 清空或覆盖 live 文件前，会把其中的外部编辑回填到对应提示词或另存为备份提示词。
    /// 保存启用项时，该应用的其它提示词都会被禁用。
    pub fn upsert_prompt(
        state: &AppState,
        app: AppType,
        _id: &str,
        prompt: Prompt,
    ) -> Result<(), AppError> {
        let mut incoming = prompt;
        let target_path = prompt_file_path(&app)?;
        let mut prompts = state.db.get_prompts(app.as_str())?;
        let prev = prompts.get(&incoming.id).cloned();

        if !incoming.enabled {
            let other_enabled = prompts.values().any(|p| p.enabled && p.id != incoming.id);
            // 只有“禁用唯一启用项”才会清空 live 文件；其它情况只保存，不触碰 live 文件
            let Some(prev) = prev.filter(|p| p.enabled && !other_enabled) else {
                state.db.save_prompt(app.as_str(), &incoming)?;
                return Ok(());
            };

            // 清空前保留 live 中的外部编辑：纯禁用则回填，同时改了内容则另存备份
            let mut backup_content = None;
            if let Some(live) = read_live_content(&target_path) {
                if live.trim() != prev.content.trim() {
                    if incoming.content.trim() == prev.content.trim() {
                        backfill_live_content(&mut incoming, live)?;
                    } else if live.trim() != incoming.content.trim() {
                        backup_content = Some(live);
                    }
                }
            }

            state.db.save_prompt(app.as_str(), &incoming)?;
            if let Some(content) = backup_content {
                save_backup_prompt(state, &app, &content)?;
            }
            if target_path.exists() {
                write_text_file(&target_path, "")?;
            }
            return Ok(());
        }

        // 启用（或编辑启用项）：确定 live 文件当前对应的启用项
        let db_enabled_id = match &prev {
            Some(p) if p.enabled => Some(p.id.clone()),
            _ => prompts.values().find(|p| p.enabled).map(|p| p.id.clone()),
        };

        let mut backup_content = None;
        if let Some(live) = read_live_content(&target_path) {
            match db_enabled_id.as_deref() {
                Some(enabled_id) if enabled_id == incoming.id => {
                    let prev_content = prev.as_ref().map(|p| p.content.trim()).unwrap_or_default();
                    if live.trim() != prev_content && live.trim() != incoming.content.trim() {
                        backup_content = Some(live);
                    }
                }
                Some(enabled_id) => {
                    if let Some(enabled_prompt) = prompts.get_mut(enabled_id) {
                        if live.trim() != enabled_prompt.content.trim() {
                            backfill_live_content(enabled_prompt, live)?;
                        }
                    }
                }
                None => {
                    if live.trim() != incoming.content.trim() {
                        backup_content = Some(live);
                    }
                }
            }
        }

        for other in prompts
            .values_mut()
            .filter(|p| p.enabled && p.id != incoming.id)
        {
            other.enabled = false;
            state.db.save_prompt(app.as_str(), other)?;
        }
        state.db.save_prompt(app.as_str(), &incoming)?;
        if let Some(content) = backup_content {
            save_backup_prompt(state, &app, &content)?;
        }

        write_text_file(&target_path, &incoming.content)?;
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
        if let Some(live_content) = read_live_content(&target_path) {
            let prompts = state.db.get_prompts(app.as_str())?;
            if let Some(mut enabled_prompt) = prompts.into_values().find(|p| p.enabled) {
                backfill_live_content(&mut enabled_prompt, live_content)?;
                state.db.save_prompt(app.as_str(), &enabled_prompt)?;
            } else {
                save_backup_prompt(state, &app, &live_content)?;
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
