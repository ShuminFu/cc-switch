use indexmap::IndexMap;

use crate::app_config::AppType;
use crate::config::write_text_file;
use crate::error::AppError;
use crate::prompt::Prompt;
use crate::prompt_files::prompt_file_path;
use crate::services::prompt_template::{self, TemplateContext};
use crate::store::AppState;

/// 安全地获取当前 Unix 时间戳
fn get_unix_timestamp() -> Result<i64, AppError> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .map_err(|e| AppError::Message(format!("Failed to get system time: {e}")))
}

pub struct PromptService;

/// Result of writing a prompt to a project folder (PROMPT-F1).
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptExportResult {
    pub path: String,
    /// The file was written.
    pub written: bool,
    /// A file with different content already existed (not written unless
    /// `overwrite` was set; then it was backed up first).
    pub existed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup_path: Option<String>,
}

impl PromptService {
    /// Template context for `app`: the current project's name fills `{{project}}`.
    fn template_context(state: &AppState, app: &AppType) -> TemplateContext {
        let project = state
            .db
            .get_current_profile_id(app.as_str())
            .ok()
            .flatten()
            .and_then(|id| state.db.get_profile(&id).ok().flatten())
            .map(|p| p.name);
        TemplateContext::new(app.as_str(), project)
    }

    /// Content as written to a prompt file: templates rendered (PROMPT-F1).
    pub fn rendered_content(
        state: &AppState,
        app: &AppType,
        content: &str,
    ) -> Result<String, AppError> {
        if !prompt_template::is_template(content) {
            return Ok(content.to_string());
        }
        let prompts = state.db.get_prompts(app.as_str())?;
        let ctx = Self::template_context(state, app);
        Ok(prompt_template::render(content, &prompts, &ctx))
    }

    /// Re-render the active prompt of `app` into its live file when it is a
    /// template (e.g. after switching project, so `{{project}}` is current).
    pub fn rerender_active_template(state: &AppState, app: &AppType) -> Result<(), AppError> {
        if !app.capabilities().prompts {
            return Ok(());
        }
        let prompts = state.db.get_prompts(app.as_str())?;
        let Some(active) = prompts.values().find(|p| p.enabled) else {
            return Ok(());
        };
        if !prompt_template::is_template(&active.content) {
            return Ok(());
        }
        let rendered = Self::rendered_content(state, app, &active.content)?;
        let target_path = prompt_file_path(app)?;
        let current = std::fs::read_to_string(&target_path).unwrap_or_default();
        if current != rendered {
            write_text_file(&target_path, &rendered)?;
        }
        Ok(())
    }

    /// Write a prompt (rendered) as the project-level file in `dir`, e.g.
    /// `<dir>/CLAUDE.md` (PROMPT-F1). An existing file with other content is
    /// left alone unless `overwrite`, and then backed up next to it first.
    pub fn export_to_project(
        state: &AppState,
        app: AppType,
        id: &str,
        dir: &str,
        overwrite: bool,
    ) -> Result<PromptExportResult, AppError> {
        let prompts = state.db.get_prompts(app.as_str())?;
        let prompt = prompts
            .get(id)
            .ok_or_else(|| AppError::InvalidInput(format!("提示词 {id} 不存在")))?;
        let dir_path = std::path::PathBuf::from(dir.trim());
        if !dir_path.is_absolute() || !dir_path.is_dir() {
            return Err(AppError::InvalidInput(format!(
                "Not an existing folder: {}",
                dir_path.display()
            )));
        }
        let file_name = prompt_file_path(&app)?
            .file_name()
            .map(|n| n.to_os_string())
            .ok_or_else(|| AppError::Message("prompt file name unknown".into()))?;
        let target = dir_path.join(file_name);
        let content = Self::rendered_content(state, &app, &prompt.content)?;
        let path = target.display().to_string();

        let mut backup_path = None;
        let existing = std::fs::read_to_string(&target).ok();
        let existed = existing
            .as_deref()
            .is_some_and(|e| e.trim() != content.trim());
        if existed {
            if !overwrite {
                return Ok(PromptExportResult {
                    path,
                    written: false,
                    existed: true,
                    backup_path: None,
                });
            }
            let backup = target.with_file_name(format!(
                "{}.cc-switch-backup-{}",
                target.file_name().unwrap_or_default().to_string_lossy(),
                chrono::Local::now().format("%Y%m%d-%H%M%S")
            ));
            std::fs::copy(&target, &backup).map_err(|e| AppError::io(&backup, e))?;
            backup_path = Some(backup.display().to_string());
        }
        write_text_file(&target, &content)?;
        log::info!("[PROMPT-F1] prompt {id} written to project file {path}");
        Ok(PromptExportResult {
            path,
            written: true,
            existed,
            backup_path,
        })
    }

    pub fn get_prompts(
        state: &AppState,
        app: AppType,
    ) -> Result<IndexMap<String, Prompt>, AppError> {
        state.db.get_prompts(app.as_str())
    }

    pub fn upsert_prompt(
        state: &AppState,
        app: AppType,
        _id: &str,
        prompt: Prompt,
    ) -> Result<(), AppError> {
        // 检查是否为已启用的提示词
        let is_enabled = prompt.enabled;
        let target_path = prompt_file_path(&app)?;

        // 覆盖 live 文件之前，先保存用户在 CC Switch 之外对它做的修改（LIVE-21 / PROMPT-01）
        if is_enabled || target_path.exists() {
            Self::preserve_external_live_edits(state, &app, Some(&prompt))?;
        }

        state.db.save_prompt(app.as_str(), &prompt)?;

        if is_enabled {
            // 同一应用同时只能有一个启用的提示词
            let prompts = state.db.get_prompts(app.as_str())?;
            for (other_id, other) in prompts.iter() {
                if other.enabled && other_id != &prompt.id {
                    let mut other = other.clone();
                    other.enabled = false;
                    state.db.save_prompt(app.as_str(), &other)?;
                }
            }
            // 启用提示词：写入内容到文件（模板变量在写入时展开，PROMPT-F1）
            let rendered = Self::rendered_content(state, &app, &prompt.content)?;
            write_text_file(&target_path, &rendered)?;
        } else {
            // 禁用提示词：检查是否还有其他已启用的提示词
            let prompts = state.db.get_prompts(app.as_str())?;
            let any_enabled = prompts.values().any(|p| p.enabled);

            if !any_enabled {
                // 所有提示词都已禁用，清空文件（外部修改已在上方备份为提示词，可恢复）
                if target_path.exists() {
                    write_text_file(&target_path, "")?;
                }
            }
        }

        Ok(())
    }

    /// 若 live 提示词文件的内容不等于数据库中任何提示词（即在 CC Switch 之外被修改过），
    /// 将其保存为一条未启用的备份提示词，避免随后的覆盖写入丢失用户内容。
    ///
    /// `incoming`：即将保存的提示词（其新内容同样视为“已知内容”）。
    fn preserve_external_live_edits(
        state: &AppState,
        app: &AppType,
        incoming: Option<&Prompt>,
    ) -> Result<(), AppError> {
        let target_path = prompt_file_path(app)?;
        let Ok(live_content) = std::fs::read_to_string(&target_path) else {
            return Ok(());
        };
        if live_content.trim().is_empty() {
            return Ok(());
        }
        let prompts = state.db.get_prompts(app.as_str())?;
        let live = live_content.trim();
        let known = prompts.values().chain(incoming).any(|p| {
            p.content.trim() == live
                || (prompt_template::is_template(&p.content)
                    && Self::rendered_content(state, app, &p.content)
                        .is_ok_and(|r| r.trim() == live))
        });
        if known {
            return Ok(());
        }
        let backup_prompt = Self::new_backup_prompt(live_content);
        log::info!(
            "live 提示词文件在 CC Switch 外被修改，覆盖前已备份: {}",
            backup_prompt.id
        );
        state.db.save_prompt(app.as_str(), &backup_prompt)
    }

    /// 生成唯一 ID 的备份提示词（毫秒时间戳 + 随机后缀，避免同一秒内冲突）
    fn new_backup_prompt(content: String) -> Prompt {
        let timestamp = chrono::Utc::now().timestamp();
        let id = format!(
            "backup-{}-{}",
            chrono::Utc::now().timestamp_millis(),
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        );
        Prompt {
            id,
            name: format!(
                "原始提示词 {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M")
            ),
            content,
            description: Some("自动备份的原始提示词".to_string()),
            enabled: false,
            created_at: Some(timestamp),
            updated_at: Some(timestamp),
        }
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

                    // 模板展开后的内容与 live 相同：不是外部修改，不能把展开结果回填覆盖模板（PROMPT-F1）
                    let rendered_active = prompts
                        .values()
                        .find(|p| p.enabled && prompt_template::is_template(&p.content))
                        .map(|p| p.content.clone())
                        .map(|c| Self::rendered_content(state, &app, &c))
                        .transpose()?;
                    let unchanged_template = rendered_active
                        .as_deref()
                        .is_some_and(|r| r.trim() == live_content.trim());

                    // 尝试回填到当前已启用的提示词
                    if unchanged_template {
                        // nothing to back up
                    } else if let Some((enabled_id, enabled_prompt)) = prompts
                        .iter_mut()
                        // 模板提示词不回填（会丢掉占位符），改为下方的备份
                        .find(|(_, p)| p.enabled && !prompt_template::is_template(&p.content))
                        .map(|(id, p)| (id.clone(), p))
                    {
                        let timestamp = get_unix_timestamp()?;
                        enabled_prompt.content = live_content.clone();
                        enabled_prompt.updated_at = Some(timestamp);
                        log::info!("回填 live 提示词内容到已启用项: {enabled_id}");
                        state.db.save_prompt(app.as_str(), enabled_prompt)?;
                    } else {
                        // 没有已启用的提示词，则创建一次备份（避免重复备份）
                        let content_exists = prompts
                            .values()
                            .any(|p| p.content.trim() == live_content.trim());
                        if !content_exists {
                            let backup_prompt = Self::new_backup_prompt(live_content);
                            let backup_id = backup_prompt.id.clone();
                            log::info!("回填 live 提示词内容，创建备份: {backup_id}");
                            state.db.save_prompt(app.as_str(), &backup_prompt)?;
                        }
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
            let rendered = Self::rendered_content(state, &app, &prompt.content)?;
            write_text_file(&target_path, &rendered)?; // 原子写入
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
            return Err(AppError::NotFound("提示词文件不存在".to_string()));
        }

        let content =
            std::fs::read_to_string(&file_path).map_err(|e| AppError::io(&file_path, e))?;
        let timestamp = get_unix_timestamp()?;

        let id = format!(
            "imported-{}-{}",
            chrono::Utc::now().timestamp_millis(),
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        );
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
