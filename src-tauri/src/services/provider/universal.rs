//! 统一供应商（Universal Provider）服务方法

use std::collections::HashMap;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::{Provider, ProviderMeta, UniversalProvider};
use crate::store::AppState;

use super::ProviderService;

/// Builds the child provider for one app; `None` when that app is disabled.
type UniversalChildBuilder = fn(&UniversalProvider) -> Option<Provider>;

/// Apps a universal provider projects child providers into.
const UNIVERSAL_CHILD_APPS: [(AppType, UniversalChildBuilder); 3] = [
    (AppType::Claude, UniversalProvider::to_claude_provider),
    (AppType::Codex, UniversalProvider::to_codex_provider),
    (AppType::Gemini, UniversalProvider::to_gemini_provider),
];

/// Id of the child provider generated for `app` (matches `UniversalProvider::to_*_provider`).
pub(super) fn universal_child_id(app: &AppType, id: &str) -> String {
    format!("universal-{}-{id}", app.as_str())
}

impl ProviderService {
    /// 获取所有统一供应商
    pub fn list_universal(
        state: &AppState,
    ) -> Result<HashMap<String, UniversalProvider>, AppError> {
        state.db.get_all_universal_providers()
    }

    /// 获取单个统一供应商
    pub fn get_universal(
        state: &AppState,
        id: &str,
    ) -> Result<Option<UniversalProvider>, AppError> {
        state.db.get_universal_provider(id)
    }

    /// 添加或更新统一供应商（不自动同步，需手动调用 sync_universal_to_apps）
    pub fn upsert_universal(
        state: &AppState,
        provider: UniversalProvider,
    ) -> Result<bool, AppError> {
        // 保存统一供应商
        state.db.save_universal_provider(&provider)?;

        Ok(true)
    }

    /// 删除统一供应商
    ///
    /// 已存在的子供应商随之删除（包括应用已被禁用、但因同步被拒绝或未同步而残留的子供应商，
    /// 避免留下孤儿）；若其中任一子供应商正被使用，则拒绝并且不做任何改动。
    pub fn delete_universal(state: &AppState, id: &str) -> Result<bool, AppError> {
        let mut children: Vec<(AppType, String)> = Vec::new();
        if state.db.get_universal_provider(id)?.is_some() {
            for (app, _) in &UNIVERSAL_CHILD_APPS {
                let child_id = universal_child_id(app, id);
                if state.db.provider_exists(app.as_str(), &child_id)? {
                    Self::ensure_universal_child_not_current(state, app, &child_id)?;
                    children.push((app.clone(), child_id));
                }
            }
        }

        state.db.delete_universal_provider(id)?;

        for (app, child_id) in &children {
            let _ = state.db.delete_provider(app.as_str(), child_id);
        }

        Ok(true)
    }

    /// 同步统一供应商到各应用
    ///
    /// 为启用的应用写入/合并子供应商，为禁用的应用删除子供应商。若某个子供应商是该应用
    /// 当前生效的供应商，则重新投影其 live 配置（接管时更新恢复备份），否则用户修改的
    /// key / 地址 / 模型要等到手动重新切换才会生效。
    pub fn sync_universal_to_apps(state: &AppState, id: &str) -> Result<bool, AppError> {
        let provider = state
            .db
            .get_universal_provider(id)?
            .ok_or_else(|| AppError::Message(format!("统一供应商 {id} 不存在")))?;

        let children: Vec<(AppType, String, Option<Provider>)> = UNIVERSAL_CHILD_APPS
            .iter()
            .map(|(app, build)| (app.clone(), universal_child_id(app, id), build(&provider)))
            .collect();

        // Children of now-disabled apps are deleted below: refuse before any write if one is in use.
        for (app, child_id, child) in &children {
            if child.is_none() && state.db.provider_exists(app.as_str(), child_id)? {
                Self::ensure_universal_child_not_current(state, app, child_id)?;
            }
        }

        let mut refresh_failures = Vec::new();
        for (app, child_id, child) in children {
            let Some(mut child) = child else {
                let _ = state.db.delete_provider(app.as_str(), &child_id);
                continue;
            };

            if let Some(existing) = state.db.get_provider_by_id(&child_id, app.as_str())? {
                Self::merge_existing_universal_child(&mut child, existing);
            }
            state.db.save_provider(app.as_str(), &child)?;

            let is_current = crate::settings::get_effective_current_provider(&state.db, &app)?
                .as_deref()
                == Some(child_id.as_str());
            if is_current {
                if let Err(e) = Self::sync_current_provider_for_app(state, app.clone()) {
                    log::warn!(
                        "Failed to refresh {} live config for universal child '{child_id}': {e}",
                        app.as_str()
                    );
                    refresh_failures.push(format!("{}: {e}", app.as_str()));
                }
            }
        }

        if !refresh_failures.is_empty() {
            let joined = refresh_failures.join("; ");
            return Err(AppError::localized(
                "universal.live_refresh_failed",
                format!("统一供应商已同步，但刷新正在使用的子供应商配置失败: {joined}"),
                format!(
                    "Universal provider synced, but refreshing the in-use child provider config failed: {joined}"
                ),
            ));
        }

        Ok(true)
    }

    /// 将重新生成的子供应商与数据库中已有的同 id 子供应商合并。
    ///
    /// 子供应商在各应用列表中是可编辑、可拖拽排序的普通供应商：重新同步时 settings_config
    /// 以已有配置为底叠加统一供应商的值，并保留用户的排序位置、创建时间与 per-app meta
    /// （API 格式、成本倍数、每日/每月消费限额、用量脚本等），meta 只让统一供应商实际
    /// 设置的字段覆盖。
    fn merge_existing_universal_child(child: &mut Provider, existing: Provider) {
        let mut merged = existing.settings_config;
        Self::merge_json(&mut merged, &child.settings_config);
        child.settings_config = merged;
        child.sort_index = existing.sort_index;
        child.created_at = existing.created_at.or(child.created_at);
        child.meta = Self::merge_universal_child_meta(existing.meta, child.meta.take());
    }

    /// 字段级合并子供应商 meta：以已有 meta 为底，统一供应商 meta 中已设置的字段覆盖。
    ///
    /// ProviderMeta 序列化时跳过未设置（None / 空）的字段，因此统一供应商未设置的字段
    /// 不会覆盖子供应商上的值。
    pub(super) fn merge_universal_child_meta(
        existing: Option<ProviderMeta>,
        universal: Option<ProviderMeta>,
    ) -> Option<ProviderMeta> {
        let (existing, universal) = match (existing, universal) {
            (existing, None) => return existing,
            (None, universal) => return universal,
            (Some(existing), Some(universal)) => (existing, universal),
        };

        let (mut merged, patch) = match (
            serde_json::to_value(&existing),
            serde_json::to_value(&universal),
        ) {
            (Ok(merged), Ok(patch)) => (merged, patch),
            (Err(e), _) | (_, Err(e)) => {
                log::warn!("序列化统一供应商子供应商 meta 失败，保留已有 meta: {e}");
                return Some(existing);
            }
        };
        Self::merge_json(&mut merged, &patch);

        match serde_json::from_value(merged) {
            Ok(meta) => Some(meta),
            Err(e) => {
                log::warn!("合并统一供应商子供应商 meta 失败，保留已有 meta: {e}");
                Some(existing)
            }
        }
    }

    /// 与 `ProviderService::delete` 相同的规则：本地或数据库任一端正在使用该子供应商时拒绝删除。
    fn ensure_universal_child_not_current(
        state: &AppState,
        app: &AppType,
        child_id: &str,
    ) -> Result<(), AppError> {
        let local_current = crate::settings::get_current_provider(app);
        let db_current = state.db.get_current_provider(app.as_str())?;
        if local_current.as_deref() == Some(child_id) || db_current.as_deref() == Some(child_id) {
            let app_name = app.as_str();
            return Err(AppError::localized(
                "universal.child_in_use",
                format!("统一供应商的子供应商 {child_id} 正在被 {app_name} 使用，请先切换到其他供应商"),
                format!(
                    "Child provider {child_id} of this universal provider is currently used by {app_name}; switch to another provider first"
                ),
            ));
        }
        Ok(())
    }

    /// 递归合并 JSON：base 为底，patch 覆盖同名字段
    fn merge_json(base: &mut serde_json::Value, patch: &serde_json::Value) {
        use serde_json::Value;

        match (base, patch) {
            (Value::Object(base_map), Value::Object(patch_map)) => {
                for (k, v_patch) in patch_map {
                    match base_map.get_mut(k) {
                        Some(v_base) => Self::merge_json(v_base, v_patch),
                        None => {
                            base_map.insert(k.clone(), v_patch.clone());
                        }
                    }
                }
            }
            // 其它类型：直接覆盖
            (base_val, patch_val) => {
                *base_val = patch_val.clone();
            }
        }
    }
}
