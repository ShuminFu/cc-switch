use std::path::Path;

use indexmap::IndexMap;

use crate::app_config::AppType;
use crate::config::write_text_file;
use crate::error::AppError;
use crate::prompt::Prompt;
use crate::prompt_files::prompt_file_path;
use crate::settings;
use crate::store::AppState;
use crate::ui_language;

/// 读取 live 提示词文件。文件缺失时视为空（`Some("")`）；文件存在但无法读取
/// （权限、非 UTF-8 编码等）时返回 `None`——其内容无法回填，调用方不得清空它。
fn read_live_prompt_file(path: &Path) -> Option<String> {
    match std::fs::read_to_string(path) {
        Ok(content) => Some(content),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
        Err(err) => {
            log::warn!("读取 live 提示词文件失败 {}: {err}", path.display());
            None
        }
    }
}

/// 安全地获取当前 Unix 时间戳
fn get_unix_timestamp() -> Result<i64, AppError> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .map_err(|e| AppError::Message(format!("Failed to get system time: {e}")))
}

/// 后端自动创建的提示词（手动导入 / 自动备份）的名称与描述。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PromptLabels {
    imported_name: &'static str,
    imported_description: &'static str,
    backup_name: &'static str,
    backup_description: &'static str,
}

/// 按界面语言取提示词标签；未知语言使用英文。
fn prompt_labels(language: &str) -> PromptLabels {
    match language {
        "zh" => PromptLabels {
            imported_name: "导入的提示词",
            imported_description: "从现有配置文件导入",
            backup_name: "原始提示词",
            backup_description: "自动备份的原始提示词",
        },
        "zh-TW" => PromptLabels {
            imported_name: "匯入的提示詞",
            imported_description: "從現有設定檔匯入",
            backup_name: "原始提示詞",
            backup_description: "自動備份的原始提示詞",
        },
        "ja" => PromptLabels {
            imported_name: "インポートしたプロンプト",
            imported_description: "既存の設定ファイルからインポート",
            backup_name: "元のプロンプト",
            backup_description: "自動バックアップされた元のプロンプト",
        },
        _ => PromptLabels {
            imported_name: "Imported Prompt",
            imported_description: "Imported from the existing config file",
            backup_name: "Original Prompt",
            backup_description: "Automatic backup of the original prompt",
        },
    }
}

/// 当前界面语言的提示词标签：`settings.language` 优先，未设置时按系统区域，
/// 未知区域回退 `zh`（与前端默认一致）。
fn current_prompt_labels() -> PromptLabels {
    let language = ui_language::resolve_ui_language(
        settings::get_settings().language.as_deref(),
        sys_locale::get_locale().as_deref(),
        "zh",
    );
    prompt_labels(language)
}

/// `"<label> YYYY-MM-DD HH:MM"` 形式的提示词名称
fn timestamped_prompt_name(label: &str) -> String {
    format!("{label} {}", chrono::Local::now().format("%Y-%m-%d %H:%M"))
}

/// 以 `{prefix}-{timestamp}` 为基础生成不与现有提示词冲突的 id（冲突时追加 `-N`）。
fn unique_prompt_id(prompts: &IndexMap<String, Prompt>, prefix: &str, timestamp: i64) -> String {
    let mut id = format!("{prefix}-{timestamp}");
    let mut suffix = 1;
    while prompts.contains_key(&id) {
        id = format!("{prefix}-{timestamp}-{suffix}");
        suffix += 1;
    }
    id
}

pub struct PromptService;

impl PromptService {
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
        mut prompt: Prompt,
    ) -> Result<(), AppError> {
        if prompt.enabled {
            // 启用提示词：写入内容到文件
            state.db.save_prompt(app.as_str(), &prompt)?;
            let target_path = prompt_file_path(&app)?;
            write_text_file(&target_path, &prompt.content)?;
            return Ok(());
        }

        // 只有「已启用 → 禁用」的切换才可能清空 live 文件。新建、导入或编辑
        // 一个本就禁用的提示词时，live 文件可能是用户自己维护、未存入数据库的
        // 内容，绝不能触碰。
        let prev = state.db.get_prompts(app.as_str())?.shift_remove(&prompt.id);
        let Some(prev) = prev.filter(|p| p.enabled) else {
            state.db.save_prompt(app.as_str(), &prompt)?;
            return Ok(());
        };

        // 清空前先保留 live 文件中的外部修改（/memory、手动编辑等）。
        let target_path = prompt_file_path(&app)?;
        let Some(live) = read_live_prompt_file(&target_path) else {
            // 无法读取的内容既不能回填也不能备份：只保存禁用状态，保留 live 文件原样。
            log::warn!(
                "live 提示词文件无法读取，禁用 {} 时保留该文件: {}",
                prompt.id,
                target_path.display()
            );
            state.db.save_prompt(app.as_str(), &prompt)?;
            return Ok(());
        };
        let live_trimmed = live.trim();
        if !live_trimmed.is_empty() && live_trimmed != prev.content.trim() {
            if prompt.content == prev.content {
                // 单纯的禁用切换：把外部修改回填到该提示词
                log::info!("禁用前回填 live 提示词内容: {}", prompt.id);
                prompt.content = live;
                prompt.updated_at = Some(get_unix_timestamp()?);
            } else if live_trimmed != prompt.content.trim() {
                // 编辑器内容与 live 文件都被修改：保留编辑内容，live 内容另存为备份
                Self::save_live_backup_prompt(state, &app, live)?;
            }
        }

        state.db.save_prompt(app.as_str(), &prompt)?;

        let any_enabled = state
            .db
            .get_prompts(app.as_str())?
            .values()
            .any(|p| p.enabled);
        if !any_enabled && target_path.exists() {
            // 所有提示词都已禁用，清空文件
            write_text_file(&target_path, "")?;
        }

        Ok(())
    }

    /// 将 live 文件内容保存为一个禁用的备份提示词（内容已存在时跳过，避免重复备份）。
    fn save_live_backup_prompt(
        state: &AppState,
        app: &AppType,
        live_content: String,
    ) -> Result<(), AppError> {
        let prompts = state.db.get_prompts(app.as_str())?;
        let content_exists = prompts
            .values()
            .any(|p| p.content.trim() == live_content.trim());
        if content_exists {
            return Ok(());
        }

        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let backup_id = unique_prompt_id(&prompts, "backup", timestamp);
        let labels = current_prompt_labels();
        let backup_prompt = Prompt {
            id: backup_id.clone(),
            name: timestamped_prompt_name(labels.backup_name),
            content: live_content,
            description: Some(labels.backup_description.to_string()),
            enabled: false,
            created_at: Some(timestamp),
            updated_at: Some(timestamp),
        };
        log::info!("回填 live 提示词内容，创建备份: {backup_id}");
        state.db.save_prompt(app.as_str(), &backup_prompt)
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
                        Self::save_live_backup_prompt(state, &app, live_content)?;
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

    pub fn import_from_file(state: &AppState, app: AppType) -> Result<String, AppError> {
        let file_path = prompt_file_path(&app)?;

        if !file_path.exists() {
            return Err(AppError::Message("提示词文件不存在".to_string()));
        }

        let content =
            std::fs::read_to_string(&file_path).map_err(|e| AppError::io(&file_path, e))?;
        if content.trim().is_empty() {
            return Err(AppError::InvalidInput(format!(
                "提示词文件为空: {}",
                file_path.display()
            )));
        }
        let timestamp = get_unix_timestamp()?;

        // 同一秒内的两次导入不得互相覆盖
        let existing = state.db.get_prompts(app.as_str())?;
        let id = unique_prompt_id(&existing, "imported", timestamp);
        let labels = current_prompt_labels();
        let prompt = Prompt {
            id: id.clone(),
            name: timestamped_prompt_name(labels.imported_name),
            content,
            description: Some(labels.imported_description.to_string()),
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
    use super::{prompt_labels, unique_prompt_id};
    use crate::prompt::Prompt;
    use indexmap::IndexMap;

    fn has_cjk(text: &str) -> bool {
        text.chars().any(|c| c >= '\u{3040}')
    }

    #[test]
    fn prompt_labels_cover_all_languages_and_default_to_english() {
        let zh = prompt_labels("zh");
        let zh_tw = prompt_labels("zh-TW");
        let ja = prompt_labels("ja");
        let en = prompt_labels("en");

        for labels in [zh, zh_tw, ja, en] {
            assert!(!labels.imported_name.is_empty());
            assert!(!labels.imported_description.is_empty());
            assert!(!labels.backup_name.is_empty());
            assert!(!labels.backup_description.is_empty());
            assert_ne!(labels.imported_name, labels.backup_name);
        }

        assert_eq!(zh.imported_name, "导入的提示词");
        assert_eq!(zh.backup_name, "原始提示词");
        assert_ne!(zh_tw.imported_name, zh.imported_name);
        assert_ne!(zh_tw.backup_description, zh.backup_description);
        assert!(ja.imported_name.contains("プロンプト"));
        for text in [
            en.imported_name,
            en.imported_description,
            en.backup_name,
            en.backup_description,
        ] {
            assert!(!has_cjk(text), "English label contains CJK: {text}");
        }

        // 未知语言回退英文
        assert_eq!(prompt_labels("fr"), en);
        assert_eq!(prompt_labels(""), en);
    }

    #[test]
    fn unique_prompt_id_appends_suffix_on_collision() {
        let mut prompts: IndexMap<String, Prompt> = IndexMap::new();
        assert_eq!(unique_prompt_id(&prompts, "imported", 42), "imported-42");

        for id in ["imported-42", "imported-42-1"] {
            prompts.insert(
                id.to_string(),
                Prompt {
                    id: id.to_string(),
                    name: id.to_string(),
                    content: String::new(),
                    description: None,
                    enabled: false,
                    created_at: None,
                    updated_at: None,
                },
            );
        }
        assert_eq!(unique_prompt_id(&prompts, "imported", 42), "imported-42-2");
        assert_eq!(unique_prompt_id(&prompts, "backup", 42), "backup-42");
    }
}
