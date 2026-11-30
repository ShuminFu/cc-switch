//! Test-only global logger that records log lines while a capture is active
//! (SEC-06 log-capture tests).
//!
//! The `log` crate allows one logger per process; nothing else in the unit
//! test binary installs one, so this installs itself on first use. Records
//! are formatted exactly as the real log line body (`args`) plus the target,
//! and are only kept while at least one [`Capture`] is alive, so the rest of
//! the test suite does not accumulate output.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, Once};

static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static INSTALL: Once = Once::new();

struct CaptureLogger;

impl log::Log for CaptureLogger {
    fn enabled(&self, _metadata: &log::Metadata) -> bool {
        ACTIVE.load(Ordering::Relaxed) > 0
    }

    fn log(&self, record: &log::Record) {
        if ACTIVE.load(Ordering::Relaxed) == 0 {
            return;
        }
        let line = format!(
            "[{}] {}: {}",
            record.level(),
            record.target(),
            record.args()
        );
        if let Ok(mut lines) = LINES.lock() {
            lines.push(line);
        }
    }

    fn flush(&self) {}
}

/// While alive, every log record (all levels) is captured.
pub(crate) struct Capture {
    start: usize,
}

impl Capture {
    pub(crate) fn start() -> Self {
        INSTALL.call_once(|| {
            if log::set_logger(&CaptureLogger).is_ok() {
                log::set_max_level(log::LevelFilter::Trace);
            }
        });
        let start = LINES.lock().map(|l| l.len()).unwrap_or(0);
        ACTIVE.fetch_add(1, Ordering::SeqCst);
        Self { start }
    }

    /// Lines logged since this capture started (from any thread).
    pub(crate) fn lines(&self) -> Vec<String> {
        LINES
            .lock()
            .map(|l| l[self.start.min(l.len())..].to_vec())
            .unwrap_or_default()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if ACTIVE.fetch_sub(1, Ordering::SeqCst) == 1 {
            if let Ok(mut lines) = LINES.lock() {
                lines.clear();
            }
        }
    }
}
