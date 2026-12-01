//! Background update check for team bundles (CL-03).
//!
//! Once a day (like the skill update check, PL-13) every subscription's
//! bundle and signature are downloaded and verified. Nothing is applied:
//!
//! * a newer `bundleVersion` with a valid signature sets
//!   `availableVersion` and records a `team_bundle_update` activity event
//!   (once per version); the member reviews the diff as usual;
//! * an invalid signature (or a bundle that fails the member-side checks)
//!   records a `team_bundle_invalid` warning event (once per problem);
//! * a network error changes nothing and is not reported: the last result
//!   stays as it was.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use crate::database::Database;
use crate::error::AppError;
use crate::services::activity::{self, ActivityKind};

use super::{TeamBundle, TeamSubscription, SUBSCRIPTIONS_KEY};

pub const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 3600);

static STARTED: AtomicBool = AtomicBool::new(false);

/// Result of checking one subscription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutcome {
    UpToDate,
    UpdateAvailable(u64),
    /// Signature or format check failed (warning recorded).
    Invalid,
    /// Download failed: the previous result is kept, nothing reported.
    Unreachable,
}

fn load(db: &Database) -> Vec<TeamSubscription> {
    db.get_setting(SUBSCRIPTIONS_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Re-read the list and patch one subscription (an apply may have run
/// meanwhile).
fn patch(db: &Database, id: &str, f: impl FnOnce(&mut TeamSubscription)) -> Result<(), AppError> {
    let mut subs = load(db);
    if let Some(s) = subs.iter_mut().find(|s| s.id == id) {
        f(s);
        let text =
            serde_json::to_string(&subs).map_err(|e| AppError::JsonSerialize { source: e })?;
        db.set_setting(SUBSCRIPTIONS_KEY, &text)?;
    }
    Ok(())
}

fn team_label(sub: &TeamSubscription) -> String {
    sub.team.clone().unwrap_or_else(|| sub.name.clone())
}

/// Last invalid-bundle warning per subscription (`id|error`), so a broken
/// bundle is reported once, not every day.
fn warned() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static W: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    W.get_or_init(Default::default)
}

/// Decide on the downloaded `(bundle, signature)` of `sub`; `fetched` is
/// `Err` when the download itself failed.
pub(crate) fn evaluate(
    db: &Database,
    sub: &TeamSubscription,
    fetched: Result<(Vec<u8>, String), AppError>,
) -> Result<CheckOutcome, AppError> {
    let Ok((data, sig)) = fetched else {
        return Ok(CheckOutcome::Unreachable);
    };
    let bundle: TeamBundle = match super::verify_bundle(&data, &sig, &sub.public_key) {
        Ok(b) => b,
        Err(e) => {
            let mark = format!("{}|{}", sub.id, e.code());
            if warned()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(mark)
            {
                activity::record(
                    db,
                    ActivityKind::TeamBundleInvalid,
                    None,
                    json!({
                        "service": team_label(sub),
                        "subscriptionId": sub.id,
                        "error": e.to_string(),
                        "code": e.code(),
                    }),
                );
            }
            return Ok(CheckOutcome::Invalid);
        }
    };
    let now = chrono::Utc::now().timestamp_millis();
    let applied = sub.bundle_version.unwrap_or(0);
    let newer = bundle.bundle_version > applied || sub.bundle_version.is_none();
    let announce = newer && sub.available_version != Some(bundle.bundle_version);
    patch(db, &sub.id, |s| {
        s.last_checked_at = Some(now);
        s.available_version = newer.then_some(bundle.bundle_version);
    })?;
    // A good bundle clears the "already warned" marks of this subscription.
    warned()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .retain(|m| !m.starts_with(&format!("{}|", sub.id)));
    if !newer {
        return Ok(CheckOutcome::UpToDate);
    }
    if announce {
        activity::record(
            db,
            ActivityKind::TeamBundleUpdate,
            None,
            json!({
                "service": bundle.team,
                "subscriptionId": sub.id,
                "to": bundle.bundle_version,
                "from": sub.bundle_version,
            }),
        );
    }
    Ok(CheckOutcome::UpdateAvailable(bundle.bundle_version))
}

async fn fetch(sub: &TeamSubscription) -> Result<(Vec<u8>, String), AppError> {
    let data = super::fetch_bytes(&sub.url).await?;
    let sig = super::fetch_bytes(&format!("{}.sig", sub.url)).await?;
    Ok((data, String::from_utf8_lossy(&sig).to_string()))
}

/// Check every subscription once.
pub async fn check_all(db: &Database) -> Vec<(String, CheckOutcome)> {
    let mut out = Vec::new();
    for sub in load(db) {
        let fetched = fetch(&sub).await;
        match evaluate(db, &sub, fetched) {
            Ok(o) => out.push((sub.id.clone(), o)),
            Err(e) => log::warn!("[team] update check for {} failed: {e}", sub.name),
        }
    }
    out
}

/// Daily background check (starts after a short delay).
pub fn start_worker(db: Arc<Database>) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5 * 60)).await;
        loop {
            check_all(&db).await;
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}
