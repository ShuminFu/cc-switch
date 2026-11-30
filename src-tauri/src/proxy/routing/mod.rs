//! Routing state of the local proxy.
//!
//! - [`snapshot`]: immutable routing snapshot, rebuilt on database change
//!   (CCS-512).
//! - [`cooldown`]: rate-limit cooldowns and exhausted quotas (CCS-704/714).
//! - [`decision`]: why a request was routed where it went, and the journal
//!   of recent decisions (roadmap risk #4).

pub mod cooldown;
pub mod decision;
pub mod snapshot;

pub use snapshot::{RoutingSnapshot, SnapshotStore};
