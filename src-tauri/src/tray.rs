//! 托盘菜单管理模块
//!
//! 负责系统托盘图标和菜单的创建、更新和事件处理。

use once_cell::sync::Lazy;
use tauri::menu::{CheckMenuItem, Menu, MenuBuilder, MenuItem, Submenu, SubmenuBuilder};
use tauri::{Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::store::AppState;

const TEMPLATE_TYPE_OFFICIAL_SUBSCRIPTION: &str = "official_subscription";
const H_TIER_NAMES: &[&str] = &[crate::services::subscription::TIER_FIVE_HOUR];
const W_TIER_NAMES: &[&str] = &[
    crate::services::subscription::TIER_WEEKLY_LIMIT,
    crate::services::subscription::TIER_SEVEN_DAY,
    crate::services::subscription::TIER_SEVEN_DAY_OPUS,
    crate::services::subscription::TIER_SEVEN_DAY_SONNET,
];
// 月窗口分组：火山方舟 Agent/Coding Plan 的月窗口（5h/周/月 三档），
// 以及 Codex 免费方案的 30 天窗口（#3651）——两者都归入 "m" 档，避免免费
// Codex 账号在托盘里空白（前端 footer 能看到、托盘却不显示的不对称）。
const M_TIER_NAMES: &[&str] = &[
    crate::services::subscription::TIER_MONTHLY,
    crate::services::subscription::TIER_THIRTY_DAY,
];
const GEMINI_PRO_TIER_NAMES: &[&str] = &[crate::services::subscription::TIER_GEMINI_PRO];
const GEMINI_FLASH_TIER_NAMES: &[&str] = &[crate::services::subscription::TIER_GEMINI_FLASH];
const GEMINI_FLASH_LITE_TIER_NAMES: &[&str] =
    &[crate::services::subscription::TIER_GEMINI_FLASH_LITE];
const TIER_LABEL_GROUPS: &[(&str, &[&str])] = &[
    ("h", H_TIER_NAMES),
    ("w", W_TIER_NAMES),
    ("m", M_TIER_NAMES),
    ("p", GEMINI_PRO_TIER_NAMES),
    ("f", GEMINI_FLASH_TIER_NAMES),
    ("l", GEMINI_FLASH_LITE_TIER_NAMES),
];

/// 每个 app 分区的子菜单句柄，用于 usage 更新时就地改 label 而非整菜单重建。
/// `create_tray_menu` 每次重建都会整表覆盖写入，保证句柄始终指向当前活跃菜单。
static TRAY_SECTION_SUBMENUS: Lazy<
    std::sync::Mutex<std::collections::HashMap<AppType, Submenu<tauri::Wry>>>,
> = Lazy::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

/// 托盘菜单文本（国际化）
#[derive(Clone, Copy)]
pub struct TrayTexts {
    pub show_main: &'static str,
    pub open_website: &'static str,
    pub no_providers_label: &'static str,
    pub lightweight_mode: &'static str,
    pub quit: &'static str,
    pub _auto_label: &'static str,
    pub projects_label: &'static str,
    pub no_project_label: &'static str,
}

impl TrayTexts {
    pub fn from_language(language: &str) -> Self {
        match language {
            "en" => Self {
                show_main: "Open main window",
                open_website: "Open Official Website",
                no_providers_label: "(no providers)",
                lightweight_mode: "Lightweight Mode",
                quit: "Quit",
                _auto_label: "Auto (Failover)",
                projects_label: "Projects",
                no_project_label: "No project",
            },
            "ja" => Self {
                show_main: "メインウィンドウを開く",
                open_website: "公式サイトを開く",
                no_providers_label: "(プロバイダーなし)",
                lightweight_mode: "軽量モード",
                quit: "終了",
                _auto_label: "自動 (フェイルオーバー)",
                projects_label: "プロジェクト",
                no_project_label: "プロジェクトを使用しない",
            },
            "zh-TW" => Self {
                show_main: "開啟主介面",
                open_website: "開啟官方網站",
                no_providers_label: "(無供應商)",
                lightweight_mode: "輕量模式",
                quit: "退出",
                _auto_label: "自動 (故障轉移)",
                projects_label: "專案",
                no_project_label: "不使用專案",
            },
            _ => Self {
                show_main: "打开主界面",
                open_website: "打开官方网站",
                no_providers_label: "(无供应商)",
                lightweight_mode: "轻量模式",
                quit: "退出",
                _auto_label: "自动 (故障转移)",
                projects_label: "项目",
                no_project_label: "不使用项目",
            },
        }
    }
}

/// 托盘应用分区配置
pub struct TrayAppSection {
    pub app_type: AppType,
    pub prefix: &'static str,
    pub empty_id: &'static str,
    pub header_label: &'static str,
    pub log_name: &'static str,
}

/// Auto 菜单项后缀
pub const AUTO_SUFFIX: &str = "auto";
pub const TRAY_ID: &str = "cc-switch";

pub const TRAY_SECTIONS: [TrayAppSection; 4] = [
    TrayAppSection {
        app_type: AppType::Claude,
        prefix: "claude_",
        empty_id: "claude_empty",
        header_label: "Claude",
        log_name: "Claude",
    },
    TrayAppSection {
        app_type: AppType::Codex,
        prefix: "codex_",
        empty_id: "codex_empty",
        header_label: "Codex",
        log_name: "Codex",
    },
    TrayAppSection {
        app_type: AppType::Gemini,
        prefix: "gemini_",
        empty_id: "gemini_empty",
        header_label: "Gemini",
        log_name: "Gemini",
    },
    TrayAppSection {
        app_type: AppType::GrokBuild,
        prefix: "grokbuild_",
        empty_id: "grokbuild_empty",
        header_label: "Grok Build",
        log_name: "Grok Build",
    },
];

/// 配色阈值（与前端 `utilizationColor` 语义一致）。
const UTIL_WARN_PCT: f64 = 70.0;
const UTIL_DANGER_PCT: f64 = 90.0;

fn emoji_for_utilization(pct: f64) -> &'static str {
    if pct >= UTIL_DANGER_PCT {
        "\u{1F534}" // 🔴
    } else if pct >= UTIL_WARN_PCT {
        "\u{1F7E0}" // 🟠
    } else {
        "\u{1F7E2}" // 🟢
    }
}

/// Escape user-controlled text (provider, project and plan names) for a tray
/// menu label. muda treats a single `&` as a mnemonic marker: macOS drops it,
/// Windows and Linux underline the next letter; `&&` shows one `&` (CCS-269).
fn menu_label(text: &str) -> String {
    text.replace('&', "&&")
}

fn format_subscription_summary(
    quota: &crate::services::subscription::SubscriptionQuota,
) -> Option<String> {
    if !quota.success {
        return None;
    }

    let entries: Vec<(&str, f64)> = quota
        .tiers
        .iter()
        .map(|tier| (tier.name.as_str(), tier.utilization))
        .collect();
    let parts = labeled_tier_parts(&entries);

    if parts.is_empty() {
        return None;
    }

    // 色标取所有已选 tier 里最高的利用率——用户更关心"离上限多近"。
    let worst = parts
        .iter()
        .map(|(_, u)| *u)
        .fold(f64::NEG_INFINITY, f64::max);
    if !worst.is_finite() {
        return None;
    }

    let emoji = emoji_for_utilization(worst);
    let body = parts
        .iter()
        .map(|(label, u)| format!("{label}{}%", u.round() as i64))
        .collect::<Vec<_>>()
        .join(" ");
    Some(format!("{emoji} {body}"))
}

fn labeled_tier_parts(entries: &[(&str, f64)]) -> Vec<(&'static str, f64)> {
    let mut parts = Vec::new();
    for &(label, tier_names) in TIER_LABEL_GROUPS {
        let max_utilization = entries
            .iter()
            .filter(|(name, _)| tier_names.contains(name))
            .map(|(_, utilization)| *utilization)
            .filter(|utilization| utilization.is_finite())
            .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        if let Some(utilization) = max_utilization {
            parts.push((label, utilization));
        }
    }
    parts
}

fn tier_pct(data: &crate::provider::UsageData) -> Option<f64> {
    match (data.used, data.total) {
        (Some(used), Some(total)) if total > 0.0 => Some(used / total * 100.0),
        _ => None,
    }
}

fn format_script_summary(result: &crate::provider::UsageResult) -> Option<String> {
    if !result.success {
        return None;
    }
    let data = result.data.as_ref()?;
    if data.is_empty() {
        return None;
    }

    // commands::provider 的 token_plan / official_subscription 分支都会把
    // SubscriptionQuota 的每个 tier 扁平化为一条 UsageData（plan_name 承载
    // tier 名），所以这里按 plan_name 恢复托盘短标签。其余 usage 结果
    //（Copilot / balance / 自定义脚本）走 fallback。
    let entries: Vec<(&str, f64)> = data
        .iter()
        .filter_map(|d| Some((d.plan_name.as_deref()?, tier_pct(d)?)))
        .collect();
    let parts = labeled_tier_parts(&entries);
    if !parts.is_empty() {
        let worst = parts
            .iter()
            .map(|(_, u)| *u)
            .fold(f64::NEG_INFINITY, f64::max);
        let emoji = emoji_for_utilization(worst);
        let body = parts
            .iter()
            .map(|(label, u)| format!("{label}{}%", u.round() as i64))
            .collect::<Vec<_>>()
            .join(" ");
        return Some(format!("{emoji} {body}"));
    }

    let first = data.first()?;
    let pct = tier_pct(first)?;
    let emoji = emoji_for_utilization(pct);
    let plan = first.plan_name.as_deref().unwrap_or("");
    let rounded = pct.round() as i64;
    if plan.is_empty() {
        Some(format!("{} {}%", emoji, rounded))
    } else {
        Some(format!("{} {} {}%", emoji, menu_label(plan), rounded))
    }
}

fn provider_uses_official_subscription(provider: &crate::provider::Provider) -> bool {
    provider
        .meta
        .as_ref()
        .and_then(|m| m.usage_script.as_ref())
        .map(|script| {
            script.enabled
                && script.template_type.as_deref() == Some(TEMPLATE_TYPE_OFFICIAL_SUBSCRIPTION)
        })
        .unwrap_or(false)
}

fn format_usage_suffix(
    app_state: &AppState,
    app_type: &AppType,
    provider: &crate::provider::Provider,
    provider_id: &str,
) -> Option<String> {
    // 当前脚本是否启用：禁用/删除时不再沿用旧 UsageCache 结果，
    // 并顺手 invalidate，防止后续重建继续命中过期数据。
    let is_official_provider = provider.category.as_deref() == Some("official");
    let can_use_script = provider.has_usage_script_enabled()
        && (!is_official_provider || provider_uses_official_subscription(provider));
    if can_use_script {
        // 脚本缓存优先（覆盖 Copilot/coding_plan/balance/自定义脚本），借用访问避免克隆整条 UsageResult。
        if let Some(Some(s)) =
            app_state
                .usage_cache
                .with_script(app_type, provider_id, format_script_summary)
        {
            return Some(format!(" · {s}"));
        }
        if provider_uses_official_subscription(provider) {
            if let Some(Some(s)) = app_state
                .usage_cache
                .with_subscription(app_type, format_subscription_summary)
            {
                return Some(format!(" · {s}"));
            }
        }
    } else {
        app_state
            .usage_cache
            .invalidate_script(app_type, provider_id);
    }

    if !provider_uses_official_subscription(provider) {
        app_state.usage_cache.invalidate_subscription(app_type);
    }
    None
}

/// 对供应商列表排序：sort_index → created_at → name
fn sort_providers(
    providers: &indexmap::IndexMap<String, crate::provider::Provider>,
) -> Vec<(&String, &crate::provider::Provider)> {
    let mut sorted: Vec<_> = providers.iter().collect();
    sorted.sort_by(|(_, a), (_, b)| {
        match (a.sort_index, b.sort_index) {
            (Some(idx_a), Some(idx_b)) => return idx_a.cmp(&idx_b),
            (Some(_), None) => return std::cmp::Ordering::Less,
            (None, Some(_)) => return std::cmp::Ordering::Greater,
            _ => {}
        }

        match (a.created_at, b.created_at) {
            (Some(time_a), Some(time_b)) => return time_a.cmp(&time_b),
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            _ => {}
        }

        a.name.cmp(&b.name)
    });
    sorted
}

/// 处理项目 Profile 托盘事件，返回是否已处理
///
/// 事件 id 形如 `profile_<scope>_<uuid>`（同一项目在各分组子菜单里各有一项，
/// 应用时只作用于该分组）；`profile_none_<scope>` 表示某分组"不使用项目"
/// （只清该分组标记，不动配置）。
pub fn handle_profile_tray_event(app: &tauri::AppHandle, event_id: &str) -> bool {
    let Some(suffix) = event_id.strip_prefix("profile_") else {
        return false;
    };

    if let Some(scope_str) = suffix.strip_prefix("none_") {
        let Ok(scope) = crate::services::profile::ProfileScope::parse(scope_str) else {
            log::error!("未知的项目分组托盘事件: {event_id}");
            return true;
        };
        if let Some(app_state) = app.try_state::<AppState>() {
            clear_profile_from_tray(app_state.inner(), scope, &mut |event, payload| {
                emit_tray_event(app, event, payload)
            });
        }
        refresh_tray_menu(app);
        return true;
    }

    // scope 是固定枚举字符串（不含下划线），uuid 只含连字符，首个下划线即分界
    let Some((scope_str, profile_id)) = suffix.split_once('_') else {
        log::error!("无法解析项目托盘事件: {event_id}");
        return true;
    };
    let Ok(scope) = crate::services::profile::ProfileScope::parse(scope_str) else {
        log::error!("未知的项目分组托盘事件: {event_id}");
        return true;
    };

    log::info!("应用项目: {profile_id}（{scope_str} 组）");
    let app_handle = app.clone();
    let profile_id = profile_id.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(app_state) = app_handle.try_state::<AppState>() else {
            return;
        };
        let result =
            crate::services::profile::ProfileService::apply(app_state.inner(), &profile_id, scope);
        let report = profile_apply_report(&profile_id, scope, &result);
        match result {
            Ok((warnings, should_stop_proxy)) => {
                for warning in &warnings {
                    log::warn!("[Profile] 应用项目 {profile_id} 警告: {warning}");
                }

                if should_stop_proxy {
                    let app_handle2 = app_handle.clone();
                    let proxy_service = app_state.proxy_service.clone();
                    tauri::async_runtime::spawn(async move {
                        // Re-checked under the lifecycle lock, as apply_profile does.
                        if let Err(e) = proxy_service.stop_unless_taken_over().await {
                            log::warn!("托盘切换项目后停止代理服务失败: {e}");
                        }
                        if let Some(state) = app_handle2.try_state::<AppState>() {
                            crate::commands::emit_profile_apply_events(
                                &app_handle2,
                                state.inner(),
                                &profile_id,
                                scope,
                            );
                        }
                    });
                } else {
                    crate::commands::emit_profile_apply_events(
                        &app_handle,
                        app_state.inner(),
                        &profile_id,
                        scope,
                    );
                }
            }
            Err(e) => {
                log::error!("应用项目 {profile_id} 失败: {e}");
                refresh_tray_menu(&app_handle);
            }
        }
        if let Some((event, payload)) = report {
            emit_tray_event(&app_handle, event, payload);
        }
    });
    true
}

/// Clear a scope's current project ("no project" in the tray). Like the other
/// tray clicks, it reports `profile-applied` only when the clear succeeded and
/// `tray-action-failed` with the scope when it did not (CCS-270).
fn clear_profile_from_tray(
    app_state: &AppState,
    scope: crate::services::profile::ProfileScope,
    emit: &mut dyn FnMut(&'static str, serde_json::Value),
) {
    match app_state.db.set_current_profile_id(scope.as_str(), None) {
        // 通知主窗口刷新（profileId=null 表示该分组已清除当前项目）
        Ok(()) => emit(
            "profile-applied",
            serde_json::json!({ "profileId": null, "scope": scope.as_str() }),
        ),
        Err(e) => {
            log::error!("清除当前项目失败: {e}");
            emit(
                EVENT_TRAY_ACTION_FAILED,
                serde_json::json!({ "scope": scope.as_str(), "message": e.to_string() }),
            );
        }
    }
}

/// What a tray project apply reports besides the usual apply events
/// (CCS-270): `tray-action-failed` with the scope when it failed, or the
/// warnings of an apply that only partly succeeded.
fn profile_apply_report(
    profile_id: &str,
    scope: crate::services::profile::ProfileScope,
    result: &Result<(Vec<String>, bool), AppError>,
) -> Option<(&'static str, serde_json::Value)> {
    match result {
        Err(e) => Some((
            EVENT_TRAY_ACTION_FAILED,
            serde_json::json!({ "scope": scope.as_str(), "message": e.to_string() }),
        )),
        Ok((warnings, _)) if !warnings.is_empty() => Some((
            EVENT_TRAY_PROFILE_WARNINGS,
            serde_json::json!({
                "profileId": profile_id,
                "scope": scope.as_str(),
                "warnings": warnings,
            }),
        )),
        Ok(_) => None,
    }
}

/// 处理供应商托盘事件
pub fn handle_provider_tray_event(app: &tauri::AppHandle, event_id: &str) -> bool {
    for section in TRAY_SECTIONS.iter() {
        if let Some(suffix) = event_id.strip_prefix(section.prefix) {
            // 处理 Auto 点击
            if suffix == AUTO_SUFFIX {
                log::info!("切换到{} Auto模式", section.log_name);
                let app_handle = app.clone();
                let app_type = section.app_type.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let result = handle_auto_click(&app_handle, &app_type);
                    finish_tray_action(&app_handle, &app_type, section.log_name, result);
                });
                return true;
            }

            // 处理供应商点击
            log::info!("切换到{}供应商: {suffix}", section.log_name);
            let app_handle = app.clone();
            let provider_id = suffix.to_string();
            let app_type = section.app_type.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let result = handle_provider_click(&app_handle, &app_type, &provider_id);
                finish_tray_action(&app_handle, &app_type, section.log_name, result);
            });
            return true;
        }
    }
    false
}

/// Event emitted when a tray switch/Auto click or project click fails
/// (CCS-164, CCS-270).
pub const EVENT_TRAY_ACTION_FAILED: &str = "tray-action-failed";

/// Event emitted when a project applied from the tray returned warnings
/// (CCS-270).
pub const EVENT_TRAY_PROFILE_WARNINGS: &str = "tray-profile-warnings";

fn emit_tray_event(app: &tauri::AppHandle, event: &str, payload: serde_json::Value) {
    if let Err(e) = app.emit(event, payload) {
        log::error!("发射 {event} 事件失败: {e}");
    }
}

/// Runs after every tray switch/Auto click, whatever the outcome: resync the
/// menu (a failed click must not leave the clicked item checked) and report a
/// failure to the frontend.
fn finish_tray_action(
    app: &tauri::AppHandle,
    app_type: &AppType,
    log_name: &str,
    result: Result<(), AppError>,
) {
    refresh_tray_menu(app);
    if let Err(e) = result {
        log::error!("托盘操作失败（{log_name}）: {e}");
        let payload = serde_json::json!({
            "appType": app_type.as_str(),
            "message": e.to_string(),
        });
        emit_tray_event(app, EVENT_TRAY_ACTION_FAILED, payload);
    }
}

/// 处理 Auto 点击：启用 proxy 和 auto_failover
fn handle_auto_click(app: &tauri::AppHandle, app_type: &AppType) -> Result<(), AppError> {
    let Some(app_state) = app.try_state::<AppState>() else {
        return Ok(());
    };
    let p1_provider_id = enable_auto_mode(app_state.inner(), app_type)?;

    // 发射事件到前端
    let event_data = serde_json::json!({
        "appType": app_type.as_str(),
        "proxyEnabled": true,
        "autoFailoverEnabled": true,
        "providerId": p1_provider_id
    });
    if let Err(e) = app.emit("proxy-flags-changed", event_data.clone()) {
        log::error!("发射 proxy-flags-changed 事件失败: {e}");
    }
    // 发射 provider-switched 事件（保持向后兼容，Auto 切换也算一种切换）
    if let Err(e) = app.emit("provider-switched", event_data) {
        log::error!("发射 provider-switched 事件失败: {e}");
    }
    Ok(())
}

/// Start the proxy, take the app over, set the Auto flags and switch to queue
/// P1. Any failure after the first change undoes what this call changed
/// (takeover, flags, a proxy it started). Returns the P1 provider id.
pub(crate) fn enable_auto_mode(
    app_state: &AppState,
    app_type: &AppType,
) -> Result<String, AppError> {
    let app_type_str = app_type.as_str();
    let proxy_service = &app_state.proxy_service;
    let before = AutoModeBefore::read(app_state, app_type);
    let was_running = before.was_running;
    let rollback = |reason: &str| rollback_auto_mode(app_state, app_type, &before, reason);

    // 1) 确保代理服务运行（会自动设置 proxy_enabled = true）
    if !was_running {
        log::info!("[Tray] Auto 模式：启动代理服务");
        if let Err(e) = futures::executor::block_on(proxy_service.start()) {
            rollback(&e);
            return Err(AppError::Message(format!("启动代理服务失败: {e}")));
        }
    }

    // 2) 执行 Live 配置接管（确保该 app 被代理接管）
    log::info!("[Tray] Auto 模式：对 {app_type_str} 执行接管");
    if let Err(e) =
        futures::executor::block_on(proxy_service.set_takeover_for_app(app_type_str, true))
    {
        rollback(&e);
        return Err(AppError::Message(format!("执行接管失败: {e}")));
    }

    // 3) 切到队列 P1，成功后才开启 auto_failover（FailoverService 自己回滚
    //    自动加入的队列项）；失败时再撤销上面的启动与接管。
    futures::executor::block_on(crate::services::failover::FailoverService::enable(
        &app_state.db,
        proxy_service,
        app_type_str,
    ))
    .map_err(|e| {
        rollback(&e);
        AppError::Message(format!("Auto 模式开启失败: {e}"))
    })
}

/// What [`enable_auto_mode`] may change, as it was before the call.
#[derive(Clone, Copy)]
struct AutoModeBefore {
    /// (proxy_enabled, auto_failover_enabled) of the app.
    flags: (bool, bool),
    was_running: bool,
    was_taken_over: bool,
}

impl AutoModeBefore {
    /// The rollback acts on `was_taken_over`, so it is read under the switch
    /// lock, not from the tray's lock-free hint, and never in the middle of a
    /// running switch or takeover toggle. The lock is released at once: the
    /// takeover below takes it again (CCS-253 follow-up).
    fn read(app_state: &AppState, app_type: &AppType) -> Self {
        let was_taken_over =
            crate::services::provider::LiveConfigLock::acquire(app_state, app_type)
                .ownership(app_state)
                .taken_over();
        AutoModeBefore {
            flags: app_state.db.get_proxy_flags_sync(app_type.as_str()),
            was_running: futures::executor::block_on(app_state.proxy_service.is_running()),
            was_taken_over,
        }
    }
}

/// Undo what a failed [`enable_auto_mode`] changed. The server it started is
/// stopped only if nothing uses it now: a takeover enabled from the UI in the
/// meantime keeps its server (CCS-223 follow-up).
fn rollback_auto_mode(
    app_state: &AppState,
    app_type: &AppType,
    before: &AutoModeBefore,
    reason: &str,
) {
    let app_type_str = app_type.as_str();
    let proxy_service = &app_state.proxy_service;
    log::warn!("[Tray] Auto 模式启用失败，回滚: {reason}");
    if !before.was_taken_over {
        if let Err(e) =
            futures::executor::block_on(proxy_service.set_takeover_for_app(app_type_str, false))
        {
            log::error!("[Tray] 回滚接管失败: {e}");
        }
    }
    let (proxy_enabled, auto_failover_enabled) = before.flags;
    if let Err(e) =
        app_state
            .db
            .set_proxy_flags_sync(app_type_str, proxy_enabled, auto_failover_enabled)
    {
        log::error!("[Tray] 回滚代理标志失败: {e}");
    }
    if !before.was_running {
        if let Err(e) =
            futures::executor::block_on(proxy_service.stop_unless_used_besides(app_type_str))
        {
            log::error!("[Tray] 回滚停止代理服务失败: {e}");
        }
    }
}

/// 处理供应商点击：关闭 auto_failover + 切换供应商
fn handle_provider_click(
    app: &tauri::AppHandle,
    app_type: &AppType,
    provider_id: &str,
) -> Result<(), AppError> {
    let Some(app_state) = app.try_state::<AppState>() else {
        return Ok(());
    };
    let proxy_enabled = switch_provider_from_tray(app_state.inner(), app_type, provider_id)?;

    // 发射事件到前端
    let event_data = serde_json::json!({
        "appType": app_type.as_str(),
        "proxyEnabled": proxy_enabled,
        "autoFailoverEnabled": false,
        "providerId": provider_id
    });
    if let Err(e) = app.emit("proxy-flags-changed", event_data.clone()) {
        log::error!("发射 proxy-flags-changed 事件失败: {e}");
    }
    // 发射 provider-switched 事件（保持向后兼容）
    if let Err(e) = app.emit("provider-switched", event_data) {
        log::error!("发射 provider-switched 事件失败: {e}");
    }
    Ok(())
}

/// Turn Auto off and switch to `provider_id`. If the switch fails the previous
/// flags are restored, so a failed click never silently disables Auto.
/// Returns the (unchanged) proxy-enabled flag.
pub(crate) fn switch_provider_from_tray(
    app_state: &AppState,
    app_type: &AppType,
    provider_id: &str,
) -> Result<bool, AppError> {
    let app_type_str = app_type.as_str();

    // 获取当前 proxy 状态，保持 enabled 不变，只关闭 auto_failover
    let (proxy_enabled, auto_failover) = app_state.db.get_proxy_flags_sync(app_type_str);
    app_state
        .db
        .set_proxy_flags_sync(app_type_str, proxy_enabled, false)?;

    // 切换供应商。需要本地路由的供应商也不在这里自动启动代理，
    // 由用户在页面/设置中手动开启。
    if let Err(e) =
        crate::services::ProviderService::switch(app_state, app_type.clone(), provider_id)
    {
        if let Err(restore_err) =
            app_state
                .db
                .set_proxy_flags_sync(app_type_str, proxy_enabled, auto_failover)
        {
            log::error!("[Tray] 恢复代理标志失败: {restore_err}");
        }
        return Err(e);
    }
    Ok(proxy_enabled)
}

/// 创建动态托盘菜单
pub fn create_tray_menu(
    app: &tauri::AppHandle,
    app_state: &AppState,
) -> Result<Menu<tauri::Wry>, AppError> {
    let app_settings = crate::settings::get_settings();
    // 用户未显式设置语言（首次安装）时，按系统区域回退而非硬编码简体，
    // 否则繁中系统的托盘会固定显示简体直到用户手动切换一次。
    let language = crate::settings::resolve_locale();
    let tray_texts = TrayTexts::from_language(&language);

    // Get visible apps setting, default to all visible
    let visible_apps = app_settings.visible_apps.unwrap_or_default();

    let mut menu_builder = MenuBuilder::new(app);
    let mut section_handles: std::collections::HashMap<AppType, Submenu<tauri::Wry>> =
        std::collections::HashMap::new();

    // 顶部：打开主界面 / 打开官方网站
    let show_main_item =
        MenuItem::with_id(app, "show_main", tray_texts.show_main, true, None::<&str>)
            .map_err(|e| AppError::Message(format!("创建打开主界面菜单失败: {e}")))?;
    let open_website_item = MenuItem::with_id(
        app,
        "open_website",
        tray_texts.open_website,
        true,
        None::<&str>,
    )
    .map_err(|e| AppError::Message(format!("创建打开官方网站菜单失败: {e}")))?;
    menu_builder = menu_builder
        .item(&show_main_item)
        .item(&open_website_item)
        .separator();

    // 每个应用类型折叠为子菜单，避免供应商过多时菜单过长
    for section in TRAY_SECTIONS.iter() {
        if !visible_apps.is_visible(&section.app_type) {
            continue;
        }

        let app_type_str = section.app_type.as_str();
        let providers = app_state.db.get_all_providers(app_type_str)?;

        let current_id =
            crate::settings::get_effective_current_provider(&app_state.db, &section.app_type)?
                .unwrap_or_default();

        if providers.is_empty() {
            // 空供应商：显示禁用的菜单项
            let label = format!("{} {}", section.header_label, tray_texts.no_providers_label);
            let empty_item = MenuItem::with_id(app, section.empty_id, &label, false, None::<&str>)
                .map_err(|e| {
                    AppError::Message(format!("创建{}空提示失败: {e}", section.log_name))
                })?;
            menu_builder = menu_builder.item(&empty_item);
        } else {
            let current_provider = providers.get(&current_id);
            let submenu_label = match current_provider {
                Some(p) => {
                    let suffix = format_usage_suffix(app_state, &section.app_type, p, &current_id)
                        .unwrap_or_default();
                    format!(
                        "{} · {}{}",
                        section.header_label,
                        menu_label(&p.name),
                        suffix
                    )
                }
                None => section.header_label.to_string(),
            };
            let submenu_id = format!("submenu_{}", app_type_str);

            // Same check switch() uses: official providers are refused while the
            // app is taken over, even if the proxy server is stopped (CCS-164).
            let is_app_taken_over =
                crate::services::provider::is_app_taken_over(app_state, &section.app_type);

            let mut submenu_builder = SubmenuBuilder::with_id(app, &submenu_id, &submenu_label);

            for (id, provider) in sort_providers(&providers) {
                let is_current = current_id == *id;
                let is_official_blocked =
                    crate::services::provider::official_provider_blocked_under_takeover(
                        &section.app_type,
                        provider,
                        is_app_taken_over,
                    );
                let label = if is_official_blocked {
                    format!("{} \u{26D4}", menu_label(&provider.name)) // ⛔ emoji
                } else {
                    menu_label(&provider.name)
                };
                let item = CheckMenuItem::with_id(
                    app,
                    format!("{}{}", section.prefix, id),
                    &label,
                    !is_official_blocked, // disabled when blocked
                    is_current,
                    None::<&str>,
                )
                .map_err(|e| {
                    AppError::Message(format!("创建{}菜单项失败: {e}", section.log_name))
                })?;
                submenu_builder = submenu_builder.item(&item);
            }

            let submenu = submenu_builder.build().map_err(|e| {
                AppError::Message(format!("构建{}子菜单失败: {e}", section.log_name))
            })?;
            section_handles.insert(section.app_type.clone(), submenu.clone());
            menu_builder = menu_builder.item(&submenu);
        }

        menu_builder = menu_builder.separator();
    }

    // 项目 Profile 子菜单：项目列表全应用共享，按分组嵌套子菜单各自勾选/应用
    // （组内应用可见且存在项目时才显示该组）
    {
        use crate::services::profile::ProfileScope;

        let any_scope_visible = ProfileScope::ALL.iter().any(|scope| {
            scope
                .apps()
                .iter()
                .any(|app_type| visible_apps.is_visible(app_type))
        });
        let profiles = if any_scope_visible {
            app_state.db.get_all_profiles()?
        } else {
            Vec::new()
        };

        let mut scope_submenus = Vec::new();
        for scope in ProfileScope::ALL {
            if profiles.is_empty()
                || !scope
                    .apps()
                    .iter()
                    .any(|app_type| visible_apps.is_visible(app_type))
            {
                continue;
            }
            let current_profile_id = app_state
                .db
                .get_current_profile_id(scope.as_str())?
                .unwrap_or_default();
            // 分组标签用产品名，不进 i18n
            let scope_label = match scope {
                ProfileScope::Claude => "Claude Code",
                ProfileScope::ClaudeDesktop => "Claude Desktop",
                ProfileScope::Codex => "Codex",
            };
            let mut scope_builder = SubmenuBuilder::with_id(
                app,
                format!("submenu_profiles_{}", scope.as_str()),
                scope_label,
            );
            for profile in &profiles {
                let item = CheckMenuItem::with_id(
                    app,
                    format!("profile_{}_{}", scope.as_str(), profile.id),
                    menu_label(&profile.name),
                    true,
                    current_profile_id == profile.id,
                    None::<&str>,
                )
                .map_err(|e| AppError::Message(format!("创建项目菜单项失败: {e}")))?;
                scope_builder = scope_builder.item(&item);
            }
            let none_item = CheckMenuItem::with_id(
                app,
                format!("profile_none_{}", scope.as_str()),
                tray_texts.no_project_label,
                true,
                current_profile_id.is_empty(),
                None::<&str>,
            )
            .map_err(|e| AppError::Message(format!("创建不使用项目菜单项失败: {e}")))?;
            let scope_submenu = scope_builder
                .separator()
                .item(&none_item)
                .build()
                .map_err(|e| AppError::Message(format!("构建项目分组子菜单失败: {e}")))?;
            scope_submenus.push(scope_submenu);
        }

        if !scope_submenus.is_empty() {
            let mut profiles_builder =
                SubmenuBuilder::with_id(app, "submenu_profiles", tray_texts.projects_label);
            for scope_submenu in &scope_submenus {
                profiles_builder = profiles_builder.item(scope_submenu);
            }
            let profiles_submenu = profiles_builder
                .build()
                .map_err(|e| AppError::Message(format!("构建项目子菜单失败: {e}")))?;
            menu_builder = menu_builder.item(&profiles_submenu).separator();
        }
    }

    let lightweight_item = CheckMenuItem::with_id(
        app,
        "lightweight_mode",
        tray_texts.lightweight_mode,
        true,
        crate::lightweight::is_lightweight_mode(),
        None::<&str>,
    )
    .map_err(|e| AppError::Message(format!("创建轻量模式菜单失败: {e}")))?;

    menu_builder = menu_builder.item(&lightweight_item).separator();

    // 退出菜单（分隔符已在上面的 section 循环中添加）
    let quit_item = MenuItem::with_id(app, "quit", tray_texts.quit, true, None::<&str>)
        .map_err(|e| AppError::Message(format!("创建退出菜单失败: {e}")))?;

    menu_builder = menu_builder.item(&quit_item);

    let menu = menu_builder
        .build()
        .map_err(|e| AppError::Message(format!("构建菜单失败: {e}")))?;

    *TRAY_SECTION_SUBMENUS
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = section_handles;

    Ok(menu)
}

/// The section submenu handles in `TRAY_SECTIONS` order, cloned so the lock is
/// released before they are used. Off the main thread, `Submenu::set_text`
/// waits for a task on the main thread, and a menu rebuild there
/// (`create_tray_menu`) takes this lock: holding it across `set_text` can
/// freeze the app (CCS-262).
fn section_submenus<T: Clone>(
    submenus: &std::sync::Mutex<std::collections::HashMap<AppType, T>>,
) -> Vec<(&'static TrayAppSection, T)> {
    let submenus = submenus.lock().unwrap_or_else(|p| p.into_inner());
    TRAY_SECTIONS
        .iter()
        .filter_map(|section| Some((section, submenus.get(&section.app_type)?.clone())))
        .collect()
}

/// 就地更新各 app 分区子菜单的标题（usage 后缀变化时走这条），
/// 避免 `set_menu` 导致用户打开中的菜单被关闭。
/// 句柄由上一次 `create_tray_menu` 填充；为空（从未构建过菜单）时无事发生。
fn update_tray_usage_labels(app: &tauri::AppHandle) {
    let Some(app_state) = app.try_state::<AppState>() else {
        return;
    };
    for (section, submenu) in section_submenus(&TRAY_SECTION_SUBMENUS) {
        let Ok(providers) = app_state.db.get_all_providers(section.app_type.as_str()) else {
            continue;
        };
        let Ok(Some(current_id)) =
            crate::settings::get_effective_current_provider(&app_state.db, &section.app_type)
        else {
            continue;
        };
        let Some(provider) = providers.get(&current_id) else {
            continue;
        };
        let suffix = format_usage_suffix(&app_state, &section.app_type, provider, &current_id)
            .unwrap_or_default();
        let new_label = format!(
            "{} · {}{}",
            section.header_label,
            menu_label(&provider.name),
            suffix
        );
        if let Err(e) = submenu.set_text(&new_label) {
            log::debug!("[Tray] 更新{}子菜单标题失败: {e}", section.log_name);
        }
    }
}

/// Rebuild the tray menu from the current state. The one place that calls
/// `create_tray_menu` + `set_menu` after startup. Returns whether the menu was
/// replaced.
pub fn refresh_tray_menu(app: &tauri::AppHandle) -> bool {
    use crate::store::AppState;

    let Some(state) = app.try_state::<AppState>() else {
        return false;
    };
    let new_menu = match create_tray_menu(app, state.inner()) {
        Ok(menu) => menu,
        Err(e) => {
            log::error!("创建托盘菜单失败: {e}");
            return false;
        }
    };
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return false;
    };
    match tray.set_menu(Some(new_menu)) {
        Ok(()) => true,
        Err(e) => {
            log::error!("刷新托盘菜单失败: {e}");
            false
        }
    }
}

#[cfg(target_os = "macos")]
pub fn apply_tray_policy(app: &tauri::AppHandle, dock_visible: bool) {
    use tauri::ActivationPolicy;

    let desired_policy = if dock_visible {
        ActivationPolicy::Regular
    } else {
        ActivationPolicy::Accessory
    };

    if let Err(err) = app.set_dock_visibility(dock_visible) {
        log::warn!("设置 Dock 显示状态失败: {err}");
    }

    if let Err(err) = app.set_activation_policy(desired_policy) {
        log::warn!("设置激活策略失败: {err}");
    }
}

/// 处理托盘菜单事件
pub fn handle_tray_menu_event(app: &tauri::AppHandle, event_id: &str) {
    log::info!("处理托盘菜单事件: {event_id}");

    match event_id {
        "show_main" => {
            if let Some(window) = app.get_webview_window("main") {
                #[cfg(target_os = "windows")]
                {
                    let _ = window.set_skip_taskbar(false);
                }
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
                #[cfg(target_os = "linux")]
                {
                    crate::linux_fix::nudge_main_window(window.clone());
                }
                #[cfg(target_os = "macos")]
                {
                    apply_tray_policy(app, true);
                }
            } else if crate::lightweight::is_lightweight_mode() {
                if let Err(e) = crate::lightweight::exit_lightweight_mode(app) {
                    log::error!("退出轻量模式重建窗口失败: {e}");
                }
            }
        }
        "open_website" => {
            if let Err(e) = app.opener().open_url("https://ccswitch.io", None::<String>) {
                log::error!("打开官方网站失败: {e}");
            }
        }
        "lightweight_mode" => {
            if crate::lightweight::is_lightweight_mode() {
                if let Err(e) = crate::lightweight::exit_lightweight_mode(app) {
                    log::error!("退出轻量模式失败: {e}");
                }
            } else if let Err(e) = crate::lightweight::enter_lightweight_mode(app) {
                log::error!("进入轻量模式失败: {e}");
            }
        }
        "quit" => {
            log::info!("退出应用");
            app.exit(0);
        }
        _ => {
            if handle_profile_tray_event(app, event_id) {
                return;
            }
            if handle_provider_tray_event(app, event_id) {
                return;
            }
            log::warn!("未处理的菜单事件: {event_id}");
        }
    }
}

static LAST_TRAY_USAGE_REFRESH: std::sync::Mutex<Option<std::time::Instant>> =
    std::sync::Mutex::new(None);
const MIN_TRAY_USAGE_REFRESH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);

/// 合并多次快速触发的"usage 标题软更新"：批量刷新期间多个 usage 命令
/// 同时成功时，只会产生一次就地 `set_text` 批量调用。走软更新而不是
/// `refresh_tray_menu` 整建，避免用户打开中的菜单被 macOS 系统关闭。
static TRAY_REBUILD_SCHEDULED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn schedule_tray_refresh(app: &tauri::AppHandle) {
    use std::sync::atomic::Ordering;
    if TRAY_REBUILD_SCHEDULED.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // 50ms 合窗：让同一轮 React Query / 托盘批量刷新触发的多个写入
        // 共享一次标题更新。
        std::thread::sleep(std::time::Duration::from_millis(50));
        TRAY_REBUILD_SCHEDULED.store(false, Ordering::Release);
        update_tray_usage_labels(&app);
    });
}

/// 并行刷新每个可见 app "当前 provider" 的用量；成功 / 失败结果都通过各
/// command 的 write-through 逻辑写入 `UsageCache`，单次重建菜单由
/// `schedule_tray_refresh` 做合并。内部 10 秒节流防止鼠标悬停反复进出时
/// 雪崩请求；互斥锁被毒化时以上次状态为准继续推进，不会永久阻塞。
///
/// 刷新面与 `format_usage_suffix` 的展示面严格对齐 —— 每次悬停最多发
/// `TRAY_SECTIONS.len()` 次外部请求；只有显式启用的用量查询（含官方订阅、
/// coding_plan / balance / Copilot / 自定义脚本）才会发请求。
pub(crate) async fn refresh_all_usage_in_tray(app: &tauri::AppHandle) {
    use crate::commands::CopilotAuthState;
    use futures::future::join_all;

    {
        let mut guard = LAST_TRAY_USAGE_REFRESH
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = std::time::Instant::now();
        if let Some(last) = *guard {
            if now.duration_since(last) < MIN_TRAY_USAGE_REFRESH_INTERVAL {
                return;
            }
        }
        *guard = Some(now);
    }

    let Some(app_state) = app.try_state::<AppState>() else {
        return;
    };

    // 与 `create_tray_menu` 保持一致：用户隐藏的 app 不参与外部 API 查询，
    // 避免在未使用的 app 上浪费请求、撞 rate limit 或反复触发鉴权失败日志。
    let visible_apps = crate::settings::get_settings()
        .visible_apps
        .unwrap_or_default();

    let mut script_futures = Vec::new();

    for section in TRAY_SECTIONS.iter() {
        if !visible_apps.is_visible(&section.app_type) {
            continue;
        }

        let app_type_str = section.app_type.as_str();
        let log_name = section.log_name;

        // 解析 effective current provider；未设置 / 出错都静默跳过，
        // 与 create_tray_menu 的行为保持一致。
        let current_id =
            match crate::settings::get_effective_current_provider(&app_state.db, &section.app_type)
            {
                Ok(Some(id)) => id,
                Ok(None) => continue,
                Err(e) => {
                    log::warn!("[Tray] 读取{log_name}当前供应商失败: {e}");
                    continue;
                }
            };
        // 只需当前 provider —— by-id 查询避免把整个 app 的 provider 列表加载
        // 进内存（每次悬停 × 3 sections 的热路径）。
        let current = match app_state.db.get_provider_by_id(&current_id, app_type_str) {
            Ok(Some(p)) => p,
            Ok(None) => continue,
            Err(e) => {
                log::warn!("[Tray] 读取{log_name}当前供应商失败: {e}");
                continue;
            }
        };

        // 与 format_usage_suffix 同一优先级：只有显式启用的用量查询才发请求。
        let is_official_provider = current.category.as_deref() == Some("official");
        if current.has_usage_script_enabled()
            && (!is_official_provider || provider_uses_official_subscription(&current))
        {
            let app_clone = app.clone();
            let state = app.state::<AppState>();
            let copilot_state = app.state::<CopilotAuthState>();
            let provider_id = current_id.clone();
            let app_str = app_type_str.to_string();
            script_futures.push(async move {
                if let Err(e) = crate::commands::queryProviderUsage(
                    app_clone,
                    state,
                    copilot_state,
                    provider_id.clone(),
                    app_str,
                )
                .await
                {
                    log::debug!("[Tray] 刷新{log_name}供应商 {provider_id} 用量失败: {e}");
                }
            });
        }
    }

    join_all(script_futures).await;
}

#[cfg(test)]
mod tests {
    use super::{
        format_script_summary, format_subscription_summary, menu_label, TRAY_ID, TRAY_SECTIONS,
    };

    /// CCS-262: the label update runs `set_text` off the main thread, which
    /// waits for the main thread, while a menu rebuild on the main thread
    /// stores new handles under the same lock. The handles are copied out of
    /// the lock first, so the rebuild and the label update both complete.
    #[test]
    fn label_update_holds_no_lock_while_waiting_for_the_main_thread() {
        use crate::app_config::AppType;
        use std::collections::HashMap;
        use std::sync::{mpsc, Arc, Mutex};
        use std::time::Duration;

        let submenus = Arc::new(Mutex::new(HashMap::from([
            (AppType::Claude, "claude"),
            (AppType::Codex, "codex"),
        ])));
        // The "main thread" runs posted tasks, like Tauri's run_on_main_thread.
        let (main_tx, main_rx) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
        let main = std::thread::spawn(move || {
            while let Ok(task) = main_rx.recv() {
                task();
            }
        });

        let updater = {
            let submenus = Arc::clone(&submenus);
            let main_tx = main_tx.clone();
            std::thread::spawn(move || {
                let mut updated = Vec::new();
                for (section, handle) in super::section_submenus(&submenus) {
                    // A menu rebuild reaches the main thread first ...
                    let rebuild_submenus = Arc::clone(&submenus);
                    main_tx
                        .send(Box::new(move || {
                            *rebuild_submenus.lock().unwrap() = HashMap::new();
                        }))
                        .unwrap();
                    // ... then `set_text` posts its task and blocks on the reply.
                    let (done_tx, done_rx) = mpsc::channel();
                    main_tx
                        .send(Box::new(move || done_tx.send(()).unwrap()))
                        .unwrap();
                    done_rx
                        .recv_timeout(Duration::from_secs(5))
                        .expect("the main thread must not block on the submenu lock");
                    updated.push((section.app_type.clone(), handle));
                }
                updated
            })
        };

        let updated = updater.join().unwrap();
        assert_eq!(
            updated,
            vec![(AppType::Claude, "claude"), (AppType::Codex, "codex")]
        );
        drop(main_tx);
        main.join().unwrap();
    }

    mod actions {
        use crate::app_config::AppType;
        use crate::provider::Provider;
        use crate::services::provider::{
            is_app_taken_over, official_provider_blocked_under_takeover,
        };
        use crate::store::AppState;
        use std::sync::Arc;

        fn state() -> AppState {
            AppState::new(Arc::new(
                crate::database::Database::memory().expect("memory db"),
            ))
        }

        fn provider(id: &str, category: Option<&str>) -> Provider {
            let mut p = Provider::with_id(
                id.to_string(),
                format!("Provider {id}"),
                serde_json::json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "k" } }),
                None,
            );
            p.category = category.map(str::to_string);
            p
        }

        /// CCS-164: a failed tray switch must not leave Auto failover off.
        #[test]
        #[serial_test::serial]
        fn failed_tray_switch_restores_the_auto_failover_flag() {
            let _home = crate::test_support::TestHome::new();
            let state = state();
            state
                .db
                .set_proxy_flags_sync("claude", true, true)
                .expect("set flags");

            let result =
                super::super::switch_provider_from_tray(&state, &AppType::Claude, "does-not-exist");

            assert!(result.is_err());
            assert_eq!(state.db.get_proxy_flags_sync("claude"), (true, true));
        }

        /// CCS-270: "no project" in the tray reports profile-applied only when
        /// the clear succeeded, and the tray failure otherwise.
        #[test]
        #[serial_test::serial]
        fn clearing_the_tray_project_reports_profile_applied_only_on_success() {
            use crate::services::profile::ProfileScope;
            let _home = crate::test_support::TestHome::new();
            let state = state();
            state
                .db
                .set_current_profile_id("claude", Some("p1"))
                .unwrap();
            state
                .db
                .set_current_profile_id("codex", Some("p1"))
                .unwrap();

            let mut events = Vec::new();
            super::super::clear_profile_from_tray(&state, ProfileScope::Claude, &mut |e, p| {
                events.push((e, p))
            });
            assert_eq!(
                events,
                vec![(
                    "profile-applied",
                    serde_json::json!({ "profileId": null, "scope": "claude" })
                )]
            );
            assert_eq!(state.db.get_current_profile_id("claude").unwrap(), None);

            state
                .db
                .conn
                .lock()
                .unwrap()
                .execute_batch(
                    "CREATE TRIGGER keep_settings BEFORE DELETE ON settings
                     BEGIN SELECT RAISE(ABORT, 'settings are read-only'); END;",
                )
                .unwrap();
            let mut events = Vec::new();
            super::super::clear_profile_from_tray(&state, ProfileScope::Codex, &mut |e, p| {
                events.push((e, p))
            });
            assert_eq!(events.len(), 1, "{events:?}");
            assert_eq!(events[0].0, super::super::EVENT_TRAY_ACTION_FAILED);
            assert_eq!(events[0].1["scope"], "codex");
            assert!(
                events[0].1["message"]
                    .as_str()
                    .unwrap()
                    .contains("settings are read-only"),
                "{events:?}"
            );
            assert_eq!(
                state.db.get_current_profile_id("codex").unwrap().as_deref(),
                Some("p1")
            );
        }

        /// CCS-270: a failed tray project apply reports tray-action-failed with
        /// the scope; one that returns warnings reports them for a toast.
        #[test]
        #[serial_test::serial]
        fn tray_project_apply_reports_failures_and_warnings() {
            use super::super::{
                profile_apply_report, EVENT_TRAY_ACTION_FAILED, EVENT_TRAY_PROFILE_WARNINGS,
            };
            use crate::services::profile::{ProfilePayload, ProfileScope, ProfileService};
            let _home = crate::test_support::TestHome::new();
            let state = state();

            let result = ProfileService::apply(&state, "missing", ProfileScope::Claude);
            let (event, payload) = profile_apply_report("missing", ProfileScope::Claude, &result)
                .expect("a failed apply is reported");
            assert_eq!(event, EVENT_TRAY_ACTION_FAILED);
            assert_eq!(payload["scope"], "claude");
            assert!(
                payload["message"].as_str().unwrap().contains("missing"),
                "{payload}"
            );

            let mut snapshot = ProfilePayload::default();
            snapshot.providers.codex = Some("gone".to_string());
            state
                .db
                .save_profile(&crate::database::Profile {
                    id: "p1".to_string(),
                    name: "Project".to_string(),
                    payload: serde_json::to_string(&snapshot).unwrap(),
                    sort_order: None,
                    created_at: None,
                    updated_at: None,
                })
                .unwrap();
            let result = ProfileService::apply(&state, "p1", ProfileScope::Codex);
            let warnings = result.as_ref().expect("the apply succeeds").0.clone();
            assert!(
                warnings.iter().any(|w| w.contains("'gone'")),
                "{warnings:?}"
            );
            assert_eq!(
                profile_apply_report("p1", ProfileScope::Codex, &result),
                Some((
                    EVENT_TRAY_PROFILE_WARNINGS,
                    serde_json::json!({
                        "profileId": "p1",
                        "scope": "codex",
                        "warnings": warnings,
                    })
                ))
            );
            assert_eq!(
                profile_apply_report("p1", ProfileScope::Codex, &Ok((Vec::new(), false))),
                None
            );
        }

        /// CCS-253 follow-up: Auto mode reads whether the app was taken over
        /// once a running takeover toggle is done, not halfway through it.
        #[test]
        #[serial_test::serial]
        fn auto_mode_reads_the_takeover_state_after_a_running_toggle() {
            let _home = crate::test_support::TestHome::new();
            let state = state();
            // A takeover toggle holds the lock and has written the backup ...
            let guard =
                futures::executor::block_on(state.proxy_service.lock_switch_for_app("claude"));
            futures::executor::block_on(state.db.save_live_backup("claude", "{}")).expect("backup");
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn({
                let state = state.clone();
                move || {
                    let at_lock = tx.clone();
                    crate::services::provider::live_lock_test_hook::on_this_thread(move || {
                        let _ = at_lock.send(None);
                    });
                    let before = super::super::AutoModeBefore::read(&state, &AppType::Claude);
                    let _ = tx.send(Some(before.was_taken_over));
                }
            });
            let timeout = std::time::Duration::from_secs(10);
            let read_early = rx.recv_timeout(timeout).expect("the read runs");

            // ... then fails and removes it again.
            futures::executor::block_on(state.db.delete_live_backup("claude"))
                .expect("delete backup");
            drop(guard);

            let was_taken_over = read_early
                .or_else(|| rx.recv_timeout(timeout).expect("the read ends"))
                .expect("one read");
            assert!(!was_taken_over, "read in the middle of the toggle");
        }

        /// CCS-223 follow-up: the Auto-mode rollback stops the server the
        /// failed call started only when nothing uses it; a takeover enabled
        /// from the UI meanwhile keeps its server.
        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        #[serial_test::serial]
        async fn auto_mode_rollback_keeps_a_server_another_takeover_uses() {
            let _home = crate::test_support::TestHome::new();
            crate::settings::reload_settings().expect("reload settings");
            let state = state();
            let mut proxy_config = state.db.get_proxy_config().await.unwrap();
            proxy_config.listen_port = 0;
            state.db.update_proxy_config(proxy_config).await.unwrap();
            let config = "model_provider = \"relay\"\nmodel = \"gpt-5.4\"\n\n[model_providers.relay]\nname = \"Relay\"\nbase_url = \"https://relay.example/v1\"\nwire_api = \"responses\"\n";
            let codex = Provider::with_id(
                "relay".to_string(),
                "Relay".to_string(),
                serde_json::json!({ "auth": { "OPENAI_API_KEY": "sk-relay" }, "config": config }),
                None,
            );
            state.db.save_provider("codex", &codex).unwrap();
            state.db.set_current_provider("codex", "relay").unwrap();
            crate::settings::set_current_provider(&AppType::Codex, Some("relay")).unwrap();
            crate::codex_config::write_codex_live_atomic(
                &serde_json::json!({ "OPENAI_API_KEY": "sk-relay" }),
                Some(config),
            )
            .unwrap();

            // Auto mode for Claude started the server; the UI took Codex over
            // before the Claude change failed.
            state.proxy_service.start().await.expect("start");
            state
                .proxy_service
                .set_takeover_for_app("codex", true)
                .await
                .expect("codex takeover");
            let before = super::super::AutoModeBefore {
                flags: (false, false),
                was_running: false,
                was_taken_over: false,
            };
            let rollback = |state: AppState| {
                tokio::task::spawn_blocking(move || {
                    super::super::rollback_auto_mode(&state, &AppType::Claude, &before, "test")
                })
            };
            rollback(state.clone()).await.unwrap();
            assert!(
                state.proxy_service.is_running().await,
                "codex keeps its server"
            );

            // Nothing else uses it: the rollback stops the server it started.
            state
                .proxy_service
                .set_takeover_for_app("codex", false)
                .await
                .expect("codex off");
            state.proxy_service.start().await.expect("start again");
            rollback(state.clone()).await.unwrap();
            assert!(!state.proxy_service.is_running().await);
        }

        /// CCS-164: the tray disables exactly the providers switch() refuses.
        #[tokio::test]
        #[serial_test::serial]
        async fn tray_blocking_and_switch_share_the_takeover_check() {
            let _home = crate::test_support::TestHome::new();
            let state = state();
            let official = provider("official", Some("official"));
            let third_party = provider("relay", Some("custom"));
            state.db.save_provider("claude", &official).unwrap();
            state.db.save_provider("claude", &third_party).unwrap();

            // Not taken over: nothing is blocked.
            assert!(!is_app_taken_over(&state, &AppType::Claude));
            assert!(!official_provider_blocked_under_takeover(
                &AppType::Claude,
                &official,
                false
            ));

            // A restore backup marks the app as taken over even with the proxy stopped.
            state
                .db
                .save_live_backup("claude", "{}")
                .await
                .expect("seed backup");
            let taken_over = is_app_taken_over(&state, &AppType::Claude);
            assert!(taken_over);
            assert!(official_provider_blocked_under_takeover(
                &AppType::Claude,
                &official,
                taken_over
            ));
            assert!(!official_provider_blocked_under_takeover(
                &AppType::Claude,
                &third_party,
                taken_over
            ));

            let err = crate::services::ProviderService::switch(&state, AppType::Claude, "official")
                .expect_err("switch refuses the blocked official provider");
            assert!(
                err.to_string().contains("official") || err.to_string().contains("官方"),
                "{err}"
            );
        }
    }
    use crate::app_config::AppType;
    use crate::provider::{UsageData, UsageResult};
    use crate::services::subscription::{
        CredentialStatus, QuotaTier, SubscriptionQuota, TIER_FIVE_HOUR, TIER_GEMINI_FLASH,
        TIER_GEMINI_FLASH_LITE, TIER_GEMINI_PRO, TIER_MONTHLY, TIER_SEVEN_DAY, TIER_SEVEN_DAY_OPUS,
        TIER_SEVEN_DAY_SONNET, TIER_THIRTY_DAY, TIER_WEEKLY_LIMIT,
    };

    #[test]
    fn tray_id_is_unique_to_app() {
        assert_eq!(TRAY_ID, "cc-switch");
        assert_ne!(TRAY_ID, "main");
    }

    #[test]
    fn locale_maps_traditional_chinese_variants_to_zh_tw() {
        use crate::settings::map_locale_to_language as map_locale_to_tray_language;
        for locale in [
            "zh-TW",
            "zh-HK",
            "zh-MO",
            "zh-Hant",
            "zh-Hant-TW",
            "zh-hant-hk",
        ] {
            assert_eq!(
                map_locale_to_tray_language(locale),
                "zh-TW",
                "expected {locale} -> zh-TW"
            );
        }
    }

    #[test]
    fn locale_maps_simplified_chinese_variants_to_zh() {
        use crate::settings::map_locale_to_language as map_locale_to_tray_language;
        for locale in ["zh", "zh-CN", "zh-SG", "zh-Hans", "zh-Hans-CN"] {
            assert_eq!(
                map_locale_to_tray_language(locale),
                "zh",
                "expected {locale} -> zh"
            );
        }
    }

    #[test]
    fn locale_maps_japanese_and_english() {
        use crate::settings::map_locale_to_language as map_locale_to_tray_language;
        assert_eq!(map_locale_to_tray_language("ja-JP"), "ja");
        assert_eq!(map_locale_to_tray_language("ja"), "ja");
        assert_eq!(map_locale_to_tray_language("en-US"), "en");
        assert_eq!(map_locale_to_tray_language("en"), "en");
    }

    #[test]
    fn locale_unknown_falls_back_to_zh() {
        use crate::settings::map_locale_to_language as map_locale_to_tray_language;
        // 与前端 getInitialLanguage 的默认值保持一致。
        for locale in ["de-DE", "fr", "ko-KR", ""] {
            assert_eq!(
                map_locale_to_tray_language(locale),
                "zh",
                "expected {locale} -> zh (default)"
            );
        }
    }

    #[test]
    fn tray_sections_include_grokbuild_provider_switching() {
        let section = TRAY_SECTIONS
            .iter()
            .find(|section| section.app_type == AppType::GrokBuild)
            .expect("Grok Build tray section should exist");

        assert_eq!(section.prefix, "grokbuild_");
        assert_eq!(section.empty_id, "grokbuild_empty");
        assert_eq!(section.header_label, "Grok Build");
    }

    fn make_quota(tool: &str, success: bool, tiers: Vec<QuotaTier>) -> SubscriptionQuota {
        SubscriptionQuota {
            tool: tool.to_string(),
            credential_status: CredentialStatus::Valid,
            credential_message: None,
            success,
            tiers,
            extra_usage: None,
            error: None,
            queried_at: Some(0),
            error_kind: None,
            http_status: None,
        }
    }

    fn tier(name: &str, utilization: f64) -> QuotaTier {
        QuotaTier {
            name: name.to_string(),
            utilization,
            resets_at: None,
            used_value_usd: None,
            max_value_usd: None,
        }
    }

    #[test]
    fn claude_summary_uses_h_and_w_labels() {
        let quota = make_quota(
            "claude",
            true,
            vec![tier("five_hour", 9.0), tier("seven_day", 27.0)],
        );
        let s = format_subscription_summary(&quota).expect("should format");
        assert!(s.contains("h9%"), "expected h9% in {s}");
        assert!(s.contains("w27%"), "expected w27% in {s}");
    }

    #[test]
    fn gemini_summary_uses_p_and_f_labels() {
        let quota = make_quota(
            "gemini",
            true,
            vec![tier("gemini_pro", 15.0), tier("gemini_flash", 42.0)],
        );
        let s = format_subscription_summary(&quota).expect("should format");
        assert!(s.contains("p15%"), "expected p15% in {s}");
        assert!(s.contains("f42%"), "expected f42% in {s}");
    }

    #[test]
    fn gemini_summary_includes_all_three_tiers() {
        let quota = make_quota(
            "gemini",
            true,
            vec![
                tier("gemini_pro", 5.0),
                tier("gemini_flash", 42.0),
                tier("gemini_flash_lite", 80.0),
            ],
        );
        let s = format_subscription_summary(&quota).expect("should format");
        assert!(s.contains("p5%"), "expected p5% in {s}");
        assert!(s.contains("f42%"), "expected f42% in {s}");
        assert!(s.contains("l80%"), "expected l80% in {s}");
    }

    #[test]
    fn gemini_summary_lite_only_still_renders() {
        // flash_lite 如果是 API 返回的唯一 tier，仍应显示（避免前端 footer 能看到、
        // 托盘空白的不对称）。
        let quota = make_quota("gemini", true, vec![tier("gemini_flash_lite", 80.0)]);
        let s = format_subscription_summary(&quota).expect("should format");
        assert!(s.contains("l80%"), "expected l80% in {s}");
    }

    #[test]
    fn codex_summary_thirty_day_only_still_renders() {
        // Codex 免费方案的唯一 tier 是 30 天窗口。前端 footer 已能显示（TIER_I18N_KEYS
        // 有 "30_day"），托盘也必须能显示——否则就是这条不变量要防的非对称：footer
        // 能看到、托盘却空白。30_day 归入 "m" 月分组。见 #3651。
        let quota = make_quota("codex", true, vec![tier(TIER_THIRTY_DAY, 85.0)]);
        let s = format_subscription_summary(&quota).expect("should format");
        assert!(s.contains("m85%"), "expected m85% in {s}");
    }

    #[test]
    fn gemini_summary_emoji_reflects_highest_tier_including_lite() {
        // lite 是利用率最高的那条 → emoji 必须是红色，不能被 pro/flash 掩盖。
        let quota = make_quota(
            "gemini",
            true,
            vec![
                tier("gemini_pro", 10.0),
                tier("gemini_flash", 20.0),
                tier("gemini_flash_lite", 95.0),
            ],
        );
        let s = format_subscription_summary(&quota).unwrap();
        assert!(
            s.starts_with("\u{1F534}"),
            "expected red emoji (lite worst) in {s}"
        );
    }

    #[test]
    fn worst_emoji_reflects_highest_utilization() {
        // 🔴 = \u{1F534}; 任一 tier ≥ 90% 时预期显示红色。
        let quota = make_quota(
            "claude",
            true,
            vec![tier("five_hour", 10.0), tier("seven_day", 95.0)],
        );
        let s = format_subscription_summary(&quota).unwrap();
        assert!(s.starts_with("\u{1F534}"), "expected red emoji in {s}");
    }

    #[test]
    fn subscription_summary_week_aliases_use_highest_utilization() {
        let quota = make_quota(
            "claude",
            true,
            vec![
                tier(TIER_FIVE_HOUR, 10.0),
                tier(TIER_SEVEN_DAY_OPUS, 20.0),
                tier(TIER_SEVEN_DAY_SONNET, 95.0),
            ],
        );
        let s = format_subscription_summary(&quota).unwrap();
        assert!(s.contains("w95%"), "expected w95% in {s}");
        assert!(s.starts_with("\u{1F534}"), "expected red emoji in {s}");
    }

    #[test]
    fn failure_quota_returns_none() {
        let quota = make_quota("claude", false, vec![tier("five_hour", 50.0)]);
        assert!(format_subscription_summary(&quota).is_none());
    }

    #[test]
    fn unknown_tiers_return_none() {
        let quota = make_quota("claude", true, vec![tier("one_hour", 80.0)]);
        assert!(format_subscription_summary(&quota).is_none());
    }

    #[test]
    fn gemini_without_any_known_tiers_returns_none() {
        // 完全没有 pro/flash/flash_lite 三种 tier 的退化响应 → None。
        let quota = make_quota("gemini", true, vec![tier("some_future_tier", 80.0)]);
        assert!(format_subscription_summary(&quota).is_none());
    }

    fn usage_data(plan_name: Option<&str>, utilization: f64) -> UsageData {
        UsageData {
            plan_name: plan_name.map(String::from),
            extra: None,
            is_valid: Some(true),
            invalid_message: None,
            total: Some(100.0),
            used: Some(utilization),
            remaining: Some(100.0 - utilization),
            unit: Some("%".to_string()),
        }
    }

    fn usage_result(success: bool, data: Vec<UsageData>) -> UsageResult {
        UsageResult {
            success,
            data: if data.is_empty() { None } else { Some(data) },
            error: None,
            error_kind: None,
            http_status: None,
        }
    }

    #[test]
    fn script_summary_token_plan_two_tiers() {
        let r = usage_result(
            true,
            vec![
                usage_data(Some(TIER_FIVE_HOUR), 12.0),
                usage_data(Some(TIER_WEEKLY_LIMIT), 80.0),
            ],
        );
        let s = format_script_summary(&r).expect("should format");
        assert!(s.contains("h12%"), "expected h12% in {s}");
        assert!(s.contains("w80%"), "expected w80% in {s}");
        assert!(s.starts_with("\u{1F7E0}"), "expected orange emoji in {s}");
    }

    #[test]
    fn script_summary_token_plan_worst_drives_emoji() {
        let r = usage_result(
            true,
            vec![
                usage_data(Some(TIER_FIVE_HOUR), 20.0),
                usage_data(Some(TIER_WEEKLY_LIMIT), 95.0),
            ],
        );
        let s = format_script_summary(&r).unwrap();
        assert!(s.starts_with("\u{1F534}"), "expected red emoji in {s}");
    }

    #[test]
    fn script_summary_token_plan_five_hour_only() {
        let r = usage_result(true, vec![usage_data(Some(TIER_FIVE_HOUR), 8.0)]);
        let s = format_script_summary(&r).expect("should format");
        assert!(s.contains("h8%"), "expected h8% in {s}");
        assert!(
            !s.contains("plan_name"),
            "plan_name should not leak into label: {s}"
        );
    }

    #[test]
    fn script_summary_token_plan_weekly_only() {
        let r = usage_result(true, vec![usage_data(Some(TIER_WEEKLY_LIMIT), 50.0)]);
        let s = format_script_summary(&r).expect("should format");
        assert!(s.contains("w50%"), "expected w50% in {s}");
    }

    #[test]
    fn script_summary_token_plan_volcengine_three_tiers_with_monthly() {
        // 火山方舟 Agent Plan 回 5h/周/月三档，托盘应包含 m（月）窗口，
        // 不再静默丢弃。
        let r = usage_result(
            true,
            vec![
                usage_data(Some(TIER_FIVE_HOUR), 25.0),
                usage_data(Some(TIER_WEEKLY_LIMIT), 30.0),
                usage_data(Some(TIER_MONTHLY), 42.0),
            ],
        );
        let s = format_script_summary(&r).expect("should format");
        assert!(s.contains("h25%"), "expected h25% in {s}");
        assert!(s.contains("w30%"), "expected w30% in {s}");
        assert!(s.contains("m42%"), "expected m42% in {s}");
    }

    #[test]
    fn script_summary_token_plan_monthly_only_renders_label_not_raw_name() {
        // 仅月窗口激活时不应回落到原始 "monthly" 机器名，而是走 m 标签。
        let r = usage_result(true, vec![usage_data(Some(TIER_MONTHLY), 60.0)]);
        let s = format_script_summary(&r).expect("should format");
        assert!(s.contains("m60%"), "expected m60% in {s}");
        assert!(
            !s.contains("monthly"),
            "raw tier name should not leak into label: {s}"
        );
    }

    #[test]
    fn script_summary_official_subscription_claude_uses_h_and_w_labels() {
        let r = usage_result(
            true,
            vec![
                usage_data(Some(TIER_FIVE_HOUR), 12.0),
                usage_data(Some(TIER_SEVEN_DAY), 80.0),
            ],
        );
        let s = format_script_summary(&r).expect("should format");
        assert!(s.contains("h12%"), "expected h12% in {s}");
        assert!(s.contains("w80%"), "expected w80% in {s}");
        assert!(
            !s.contains(TIER_SEVEN_DAY),
            "tier machine name should not leak into label: {s}"
        );
    }

    #[test]
    fn script_summary_week_aliases_use_highest_utilization() {
        let r = usage_result(
            true,
            vec![
                usage_data(Some(TIER_FIVE_HOUR), 10.0),
                usage_data(Some(TIER_SEVEN_DAY_OPUS), 20.0),
                usage_data(Some(TIER_SEVEN_DAY_SONNET), 95.0),
            ],
        );
        let s = format_script_summary(&r).unwrap();
        assert!(s.contains("w95%"), "expected w95% in {s}");
        assert!(s.starts_with("\u{1F534}"), "expected red emoji in {s}");
    }

    #[test]
    fn script_summary_official_subscription_gemini_uses_short_labels() {
        let r = usage_result(
            true,
            vec![
                usage_data(Some(TIER_GEMINI_PRO), 15.0),
                usage_data(Some(TIER_GEMINI_FLASH), 42.0),
                usage_data(Some(TIER_GEMINI_FLASH_LITE), 80.0),
            ],
        );
        let s = format_script_summary(&r).expect("should format");
        assert!(s.contains("p15%"), "expected p15% in {s}");
        assert!(s.contains("f42%"), "expected f42% in {s}");
        assert!(s.contains("l80%"), "expected l80% in {s}");
        assert!(
            !s.contains("gemini_"),
            "Gemini tier machine names should not leak into label: {s}"
        );
    }

    #[test]
    fn script_summary_single_bucket_fallback_with_plan_name() {
        let r = usage_result(true, vec![usage_data(Some("Copilot Pro"), 40.0)]);
        let s = format_script_summary(&r).expect("should format");
        assert!(s.contains("Copilot Pro"), "expected plan name in {s}");
        assert!(s.contains("40%"), "expected 40% in {s}");
        assert!(
            !s.contains("h40%"),
            "must not relabel non-token-plan data as h: {s}"
        );
    }

    /// CCS-269: a single `&` is a mnemonic marker in muda menus, so names
    /// placed in tray labels show it doubled.
    #[test]
    fn menu_label_keeps_ampersands_visible() {
        assert_eq!(menu_label("R&D"), "R&&D");
        assert_eq!(menu_label("AT&T && Co"), "AT&&T &&&& Co");
        assert_eq!(menu_label("Plain"), "Plain");

        let r = usage_result(true, vec![usage_data(Some("Pro & Team"), 40.0)]);
        let s = format_script_summary(&r).expect("should format");
        assert!(
            s.contains("Pro && Team 40%"),
            "expected an escaped plan in {s}"
        );
    }

    #[test]
    fn script_summary_single_bucket_fallback_without_plan_name() {
        let r = usage_result(true, vec![usage_data(None, 15.0)]);
        let s = format_script_summary(&r).expect("should format");
        assert_eq!(s, "\u{1F7E2} 15%", "expected emoji + pct only, got {s}");
    }

    #[test]
    fn script_summary_failure_returns_none() {
        let r = usage_result(false, vec![usage_data(Some(TIER_FIVE_HOUR), 12.0)]);
        assert!(format_script_summary(&r).is_none());
    }

    #[test]
    fn script_summary_empty_data_returns_none() {
        let r = usage_result(true, vec![]);
        assert!(format_script_summary(&r).is_none());
    }
}
