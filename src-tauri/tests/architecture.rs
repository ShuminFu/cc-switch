//! Layering guard (TEST-30): the service, proxy and database layers, and the
//! `ccs` CLI (CCS-100), must not depend on the Tauri command layer
//! (`crate::commands`). The CLI also must not name `tauri` itself, as the
//! first step towards a ccs built without Tauri/WebKit.
//!
//! UI-thread guard (CCS-071): Tauri runs a plain `#[tauri::command] fn`
//! inline on the main/UI thread, so every command must be `async` (and hand
//! blocking work to `run_blocking` / `timed_blocking*`), apart from the
//! in-memory getters listed in `SYNC_COMMANDS_ALLOWED`.
//!
//! One test walks every `.rs` file under those layers, strips comments and
//! string literals, and looks for any path into `commands`: `crate::commands`,
//! `use crate::{.., commands, ..}`, or a `super::`-chain that climbs back to
//! the crate root and into `commands`. Known pre-existing proxy violations are
//! listed in `ALLOWED` so the guard ratchets: new ones fail, and an entry that
//! is no longer needed fails too (so the list only shrinks).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Layers that must stay independent of `crate::commands`.
const GUARDED_LAYERS: &[&str] = &["services", "proxy", "database", "cli"];

/// `(file relative to src/, offending path)` pairs that predate the guard.
/// Remove an entry once the dependency is gone (the test enforces that).
const ALLOWED: &[(&str, &str)] = &[
    // OAuth state structs live in commands/ but are read by the pipeline.
    (
        "proxy/pipeline/auth.rs",
        "crate::commands::{CodexOAuthState",
    ),
    // Upstream v3.20.x (Codex multi-account OAuth, xAI OAuth quota) calls into
    // commands/ from services; move these helpers into services later.
    (
        "services/provider/mod.rs",
        "crate::commands::logout_codex_oauth_with_switch_lock",
    ),
    (
        "services/provider/mod.rs",
        "crate::commands::remove_codex_oauth_account_with_switch_lock",
    ),
    ("services/usage_query.rs", "crate::commands::XaiOAuthState"),
    (
        "services/usage_query.rs",
        "crate::commands::query_xai_oauth_quota_for",
    ),
];

fn src_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Replace comments and the contents of string/char literals with spaces so
/// that prose and test fixtures mentioning `crate::commands` do not count.
fn strip_comments_and_strings(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if c == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut depth = 0;
            while i < bytes.len() {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            out.push(' ');
        } else if c == b'r'
            && matches!(bytes.get(i + 1), Some(b'"') | Some(b'#'))
            && !prev_is_ident(bytes, i)
        {
            // Raw string r"..." / r#"..."#.
            let mut j = i + 1;
            let mut hashes = 0;
            while bytes.get(j) == Some(&b'#') {
                hashes += 1;
                j += 1;
            }
            if bytes.get(j) != Some(&b'"') {
                out.push(c as char);
                i += 1;
                continue;
            }
            j += 1;
            loop {
                if j >= bytes.len() {
                    break;
                }
                if bytes[j] == b'"' && (0..hashes).all(|k| bytes.get(j + 1 + k) == Some(&b'#')) {
                    j += 1 + hashes;
                    break;
                }
                j += 1;
            }
            out.push_str("\"\"");
            i = j;
        } else if c == b'\'' && is_char_literal(bytes, i) {
            // Char literal such as '"' or '\''; lifetimes fall through.
            let mut j = i + 1;
            if bytes[j] == b'\\' {
                j += 2;
            }
            while j < bytes.len() && bytes[j] != b'\'' {
                j += 1;
            }
            out.push_str("' '");
            i = j + 1;
        } else if c == b'"' {
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            out.push_str("\"\"");
        } else {
            // Push the full UTF-8 character.
            let ch = src[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_char_literal(bytes: &[u8], i: usize) -> bool {
    match bytes.get(i + 1) {
        Some(b'\\') => true,
        Some(_) => {
            // 'x' (ASCII) or a multi-byte char closed within 4 bytes.
            (2..=5).any(|k| bytes.get(i + k) == Some(&b'\'')) && !bytes[i + 1].is_ascii_alphabetic()
                || bytes.get(i + 2) == Some(&b'\'')
        }
        None => false,
    }
}

fn prev_is_ident(bytes: &[u8], i: usize) -> bool {
    i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_')
}

/// Every textual path into the commands module found in `code`.
fn command_paths(code: &str, module_depth: usize) -> Vec<String> {
    let squeezed: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    let compact = squeezed
        .replace(" :: ", "::")
        .replace(":: ", "::")
        .replace(" ::", "::");
    let mut hits = Vec::new();

    // 1. `crate::commands...`
    for (idx, _) in compact.match_indices("crate::commands") {
        let rest = &compact[idx..];
        let end = rest.find([';', ' ', '(', ',', '}']).unwrap_or(rest.len());
        hits.push(rest[..end].to_string());
    }

    // 2. `use crate::{ ..., commands, ... }`
    let mut search = 0;
    while let Some(pos) = compact[search..].find("crate::{") {
        let start = search + pos;
        let block_end = compact[start..]
            .find(';')
            .map(|e| start + e)
            .unwrap_or(compact.len());
        let block = &compact[start..block_end];
        let has_commands = block
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|tok| tok == "commands");
        if has_commands {
            hits.push(block.to_string());
        }
        search = start + 1;
    }

    // 3. `super::super::...::commands` that climbs to the crate root.
    let needle = format!("{}commands", "super::".repeat(module_depth));
    for (idx, _) in compact.match_indices(&needle) {
        if idx >= 7 && &compact[idx - 7..idx] == "super::" {
            continue;
        }
        hits.push(needle.clone());
    }
    hits
}

#[test]
fn guarded_layers_do_not_depend_on_commands() {
    let root = src_root();
    let mut violations = BTreeSet::new();
    let mut scanned = 0;
    for layer in GUARDED_LAYERS {
        let mut files = Vec::new();
        rust_files(&root.join(layer), &mut files);
        for file in files {
            scanned += 1;
            let rel = file
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            // Depth of the file's module below the crate root: `services/x.rs`
            // is `crate::services::x`, so `super::super` reaches the root.
            let depth = rel.matches('/').count() + usize::from(!rel.ends_with("/mod.rs"));
            let code = strip_comments_and_strings(&fs::read_to_string(&file).unwrap());
            for hit in command_paths(&code, depth) {
                violations.insert((rel.clone(), hit));
            }
        }
    }
    assert!(
        scanned > 50,
        "scanned only {scanned} files; is the src layout different?"
    );

    let mut unexpected = Vec::new();
    let mut used = BTreeSet::new();
    for (file, hit) in &violations {
        match ALLOWED
            .iter()
            .find(|(f, prefix)| f == file && hit.starts_with(prefix))
        {
            Some(entry) => {
                used.insert(*entry);
            }
            None => unexpected.push(format!("{file}: {hit}")),
        }
    }
    assert!(
        unexpected.is_empty(),
        "service/proxy/database/cli code must not depend on the commands layer \
         (move the shared type into the lower layer instead):\n{}",
        unexpected.join("\n")
    );
    let stale: Vec<_> = ALLOWED.iter().filter(|e| !used.contains(e)).collect();
    assert!(
        stale.is_empty(),
        "these ALLOWED entries are no longer needed; delete them: {stale:?}"
    );
}

/// Every textual use of the `tauri` crates in `code` (comments and strings
/// already stripped): `tauri::`, `tauri_plugin_*`, `::tauri` or `AppHandle`.
fn tauri_paths(code: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for token in code.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':')) {
        let token = token.trim_matches(':');
        let first = token.split("::").next().unwrap_or_default();
        if first == "tauri" || first.starts_with("tauri_plugin") || token.contains("AppHandle") {
            hits.push(token.to_string());
        }
    }
    hits
}

/// First decoupling step of CCS-100: the ccs CLI (src/cli, src/bin/ccs.rs)
/// reaches the app only through services, database and config, never through
/// Tauri, so it can later move to a crate without Tauri/WebKit.
#[test]
fn ccs_cli_does_not_use_tauri_directly() {
    let root = src_root();
    let mut files = vec![root.join("bin/ccs.rs")];
    rust_files(&root.join("cli"), &mut files);
    assert!(files.len() >= 5, "is the src layout different? {files:?}");
    let mut violations = Vec::new();
    for file in files {
        let code = strip_comments_and_strings(&fs::read_to_string(&file).unwrap());
        for hit in tauri_paths(&code) {
            violations.push(format!("{}: {hit}", file.display()));
        }
    }
    assert!(
        violations.is_empty(),
        "the ccs CLI must not depend on Tauri; go through services instead:\n{}",
        violations.join("\n")
    );
}

#[test]
fn tauri_guard_detects_tauri_paths() {
    let samples = [
        ("use tauri::Manager;", 1),
        ("fn f(app: &tauri::AppHandle) {}", 1),
        ("tauri_plugin_store::StoreExt::store(&app)", 1),
        ("let h: AppHandle = todo!();", 1),
        ("use crate::store::AppState;", 0),
        ("let tauri_like = 1;", 0),
    ];
    for (code, expected) in samples {
        let code = strip_comments_and_strings(code);
        assert_eq!(tauri_paths(&code).len(), expected, "{code}");
    }
    let ignored = strip_comments_and_strings("// tauri::Manager\nlet s = \"tauri::AppHandle\";");
    assert!(tauri_paths(&ignored).is_empty(), "{ignored}");
}

#[test]
fn guard_detects_every_import_form() {
    let samples = [
        ("use crate::commands::Foo;", 1),
        ("use crate :: commands :: Foo;", 1),
        ("use crate::{config, commands::Foo};", 1),
        ("fn f() { crate::commands::foo(); }", 1),
        ("use super::super::commands::Foo;", 1),
        ("use super::commands::Foo;", 0), // a sibling module named commands
        ("use crate::config;", 0),
    ];
    for (code, expected) in samples {
        let code = strip_comments_and_strings(code);
        assert_eq!(command_paths(&code, 2).len(), expected, "{code}");
    }
    let ignored = strip_comments_and_strings(
        "// use crate::commands::X;\n/* crate::commands */ let s = \"crate::commands\"; let r = r#\"crate::commands\"#;",
    );
    assert!(command_paths(&ignored, 2).is_empty(), "{ignored}");
}

/// `(file relative to src/, command)` pairs allowed to stay synchronous: they
/// only touch memory or the window, never files, SQLite or the network. A new
/// entry needs that justification; a stale entry fails the test.
const SYNC_COMMANDS_ALLOWED: &[(&str, &str)] = &[
    ("commands/deeplink.rs", "deeplink_frontend_ready"),
    ("commands/deeplink.rs", "discard_pending_deeplink"),
    // Decodes the Base64 config carried in the link; no I/O.
    ("commands/deeplink.rs", "merge_deeplink_config"),
    ("commands/global_proxy.rs", "get_upstream_proxy_status"),
    ("commands/instrument.rs", "get_command_stats"),
    // Window show/hide/destroy; they must not race other window work.
    ("commands/lightweight.rs", "enter_lightweight_mode"),
    ("commands/lightweight.rs", "exit_lightweight_mode"),
    ("commands/lightweight.rs", "is_lightweight_mode"),
    ("commands/provider.rs", "get_claude_desktop_default_routes"),
    ("features/deeplink_nav.rs", "take_deeplink_action"),
];

/// Names of the `#[tauri::command]` functions in `code` (comments and
/// strings already stripped) that are not `async`.
fn sync_commands(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (idx, _) in code.match_indices("#[tauri::command") {
        let rest = &code[idx..];
        // Skip the attribute itself, including `#[tauri::command(...)]`.
        let Some(close) = rest.find(']') else {
            continue;
        };
        let after = &rest[close + 1..];
        // The signature runs up to the first `fn <name>`; other attributes
        // (`#[specta::specta]`) and visibility may come before it.
        let tokens: Vec<&str> = after
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|t| !t.is_empty())
            .take(64)
            .collect();
        let Some(fn_pos) = tokens.iter().position(|t| *t == "fn") else {
            continue;
        };
        let name = tokens.get(fn_pos + 1).copied().unwrap_or_default();
        if !tokens[..fn_pos].contains(&"async") {
            out.push(name.to_string());
        }
    }
    out
}

#[test]
fn tauri_commands_do_not_run_on_the_ui_thread() {
    let root = src_root();
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    let mut found = BTreeSet::new();
    let mut commands = 0;
    for file in files {
        let rel = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let code = strip_comments_and_strings(&fs::read_to_string(&file).unwrap());
        commands += code.matches("#[tauri::command").count();
        for name in sync_commands(&code) {
            found.insert((rel.clone(), name));
        }
    }
    assert!(
        commands > 100,
        "found only {commands} commands; is the src layout different?"
    );

    let unexpected: Vec<_> = found
        .iter()
        .filter(|(f, n)| !SYNC_COMMANDS_ALLOWED.contains(&(f.as_str(), n.as_str())))
        .map(|(f, n)| format!("{f}: {n}"))
        .collect();
    assert!(
        unexpected.is_empty(),
        "these #[tauri::command] functions are synchronous and run on the UI \
         thread; make them `async` and move the body into `timed_blocking` / \
         `timed_blocking_with_state` (or, for a pure in-memory getter, add it \
         to SYNC_COMMANDS_ALLOWED with a reason):\n{}",
        unexpected.join("\n")
    );
    let stale: Vec<_> = SYNC_COMMANDS_ALLOWED
        .iter()
        .filter(|(f, n)| !found.contains(&(f.to_string(), n.to_string())))
        .collect();
    assert!(
        stale.is_empty(),
        "these SYNC_COMMANDS_ALLOWED entries are async now or gone; delete them: {stale:?}"
    );
}

#[test]
fn sync_command_guard_detects_signatures() {
    let samples = [
        ("#[tauri::command]\npub fn a() {}", vec!["a"]),
        (
            "#[tauri::command]\n#[specta::specta]\npub(crate) fn b() {}",
            vec!["b"],
        ),
        (
            "#[tauri::command(rename_all = \"snake_case\")]\nfn c() {}",
            vec!["c"],
        ),
        (
            "#[tauri::command]\npub fn d<R: tauri::Runtime>(app: AppHandle<R>) {}",
            vec!["d"],
        ),
        ("#[tauri::command]\npub async fn e() {}", vec![]),
        (
            "#[tauri::command]\n#[specta::specta]\npub(crate) async fn f() {}",
            vec![],
        ),
        ("pub fn not_a_command() {}", vec![]),
    ];
    for (code, expected) in samples {
        let code = strip_comments_and_strings(code);
        assert_eq!(sync_commands(&code), expected, "{code}");
    }
}
