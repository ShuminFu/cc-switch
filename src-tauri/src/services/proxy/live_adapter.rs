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

    /// 接管时是否需要当前供应商参与改写
    fn takeover_uses_provider(&self) -> bool {
        false
    }
    /// 即使在"尽力而为"的刷新中，缺少供应商或写入失败也视为错误
    /// （Codex：半接管会破坏 auth.json / config.toml 的一致性）
    fn takeover_is_all_or_nothing(&self) -> bool {
        false
    }
    /// live 中的基础地址是否指向给定代理地址
    fn live_points_at(&self, config: &Value, url: &str) -> bool;
    /// 本应用 live 中应写入的代理地址
    fn takeover_url<'a>(&self, urls: &'a TakeoverUrls) -> &'a str {
        &urls.proxy_url
    }
    /// 把接管字段写入 live 配置（不落盘）
    fn apply_takeover(
        &self,
        svc: &ProxyService,
        config: &mut Value,
        urls: &TakeoverUrls,
        provider: Option<&Provider>,
    ) -> Result<(), String>;
    /// 释放接管时写回备份（默认原样写回；多供应商应用会保留接管期间的改动，见
    /// `additive_takeover.rs`）
    fn restore_backup(&self, svc: &ProxyService, backup: &Value) -> Result<(), String> {
        self.write_live(svc, backup)
    }
    /// 落盘接管后的 live 配置
    fn write_takeover(
        &self,
        svc: &ProxyService,
        config: &Value,
        _provider: Option<&Provider>,
    ) -> Result<(), String> {
        self.write_live(svc, config)
    }
}

/// 各应用接管时使用的代理地址
pub(crate) struct TakeoverUrls {
    pub proxy_url: String,
    pub codex_base_url: String,
    pub grok_base_url: String,
}

impl TakeoverUrls {
    pub(crate) fn new(proxy_url: String, codex_base_url: String) -> Self {
        let grok_base_url = format!("{}/grokbuild/v1", proxy_url.trim_end_matches('/'));
        Self {
            proxy_url,
            codex_base_url,
            grok_base_url,
        }
    }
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
    fn takeover_uses_provider(&self) -> bool {
        true
    }
    fn apply_takeover(
        &self,
        svc: &ProxyService,
        config: &mut Value,
        urls: &TakeoverUrls,
        provider: Option<&Provider>,
    ) -> Result<(), String> {
        match provider {
            Some(provider) => {
                let provider = svc.claude_provider_with_effective_settings(provider)?;
                ProxyService::apply_claude_takeover_fields_for_provider(
                    config,
                    &urls.proxy_url,
                    &provider,
                );
            }
            None => ProxyService::apply_claude_takeover_fields_with_policy(
                config,
                &urls.proxy_url,
                ClaudeTakeoverAuthPolicy::PreserveExistingOrAuthToken,
            ),
        }
        Ok(())
    }
    fn live_points_at(&self, config: &Value, url: &str) -> bool {
        config
            .get("env")
            .and_then(|value| value.get("ANTHROPIC_BASE_URL"))
            .and_then(|value| value.as_str())
            .is_some_and(|actual| ProxyService::proxy_urls_match(actual, url))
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
    fn takeover_uses_provider(&self) -> bool {
        true
    }
    fn takeover_is_all_or_nothing(&self) -> bool {
        true
    }
    fn takeover_url<'a>(&self, urls: &'a TakeoverUrls) -> &'a str {
        &urls.codex_base_url
    }
    fn apply_takeover(
        &self,
        _svc: &ProxyService,
        config: &mut Value,
        urls: &TakeoverUrls,
        provider: Option<&Provider>,
    ) -> Result<(), String> {
        let provider = provider.ok_or_else(|| "Codex 接管缺少当前供应商".to_string())?;
        ProxyService::apply_codex_takeover_fields_for_provider(
            config,
            &urls.codex_base_url,
            provider,
        )
    }
    fn write_takeover(
        &self,
        svc: &ProxyService,
        config: &Value,
        provider: Option<&Provider>,
    ) -> Result<(), String> {
        svc.write_codex_takeover_live_for_provider(config, provider)
    }
    fn live_points_at(&self, config: &Value, url: &str) -> bool {
        config
            .get("config")
            .and_then(|value| value.as_str())
            .is_some_and(|config_text| {
                ProxyService::codex_config_has_base_url_matching(config_text, |actual| {
                    ProxyService::proxy_urls_match(actual, url)
                })
            })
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
    fn apply_takeover(
        &self,
        _svc: &ProxyService,
        config: &mut Value,
        urls: &TakeoverUrls,
        _provider: Option<&Provider>,
    ) -> Result<(), String> {
        // 使用占位符替代真实 Token（代理会注入），避免显示缺少 key 的警告
        ProxyService::apply_gemini_takeover_fields(config, &urls.proxy_url);
        Ok(())
    }
    fn live_points_at(&self, config: &Value, url: &str) -> bool {
        config
            .get("env")
            .and_then(|value| value.get("GOOGLE_GEMINI_BASE_URL"))
            .and_then(|value| value.as_str())
            .is_some_and(|actual| ProxyService::proxy_urls_match(actual, url))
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
    fn takeover_url<'a>(&self, urls: &'a TakeoverUrls) -> &'a str {
        &urls.grok_base_url
    }
    fn apply_takeover(
        &self,
        _svc: &ProxyService,
        config: &mut Value,
        urls: &TakeoverUrls,
        _provider: Option<&Provider>,
    ) -> Result<(), String> {
        ProxyService::apply_grok_takeover_fields(config, &urls.grok_base_url)
    }
    fn live_points_at(&self, config: &Value, url: &str) -> bool {
        config
            .get("config")
            .and_then(Value::as_str)
            .is_some_and(|config_toml| {
                crate::grok_config::base_url_matches(config_toml, |actual| {
                    ProxyService::proxy_urls_match(actual, url)
                })
            })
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
        // FEAT-09：多供应商共存应用逐条目改写为 `/<app>/p/<provider_key>`
        AppType::OpenCode => Some(&super::additive_takeover::OPENCODE_LIVE),
        AppType::OpenClaw => Some(&super::additive_takeover::OPENCLAW_LIVE),
        AppType::Hermes => Some(&super::additive_takeover::HERMES_LIVE),
        AppType::ClaudeDesktop => None,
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
