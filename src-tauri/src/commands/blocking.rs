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
        let ticker = tokio::spawn(async {
            let mut ticks = 0u32;
            let started = std::time::Instant::now();
            while started.elapsed() < std::time::Duration::from_millis(300) {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                ticks += 1;
            }
            ticks
        });
        let value = run_blocking(|| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            42
        });
        assert_eq!(value, 42);
        assert!(ticker.await.unwrap() >= 10);
    }

    #[test]
    fn run_blocking_runs_inline_without_a_runtime() {
        assert_eq!(run_blocking(|| 7), 7);
    }
}
