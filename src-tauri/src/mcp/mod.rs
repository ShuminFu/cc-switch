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
//! - `target` - `McpTarget` 注册表：每个应用一次读取、一次写入的 live 配置投影

mod claude;
mod codex;
mod gemini;
mod grokbuild;
mod hermes;
mod opencode;
mod target;
mod validation;

pub use validation::{normalize_and_validate, specs_equivalent, unwrap_windows_cmd};

pub(crate) use target::{edit_target, target, targets, McpLiveDoc, McpTarget};

/// Live entries an importer could not import, as `(id, reason)` pairs.
pub type ImportSkips = Vec<(String, String)>;

// 重新导出公共 API
pub use claude::{import_from_claude, remove_server_from_claude, sync_single_server_to_claude};
pub use codex::{import_from_codex, remove_server_from_codex, sync_single_server_to_codex};
pub use gemini::{import_from_gemini, remove_server_from_gemini, sync_single_server_to_gemini};
pub use grokbuild::{
    import_from_grokbuild, remove_server_from_grokbuild, sync_single_server_to_grokbuild,
};
