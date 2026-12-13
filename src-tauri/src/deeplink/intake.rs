//! Single intake point for ccswitch:// URLs from every source (plugin
//! `on_open_url`, which also carries macOS `RunEvent::Opened`; single-instance
//! CLI args; the cold-start `get_current()` read).
//!
//! Parsed requests are queued here and pulled by the frontend with
//! `take_pending_deeplinks`, so links that arrive before the import dialog
//! listens are not lost. Identical URLs seen within [`DEDUPE_WINDOW`] are
//! dropped. Nothing here logs a URL other than through
//! [`redact_url_for_log`].

use super::{parse_deeplink_url, DeepLinkImportRequest};
use crate::url_redact::redact_url_for_log;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Identical URLs arriving within this window are treated as one click.
pub const DEDUPE_WINDOW: Duration = Duration::from_secs(2);

/// Upper bound on queued entries, so a link flood cannot grow memory.
const MAX_PENDING: usize = 32;

/// One queued deep-link outcome, in arrival order.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PendingDeeplink {
    Import {
        request: Box<DeepLinkImportRequest>,
    },
    /// `url` is always the redacted form.
    Error {
        url: String,
        error: String,
    },
}

/// What [`PendingDeeplinks::intake`] did with a URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntakeOutcome {
    /// Not a ccswitch:// URL; ignored.
    NotDeeplink,
    /// Same URL already seen within the dedupe window; dropped.
    Duplicate,
    /// Parsed and queued as an import request.
    Queued,
    /// Parse failed; an error entry was queued.
    QueuedError,
}

#[derive(Default)]
struct Inner {
    queue: VecDeque<PendingDeeplink>,
    recent: Vec<(String, Instant)>,
}

/// Managed state holding deep-link requests until the frontend takes them.
#[derive(Default)]
pub struct PendingDeeplinks {
    inner: Mutex<Inner>,
}

impl PendingDeeplinks {
    /// Parse `url` and queue the result. `source` names the caller for logs.
    pub fn intake(&self, url: &str, source: &str, now: Instant) -> IntakeOutcome {
        if !url.starts_with("ccswitch://") {
            return IntakeOutcome::NotDeeplink;
        }
        let redacted = redact_url_for_log(url);

        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner
            .recent
            .retain(|(_, seen)| now.saturating_duration_since(*seen) < DEDUPE_WINDOW);
        if inner.recent.iter().any(|(seen_url, _)| seen_url == url) {
            log::info!("Deep link from {source} ignored (duplicate within 2s): {redacted}");
            return IntakeOutcome::Duplicate;
        }
        inner.recent.push((url.to_string(), now));

        log::info!("Deep link URL received from {source}: {redacted}");
        let (entry, outcome) = match parse_deeplink_url(url) {
            Ok(request) => {
                log::info!(
                    "Parsed deep link: resource={}, app={:?}",
                    request.resource,
                    request.app
                );
                (
                    PendingDeeplink::Import {
                        request: Box::new(request),
                    },
                    IntakeOutcome::Queued,
                )
            }
            Err(e) => {
                log::error!("Failed to parse deep link {redacted}: {e}");
                (
                    PendingDeeplink::Error {
                        url: redacted,
                        error: e.to_string(),
                    },
                    IntakeOutcome::QueuedError,
                )
            }
        };

        if inner.queue.len() >= MAX_PENDING {
            inner.queue.pop_front();
        }
        inner.queue.push_back(entry);
        outcome
    }

    /// Remove and return every queued entry, oldest first.
    pub fn take_all(&self) -> Vec<PendingDeeplink> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.queue.drain(..).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    const SECRET: &str = "sk-intake-capture-7f3a";

    fn provider_url(name: &str) -> String {
        format!(
            "ccswitch://v1/import?resource=provider&app=claude&name={name}\
             &endpoint=https%3A%2F%2Fapi.example.com&apiKey={SECRET}\
             &usageAccessToken={SECRET}"
        )
    }

    struct CaptureLogger;
    static CAPTURED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    impl log::Log for CaptureLogger {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, record: &log::Record) {
            CAPTURED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(record.args().to_string());
        }
        fn flush(&self) {}
    }

    fn install_capture_logger() {
        static INIT: OnceLock<()> = OnceLock::new();
        INIT.get_or_init(|| {
            let _ = log::set_boxed_logger(Box::new(CaptureLogger));
            log::set_max_level(log::LevelFilter::Trace);
        });
    }

    #[test]
    fn queues_until_taken_in_arrival_order() {
        let pending = PendingDeeplinks::default();
        let now = Instant::now();
        assert_eq!(
            pending.intake(&provider_url("First"), "get_current", now),
            IntakeOutcome::Queued
        );
        assert_eq!(
            pending.intake(&provider_url("Second"), "on_open_url", now),
            IntakeOutcome::Queued
        );

        let taken = pending.take_all();
        let names: Vec<_> = taken
            .iter()
            .map(|e| match e {
                PendingDeeplink::Import { request } => request.name.clone().unwrap(),
                PendingDeeplink::Error { .. } => panic!("unexpected error entry"),
            })
            .collect();
        assert_eq!(names, vec!["First", "Second"]);
        assert!(pending.take_all().is_empty());
    }

    #[test]
    fn identical_url_within_window_is_dropped_once() {
        let pending = PendingDeeplinks::default();
        let url = provider_url("Dup");
        let t0 = Instant::now();
        assert_eq!(
            pending.intake(&url, "on_open_url", t0),
            IntakeOutcome::Queued
        );
        // macOS: same click re-delivered, e.g. Opened + plugin event.
        assert_eq!(
            pending.intake(&url, "on_open_url", t0 + Duration::from_millis(300)),
            IntakeOutcome::Duplicate
        );
        assert_eq!(pending.take_all().len(), 1);

        // A deliberate second click after the window is a new request.
        assert_eq!(
            pending.intake(
                &url,
                "on_open_url",
                t0 + DEDUPE_WINDOW + Duration::from_millis(1)
            ),
            IntakeOutcome::Queued
        );
    }

    #[test]
    fn non_ccswitch_args_are_ignored() {
        let pending = PendingDeeplinks::default();
        assert_eq!(
            pending.intake("/usr/bin/cc-switch", "single_instance args", Instant::now()),
            IntakeOutcome::NotDeeplink
        );
        assert!(pending.take_all().is_empty());
    }

    #[test]
    fn parse_errors_queue_a_redacted_error_entry() {
        let pending = PendingDeeplinks::default();
        let url = format!("ccswitch://v1/import?resource=bogus&apiKey={SECRET}");
        assert_eq!(
            pending.intake(&url, "on_open_url", Instant::now()),
            IntakeOutcome::QueuedError
        );
        match &pending.take_all()[..] {
            [PendingDeeplink::Error { url, error }] => {
                assert_eq!(url, "ccswitch://v1/import?[keys:apiKey,resource]");
                assert!(!error.contains(SECRET));
            }
            other => panic!("unexpected entries: {other:?}"),
        }
    }

    #[test]
    fn no_log_line_contains_url_secrets_for_any_source() {
        install_capture_logger();
        let pending = PendingDeeplinks::default();
        let now = Instant::now();
        let ok = provider_url("Logged");
        let bad = format!("ccswitch://v1/import?resource=nope&apiKey={SECRET}&config={SECRET}");
        for source in ["on_open_url", "single_instance args", "get_current"] {
            pending.intake(&ok, source, now);
            pending.intake(&ok, source, now); // duplicate path logs too
            pending.intake(&bad, source, now + DEDUPE_WINDOW * 2);
        }

        let captured = CAPTURED.lock().unwrap_or_else(|e| e.into_inner());
        assert!(
            captured
                .iter()
                .any(|line| line.contains("ccswitch://v1/import?[keys:")),
            "expected redacted deep-link log lines, got {captured:?}"
        );
        for line in captured.iter() {
            assert!(!line.contains(SECRET), "secret leaked into log: {line}");
        }
    }
}
