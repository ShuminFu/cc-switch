//! `AppLiveAdapter`：每个支持代理接管的应用一份 live 配置适配器（REF-10）。
//!
//! 原先"按应用分派 read/write/detect"的 `match app_type` 散落在 proxy 服务各处，
//! 每处都要重复 `_ => Err("该应用不支持代理功能")`。现在统一由 [`live_adapter`]
//! 注册表分派；新增一个支持接管的应用只需实现本 trait 并在注册表加一行。
//! 注册表与 `AppType::capabilities().proxy_takeover` 由测试保持一致。

#[allow(unused_imports)]
use super::*;

/// 单个应用的 live 配置读写与接管检测
pub(crate) trait AppLiveAdapter: Send + Sync {
    /// 该适配器对应的应用
    fn app(&self) -> AppType;
    /// 读取 live 配置（统一为 JSON 形态）
    fn read_live(&self, svc: &ProxyService) -> Result<Value, String>;
    /// 写回 live 配置
    fn write_live(&self, svc: &ProxyService, config: &Value) -> Result<(), String>;
    /// live 配置是否已被代理接管（含占位符或指向本地代理）
    fn detect_takeover(&self, config: &Value) -> bool;
    /// 清理 live 中残留的接管占位符（无备份可恢复时的兜底）
    fn strip_takeover(&self, svc: &ProxyService) -> Result<(), String>;
}

struct ClaudeLive;
struct CodexLive;
struct GeminiLive;
struct GrokLive;

impl AppLiveAdapter for ClaudeLive {
    fn app(&self) -> AppType {
        AppType::Claude
    }
    fn read_live(&self, svc: &ProxyService) -> Result<Value, String> {
        svc.read_claude_live()
    }
    fn write_live(&self, svc: &ProxyService, config: &Value) -> Result<(), String> {
        svc.write_claude_live(config)
    }
    fn detect_takeover(&self, config: &Value) -> bool {
        ProxyService::is_claude_live_taken_over(config)
    }
    fn strip_takeover(&self, svc: &ProxyService) -> Result<(), String> {
        svc.cleanup_claude_takeover_placeholders_in_live()
    }
}

impl AppLiveAdapter for CodexLive {
    fn app(&self) -> AppType {
        AppType::Codex
    }
    fn read_live(&self, svc: &ProxyService) -> Result<Value, String> {
        svc.read_codex_live()
    }
    fn write_live(&self, svc: &ProxyService, config: &Value) -> Result<(), String> {
        svc.write_codex_live(config)
    }
    fn detect_takeover(&self, config: &Value) -> bool {
        ProxyService::is_codex_live_taken_over(config)
    }
    fn strip_takeover(&self, svc: &ProxyService) -> Result<(), String> {
        svc.cleanup_codex_takeover_placeholders_in_live()
    }
}

impl AppLiveAdapter for GeminiLive {
    fn app(&self) -> AppType {
        AppType::Gemini
    }
    fn read_live(&self, svc: &ProxyService) -> Result<Value, String> {
        svc.read_gemini_live()
    }
    fn write_live(&self, svc: &ProxyService, config: &Value) -> Result<(), String> {
        svc.write_gemini_live(config)
    }
    fn detect_takeover(&self, config: &Value) -> bool {
        ProxyService::is_gemini_live_taken_over(config)
    }
    fn strip_takeover(&self, svc: &ProxyService) -> Result<(), String> {
        svc.cleanup_gemini_takeover_placeholders_in_live()
    }
}

impl AppLiveAdapter for GrokLive {
    fn app(&self) -> AppType {
        AppType::GrokBuild
    }
    fn read_live(&self, svc: &ProxyService) -> Result<Value, String> {
        svc.read_grok_live()
    }
    fn write_live(&self, svc: &ProxyService, config: &Value) -> Result<(), String> {
        svc.write_grok_live(config)
    }
    fn detect_takeover(&self, config: &Value) -> bool {
        ProxyService::is_grok_live_taken_over(config)
    }
    fn strip_takeover(&self, svc: &ProxyService) -> Result<(), String> {
        svc.cleanup_grok_takeover_placeholders_in_live()
    }
}

/// 应用 → live 适配器；不支持代理接管的应用返回 `None`
pub(crate) fn live_adapter(app: &AppType) -> Option<&'static dyn AppLiveAdapter> {
    let adapter = registry(app);
    debug_assert!(adapter.is_none_or(|a| a.app() == *app));
    adapter
}

fn registry(app: &AppType) -> Option<&'static dyn AppLiveAdapter> {
    match app {
        AppType::Claude => Some(&ClaudeLive),
        AppType::Codex => Some(&CodexLive),
        AppType::Gemini => Some(&GeminiLive),
        AppType::GrokBuild => Some(&GrokLive),
        AppType::ClaudeDesktop | AppType::OpenCode | AppType::OpenClaw | AppType::Hermes => None,
    }
}

/// 所有支持代理接管的应用的适配器，按 `AppType::all()` 顺序
pub(crate) fn live_adapters() -> impl Iterator<Item = &'static dyn AppLiveAdapter> {
    AppType::all().filter_map(|app| live_adapter(&app))
}

/// 同 [`live_adapter`]，不支持时返回统一的错误文案
pub(crate) fn require_live_adapter(app: &AppType) -> Result<&'static dyn AppLiveAdapter, String> {
    live_adapter(app).ok_or_else(|| "该应用不支持代理功能".to_string())
}

#[cfg(test)]
mod adapter_tests {
    use super::*;

    #[test]
    fn registry_matches_proxy_takeover_capability() {
        for app in AppType::all() {
            let adapter = live_adapter(&app);
            assert_eq!(
                adapter.is_some(),
                app.capabilities().proxy_takeover,
                "{app:?}"
            );
            if let Some(adapter) = adapter {
                assert_eq!(adapter.app(), app);
            }
        }
    }
}
