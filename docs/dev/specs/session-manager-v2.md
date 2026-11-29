# Session Manager v2 — spec

Status: proposed (follows `session-manager-v1.md`, which is implemented and extended).

## Goals

1. **Resume on every OS** (FEAT-04): one-click resume works on macOS, Windows and Linux.
2. **Persistent, incremental index** (FEAT-05): listing does not rescan every file.
3. **Sensitive-content masking** (FEAT-05): optional redaction of secrets in the detail view and when copying.

## 1. Cross-platform resume

* Reuse the terminal launchers in `src-tauri/src/commands/misc/terminal.rs`
  (macOS: Terminal/iTerm2/Ghostty/Warp/kitty/…; Linux: gnome-terminal, konsole, kitty, alacritty, wezterm, xterm;
  Windows: Windows Terminal, PowerShell, cmd).
* `session_manager::terminal::launch_resume(command, cwd)` delegates to that module instead of returning
  "only supported on macOS".
* The preferred terminal (settings) is used first; on failure fall back to the platform default, then to "copy command".
* Resume command templates per provider (`claude --resume {id}`, `codex resume {id}`, …) live next to each
  session provider and are covered by quoting tests per OS.

## 2. Persistent index

* Table `session_index(provider TEXT, source_path TEXT, mtime INTEGER, size INTEGER, session_id TEXT,
  title TEXT, cwd TEXT, message_count INTEGER, last_ts INTEGER, PRIMARY KEY(provider, source_path))`.
* `scan_sessions()` stats each candidate file and only parses files whose `(mtime, size)` changed; rows for
  deleted files are removed.
* Target: listing 1,000 sessions in < 300 ms on a warm index.

## 3. Masking

* Display-time redaction of `sk-…`, `AKIA…`, bearer tokens, `KEY=value` env assignments and JSON fields whose
  name looks secret (`*key*`, `*token*`, `*secret*`, `password`).
* Toggle in the session toolbar; copy actions respect it.
* Shared patterns with `proxy::redact` so logs and the UI agree on what counts as a secret.

## Non-goals

* Editing or rewriting session files.
* Syncing sessions between machines.
