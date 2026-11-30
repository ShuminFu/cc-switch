//! MCP (Model Context Protocol) 服务器管理模块
//!
//! 本模块负责 MCP 服务器配置的验证、同步和导入导出。
//!
//! ## 模块结构
//!
//! - `validation` - 服务器配置验证
//! - `claude` - Claude MCP 同步和导入
//! - `codex` - Codex MCP 同步和导入（含 TOML 转换）
//! - `gemini` - Gemini MCP 同步和导入
//! - `opencode` - OpenCode MCP 同步和导入（含 local/remote 格式转换）
//! - `hermes` - Hermes MCP 同步和导入

mod claude;
mod codex;
mod gemini;
mod grokbuild;
mod hermes;
mod opencode;
pub(crate) mod validation;

// 重新导出公共 API
pub use claude::{
    import_from_claude, remove_server_from_claude, sync_enabled_to_claude,
    sync_single_server_to_claude,
};
pub use codex::{
    import_from_codex, remove_server_from_codex, sync_enabled_to_codex, sync_single_server_to_codex,
};
pub use gemini::{
    import_from_gemini, remove_server_from_gemini, sync_enabled_to_gemini,
    sync_single_server_to_gemini,
};
pub use grokbuild::{
    import_from_grokbuild, remove_server_from_grokbuild, sync_single_server_to_grokbuild,
};
pub use hermes::{import_from_hermes, remove_server_from_hermes};
pub use opencode::{import_from_opencode, remove_server_from_opencode};

/// How the unified MCP servers are projected into one app's live config
/// (CCS-612): one entry per app that supports MCP sync, so the service layer
/// needs no per-app code.
#[derive(Clone, Copy)]
pub(crate) struct McpProjection {
    /// Adds or replaces one server.
    pub upsert: fn(&str, &serde_json::Value) -> Result<(), crate::error::AppError>,
    /// Removes one server.
    pub remove: fn(&str) -> Result<(), crate::error::AppError>,
    /// Reads the app's servers into `config.mcp.servers` (enabled for the
    /// app); returns how many were found.
    pub import: fn(&mut crate::app_config::MultiAppConfig) -> Result<usize, crate::error::AppError>,
}

pub(crate) const CLAUDE: McpProjection = McpProjection {
    upsert: claude::upsert_server,
    remove: remove_server_from_claude,
    import: import_from_claude,
};
pub(crate) const CODEX: McpProjection = McpProjection {
    upsert: codex::upsert_server,
    remove: remove_server_from_codex,
    import: import_from_codex,
};
pub(crate) const GEMINI: McpProjection = McpProjection {
    upsert: gemini::upsert_server,
    remove: remove_server_from_gemini,
    import: import_from_gemini,
};
pub(crate) const GROKBUILD: McpProjection = McpProjection {
    upsert: grokbuild::upsert_server,
    remove: remove_server_from_grokbuild,
    import: import_from_grokbuild,
};
pub(crate) const OPENCODE: McpProjection = McpProjection {
    upsert: opencode::upsert_server,
    remove: remove_server_from_opencode,
    import: import_from_opencode,
};
pub(crate) const HERMES: McpProjection = McpProjection {
    upsert: hermes::upsert_server,
    remove: remove_server_from_hermes,
    import: import_from_hermes,
};

/// The MCP projection of an app; `None` for apps without MCP sync
/// (Claude Desktop 3P profiles, OpenClaw).
pub(crate) fn projection_for(app: &crate::app_config::AppType) -> Option<McpProjection> {
    use crate::app_config::AppType;
    match app {
        AppType::Claude => Some(CLAUDE),
        AppType::Codex => Some(CODEX),
        AppType::Gemini => Some(GEMINI),
        AppType::GrokBuild => Some(GROKBUILD),
        AppType::OpenCode => Some(OPENCODE),
        AppType::Hermes => Some(HERMES),
        AppType::ClaudeDesktop | AppType::OpenClaw => None,
    }
}
