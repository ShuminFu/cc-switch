//! S3 binding of the shared auto-sync worker ([`super::auto_sync`]).

use std::sync::Arc;

use tauri::AppHandle;

use crate::error::AppError;
use crate::services::auto_sync::{
    self, should_run_auto_sync, AutoSyncChannel, AutoSyncTarget, SuppressionGuard,
};
use crate::services::s3_sync;
use crate::services::sync_protocol::run_with_sync_lock;
use crate::settings;

static CHANNEL: AutoSyncChannel = AutoSyncChannel::new();

const TARGET: AutoSyncTarget = AutoSyncTarget {
    tag: "S3",
    status_event: "s3-sync-status-updated",
    persist_status: settings::update_s3_sync_status,
};

/// Suppresses S3 auto-sync while alive.
pub(crate) struct AutoSyncSuppressionGuard {
    _guard: SuppressionGuard,
}

impl AutoSyncSuppressionGuard {
    pub fn new() -> Self {
        Self {
            _guard: SuppressionGuard::new(&CHANNEL),
        }
    }
}

async fn run_auto_sync_upload(
    db: &crate::database::Database,
    app: &AppHandle,
) -> Result<(), AppError> {
    let Some(mut sync_settings) = settings::get_s3_sync_settings() else {
        return Ok(());
    };
    if !should_run_auto_sync(Some(&sync_settings)) {
        return Ok(());
    }

    let result = run_with_sync_lock(s3_sync::upload(db, &mut sync_settings)).await;
    auto_sync::finish_auto_upload(app, &TARGET, &mut sync_settings.status, result)
}

pub fn notify_db_changed(table: &str) {
    CHANNEL.notify(table);
}

pub fn start_worker(db: Arc<crate::database::Database>, app: AppHandle) {
    let Some(rx) = CHANNEL.open() else {
        return;
    };

    tauri::async_runtime::spawn(async move {
        auto_sync::run_worker_loop(rx, TARGET.tag, || run_auto_sync_upload(&db, &app)).await;
    });
}
