//! FIX-37: restore taken-over live configs when the OS ends the app.
//!
//! The tray "Quit" path cleans up in `handle_run_event`. Other ways the process
//! ends used to skip that, leaving CLIs pointed at a dead proxy until the next
//! start:
//!
//! - **SIGTERM / SIGHUP / SIGINT** (unix: `kill`, logout, systemd, terminal
//!   closed): a signal task runs the same cleanup, then exits.
//! - **Windows `WM_ENDSESSION`** (shutdown / logoff / Restart Manager) and
//!   **macOS `applicationWillTerminate`**: tao turns both into its loop-destroyed
//!   event, which Tauri reports as `RunEvent::Exit`; the cleanup runs there,
//!   synchronously and time-boxed, before the process goes away.
//!
//! Startup recovery stays the safety net for anything that still slips through
//! (power loss, SIGKILL).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::store::AppState;

/// Set once the exit cleanup ran, so the paths above never run it twice.
static CLEANUP_DONE: AtomicBool = AtomicBool::new(false);
/// Set on `app.restart()`: the new instance takes over again; no restore.
static RESTARTING: AtomicBool = AtomicBool::new(false);

/// How long shutdown waits for the cleanup. Windows gives an app a few seconds
/// after `WM_ENDSESSION`.
const SHUTDOWN_CLEANUP_TIMEOUT: Duration = Duration::from_secs(3);

pub(crate) fn mark_restarting() {
    RESTARTING.store(true, Ordering::SeqCst);
}

pub(crate) fn mark_cleanup_done() {
    CLEANUP_DONE.store(true, Ordering::SeqCst);
}

/// Restore taken-over live configs (keeping the proxy state for the next
/// start) or stop a plain running proxy, then flush queued usage logs.
pub(crate) async fn cleanup_state(state: &AppState) {
    let proxy_service = &state.proxy_service;

    // 退出时也需要兜底：代理可能已崩溃/未运行，但 Live 接管残留仍在（占位符/备份）。
    let has_backups = match crate::commands::run_blocking(|| state.db.has_any_live_backup()) {
        Ok(v) => v,
        Err(e) => {
            log::error!("退出时检查 Live 备份失败: {e}");
            false
        }
    };
    let live_taken_over = proxy_service.detect_takeover_in_live_configs();

    if has_backups || live_taken_over {
        log::info!("检测到接管残留，开始恢复 Live 配置（保留代理状态）...");
        // 使用 keep_state 版本，保留 settings 表中的代理状态
        if let Err(e) = proxy_service.stop_with_restore_keep_state().await {
            log::error!("退出时恢复 Live 配置失败: {e}");
        } else {
            log::info!("已恢复 Live 配置（代理状态已保留，下次启动将自动恢复）");
        }
    } else if proxy_service.is_running().await {
        // 非接管模式：代理在运行则仅停止代理
        log::info!("检测到代理服务器正在运行，开始停止...");
        if let Err(e) = proxy_service.stop().await {
            log::error!("退出时停止代理失败: {e}");
        }
    }
    state.db.flush_usage_logs();
    mark_cleanup_done();
}

/// `RunEvent::Exit`: the event loop is going away (Windows `WM_ENDSESSION`,
/// macOS `applicationWillTerminate`, ...). Run the cleanup unless the tray quit
/// path already did or the app is restarting.
pub(crate) fn cleanup_on_loop_exit(app_handle: &tauri::AppHandle) {
    use tauri::Manager;
    if CLEANUP_DONE.load(Ordering::SeqCst) || RESTARTING.load(Ordering::SeqCst) {
        return;
    }
    let Some(state) = app_handle.try_state::<AppState>() else {
        return;
    };
    log::info!("event loop exiting (OS shutdown / logoff / terminate): restoring live configs");
    let state: &AppState = state.inner();
    let finished = tauri::async_runtime::block_on(async {
        tokio::time::timeout(SHUTDOWN_CLEANUP_TIMEOUT, cleanup_state(state)).await
    });
    if finished.is_err() {
        log::warn!("exit cleanup timed out; startup recovery will finish it");
    }
}

/// The termination signals the app reacts to (unix).
#[cfg(unix)]
pub(crate) struct TerminationSignals {
    term: tokio::signal::unix::Signal,
    hup: tokio::signal::unix::Signal,
    int: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl TerminationSignals {
    /// Install the handlers. Must run inside a Tokio runtime.
    pub(crate) fn install() -> std::io::Result<Self> {
        use tokio::signal::unix::{signal, SignalKind};
        Ok(Self {
            term: signal(SignalKind::terminate())?,
            hup: signal(SignalKind::hangup())?,
            int: signal(SignalKind::interrupt())?,
        })
    }

    /// Wait for the first signal; returns its name.
    pub(crate) async fn recv(&mut self) -> &'static str {
        tokio::select! {
            _ = self.term.recv() => "SIGTERM",
            _ = self.hup.recv() => "SIGHUP",
            _ = self.int.recv() => "SIGINT",
        }
    }
}

/// Unix: on SIGTERM / SIGHUP / SIGINT, restore live configs, flush, exit.
pub(crate) fn spawn_signal_handler(app_handle: tauri::AppHandle) {
    #[cfg(unix)]
    tauri::async_runtime::spawn(async move {
        use tauri::Manager;
        let mut signals = match TerminationSignals::install() {
            Ok(s) => s,
            Err(e) => {
                log::warn!("could not install termination signal handlers: {e}");
                return;
            }
        };
        let name = signals.recv().await;
        log::info!("received {name}: restoring live configs before exit");
        if let Some(state) = app_handle.try_state::<AppState>() {
            if tokio::time::timeout(SHUTDOWN_CLEANUP_TIMEOUT, cleanup_state(state.inner()))
                .await
                .is_err()
            {
                log::warn!("signal cleanup timed out; startup recovery will finish it");
            }
        }
        crate::remove_tray_icon_before_exit(&app_handle);
        std::process::exit(0);
    });
    #[cfg(not(unix))]
    let _ = app_handle;
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::app_config::AppType;
    use crate::database::Database;
    use crate::provider::Provider;
    use serde_json::json;
    use std::sync::Arc;

    /// FIX-37 AC: a SIGTERM while takeover is active restores the live config.
    #[test]
    #[serial_test::serial]
    fn fix37_sigterm_during_takeover_restores_live_configs() {
        let home = tempfile::tempdir().expect("tempdir");
        let saved: Vec<_> = ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"]
            .iter()
            .map(|k| (*k, std::env::var_os(k)))
            .collect();
        for (k, _) in &saved {
            std::env::set_var(k, home.path());
        }
        crate::settings::reload_settings().expect("settings");

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("runtime");
        rt.block_on(async {
            let db = Arc::new(Database::memory().expect("db"));
            let mut cfg =
                crate::commands::run_blocking(|| db.get_proxy_config()).expect("proxy config");
            cfg.listen_port = 0;
            crate::commands::run_blocking(|| db.update_proxy_config(cfg)).expect("ephemeral port");
            let state = AppState::new(db.clone());

            let settings = json!({"env": {
                "ANTHROPIC_BASE_URL": "https://real.example",
                "ANTHROPIC_AUTH_TOKEN": "sk-real"
            }});
            let p = Provider::with_id("p".into(), "P".into(), settings.clone(), None);
            db.save_provider("claude", &p).expect("provider");
            db.set_current_provider("claude", "p").expect("current");
            crate::settings::set_current_provider(&AppType::Claude, Some("p")).expect("local");
            let live_path = crate::config::get_claude_settings_path();
            crate::config::write_json_file(&live_path, &settings).expect("seed live");

            state
                .proxy_service
                .set_takeover_for_app("claude", true)
                .await
                .expect("takeover");
            let taken = std::fs::read_to_string(&live_path).expect("live");
            assert!(!taken.contains("https://real.example"), "{taken}");

            let mut signals = TerminationSignals::install().expect("handlers");
            // SAFETY: sends SIGTERM to this process; the handler above catches it.
            unsafe {
                libc::kill(libc::getpid(), libc::SIGTERM);
            }
            let name = tokio::time::timeout(Duration::from_secs(5), signals.recv())
                .await
                .expect("signal delivered");
            assert_eq!(name, "SIGTERM");
            cleanup_state(&state).await;

            let restored: serde_json::Value =
                crate::config::read_json_file(&live_path).expect("restored");
            assert_eq!(
                restored["env"]["ANTHROPIC_BASE_URL"],
                "https://real.example"
            );
            assert_eq!(restored["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-real");
            assert!(!state.proxy_service.is_running().await, "proxy stopped");
        });
        CLEANUP_DONE.store(false, Ordering::SeqCst);

        for (k, v) in saved {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
        let _ = crate::settings::reload_settings();
    }
}
