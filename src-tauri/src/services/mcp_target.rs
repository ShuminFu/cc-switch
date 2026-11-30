//! MCP 投影目标：每个支持 MCP 的应用一个实现（REF-10 的 MCP 部分）。
//!
//! `McpService` 原先在 upsert / remove / 批量投影三处各写一遍
//! `match app`，并用 `matches!(app, OpenClaw | ClaudeDesktop)` 硬编码跳过。
//! 现在统一由 [`mcp_target`] 分派：不支持 MCP 的应用返回 `None`；
//! 注册表与 `AppType::capabilities().mcp` 由测试保持一致。

use serde_json::Value;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::mcp;

/// 单个应用的 MCP live 配置写入
pub(crate) trait McpTarget: Send + Sync {
    /// 写入/覆盖单个服务器
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError>;
    /// 删除单个服务器
    fn remove(&self, id: &str) -> Result<(), AppError>;
    /// 整批投影：`upserts` 写入，`removes` 删除，其余条目保持不变。
    /// 默认逐个调用；配置为单个 JSON/TOML 文件的应用覆盖为一次读写（MCP-09）。
    fn project(&self, upserts: &[(&str, &Value)], removes: &[&str]) -> Result<(), AppError> {
        for (id, spec) in upserts {
            self.upsert(id, spec)?;
        }
        for id in removes {
            self.remove(id)?;
        }
        Ok(())
    }
}

struct ClaudeMcp;
struct CodexMcp;
struct GeminiMcp;
struct GrokMcp;
struct OpenCodeMcp;
struct HermesMcp;

impl McpTarget for ClaudeMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_claude(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_claude(id)
    }
    fn project(&self, upserts: &[(&str, &Value)], removes: &[&str]) -> Result<(), AppError> {
        mcp::project_servers_to_claude(upserts, removes)
    }
}

impl McpTarget for CodexMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        // Codex 使用 TOML 格式
        mcp::sync_single_server_to_codex(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_codex(id)
    }
    fn project(&self, upserts: &[(&str, &Value)], removes: &[&str]) -> Result<(), AppError> {
        mcp::project_servers_to_codex(upserts, removes)
    }
}

impl McpTarget for GeminiMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_gemini(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_gemini(id)
    }
    fn project(&self, upserts: &[(&str, &Value)], removes: &[&str]) -> Result<(), AppError> {
        mcp::project_servers_to_gemini(upserts, removes)
    }
}

impl McpTarget for GrokMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_grokbuild(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_grokbuild(id)
    }
}

impl McpTarget for OpenCodeMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_opencode(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_opencode(id)
    }
}

impl McpTarget for HermesMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_hermes(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_hermes(id)
    }
}

/// 应用 → MCP 投影目标；不支持 MCP 的应用返回 `None`
pub(crate) fn mcp_target(app: &AppType) -> Option<&'static dyn McpTarget> {
    match app {
        AppType::Claude => Some(&ClaudeMcp),
        AppType::Codex => Some(&CodexMcp),
        AppType::Gemini => Some(&GeminiMcp),
        AppType::GrokBuild => Some(&GrokMcp),
        AppType::OpenCode => Some(&OpenCodeMcp),
        AppType::Hermes => Some(&HermesMcp),
        // Claude Desktop 3P 配置不使用 CC Switch 的 MCP 同步；
        // OpenClaw 的 MCP 支持仍在开发中（Issue #4834）
        AppType::ClaudeDesktop | AppType::OpenClaw => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_matches_mcp_capability() {
        for app in AppType::all() {
            assert_eq!(
                mcp_target(&app).is_some(),
                app.capabilities().mcp,
                "{app:?}"
            );
        }
    }
}
