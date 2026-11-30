//! Routing state of the local proxy.
//!
//! - [`snapshot`]: immutable routing snapshot, rebuilt on database change
//!   (CCS-512).

pub mod snapshot;

pub use snapshot::{RoutingSnapshot, SnapshotStore};
