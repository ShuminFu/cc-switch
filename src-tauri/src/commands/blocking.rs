//! FIX-35: keep blocking command work off the main thread.
//!
//! Tauri runs a synchronous `#[tauri::command] fn` on the main (UI) thread,
//! so a command that reads thousands of files or hits SQLite freezes the
//! window for as long as it runs. Every command that does I/O is an
//! `async fn` instead (Tauri runs those on its async runtime) and wraps its
//! blocking body in [`run_blocking`], which tells the runtime the worker is
//! busy so other tasks are moved off it meanwhile.
//!
//! The guard test below fails when a new synchronous command appears outside
//! [`ALLOWED_SYNC_COMMANDS`].

/// Run blocking command work.
///
/// On a multi-threaded runtime (Tauri's) this is `block_in_place`: the body
/// may borrow the command's `State` and arguments (no `'static` bound, unlike
/// `spawn_blocking`) and other tasks keep running on the remaining workers.
/// Elsewhere (tests on a current-thread runtime, or no runtime) it simply runs
/// the body.
pub(crate) fn run_blocking<T>(f: impl FnOnce() -> T) -> T {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(f)
        }
        _ => f(),
    }
}

/// Commands that may stay synchronous: trivial in-memory getters and window
/// management that belongs on the main thread.
#[cfg(test)]
const ALLOWED_SYNC_COMMANDS: &[&str] = &[
    "enter_lightweight_mode",
    "exit_lightweight_mode",
    "is_lightweight_mode",
    "take_pending_deeplink",
    "parse_deeplink",
    "get_upstream_proxy_status",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn command_sources() -> Vec<(std::path::PathBuf, String)> {
        fn walk(dir: &std::path::Path, out: &mut Vec<(std::path::PathBuf, String)>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    out.push((path, text));
                }
            }
        }
        let mut out = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands"),
            &mut out,
        );
        out
    }

    /// Names of `#[tauri::command]` fns declared without `async`.
    fn sync_commands(source: &str) -> Vec<String> {
        let lines: Vec<&str> = source.lines().collect();
        let mut out = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            if line.trim() != "#[tauri::command]" {
                continue;
            }
            let decl = lines[i + 1..]
                .iter()
                .map(|l| l.trim())
                .find(|l| !l.starts_with("#[") && !l.starts_with("//") && !l.is_empty());
            if let Some(decl) = decl {
                if let Some(rest) = decl.strip_prefix("pub fn ") {
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    out.push(name);
                }
            }
        }
        out
    }

    /// FIX-35 guard: no new synchronous command outside the allow-list.
    #[test]
    fn commands_doing_io_are_async() {
        let mut offenders = Vec::new();
        let mut total_commands = 0;
        for (path, source) in command_sources() {
            total_commands += source.matches("#[tauri::command]").count();
            for name in sync_commands(&source) {
                if !ALLOWED_SYNC_COMMANDS.contains(&name.as_str()) {
                    offenders.push(format!("{} ({})", name, path.display()));
                }
            }
        }
        assert!(
            total_commands > 250,
            "scan found only {total_commands} commands"
        );
        assert!(
            offenders.is_empty(),
            "synchronous #[tauri::command] fns block the UI thread; make them `async` and \
             wrap the body in `run_blocking` (or allow-list a trivial getter): {offenders:#?}"
        );
    }

    #[test]
    fn sync_command_scanner_finds_sync_and_skips_async() {
        let src = "#[tauri::command]\n#[allow(x)]\npub fn a() {}\n#[tauri::command]\npub async fn b() {}\n";
        assert_eq!(sync_commands(src), vec!["a".to_string()]);
    }

    /// `run_blocking` moves work off the async worker on a multi-threaded
    /// runtime, so a long command does not stall other tasks.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn run_blocking_keeps_other_tasks_running() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;
        let ticks = Arc::new(AtomicU32::new(0));
        let ticker = {
            let ticks = ticks.clone();
            tokio::spawn(async move {
                while ticks.load(Ordering::SeqCst) < 10 {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    ticks.fetch_add(1, Ordering::SeqCst);
                }
            })
        };
        // The blocking body only finishes once the ticker has made progress,
        // which it can only do if run_blocking left the async workers free
        // (QA-12: waits on a condition, bounded, instead of a fixed sleep).
        let value = run_blocking(|| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while ticks.load(Ordering::SeqCst) < 10 && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            42
        });
        assert_eq!(value, 42);
        assert!(ticks.load(Ordering::SeqCst) >= 10, "other tasks stalled");
        ticker.await.unwrap();
    }

    #[test]
    fn run_blocking_runs_inline_without_a_runtime() {
        assert_eq!(run_blocking(|| 7), 7);
    }

    /// FIX-35 AC measurement: a session-usage sync of 10k files runs as an
    /// async command, so the runtime keeps serving other work (other IPC
    /// commands, events) while it runs; Tauri's main/UI thread is not
    /// involved at all. Prints the sync time and the longest stall of a 5 ms
    /// ticker running alongside.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "measurement: writes 10k session files"]
    #[serial_test::serial]
    async fn session_usage_sync_of_10k_files_keeps_runtime_responsive() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use tauri::Manager;

        let home = tempfile::tempdir().unwrap();
        let prev = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let projects = home.path().join(".claude").join("projects").join("bench");
        std::fs::create_dir_all(&projects).unwrap();
        const FILES: usize = 10_000;
        for i in 0..FILES {
            let line = format!(
                r#"{{"type":"assistant","message":{{"id":"msg_{i}","model":"claude-opus-4-6","usage":{{"input_tokens":3,"output_tokens":150,"cache_read_input_tokens":5,"cache_creation_input_tokens":10}},"stop_reason":"end_turn"}},"timestamp":"2026-04-05T12:00:00Z","sessionId":"s{i}"}}"#
            );
            std::fs::write(projects.join(format!("s{i}.jsonl")), format!("{line}\n")).unwrap();
        }

        let db = Arc::new(crate::database::Database::memory().unwrap());
        let app = tauri::test::mock_app();
        app.manage(crate::store::AppState::new(db));

        let stop = Arc::new(AtomicBool::new(false));
        let ticker = {
            let stop = stop.clone();
            tokio::spawn(async move {
                let mut longest = std::time::Duration::ZERO;
                let mut last = std::time::Instant::now();
                while !stop.load(Ordering::Relaxed) {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    longest = longest.max(last.elapsed());
                    last = std::time::Instant::now();
                }
                longest
            })
        };
        let started = std::time::Instant::now();
        let result = super::super::usage::sync_session_usage(app.state())
            .await
            .unwrap();
        let elapsed = started.elapsed();
        stop.store(true, Ordering::Relaxed);
        let longest_stall = ticker.await.unwrap();
        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        println!(
            "FIX-35: sync_session_usage scanned {} files ({} imported) in {:.0} ms; \
             longest stall of a concurrent 5 ms ticker: {:.1} ms",
            result.files_scanned,
            result.imported,
            elapsed.as_secs_f64() * 1000.0,
            longest_stall.as_secs_f64() * 1000.0
        );
        assert!(result.files_scanned as usize >= FILES);
        assert!(longest_stall < std::time::Duration::from_millis(250));
    }
}
