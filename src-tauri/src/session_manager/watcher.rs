//! 会话目录监听（SESS-08）
//!
//! 监听各 CLI 的会话目录，变更后防抖 500 ms 再向前端发 `sessions-changed`，
//! 前端据此刷新会话列表（不再依赖窗口聚焦时的整体重扫）。重扫本身有
//! (mtime, size) 解析缓存（SESS-02），只会重新解析真正变化的文件。

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter};

pub const SESSIONS_CHANGED_EVENT: &str = "sessions-changed";

static WATCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 会话文件有变化时通知后端的其它消费者（USE-06：用量同步与 SESS-08 共用同一个监听器）
pub fn changes() -> &'static tokio::sync::Notify {
    static NOTIFY: std::sync::OnceLock<tokio::sync::Notify> = std::sync::OnceLock::new();
    NOTIFY.get_or_init(tokio::sync::Notify::new)
}

/// 监听器是否在运行（失败时用量同步回退到原来的 60 s 轮询）
pub fn is_watching() -> bool {
    WATCHING.load(std::sync::atomic::Ordering::Relaxed)
}
const DEBOUNCE: Duration = Duration::from_millis(500);

/// 需要监听的会话根目录（只返回已存在的目录）
pub fn watched_roots() -> Vec<PathBuf> {
    let mut roots = vec![
        crate::config::get_claude_config_dir().join("projects"),
        crate::gemini_config::get_gemini_dir().join("tmp"),
        crate::openclaw_config::get_openclaw_dir().join("agents"),
    ];
    roots.extend(super::providers::codex::session_roots());
    roots.extend(super::providers::grokbuild::session_roots());
    roots.retain(|p| p.is_dir());
    roots.sort();
    roots.dedup();
    roots
}

/// 只关心会话文件本身的增删改（忽略纯访问事件）
fn is_relevant(event: &notify::Event) -> bool {
    use notify::EventKind;
    matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
    ) && event.paths.iter().any(|p| {
        matches!(
            p.extension().and_then(|e| e.to_str()),
            Some("jsonl" | "json")
        )
    })
}

/// 启动后台监听线程；监听器创建失败只记日志，不影响应用启动
pub fn start(app: AppHandle) {
    let roots = watched_roots();
    if roots.is_empty() {
        log::debug!("[SessionWatcher] no session directories to watch");
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("session-watcher".into())
        .spawn(move || {
            let (tx, rx) = mpsc::channel::<notify::Result<notify::Event>>();
            let mut watcher = match notify::recommended_watcher(tx) {
                Ok(w) => w,
                Err(e) => {
                    log::warn!("[SessionWatcher] failed to create watcher: {e}");
                    return;
                }
            };
            for root in &roots {
                if let Err(e) = watcher.watch(root, RecursiveMode::Recursive) {
                    log::warn!("[SessionWatcher] failed to watch {}: {e}", root.display());
                }
            }
            log::info!(
                "[SessionWatcher] watching {} session directories",
                roots.len()
            );

            while let Ok(first) = rx.recv() {
                let mut dirty = matches!(&first, Ok(event) if is_relevant(event));
                // 防抖：持续写入（流式输出追加 JSONL）期间合并为一次通知
                loop {
                    match rx.recv_timeout(DEBOUNCE) {
                        Ok(Ok(event)) => dirty |= is_relevant(&event),
                        Ok(Err(_)) => {}
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                if dirty {
                    changes().notify_one();
                    if let Err(e) = app.emit(SESSIONS_CHANGED_EVENT, ()) {
                        log::debug!("[SessionWatcher] emit failed: {e}");
                    }
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("[SessionWatcher] failed to spawn watcher thread: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{CreateKind, EventKind};

    #[test]
    fn only_session_file_changes_are_relevant() {
        let jsonl = notify::Event::new(EventKind::Create(CreateKind::File))
            .add_path(PathBuf::from("/tmp/x/session.jsonl"));
        assert!(is_relevant(&jsonl));
        let other = notify::Event::new(EventKind::Create(CreateKind::File))
            .add_path(PathBuf::from("/tmp/x/notes.txt"));
        assert!(!is_relevant(&other));
        let access = notify::Event::new(EventKind::Access(notify::event::AccessKind::Read))
            .add_path(PathBuf::from("/tmp/x/session.jsonl"));
        assert!(!is_relevant(&access));
    }
}
