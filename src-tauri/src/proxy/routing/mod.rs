//! Routing state of the local proxy.
//!
//! - [`snapshot`]: immutable routing snapshot, rebuilt on database change
//!   (CCS-512).
//! - [`cooldown`]: rate-limit cooldowns and exhausted quotas (CCS-704/714).
//! - [`budget`] / [`policy`]: spend budgets enforced by the router and the
//!   stored routing policy (CCS-701).
//! - [`strategy`]: load-balancing strategies (CCS-703).
//! - [`rules`]: model routing rules and aliases (CCS-702).
//! - [`quota`]: exhausted subscription / coding-plan quotas (CCS-714).
//! - [`retry_policy`]: same-provider retries, backoff, never-retry
//!   statuses (CCS-706).
//! - [`capability`]: skip providers whose model lacks a capability the
//!   request needs (CCS-713).
//! - [`limits`]: per-provider concurrency and RPM / TPM limits, enforced
//!   on the attempt path (CCS-705).
//! - [`shadow`]: shadow (mirrored) and live-split A/B routing with a
//!   comparison report per candidate (CCS-712).
//! - [`decision`]: why a request was routed where it went, and the journal
//!   of recent decisions (roadmap risk #4).

pub mod budget;
pub mod capability;
pub mod cooldown;
pub mod decision;
#[cfg(test)]
mod e2e_tests;
pub mod limits;
pub mod policy;
pub mod quota;
pub mod retry_policy;
pub mod rules;
pub mod shadow;
pub mod snapshot;
pub mod strategy;

pub use snapshot::{RoutingSnapshot, SnapshotStore};
