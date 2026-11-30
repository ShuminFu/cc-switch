//! ccswitch:// 深链接入口（REF-15：从 lib.rs::run() 拆出）。
//!
//! 单实例转发的启动参数与 `on_open_url` 回调都汇入 [`handle_deeplink_url`]。

use tauri::{Emitter, Manager};

/// 日志用：只保留 scheme、host、path 与查询参数名，丢弃参数值（可能含 API Key）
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
    if !url_str.starts_with("ccswitch://") {
        return false;
    }

    let redacted_url = redact_url_for_log(url_str);
    log::info!("✓ Deep link URL detected from {source}: {redacted_url}");
    log::debug!("Deep link URL (raw) from {source}: {url_str}");

    match crate::deeplink::parse_deeplink_url(url_str) {
        Ok(request) => {
            log::info!(
                "✓ Successfully parsed deep link: resource={}, app={:?}, name={:?}",
                request.resource,
                request.app,
                request.name
            );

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
                        crate::linux_fix::nudge_main_window(window.clone());
                    }
                    log::info!("✓ Window shown and focused");
                }
            }
        }
        Err(e) => {
            log::error!("✗ Failed to parse deep link URL: {e}");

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

#[cfg(test)]
mod tests {
    use super::redact_url_for_log;

    #[test]
    fn redaction_keeps_only_query_keys() {
        assert_eq!(
            redact_url_for_log(
                "ccswitch://v1/import?resource=provider&apiKey=sk-secret&name=x&apiKey=2"
            ),
            "ccswitch://v1/import?[keys:apiKey,name,resource]"
        );
        assert_eq!(
            redact_url_for_log("https://example.com/path"),
            "https://example.com/path"
        );
    }

    #[test]
    fn unparseable_urls_drop_query_and_fragment() {
        assert_eq!(
            redact_url_for_log("not a url?token=abc#frag"),
            "not a url?[redacted]"
        );
        assert_eq!(redact_url_for_log("plain#frag"), "plain");
    }
}
