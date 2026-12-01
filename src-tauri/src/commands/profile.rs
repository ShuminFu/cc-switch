#![allow(non_snake_case)]
//! 项目 Profile 管理命令
use crate::error::AppError;

use serde::Serialize;
use tauri::{Emitter, Manager, State};

use crate::database::Profile;
use crate::services::profile::{ProfilePayload, ProfileScope, ProfileService};
use crate::store::AppState;

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProfileDto {
    pub id: String,
    pub name: String,
    pub payload: ProfilePayload,
    /// 载荷无法解析（PROF-03）：UI 标出，而不是悄悄当成空项目
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub corrupt: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
}

impl From<Profile> for ProfileDto {
    fn from(profile: Profile) -> Self {
        // 单条 payload 损坏不应拖垮整个列表：降级为默认值并记日志
        let (payload, corrupt) = match serde_json::from_str(&profile.payload) {
            Ok(payload) => (payload, false),
            Err(e) => {
                log::warn!(
                    "解析 profile '{}' payload 失败，使用默认值: {e}",
                    profile.id
                );
                (ProfilePayload::default(), true)
            }
        };
        Self {
            id: profile.id,
            name: profile.name,
            payload,
            corrupt,
            created_at: profile.created_at,
            updated_at: profile.updated_at,
        }
    }
}

/// 每个分组当前激活的项目 id（未使用项目时为 null）
#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CurrentProfileIds {
    pub claude: Option<String>,
    pub claude_desktop: Option<String>,
    pub codex: Option<String>,
    pub gemini: Option<String>,
    pub grokbuild: Option<String>,
    pub opencode: Option<String>,
    pub openclaw: Option<String>,
    pub hermes: Option<String>,
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesResponse {
    pub profiles: Vec<ProfileDto>,
    pub current_ids: CurrentProfileIds,
}

/// Profile 应用完成后的统一收尾：发事件 + 重建托盘菜单
///
/// 只对项目所属分组内的应用发 provider-switched。UI 与托盘两个入口必须
/// 共用此函数，保证事件 payload 形状一致（前端 App.tsx 的
/// provider-switched 监听依赖该形状）。
pub fn emit_profile_apply_events(
    app: &tauri::AppHandle,
    state: &AppState,
    profile_id: &str,
    scope: ProfileScope,
) {
    for app_type in scope.apps().iter() {
        let app_str = app_type.as_str();
        let (proxy_enabled, auto_failover_enabled) = state.db.get_proxy_flags_sync(app_str);
        let provider_id = crate::settings::get_effective_current_provider(&state.db, app_type)
            .ok()
            .flatten()
            .unwrap_or_default();
        let event_data = serde_json::json!({
            "appType": app_str,
            "proxyEnabled": proxy_enabled,
            "autoFailoverEnabled": auto_failover_enabled,
            "providerId": provider_id,
        });
        if let Err(e) = app.emit("provider-switched", event_data) {
            log::error!("发射 provider-switched 事件失败: {e}");
        }
    }
    if let Err(e) = app.emit(
        "profile-applied",
        serde_json::json!({ "profileId": profile_id, "scope": scope.as_str() }),
    ) {
        log::error!("发射 profile-applied 事件失败: {e}");
    }
    crate::tray::refresh_tray_menu(app);
}

#[tauri::command]
#[specta::specta]
pub fn list_profiles(state: State<'_, AppState>) -> Result<ProfilesResponse, AppError> {
    let profiles = ProfileService::list(&state).map_err(|e| e.to_string())?;
    let current_ids = CurrentProfileIds {
        claude: state
            .db
            .get_current_profile_id(ProfileScope::Claude.as_str())
            .map_err(|e| e.to_string())?,
        claude_desktop: state
            .db
            .get_current_profile_id(ProfileScope::ClaudeDesktop.as_str())
            .map_err(|e| e.to_string())?,
        codex: state
            .db
            .get_current_profile_id(ProfileScope::Codex.as_str())
            .map_err(|e| e.to_string())?,
        gemini: state
            .db
            .get_current_profile_id(ProfileScope::Gemini.as_str())
            .map_err(|e| e.to_string())?,
        grokbuild: state
            .db
            .get_current_profile_id(ProfileScope::GrokBuild.as_str())
            .map_err(|e| e.to_string())?,
        opencode: state
            .db
            .get_current_profile_id(ProfileScope::OpenCode.as_str())
            .map_err(|e| e.to_string())?,
        openclaw: state
            .db
            .get_current_profile_id(ProfileScope::OpenClaw.as_str())
            .map_err(|e| e.to_string())?,
        hermes: state
            .db
            .get_current_profile_id(ProfileScope::Hermes.as_str())
            .map_err(|e| e.to_string())?,
    };
    Ok(ProfilesResponse {
        profiles: profiles.into_iter().map(ProfileDto::from).collect(),
        current_ids,
    })
}

/// 当前分组激活项目的偏离状态（PROF-03）
#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStatusDto {
    pub profile_id: String,
    /// 自应用后被改动过的槽位，如 `claude.mcp`
    pub changed: Vec<String>,
    pub corrupt: bool,
}

#[tauri::command]
#[specta::specta]
pub fn get_profile_status(
    state: State<'_, AppState>,
    scope: String,
) -> Result<Option<ProfileStatusDto>, AppError> {
    let scope = ProfileScope::parse(&scope).map_err(|e| e.to_string())?;
    Ok(ProfileService::status(&state, scope)
        .map_err(|e| e.to_string())?
        .map(|(profile_id, changed, corrupt)| ProfileStatusDto {
            profile_id,
            changed,
            corrupt,
        }))
}

/// 导出项目分享包（FEAT-07）：去掉密钥后写入 `filePath`（0600）
#[tauri::command]
#[specta::specta]
pub fn export_profile_bundle(
    state: State<'_, AppState>,
    id: String,
    filePath: String,
) -> Result<String, AppError> {
    let bundle =
        crate::services::profile_bundle::export_bundle(&state, &id).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&bundle).map_err(|e| e.to_string())?;
    let path = std::path::PathBuf::from(&filePath);
    crate::config::atomic_write_secret(&path, json.as_bytes()).map_err(|e| e.to_string())?;
    Ok(filePath)
}

/// 项目分享链接（FEAT-07）：去密钥的分享包编码进 `ccswitch://` 深链
#[tauri::command]
#[specta::specta]
pub fn profile_share_link(state: State<'_, AppState>, id: String) -> Result<String, AppError> {
    let bundle = crate::services::profile_bundle::export_bundle(&state, &id)?;
    crate::deeplink::profile_share_link(&bundle)
}

/// 导入项目分享包（FEAT-07）：只新增本机缺少的条目，返回需补填密钥的供应商
#[tauri::command]
#[specta::specta]
pub fn import_profile_bundle(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    filePath: String,
) -> Result<crate::services::profile_bundle::BundleImportResult, AppError> {
    let raw = std::fs::read_to_string(&filePath).map_err(|e| e.to_string())?;
    let bundle: crate::services::profile_bundle::ProfileBundle =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid profile bundle: {e}"))?;
    let result = crate::services::profile_bundle::import_bundle(&state, bundle)
        .map_err(|e| e.to_string())?;
    crate::tray::refresh_tray_menu(&app);
    Ok(result)
}

/// 发布项目到同步存储的共享目录（FEAT-07）：上传去密钥的分享包，同名覆盖
#[tauri::command]
#[specta::specta]
pub async fn publish_shared_project(
    state: State<'_, AppState>,
    id: String,
) -> Result<crate::services::shared_projects::SharedProjectPublishResult, AppError> {
    let storage = crate::services::shared_projects::SharedStorage::from_settings()?;
    crate::services::shared_projects::publish(&state, &storage, &id).await
}

/// 列出同步存储共享目录里的项目（FEAT-07）
#[tauri::command]
#[specta::specta]
pub async fn list_shared_projects(
) -> Result<Vec<crate::services::shared_projects::SharedProjectEntry>, AppError> {
    let storage = crate::services::shared_projects::SharedStorage::from_settings()?;
    crate::services::shared_projects::list(&storage).await
}

/// 从同步存储导入共享项目（FEAT-07）：规则同分享包导入
#[tauri::command]
#[specta::specta]
pub async fn import_shared_project(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    fileName: String,
) -> Result<crate::services::profile_bundle::BundleImportResult, AppError> {
    let storage = crate::services::shared_projects::SharedStorage::from_settings()?;
    let result = crate::services::shared_projects::import(&state, &storage, &fileName).await?;
    crate::tray::refresh_tray_menu(&app);
    Ok(result)
}

/// 从同步存储共享目录删除项目（FEAT-07）
#[tauri::command]
#[specta::specta]
pub async fn unpublish_shared_project(fileName: String) -> Result<(), AppError> {
    let storage = crate::services::shared_projects::SharedStorage::from_settings()?;
    crate::services::shared_projects::unpublish(&storage, &fileName).await
}

#[tauri::command]
#[specta::specta]
pub fn create_profile(
    state: State<'_, AppState>,
    name: String,
    scope: String,
) -> Result<ProfileDto, AppError> {
    let scope = ProfileScope::parse(&scope).map_err(|e| e.to_string())?;
    (ProfileService::create(&state, &name, scope)
        .map(ProfileDto::from)
        .map_err(|e| e.to_string()))
    .map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub fn update_profile(
    state: State<'_, AppState>,
    id: String,
    name: Option<String>,
    resnapshot: Option<bool>,
    scope: Option<String>,
) -> Result<ProfileDto, AppError> {
    let scope = scope
        .map(|s| ProfileScope::parse(&s))
        .transpose()
        .map_err(|e| e.to_string())?;
    (ProfileService::update(&state, &id, name, resnapshot.unwrap_or(false), scope)
        .map(ProfileDto::from)
        .map_err(|e| e.to_string()))
    .map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub fn delete_profile(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    (ProfileService::delete(&state, &id).map_err(|e| e.to_string())).map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub fn clear_current_profile(state: State<'_, AppState>, scope: String) -> Result<(), AppError> {
    let scope = ProfileScope::parse(&scope).map_err(|e| e.to_string())?;
    (state
        .db
        .set_current_profile_id(scope.as_str(), None)
        .map_err(|e| e.to_string()))
    .map_err(AppError::from)
}

/// 应用项目快照（只作用于发起页所属分组内的应用）。
///
/// 注意：必须保持同步命令（跑在 Tauri 线程池）——`ProviderService::switch`
/// 内部使用 block_on 获取切换锁，放进 async 命令会在运行时线程上 panic。
#[tauri::command]
#[specta::specta]
pub async fn apply_profile(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    scope: String,
) -> Result<Vec<String>, AppError> {
    let scope = ProfileScope::parse(&scope).map_err(|e| e.to_string())?;
    apply_profile_scope(&app, &state, &id, scope).await
}

/// 多应用项目（FEAT-06）：依次应用该项目拍过快照的每个分组。
/// 单个分组失败不影响其它分组；警告按分组加前缀返回。
#[tauri::command]
#[specta::specta]
pub async fn apply_profile_all_scopes(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<String>, AppError> {
    let scopes = ProfileService::captured_scopes(&state, &id)?;
    if scopes.is_empty() {
        return Ok(vec![
            "no configuration captured in this project yet; nothing applied".to_string(),
        ]);
    }
    let mut warnings = Vec::new();
    for scope in scopes {
        match apply_profile_scope(&app, &state, &id, scope).await {
            Ok(ws) => warnings.extend(ws.into_iter().map(|w| format!("{}: {w}", scope.as_str()))),
            Err(e) => warnings.push(format!("{}: apply failed: {e}", scope.as_str())),
        }
    }
    Ok(warnings)
}

async fn apply_profile_scope(
    app: &tauri::AppHandle,
    state: &State<'_, AppState>,
    id: &str,
    scope: ProfileScope,
) -> Result<Vec<String>, AppError> {
    let id = id.to_string();
    let seq = crate::services::activity_log::begin();
    let outcome = ProfileService::apply_detailed(state, &id, scope)
        .await
        .map_err(|e| e.to_string())?;
    crate::services::activity_log::record(
        seq,
        None,
        "profileApply",
        format!("{id} ({})", scope.as_str()),
        Some(crate::services::activity_log::RevertOp::RestoreFiles),
    );
    let (warnings, should_stop_proxy) = (outcome.warnings, outcome.should_stop_proxy);

    if !outcome.restore_takeover.is_empty() {
        // 供应商切换失败的应用恢复代理接管（PROF-01）；需要 async 代理服务
        let app_handle = app.clone();
        let profile_id = id.clone();
        let apps = outcome.restore_takeover;
        tauri::async_runtime::spawn(async move {
            if let Some(app_state) = app_handle.try_state::<AppState>() {
                for warning in ProfileService::restore_takeover(app_state.inner(), &apps).await {
                    log::warn!("[Profile] {warning}");
                }
                emit_profile_apply_events(&app_handle, app_state.inner(), &profile_id, scope);
            }
        });
    } else if should_stop_proxy {
        // sync 命令线程没有 Tokio runtime，无法直接 await stop()；
        // 把停止服务放到 Tauri async runtime，停止后再补发事件刷新 UI。
        let app_handle = app.clone();
        let profile_id = id.clone();
        let proxy_service = state.proxy_service.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = proxy_service.stop().await {
                log::warn!("切换项目后停止代理服务失败: {e}");
            }
            if let Some(app_state) = app_handle.try_state::<AppState>() {
                emit_profile_apply_events(&app_handle, app_state.inner(), &profile_id, scope);
            }
        });
    } else {
        emit_profile_apply_events(app, state, &id, scope);
    }

    Ok(warnings)
}
