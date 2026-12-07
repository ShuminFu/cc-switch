//! WebDAV binding of the shared auto-sync worker ([`super::auto_sync`]).

use std::sync::Arc;

use tauri::AppHandle;

use crate::error::AppError;
use crate::services::auto_sync::{
    self, should_run_auto_sync, AutoSyncChannel, AutoSyncTarget, SuppressionGuard,
};
use crate::services::sync_protocol::UploadMode;
use crate::services::webdav_sync as webdav_sync_service;
use crate::settings;

static CHANNEL: AutoSyncChannel = AutoSyncChannel::new();

const TARGET: AutoSyncTarget = AutoSyncTarget {
    tag: "WebDAV",
    status_event: "webdav-sync-status-updated",
    persist_status: settings::update_webdav_sync_status,
};

/// Suppresses WebDAV auto-sync while alive.
pub(crate) struct AutoSyncSuppressionGuard {
    guard: SuppressionGuard,
}

impl AutoSyncSuppressionGuard {
    pub fn new() -> Self {
        Self {
            guard: SuppressionGuard::new(&CHANNEL),
        }
    }

    /// See [`SuppressionGuard::mark_local_config_replaced`].
    pub fn mark_local_config_replaced(&self) {
        self.guard.mark_local_config_replaced();
    }
}

async fn run_auto_sync_upload(
    db: &crate::database::Database,
    app: &AppHandle,
    final_attempt: bool,
    burst_epoch: u64,
) -> Result<(), AppError> {
    // Settings are read under the lock so the divergence check sees the remote
    // hash recorded by a manual sync that finished while this flush was waiting.
    auto_sync::run_auto_upload_locked(&CHANNEL, TARGET.tag, burst_epoch, async {
        let Some(mut sync_settings) = settings::get_webdav_sync_settings() else {
            return Ok(());
        };
        if !should_run_auto_sync(Some(&sync_settings)) {
            return Ok(());
        }

        let result =
            webdav_sync_service::upload(db, &mut sync_settings, UploadMode::IfRemoteUnchanged)
                .await;
        auto_sync::finish_auto_upload(
            app,
            &TARGET,
            &mut sync_settings.status,
            result,
            final_attempt,
        )
    })
    .await
}

pub fn notify_db_changed(table: &str) {
    CHANNEL.notify(table);
}

pub fn start_worker(db: Arc<crate::database::Database>, app: AppHandle) {
    let Some(rx) = CHANNEL.open() else {
        return;
    };

    tauri::async_runtime::spawn(async move {
        auto_sync::run_worker_loop(
            rx,
            TARGET.tag,
            &auto_sync::AUTO_SYNC_RETRY_BACKOFF,
            || CHANNEL.replaced_epoch(),
            |final_attempt, burst_epoch| {
                run_auto_sync_upload(&db, &app, final_attempt, burst_epoch)
            },
        )
        .await;
    });
}
