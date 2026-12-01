use std::collections::BTreeMap;
use std::str::FromStr;

use indexmap::IndexMap;

use crate::app_config::AppType;
use crate::config::write_text_file;
use crate::database::PromptVersion;
use crate::error::AppError;
use crate::prompt::Prompt;
use crate::prompt_files::prompt_file_path;
use crate::services::{prompt_compose, prompt_vars};
use crate::store::AppState;

/// 安全地获取当前 Unix 时间戳
fn get_unix_timestamp() -> Result<i64, AppError> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .map_err(|e| AppError::Message(format!("Failed to get system time: {e}")))
}

pub struct PromptService;

/// EX-05: tell local API subscribers.
fn publish_prompt_changed(app: &AppType, id: &str, enabled: bool) {
    crate::local_api::events::publish(
        "prompt-changed",
        serde_json::json!({ "app": app.as_str(), "promptId": id, "enabled": enabled }),
    );
}

impl PromptService {
    pub fn get_prompts(
        state: &AppState,
        app: AppType,
    ) -> Result<IndexMap<String, Prompt>, AppError> {
        state.db.get_prompts(app.as_str())
    }

    /// AG-14: the app's own prompts plus prompts of other apps shared with
    /// it (marked with `owner_app`), for the prompt list.
    pub fn list_for_app(
        state: &AppState,
        app: AppType,
    ) -> Result<IndexMap<String, Prompt>, AppError> {
        let mut out = state.db.get_prompts(app.as_str())?;
        for (owner, prompt) in shared_from_others(state, &app)? {
            if !out.contains_key(&prompt.id) {
                let mut prompt = prompt;
                prompt.owner_app = Some(owner);
                out.insert(prompt.id.clone(), prompt);
            }
        }
        Ok(out)
    }

    pub fn upsert_prompt(
        state: &AppState,
        app: AppType,
        _id: &str,
        prompt: Prompt,
    ) -> Result<(), AppError> {
        let mut prompt = prompt;
        prompt.owner_app = None;
        prompt.target_apps = normalize_targets(state, &app, prompt.target_apps.take())?;
        let previous = state.db.get_prompts(app.as_str())?.shift_remove(&prompt.id);
        // CA-13: an enabled template must render for every app it is written to.
        if prompt.enabled && prompt.templated {
            for target in prompt.apps(app.as_str()) {
                prompt_vars::render(&state.db, &target, &prompt.content)?;
            }
        }
        let mut affected = prompt.apps(app.as_str());
        if let Some(prev) = &previous {
            for a in prev.apps(app.as_str()) {
                if !affected.contains(&a) {
                    affected.push(a);
                }
            }
        }

        state.db.save_prompt(app.as_str(), &prompt)?;
        // PL-14: keep the edit history (identical saves are collapsed). The
        // template is stored, never the rendered text (CA-13).
        state.db.add_prompt_version(
            app.as_str(),
            &prompt.id,
            &prompt.name,
            &prompt.content,
            "edit",
        )?;

        let touches_files = prompt.enabled || previous.as_ref().is_some_and(|p| p.enabled);
        if !touches_files {
            // Legacy behaviour: with no prompt enabled the file is cleared;
            // otherwise saving a disabled prompt leaves the file alone.
            if enabled_for(state, &app)?.is_empty() && !compose_active(state, &app)? {
                return write_apps(state, &[app.as_str().to_string()]);
            }
            return Ok(());
        }
        // AG-14: every targeted file changes in one staged apply.
        write_apps(state, &affected)
    }

    pub fn delete_prompt(state: &AppState, app: AppType, id: &str) -> Result<(), AppError> {
        let prompts = state.db.get_prompts(app.as_str())?;

        if let Some(prompt) = prompts.get(id) {
            if prompt.enabled {
                return Err(AppError::InvalidInput("无法删除已启用的提示词".to_string()));
            }
            // UX-15: snapshot so the deletion can be undone.
            crate::services::trash::trash_prompt(&app, prompt);
        }

        state.db.delete_prompt(app.as_str(), id)?;
        Ok(())
    }

    pub fn enable_prompt(state: &AppState, app: AppType, id: &str) -> Result<(), AppError> {
        // 回填当前 live 文件内容到已启用的提示词，或创建备份
        // (legacy single-prompt files only: composed files keep user text
        // outside the markers, AG-13).
        let target_path = prompt_file_path(&app)?;
        if target_path.exists() && !compose_active(state, &app)? {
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
                        state.db.add_prompt_version(
                            app.as_str(),
                            &enabled_id,
                            &enabled_prompt.name,
                            &enabled_prompt.content,
                            "live",
                        )?;
                    } else {
                        // 没有已启用的提示词，则创建一次备份（避免重复备份）
                        let content_exists = prompts
                            .values()
                            .any(|p| p.content.trim() == live_content.trim());
                        if !content_exists {
                            let timestamp = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_secs() as i64;
                            let backup_id = format!("backup-{timestamp}");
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
                                ..Default::default()
                            };
                            log::info!("回填 live 提示词内容，创建备份: {backup_id}");
                            state.db.save_prompt(app.as_str(), &backup_prompt)?;
                        }
                    }
                }
            }
        }

        // 启用目标提示词并写入文件
        let mut prompts = state.db.get_prompts(app.as_str())?;
        let target = prompts
            .get(id)
            .cloned()
            .ok_or_else(|| AppError::InvalidInput(format!("提示词 {id} 不存在")))?;
        if target.templated {
            for a in target.apps(app.as_str()) {
                prompt_vars::render(&state.db, &a, &target.content)?;
            }
        }

        let mut affected = vec![app.as_str().to_string()];
        for prompt in prompts.values_mut() {
            let enable = prompt.id == id;
            if prompt.enabled != enable || enable {
                for a in prompt.apps(app.as_str()) {
                    if !affected.contains(&a) {
                        affected.push(a);
                    }
                }
            }
            prompt.enabled = enable;
        }

        // Save all prompts to disable others
        for (_, prompt) in prompts.iter() {
            state.db.save_prompt(app.as_str(), prompt)?;
        }

        write_apps(state, &affected)?;
        publish_prompt_changed(&app, id, true);
        Ok(())
    }

    /// AG-13: enable or disable one prompt without touching the others
    /// (composition mode).
    pub fn set_enabled(
        state: &AppState,
        app: AppType,
        id: &str,
        enabled: bool,
    ) -> Result<(), AppError> {
        let mut prompt = state
            .db
            .get_prompts(app.as_str())?
            .shift_remove(id)
            .ok_or_else(|| AppError::InvalidInput(format!("提示词 {id} 不存在")))?;
        if enabled && prompt.templated {
            for a in prompt.apps(app.as_str()) {
                prompt_vars::render(&state.db, &a, &prompt.content)?;
            }
        }
        if enabled && !compose_active(state, &app)? {
            set_compose_flag(state, &app, true)?;
            prepare_compose(state, &app)?;
        }
        prompt.enabled = enabled;
        state.db.save_prompt(app.as_str(), &prompt)?;
        write_apps(state, &prompt.apps(app.as_str()))?;
        publish_prompt_changed(&app, id, enabled);
        Ok(())
    }

    /// AG-13: order of the composed prompts (ids first to last).
    pub fn reorder(state: &AppState, app: AppType, ids: &[String]) -> Result<(), AppError> {
        let prompts = state.db.get_prompts(app.as_str())?;
        for (i, id) in ids.iter().enumerate() {
            if let Some(p) = prompts.get(id) {
                let mut p = p.clone();
                p.sort_index = Some(i as i64);
                state.db.save_prompt(app.as_str(), &p)?;
            }
        }
        write_apps(state, &[app.as_str().to_string()])
    }

    /// AG-13: turn composition on (several prompts, user text kept) or off
    /// (one prompt owns the whole file, as before). Turning it off keeps the
    /// first enabled prompt; text outside the markers is saved as a prompt.
    pub fn set_compose(state: &AppState, app: AppType, on: bool) -> Result<(), AppError> {
        if on {
            if !compose_active(state, &app)? {
                prepare_compose(state, &app)?;
            }
            set_compose_flag(state, &app, true)?;
            return write_apps(state, &[app.as_str().to_string()]);
        }
        if shared_from_others(state, &app)?
            .iter()
            .any(|(_, p)| p.enabled)
        {
            return Err(AppError::localized(
                "prompt.compose_required",
                "有其他应用共享的提示词已启用，需要保持组合模式",
                "A prompt shared from another app is enabled; composition must stay on",
            ));
        }
        let path = prompt_file_path(&app)?;
        let current = read_file(&path);
        let mut prompts = state.db.get_prompts(app.as_str())?;
        let user = prompt_compose::user_text(current.as_deref().unwrap_or_default());
        if !user.trim().is_empty() {
            let ts = get_unix_timestamp()?;
            let backup = Prompt {
                id: format!("outside-{ts}"),
                name: format!(
                    "Text outside CC Switch blocks {}",
                    chrono::Local::now().format("%Y-%m-%d %H:%M")
                ),
                content: user,
                enabled: false,
                created_at: Some(ts),
                updated_at: Some(ts),
                ..Default::default()
            };
            state.db.save_prompt(app.as_str(), &backup)?;
        }
        let mut first = true;
        for p in sorted(prompts.values_mut().collect()) {
            if p.enabled && (!first || p.is_shared()) {
                p.enabled = false;
                state.db.save_prompt(app.as_str(), p)?;
            } else if p.enabled {
                first = false;
            }
        }
        set_compose_flag(state, &app, false)?;
        // Without markers the file is written in the single-prompt form.
        if let Some(text) = &current {
            if prompt_compose::has_markers(text) {
                let enabled = state.db.get_prompts(app.as_str())?;
                let content = match enabled.values().find(|p| p.enabled) {
                    Some(p) => render_for(state, app.as_str(), p)?,
                    None => String::new(),
                };
                write_text_file(&path, &content)?;
            }
        }
        Ok(())
    }

    pub fn settings(state: &AppState, app: AppType) -> Result<PromptSettings, AppError> {
        Ok(PromptSettings {
            compose: compose_active(state, &app)?,
            variables: prompt_vars::global_variables(&state.db),
            project: prompt_vars::project_context(&state.db),
        })
    }

    /// CA-13: global variables; every app's file is re-rendered.
    pub fn set_variables(
        state: &AppState,
        variables: BTreeMap<String, String>,
    ) -> Result<(), AppError> {
        prompt_vars::set_global_variables(&state.db, &variables)?;
        write_templated_apps(state, &all_prompt_apps(state))
    }

    /// CA-13: remember the active project (profile activation) and re-render
    /// templated prompts with its variables.
    pub fn set_project_context(
        state: &AppState,
        context: &prompt_vars::ProjectContext,
    ) -> Result<(), AppError> {
        if prompt_vars::project_context(&state.db).as_ref() == Some(context) {
            return Ok(());
        }
        prompt_vars::set_project_context(&state.db, context)?;
        write_templated_apps(state, &all_prompt_apps(state))
    }

    /// PL-14: saved versions of a prompt, newest first.
    pub fn list_versions(
        state: &AppState,
        app: AppType,
        prompt_id: &str,
    ) -> Result<Vec<PromptVersion>, AppError> {
        state.db.list_prompt_versions(app.as_str(), prompt_id)
    }

    /// PL-14: put a saved version back. The prompt's name and content are
    /// replaced (recorded as a `restore` version); when the prompt is the
    /// active one, the live prompt file is rewritten with `atomic_write`.
    pub fn restore_version(
        state: &AppState,
        app: AppType,
        prompt_id: &str,
        version_id: i64,
    ) -> Result<Prompt, AppError> {
        let version = state
            .db
            .get_prompt_version(app.as_str(), version_id)?
            .filter(|v| v.prompt_id == prompt_id)
            .ok_or_else(|| {
                AppError::InvalidInput(format!("prompt version {version_id} not found"))
            })?;
        let mut prompt = state
            .db
            .get_prompts(app.as_str())?
            .shift_remove(prompt_id)
            .ok_or_else(|| AppError::InvalidInput(format!("prompt {prompt_id} not found")))?;
        prompt.name = version.name;
        prompt.content = version.content;
        prompt.updated_at = Some(get_unix_timestamp()?);
        if prompt.enabled && prompt.templated {
            for a in prompt.apps(app.as_str()) {
                prompt_vars::render(&state.db, &a, &prompt.content)?;
            }
        }
        state.db.save_prompt(app.as_str(), &prompt)?;
        if prompt.enabled {
            write_apps(state, &prompt.apps(app.as_str()))?;
        }
        state.db.add_prompt_version(
            app.as_str(),
            &prompt.id,
            &prompt.name,
            &prompt.content,
            "restore",
        )?;
        Ok(prompt)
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
            ..Default::default()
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
            ..Default::default()
        };

        // 保存到数据库
        state.db.save_prompt(app.as_str(), &prompt)?;

        log::info!("自动导入完成: {}", app.as_str());
        Ok(1)
    }
}

/// Built-in apps plus declarative apps with a prompt file (CA-21).
fn all_prompt_apps(state: &AppState) -> Vec<String> {
    let mut apps: Vec<String> = PROMPT_APPS.iter().map(|a| a.to_string()).collect();
    apps.extend(declarative::target_ids(state));
    apps
}

/// Apps with a prompt file (Claude Desktop has none).
const PROMPT_APPS: &[&str] = &[
    "claude",
    "codex",
    "gemini",
    "grokbuild",
    "opencode",
    "openclaw",
    "hermes",
];

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptSettings {
    /// AG-13: several prompts between markers; user text kept.
    pub compose: bool,
    /// CA-13: global variables.
    pub variables: BTreeMap<String, String>,
    #[cfg_attr(test, ts(optional))]
    pub project: Option<prompt_vars::ProjectContext>,
}

fn compose_key(app: &AppType) -> String {
    format!("prompt_compose.{}", app.as_str())
}

fn set_compose_flag(state: &AppState, app: &AppType, on: bool) -> Result<(), AppError> {
    state
        .db
        .set_setting(&compose_key(app), if on { "true" } else { "false" })
}

fn read_file(path: &std::path::Path) -> Option<String> {
    if crate::config::overlay_exists(path) {
        crate::config::read_to_string_overlaid(path).ok()
    } else {
        None
    }
}

fn normalize_targets(
    state: &AppState,
    own: &AppType,
    targets: Option<Vec<String>>,
) -> Result<Option<Vec<String>>, AppError> {
    let mut out: Vec<String> = Vec::new();
    for t in targets.into_iter().flatten() {
        // CA-21: declarative apps with a prompt file.
        if AppType::from_str(&t).is_err() && declarative::prompt_path(state, &t)?.is_some() {
            if !out.contains(&t) {
                out.push(t);
            }
            continue;
        }
        let app = AppType::from_str(&t)?;
        prompt_file_path(&app)?;
        let id = app.as_str().to_string();
        if &app != own && !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(if out.is_empty() { None } else { Some(out) })
}

/// Prompts of other apps that target `app` (AG-14).
fn shared_from_others(state: &AppState, app: &AppType) -> Result<Vec<(String, Prompt)>, AppError> {
    let mut out = Vec::new();
    for owner in PROMPT_APPS.iter().filter(|a| **a != app.as_str()) {
        for p in state.db.get_prompts(owner)?.into_values() {
            if p.target_apps.iter().flatten().any(|t| t == app.as_str()) {
                out.push((owner.to_string(), p));
            }
        }
    }
    Ok(out)
}

fn sorted(mut prompts: Vec<&mut Prompt>) -> Vec<&mut Prompt> {
    prompts.sort_by_key(|p| (p.sort_index.unwrap_or(i64::MAX), p.created_at.unwrap_or(0)));
    prompts
}

/// Enabled prompts written to `app`'s file, in order: (owner app, prompt).
fn enabled_for(state: &AppState, app: &AppType) -> Result<Vec<(String, Prompt)>, AppError> {
    let mut list: Vec<(String, Prompt)> = state
        .db
        .get_prompts(app.as_str())?
        .into_values()
        .filter(|p| p.enabled)
        .map(|p| (app.as_str().to_string(), p))
        .collect();
    list.extend(
        shared_from_others(state, app)?
            .into_iter()
            .filter(|(_, p)| p.enabled),
    );
    list.sort_by_key(|(_, p)| (p.sort_index.unwrap_or(i64::MAX), p.created_at.unwrap_or(0)));
    Ok(list)
}

/// Composition is on when chosen, when the file already has markers, or when
/// a shared prompt is enabled for the app.
fn compose_active(state: &AppState, app: &AppType) -> Result<bool, AppError> {
    if state.db.get_setting(&compose_key(app))?.as_deref() == Some("true") {
        return Ok(true);
    }
    if enabled_for(state, app)?
        .iter()
        .any(|(owner, p)| owner != app.as_str() || p.is_shared())
    {
        return Ok(true);
    }
    let path = prompt_file_path(app)?;
    Ok(read_file(&path).is_some_and(|t| prompt_compose::has_markers(&t)))
}

/// Switching a single-prompt file to composition: keep live edits in the
/// enabled prompt (as the legacy enable does) so the file's text is not
/// mistaken for user text.
fn prepare_compose(state: &AppState, app: &AppType) -> Result<(), AppError> {
    let path = prompt_file_path(app)?;
    let Some(text) = read_file(&path) else {
        return Ok(());
    };
    if prompt_compose::has_markers(&text) {
        return Ok(());
    }
    let mut prompts = state.db.get_prompts(app.as_str())?;
    let Some(current) = prompts.values_mut().find(|p| p.enabled) else {
        return Ok(());
    };
    let rendered = render_for(state, app.as_str(), current).unwrap_or_default();
    if text.trim() == rendered.trim() {
        // The file is exactly the prompt: start from an empty user text.
        write_text_file(&path, "")?;
        return Ok(());
    }
    if !current.templated && !text.trim().is_empty() {
        current.content = text;
        current.updated_at = Some(get_unix_timestamp()?);
        state.db.save_prompt(app.as_str(), current)?;
        state.db.add_prompt_version(
            app.as_str(),
            &current.id,
            &current.name,
            &current.content,
            "live",
        )?;
        write_text_file(&path, "")?;
    }
    Ok(())
}

fn render_for(state: &AppState, app: &str, prompt: &Prompt) -> Result<String, AppError> {
    if prompt.templated {
        prompt_vars::render(&state.db, app, &prompt.content)
    } else {
        Ok(prompt.content.clone())
    }
}

/// The content `app`'s prompt file should have (`None`: leave it alone).
fn desired_file(state: &AppState, app: &AppType) -> Result<Option<String>, AppError> {
    let path = prompt_file_path(app)?;
    let current = read_file(&path);
    let enabled = enabled_for(state, app)?;
    if compose_active(state, app)? {
        let mut blocks = Vec::new();
        for (_, p) in &enabled {
            blocks.push((p.id.clone(), render_for(state, app.as_str(), p)?));
        }
        let next = prompt_compose::compose(current.as_deref().unwrap_or_default(), &blocks);
        if current.is_none() && next.is_empty() {
            return Ok(None);
        }
        return Ok(Some(next));
    }
    // Single-prompt (legacy) form: the enabled prompt is the whole file.
    match enabled.first() {
        Some((_, p)) => Ok(Some(render_for(state, app.as_str(), p)?)),
        None if current.is_some() => Ok(Some(String::new())),
        None => Ok(None),
    }
}

/// Rewrite the prompt files of `apps` in one staged apply (AG-14).
fn write_apps(state: &AppState, apps: &[String]) -> Result<(), AppError> {
    let mut targets = Vec::new();
    for a in apps {
        let Ok(app) = AppType::from_str(a) else {
            // CA-21: a declarative app's prompt file.
            match declarative::prompt_path(state, a) {
                Ok(Some(path)) => {
                    if let Some(content) = declarative::desired(state, a, &path)? {
                        targets.push((path, content));
                    }
                }
                Ok(None) => {}
                Err(e) => log::warn!("prompt file of {a} skipped: {e}"),
            }
            continue;
        };
        if prompt_file_path(&app).is_err() {
            continue;
        }
        if let Some(content) = desired_file(state, &app)? {
            targets.push((prompt_file_path(&app)?, content));
        }
    }
    crate::config::apply_staged(
        || {
            for (path, content) in &targets {
                if read_file(path).as_deref() != Some(content.as_str()) {
                    write_text_file(path, content)?;
                }
            }
            Ok(())
        },
        |_| {},
    )
}

/// Re-render the files of apps that have an enabled templated prompt.
fn write_templated_apps(state: &AppState, apps: &[String]) -> Result<(), AppError> {
    let mut affected = Vec::new();
    for a in apps {
        let Ok(app) = AppType::from_str(a) else {
            if declarative::has_templated(state, a)? {
                affected.push(a.clone());
            }
            continue;
        };
        if enabled_for(state, &app)?.iter().any(|(_, p)| p.templated) {
            affected.push(a.clone());
        }
    }
    write_apps(state, &affected)
}

#[path = "prompt_declarative.rs"]
mod declarative;

#[cfg(test)]
#[path = "prompt_tests.rs"]
mod tests;
