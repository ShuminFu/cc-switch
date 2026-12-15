//! Grok Build: `~/.grok/config.toml`.

use std::path::PathBuf;

use serde_json::Value;

use super::{AdapterCapabilities, AppAdapter, CommonConfigShape, McpProjector, WriteMode};
use crate::app_config::{AppType, MultiAppConfig};
use crate::error::AppError;
use crate::provider::Provider;

pub(super) struct GrokAdapter;

impl AppAdapter for GrokAdapter {
    fn app(&self) -> AppType {
        AppType::GrokBuild
    }

    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            mode: WriteMode::Exclusive,
            generic_live_read: true,
            mcp: true,
            proxy_takeover: true,
            common_config: CommonConfigShape::None,
        }
    }

    fn live_paths(&self) -> Vec<PathBuf> {
        vec![crate::grok_config::get_grok_config_path()]
    }

    fn read_live(&self) -> Result<Value, AppError> {
        crate::grok_config::read_grok_live_settings()
    }

    fn write_live(&self, provider: &Provider) -> Result<(), AppError> {
        crate::grok_config::write_grok_provider_live(provider)
    }

    fn backfill(&self, provider: &Provider, live: Value) -> Value {
        let mut settings = live;
        if let Err(err) = crate::grok_config::strip_grok_mcp_servers_from_settings(&mut settings) {
            log::warn!(
                "Failed to strip Grok Build mcp_servers while backfilling '{}': {err}",
                provider.id
            );
        }
        settings
    }

    fn import_live(&self) -> Result<Value, AppError> {
        let mut settings = self.read_live()?;
        let config = settings
            .get("config")
            .and_then(Value::as_str)
            .unwrap_or_default();
        // 官方登录态（无自定义模型表）在这里必须报错：本函数也被启动
        // 自动导入调用，而全项目惯例是"启动自动导入只产出 default，
        // 从不产出官方条目"——否则删掉的官方条目每次重启都会复活。
        // 官方态的成功导入（补官方条目并激活）只挂在手动导入的命令层
        // （`import_default_config_internal`）。
        crate::grok_config::validate_config_toml(config)?;
        crate::grok_config::strip_grok_mcp_servers_from_settings(&mut settings)?;
        Ok(settings)
    }

    fn mcp(&self) -> Option<&dyn McpProjector> {
        Some(&GrokMcp)
    }
}

struct GrokMcp;

impl McpProjector for GrokMcp {
    fn missing_config_dir(&self) -> Option<std::path::PathBuf> {
        let dir = crate::grok_config::get_grok_config_dir();
        (!dir.exists()).then_some(dir)
    }

    fn upsert_server(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        crate::mcp::sync_single_server_to_grokbuild(&Default::default(), id, spec)
    }

    fn remove_server(&self, id: &str) -> Result<(), AppError> {
        crate::mcp::remove_server_from_grokbuild(id)
    }

    fn import_servers(&self, config: &mut MultiAppConfig) -> Result<usize, AppError> {
        crate::mcp::import_from_grokbuild(config)
    }
}
