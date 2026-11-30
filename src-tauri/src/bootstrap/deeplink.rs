//! Deep-link handling (REF-06).

use crate::*;

/// A deep link the app was launched with (cold start), kept until the
/// frontend's import dialog is mounted and asks for it. Events emitted before
/// the webview listens are lost, so a cold-start link cannot rely on them.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PendingDeepLink {
    Import {
        request: Box<crate::deeplink::DeepLinkImportRequest>,
    },
    Error {
        url: String,
        error: String,
    },
}

static PENDING_DEEPLINK: std::sync::Mutex<Option<PendingDeepLink>> = std::sync::Mutex::new(None);

/// Take (and clear) the cold-start deep link, if any.
pub(crate) fn take_pending_deeplink() -> Option<PendingDeepLink> {
    PENDING_DEEPLINK
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
}

/// Remember the first `ccswitch://` URL among `urls` as the pending deep link.
/// Returns whether one was found.
pub(crate) fn stash_launch_deeplink<'a>(urls: impl IntoIterator<Item = &'a str>) -> bool {
    for url in urls {
        let Some(parsed) = parse_deeplink_for_handling(url, "launch args") else {
            continue;
        };
        let pending = match parsed {
            Ok(request) => PendingDeepLink::Import {
                request: Box::new(request),
            },
            Err(e) => PendingDeepLink::Error {
                url: redact_url_for_log(url),
                error: e.to_string(),
            },
        };
        if let Ok(mut slot) = PENDING_DEEPLINK.lock() {
            *slot = Some(pending);
        }
        return true;
    }
    false
}

pub(crate) fn redact_url_for_log(url_str: &str) -> String {
    match url::Url::parse(url_str) {
        Ok(url) => {
            let mut output = format!("{}://", url.scheme());
            if let Some(host) = url.host_str() {
                output.push_str(host);
            }
            output.push_str(url.path());

            let mut keys: Vec<String> = url.query_pairs().map(|(k, _)| k.to_string()).collect();
            keys.sort();
            keys.dedup();

            if !keys.is_empty() {
                output.push_str("?[keys:");
                output.push_str(&keys.join(","));
                output.push(']');
            }

            output
        }
        Err(_) => {
            let base = url_str.split('#').next().unwrap_or(url_str);
            match base.split_once('?') {
                Some((prefix, _)) => format!("{prefix}?[redacted]"),
                None => base.to_string(),
            }
        }
    }
}

/// 识别并解析 ccswitch:// 深链接，只记录脱敏后的日志（SEC-06）。
/// 不是 ccswitch:// 链接时返回 `None`。
pub(crate) fn parse_deeplink_for_handling(
    url_str: &str,
    source: &str,
) -> Option<Result<crate::deeplink::DeepLinkImportRequest, crate::error::AppError>> {
    if !url_str.starts_with("ccswitch://") {
        return None;
    }

    let redacted_url = redact_url_for_log(url_str);
    log::info!("✓ Deep link URL detected from {source}: {redacted_url}");

    let parsed = crate::deeplink::parse_deeplink_url(url_str);
    match &parsed {
        Ok(request) => log::info!(
            "✓ Successfully parsed deep link: resource={}, app={:?}, name={:?}",
            request.resource,
            request.app,
            request.name
        ),
        Err(e) => log::error!(
            "✗ Failed to parse deep link URL: {}",
            crate::log_redact::redact_secrets(&e.to_string())
        ),
    }
    Some(parsed)
}

/// 统一处理 ccswitch:// 深链接 URL
///
/// - 解析 URL
/// - 向前端发射 `deeplink-import` / `deeplink-error` 事件
/// - 可选：在成功时聚焦主窗口
pub(crate) fn handle_deeplink_url(
    app: &tauri::AppHandle,
    url_str: &str,
    focus_main_window: bool,
    source: &str,
) -> bool {
    let Some(parsed) = parse_deeplink_for_handling(url_str, source) else {
        return false;
    };

    match parsed {
        Ok(request) => {
            if let Err(e) = app.emit("deeplink-import", &request) {
                log::error!("✗ Failed to emit deeplink-import event: {e}");
            } else {
                log::info!("✓ Emitted deeplink-import event to frontend");
            }

            if focus_main_window {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.unminimize();
                    let _ = window.show();
                    let _ = window.set_focus();
                    #[cfg(target_os = "linux")]
                    {
                        linux_fix::nudge_main_window(window.clone());
                    }
                    log::info!("✓ Window shown and focused");
                }
            }
        }
        Err(e) => {
            if let Err(emit_err) = app.emit(
                "deeplink-error",
                serde_json::json!({
                    "url": url_str,
                    "error": e.to_string()
                }),
            ) {
                log::error!("✗ Failed to emit deeplink-error event: {emit_err}");
            }
        }
    }

    true
}

/// 注册 deep-link URL 处理器（REF-06）
pub(crate) fn register_deep_link_handlers(app: &tauri::App) {
    // 注册 deep-link URL 处理器（使用正确的 DeepLinkExt API）
    log::info!("=== Registering deep-link URL handler ===");

    // Linux 和 Windows 调试模式需要显式注册
    #[cfg(any(target_os = "linux", all(debug_assertions, windows)))]
    {
        #[cfg(target_os = "linux")]
        {
            // Use Tauri's path API to get correct path (includes app identifier)
            // tauri-plugin-deep-link writes to: ~/.local/share/com.ccswitch.desktop/applications/cc-switch-handler.desktop
            // Only register if .desktop file doesn't exist to avoid overwriting user customizations
            let should_register = app
                .path()
                .data_dir()
                .map(|d| !d.join("applications/cc-switch-handler.desktop").exists())
                .unwrap_or(true);

            if should_register {
                if let Err(e) = app.deep_link().register_all() {
                    log::error!("✗ Failed to register deep link schemes: {}", e);
                } else {
                    log::info!("✓ Deep link schemes registered (Linux)");
                }
            } else {
                log::info!("⊘ Deep link handler already exists, skipping registration");
            }
        }

        #[cfg(all(debug_assertions, windows))]
        {
            if let Err(e) = app.deep_link().register_all() {
                log::error!("✗ Failed to register deep link schemes: {}", e);
            } else {
                log::info!("✓ Deep link schemes registered (Windows debug)");
            }
        }
    }

    // 注册 URL 处理回调（所有平台通用）
    app.deep_link().on_open_url({
        let app_handle = app.handle().clone();
        move |event| {
            log::info!("=== Deep Link Event Received (on_open_url) ===");
            let urls = event.urls();
            log::info!("Received {} URL(s)", urls.len());

            if crate::lightweight::is_lightweight_mode() {
                if let Err(e) = crate::lightweight::exit_lightweight_mode(&app_handle) {
                    log::error!("退出轻量模式重建窗口失败: {e}");
                }
            }

            for (i, url) in urls.iter().enumerate() {
                let url_str = url.as_str();
                log::debug!("  URL[{i}]: {}", redact_url_for_log(url_str));

                if handle_deeplink_url(&app_handle, url_str, true, "on_open_url") {
                    break; // Process only first ccswitch:// URL
                }
            }
        }
    });
    log::info!("✓ Deep-link URL handler registered");

    // Cold start: the link the app was launched with (argv on Linux/Windows,
    // the launch event on macOS) does not go through on_open_url / the
    // single-instance callback. Keep it for the import dialog.
    match app.deep_link().get_current() {
        Ok(Some(urls)) => {
            if stash_launch_deeplink(urls.iter().map(|u| u.as_str())) {
                log::info!("✓ Deep link from launch arguments kept for the import dialog");
            }
        }
        Ok(None) => {}
        Err(e) => log::warn!("读取启动深链接失败: {e}"),
    }
}

#[cfg(test)]
mod pending_tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn launch_deeplink_is_kept_until_taken_once() {
        let _ = take_pending_deeplink();
        assert!(!stash_launch_deeplink(["--flag", "https://example.com"]));
        assert!(take_pending_deeplink().is_none());

        let url = "ccswitch://v1/import?resource=provider&app=claude&name=Cold&endpoint=https%3A%2F%2Fapi.example.com&apiKey=sk-cold&enabled=false";
        assert!(stash_launch_deeplink(["--flag", url]));
        match take_pending_deeplink() {
            Some(PendingDeepLink::Import { request }) => {
                assert_eq!(request.name.as_deref(), Some("Cold"));
            }
            other => panic!("expected an import, got {other:?}"),
        }
        assert!(take_pending_deeplink().is_none(), "taken only once");
    }

    #[test]
    #[serial_test::serial]
    fn malformed_launch_deeplink_is_kept_as_a_redacted_error() {
        let _ = take_pending_deeplink();
        assert!(stash_launch_deeplink([
            "ccswitch://v1/import?resource=bogus&apiKey=sk-secret"
        ]));
        match take_pending_deeplink() {
            Some(PendingDeepLink::Error { url, .. }) => {
                assert!(!url.contains("sk-secret"), "{url}");
            }
            other => panic!("expected an error, got {other:?}"),
        }
    }
}
