//! 每个应用支持哪些功能的唯一来源（REF-10 第一步：`Capabilities`）。
//!
//! 后端各处"应用 X 不支持 Y"的判断与前端的应用列表（`SKILLS_APP_IDS`、
//! `MCP_APP_IDS`、`PROXY_TAKEOVER_APPS` 等）都以此表为准：
//! - 后端通过 `AppType::capabilities()` 读取；
//! - 前端读取由测试导出的 `src/config/appCapabilities.generated.json`
//!   （同步可用，无需等待命令返回），也可调用 `get_app_capabilities`。

use serde::Serialize;

use crate::app_config::AppType;

/// 单个应用支持的功能
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AppCapabilities {
    /// 本地代理接管 + 故障转移
    pub proxy_takeover: bool,
    /// MCP 服务器同步到应用的 live 配置
    pub mcp: bool,
    /// Skills 同步
    pub skills: bool,
    /// 提示词文件（CLAUDE.md / AGENTS.md / ...）
    pub prompts: bool,
    /// 配置档（Profile）切换
    pub profiles: bool,
}

/// 应用 ID 与其功能，供前端使用
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AppCapabilityEntry {
    pub app: String,
    pub capabilities: AppCapabilities,
}

impl AppType {
    /// 该应用支持的功能
    pub fn capabilities(&self) -> AppCapabilities {
        let (proxy_takeover, mcp, skills, prompts, profiles) = match self {
            AppType::Claude => (true, true, true, true, true),
            // Claude Desktop 的 3P 配置只承载供应商，MCP/Skills/提示词由其自身管理
            AppType::ClaudeDesktop => (false, false, false, false, true),
            AppType::Codex => (true, true, true, true, true),
            AppType::Gemini => (true, true, true, true, true),
            AppType::GrokBuild => (true, true, true, true, true),
            // 多供应商共存应用：逐供应商透传接管（FEAT-09），无跨供应商故障转移；
            // 项目记录 live 中启用的供应商集合（FEAT-06）
            AppType::OpenCode => (true, true, true, true, true),
            // OpenClaw 的 MCP 在 `mcp.servers`（FEAT-10）；不支持 Skills
            AppType::OpenClaw => (true, true, false, true, true),
            AppType::Hermes => (true, true, true, true, true),
        };
        AppCapabilities {
            proxy_takeover,
            mcp,
            skills,
            prompts,
            profiles,
        }
    }
}

/// 所有应用的功能表，按 `AppType::all()` 顺序
pub fn all_app_capabilities() -> Vec<AppCapabilityEntry> {
    AppType::all()
        .map(|app| AppCapabilityEntry {
            app: app.as_str().to_string(),
            capabilities: app.capabilities(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::{McpApps, SkillApps};

    /// 功能表必须与各处既有的判断保持一致
    #[test]
    fn capabilities_agree_with_existing_gates() {
        let mut mcp = McpApps::default();
        let mut skills = SkillApps::default();
        for app in AppType::all() {
            mcp.set_enabled_for(&app, true);
            skills.set_enabled_for(&app, true);
        }
        for app in AppType::all() {
            let caps = app.capabilities();
            assert_eq!(mcp.is_enabled_for(&app), caps.mcp, "mcp: {app:?}");
            assert_eq!(skills.is_enabled_for(&app), caps.skills, "skills: {app:?}");
            assert_eq!(
                crate::prompt_files::prompt_file_path(&app).is_ok(),
                caps.prompts,
                "prompts: {app:?}"
            );
            assert_eq!(
                crate::services::profile::ProfileScope::for_app(&app).is_some(),
                caps.profiles,
                "profiles: {app:?}"
            );
        }
    }

    /// 前端读取的 JSON 必须与功能表一致；过期时重新生成并失败（与 bindings 检查相同）
    #[test]
    fn generated_capabilities_json_is_up_to_date() {
        let path = std::path::Path::new("../src/config/appCapabilities.generated.json");
        let before = std::fs::read_to_string(path).ok();
        let mut after = serde_json::to_string_pretty(&all_app_capabilities()).unwrap();
        after.push('\n');
        if before.as_deref() != Some(after.as_str()) {
            std::fs::write(path, &after).unwrap();
        }
        assert_eq!(
            before.as_deref(),
            Some(after.as_str()),
            "appCapabilities.generated.json was out of date and has been regenerated; commit it"
        );
    }
}
