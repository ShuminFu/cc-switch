//! Data Access Object layer
//!
//! Database access operations for each domain

pub mod activity;
pub mod client_keys;
pub(crate) mod enablement;
pub mod failover;
pub mod library;
pub mod mcp;
pub mod profiles;
pub mod prompt_versions;
pub mod prompts;
pub mod provider_uptime;
pub mod providers;
pub mod providers_seed;
pub mod proxy;
pub mod session_annotations;
pub mod session_fts;
pub mod session_index;
pub mod settings;
pub mod skills;
pub mod stream_check;
pub mod universal_providers;
pub mod usage_rollup;

// 所有 DAO 方法都通过 Database impl 提供，无需单独导出
// 导出 FailoverQueueItem / Profile 供外部使用
pub use failover::FailoverQueueItem;
pub use profiles::Profile;
pub use prompt_versions::PromptVersion;
