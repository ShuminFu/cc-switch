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
mod validation;

pub use validation::specs_equivalent;

/// Live entries an importer could not import, as `(id, reason)` pairs.
pub type ImportSkips = Vec<(String, String)>;

// 重新导出公共 API
pub use claude::{
    import_from_claude, import_from_claude_with_skips, remove_server_from_claude,
    sync_enabled_to_claude, sync_single_server_to_claude,
};
pub use codex::{
    import_from_codex, import_from_codex_with_skips, remove_server_from_codex,
    sync_enabled_to_codex, sync_single_server_to_codex,
};
pub use gemini::{
    import_from_gemini, import_from_gemini_with_skips, remove_server_from_gemini,
    sync_enabled_to_gemini, sync_single_server_to_gemini,
};
pub use grokbuild::{
    import_from_grokbuild, import_from_grokbuild_with_skips, remove_server_from_grokbuild,
    sync_single_server_to_grokbuild,
};
pub use hermes::{
    disable_server_in_hermes, import_from_hermes_with_skips, remove_server_from_hermes,
    sync_single_server_to_hermes,
};
pub use opencode::{
    disable_server_in_opencode, import_from_opencode_with_skips, remove_server_from_opencode,
    sync_single_server_to_opencode,
};
