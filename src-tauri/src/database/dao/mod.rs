//! Data Access Object layer
//!
//! Database access operations for each domain

pub mod backup_secrets;
pub mod failover;
pub mod mcp;
pub mod profiles;
pub mod prompts;
pub mod provider_secrets;
pub mod providers;
pub mod providers_seed;
pub mod proxy;
pub mod reachability;
pub mod session_annotations;
pub mod settings;
pub mod skills;
pub mod universal_providers;
pub mod usage_rollup;

// 所有 DAO 方法都通过 Database impl 提供，无需单独导出
// 导出 FailoverQueueItem / Profile 供外部使用
pub use backup_secrets::BackupScrubReport;
pub use failover::FailoverQueueItem;
pub use profiles::Profile;
pub use provider_secrets::{SecretMigrationReport, SecretStorageStatus};
pub use session_annotations::SessionAnnotation;
