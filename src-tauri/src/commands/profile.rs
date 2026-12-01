//! 项目 Profile 管理命令

use crate::app_config::AppType;
use crate::error::AppError;
use crate::local_api::EventSink;
use serde::Serialize;
use tauri::{Manager, State};

use crate::database::Profile;
use crate::services::profile::{ProfilePayload, ProfileScope, ProfileService};
use crate::store::AppState;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileDto {
    pub id: String,
    pub name: String,
    pub payload: ProfilePayload,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(type = "number", optional))]
    pub created_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(type = "number", optional))]
    pub updated_at: Option<i64>,
}

impl From<Profile> for ProfileDto {
    fn from(profile: Profile) -> Self {
        // 单条 payload 损坏不应拖垮整个列表：降级为默认值并记日志
        let payload = serde_json::from_str(&profile.payload).unwrap_or_else(|e| {
            log::warn!(
                "解析 profile '{}' payload 失败，使用默认值: {e}",
                profile.id
            );
            ProfilePayload::default()
        });
        Self {
            id: profile.id,
            name: profile.name,
            payload,
            created_at: profile.created_at,
            updated_at: profile.updated_at,
        }
    }
}

/// 每个分组当前激活的项目 id（未使用项目时为 null）
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentProfileIds {
    pub claude: Option<String>,
    pub claude_desktop: Option<String>,
    pub codex: Option<String>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Serialize)]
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
///
/// PL-02: the local API emits through the same function (`EventSink` is
/// implemented for `AppHandle`).
pub fn emit_profile_apply_events(
    events: &dyn EventSink,
    state: &AppState,
    profile_id: &str,
    scope: ProfileScope,
) {
    for app_type in scope.apps().iter() {
        emit_provider_switched(events, state, app_type);
    }
    let payload = serde_json::json!({ "profileId": profile_id, "scope": scope.as_str() });
    crate::local_api::events::publish("profile-applied", payload.clone());
    events.emit("profile-applied", payload);
    events.refresh_tray();
}

/// `provider-switched` with the payload shape the UI listens for
/// (`appType`, `proxyEnabled`, `autoFailoverEnabled`, `providerId`).
pub fn emit_provider_switched(events: &dyn EventSink, state: &AppState, app_type: &AppType) {
    let app_str = app_type.as_str();
    let (proxy_enabled, auto_failover_enabled) = state.db.get_proxy_flags_sync(app_str);
    let provider_id = crate::settings::get_effective_current_provider(&state.db, app_type)
        .ok()
        .flatten()
        .unwrap_or_default();
    events.emit(
        "provider-switched",
        serde_json::json!({
            "appType": app_str,
            "proxyEnabled": proxy_enabled,
            "autoFailoverEnabled": auto_failover_enabled,
            "providerId": provider_id,
        }),
    );
}

#[tauri::command]
pub fn list_profiles(state: State<'_, AppState>) -> Result<ProfilesResponse, AppError> {
    let profiles = ProfileService::list(&state)?;
    let current_ids = CurrentProfileIds {
        claude: state
            .db
            .get_current_profile_id(ProfileScope::Claude.as_str())?,
        claude_desktop: state
            .db
            .get_current_profile_id(ProfileScope::ClaudeDesktop.as_str())?,
        codex: state
            .db
            .get_current_profile_id(ProfileScope::Codex.as_str())?,
    };
    Ok(ProfilesResponse {
        profiles: profiles.into_iter().map(ProfileDto::from).collect(),
        current_ids,
    })
}

#[tauri::command]
pub fn create_profile(
    state: State<'_, AppState>,
    name: String,
    scope: String,
) -> Result<ProfileDto, AppError> {
    let scope = ProfileScope::parse(&scope)?;
    ProfileService::create(&state, &name, scope).map(ProfileDto::from)
}

#[tauri::command]
pub fn update_profile(
    state: State<'_, AppState>,
    id: String,
    name: Option<String>,
    resnapshot: Option<bool>,
    scope: Option<String>,
) -> Result<ProfileDto, AppError> {
    let scope = scope.map(|s| ProfileScope::parse(&s)).transpose()?;
    ProfileService::update(&state, &id, name, resnapshot.unwrap_or(false), scope)
        .map(ProfileDto::from)
}

#[tauri::command]
pub fn delete_profile(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    ProfileService::delete(&state, &id)
}

#[tauri::command]
pub fn clear_current_profile(state: State<'_, AppState>, scope: String) -> Result<(), AppError> {
    let scope = ProfileScope::parse(&scope)?;
    state.db.set_current_profile_id(scope.as_str(), None)
}

/// 应用项目快照（只作用于发起页所属分组内的应用）。
///
/// 注意：必须保持同步命令（跑在 Tauri 线程池）——`ProviderService::switch`
/// 内部使用 block_on 获取切换锁，放进 async 命令会在运行时线程上 panic。
#[tauri::command]
pub fn apply_profile(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
    scope: String,
) -> Result<Vec<String>, AppError> {
    let scope = ProfileScope::parse(&scope)?;
    let (warnings, should_stop_proxy) = ProfileService::apply(&state, &id, scope)?;

    if should_stop_proxy {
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
        emit_profile_apply_events(&app, &state, &id, scope);
    }

    Ok(warnings)
}

/// Export a project as a portable JSON document (FEAT-09).
#[tauri::command]
pub fn export_profile(
    state: State<'_, AppState>,
    id: String,
) -> Result<String, crate::error::AppError> {
    crate::services::profile_link::export_profile(&state, &id)
}

/// Import a project exported with [`export_profile`]; nothing is applied.
#[tauri::command]
pub fn import_profile(
    state: State<'_, AppState>,
    json: String,
) -> Result<ImportedProfile, crate::error::AppError> {
    let profile = crate::services::profile_link::import_profile(&state, &json)?;
    Ok(ImportedProfile {
        id: profile.id,
        name: profile.name,
    })
}

/// Result of [`import_profile`]: the new project's id and (deduplicated) name.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize)]
pub struct ImportedProfile {
    pub id: String,
    pub name: String,
}

/// Shell hook that activates the project named in `.cc-switch.toml`
/// (bash | zsh | fish | pwsh).
#[tauri::command]
pub fn get_profile_hook_script(shell: String) -> Result<String, crate::error::AppError> {
    let shell = crate::services::profile_link::HookShell::parse(&shell)?;
    Ok(crate::services::profile_link::hook_script(shell))
}

/// The project named by the nearest `.cc-switch.toml` above `dir`, if any
/// (used when launching/resuming a session in that directory).
#[tauri::command]
pub fn find_project_profile(dir: String) -> Option<serde_json::Value> {
    let (path, file) =
        crate::services::profile_link::find_project_file(std::path::Path::new(&dir))?;
    Some(serde_json::json!({
        "path": path,
        "profile": file.profile,
        "scope": file.scope.unwrap_or_else(|| "claude".to_string()),
    }))
}
