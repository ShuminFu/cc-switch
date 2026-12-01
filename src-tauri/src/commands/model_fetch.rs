//! 模型列表获取命令
//!
//! 提供 Tauri 命令，供前端在供应商表单中获取可用模型列表。

use crate::services::model_fetch::{self, FetchedModel, ModelListFormat};
use crate::store::AppState;

/// 获取供应商的可用模型列表
///
/// `api_format` 选择鉴权与端点形状（openai / anthropic / gemini，默认 openai）。优先使用 `models_url` 精确覆写；
/// 否则对 baseURL 生成候选列表（含「剥离 Anthropic 兼容子路径」兜底），按序尝试。
///
/// CCS-1316: the capabilities the list reports are learned for `provider_id`
/// (or, without one, for the saved providers using this base URL) and
/// persisted.
#[allow(clippy::too_many_arguments)]
#[tauri::command(rename_all = "camelCase")]
pub async fn fetch_models_for_config(
    state: tauri::State<'_, AppState>,
    base_url: String,
    api_key: String,
    is_full_url: Option<bool>,
    models_url: Option<String>,
    custom_user_agent: Option<String>,
    api_format: Option<ModelListFormat>,
    provider_id: Option<String>,
) -> Result<Vec<FetchedModel>, String> {
    // 与转发 / 检测路径共用 parse_custom_user_agent：非法 UA 静默忽略（不阻断取模型）。
    let user_agent = crate::provider::parse_custom_user_agent(custom_user_agent.as_deref())
        .ok()
        .flatten();
    let db = state.db.clone();
    let providers = {
        let db = db.clone();
        let base_url = base_url.clone();
        tokio::task::spawn_blocking(move || {
            crate::model_capabilities::load_learned(&db);
            match provider_id.filter(|id| !id.trim().is_empty()) {
                Some(id) => vec![id],
                None => providers_with_base_url(&db, &base_url),
            }
        })
        .await
        .unwrap_or_default()
    };
    let models = model_fetch::fetch_models_for(
        &providers,
        &base_url,
        &api_key,
        is_full_url.unwrap_or(false),
        models_url.as_deref(),
        user_agent,
        api_format.unwrap_or_default(),
    )
    .await?;
    let persisted =
        tokio::task::spawn_blocking(move || crate::model_capabilities::persist_learned(&db)).await;
    if let Ok(Err(e)) = persisted {
        log::warn!("[Capabilities] storing learned capabilities failed: {e}");
    }
    Ok(models)
}

/// Ids of the saved providers (any app) whose base URL is `base_url`.
fn providers_with_base_url(db: &crate::database::Database, base_url: &str) -> Vec<String> {
    let norm = |url: &str| url.trim().trim_end_matches('/').to_ascii_lowercase();
    let wanted = norm(base_url);
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for app in crate::app_config::AppType::all() {
        let Ok(providers) = db.get_all_providers(app.as_str()) else {
            continue;
        };
        for (id, provider) in providers {
            if norm(&provider.resolve_usage_credentials(&app).0) == wanted && !out.contains(&id) {
                out.push(id);
            }
        }
    }
    out
}
