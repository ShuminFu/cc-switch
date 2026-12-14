//! CI guard (CCS-185): a synchronous `#[tauri::command]` runs on the main
//! thread and freezes the window while it works. New commands must be
//! `async` and move file/DB work into `spawn_blocking`; only cheap commands, or
//! ones that must run on the main thread (window create/destroy), may stay sync
//! and be added here deliberately.
//!
//! The list below is the set of sync commands that existed when the guard was
//! introduced. Converting one to async means deleting it here (the test also
//! fails on stale entries so the list only shrinks).

/// Existing non-async commands. Do not add to this list casually.
const SYNC_COMMAND_ALLOWLIST: &[&str] = &[
    "add_custom_endpoint",
    "add_provider",
    "add_skill_repo",
    "apply_profile",
    "check_env_conflicts",
    "clear_current_profile",
    "create_profile",
    "delete_db_backup",
    "delete_env_vars",
    "delete_profile",
    "delete_provider",
    "delete_universal_provider",
    "ensure_claude_desktop_official_provider",
    "ensure_codex_official_provider",
    "exit_app",
    "get_claude_desktop_default_routes",
    "get_codex_history_migration_status",
    "get_current_provider",
    "get_custom_endpoints",
    "get_global_proxy_url",
    "get_hermes_live_provider_ids",
    "get_hermes_memory",
    "get_hermes_memory_limits",
    "get_hermes_model_config",
    "get_installed_skills",
    "get_openclaw_agents_defaults",
    "get_openclaw_default_model",
    "get_openclaw_env",
    "get_openclaw_live_provider",
    "get_openclaw_live_provider_ids",
    "get_openclaw_model_catalog",
    "get_openclaw_tools",
    "get_opencode_live_provider_ids",
    "get_providers",
    "get_skill_repos",
    "get_stream_check_config",
    "get_universal_provider",
    "get_universal_providers",
    "get_upstream_proxy_status",
    "import_claude_desktop_providers_from_claude",
    "import_default_config",
    "import_hermes_providers_from_live",
    "import_openclaw_providers_from_live",
    "import_opencode_providers_from_live",
    "list_db_backups",
    "list_profiles",
    "merge_deeplink_config",
    "parse_deeplink",
    "preview_mcp_deeplink",
    "read_live_provider_settings",
    "remove_custom_endpoint",
    "remove_provider_from_live_config",
    "remove_skill_repo",
    "rename_db_backup",
    "resolve_usage_credentials",
    "restore_env_backup",
    "save_stream_check_config",
    "scan_openclaw_config_health",
    "set_global_proxy_url",
    "set_hermes_memory",
    "set_hermes_memory_enabled",
    "set_openclaw_agents_defaults",
    "set_openclaw_default_model",
    "set_openclaw_env",
    "set_openclaw_model_catalog",
    "set_openclaw_tools",
    "sync_universal_provider",
    "take_pending_deeplinks",
    "update_profile",
    "update_provider",
    "update_providers_sort_order",
    "upsert_universal_provider",
];

/// A `#[tauri::command]` found in the sources.
struct FoundCommand {
    name: String,
    is_async: bool,
    file: String,
}

/// The function signature that follows a `#[tauri::command]` attribute,
/// whatever its visibility (`pub`, `pub(crate)`, `pub(super)`, `pub(in ..)`)
/// and however many (multi-line) attributes or doc comments sit in between.
fn command_signature() -> &'static regex::Regex {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(
            r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?(async[ \t]+)?(?:unsafe[ \t]+)?fn[ \t]+([A-Za-z_][A-Za-z0-9_]*)",
        )
        .expect("valid regex")
    })
}

/// Parse every `#[tauri::command]` in `text` (one source file).
fn commands_in(text: &str, file: &str) -> Vec<FoundCommand> {
    let mut found = Vec::new();
    let mut search_from = 0;
    while let Some(offset) = text[search_from..].find("#[tauri::command") {
        let attr = search_from + offset;
        // Only a real attribute at the start of a line (not in a comment).
        let line_start = text[..attr].rfind('\n').map_or(0, |i| i + 1);
        search_from = attr + 1;
        if !text[line_start..attr].trim().is_empty() {
            continue;
        }
        if let Some(caps) = command_signature().captures(&text[attr..]) {
            found.push(FoundCommand {
                name: caps[2].to_string(),
                is_async: caps.get(1).is_some(),
                file: file.to_string(),
            });
        }
    }
    found
}

fn all_commands() -> Vec<FoundCommand> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read src dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            // Skip non-Rust files and this guard (its parser test has fixtures).
            if path.extension().and_then(|e| e.to_str()) != Some("rs")
                || path.file_name().and_then(|n| n.to_str()) == Some("sync_command_guard.rs")
            {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read source");
            let file = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .display()
                .to_string();
            found.extend(commands_in(&text, &file));
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

fn non_async_commands() -> Vec<(String, String)> {
    all_commands()
        .into_iter()
        .filter(|c| !c.is_async)
        .map(|c| (c.name, c.file))
        .collect()
}

#[test]
fn command_parser_handles_visibility_and_multiline_attributes() {
    let src = r#"
#[tauri::command]
pub(super) fn a() {}

#[tauri::command(
    rename_all = "camelCase"
)]
#[allow(non_snake_case)]
/// docs
pub(in crate::commands) async fn b() {}

// #[tauri::command] in a comment is ignored
#[tauri::command]
fn c() {}
"#;
    let found: Vec<(String, bool)> = commands_in(src, "x.rs")
        .into_iter()
        .map(|c| (c.name, c.is_async))
        .collect();
    assert_eq!(
        found,
        vec![
            ("a".to_string(), false),
            ("b".to_string(), true),
            ("c".to_string(), false)
        ]
    );
}

#[test]
fn no_new_synchronous_tauri_commands() {
    let found = non_async_commands();
    let unexpected: Vec<String> = found
        .iter()
        .filter(|(name, _)| !SYNC_COMMAND_ALLOWLIST.contains(&name.as_str()))
        .map(|(name, file)| format!("{name} ({file})"))
        .collect();
    assert!(
        unexpected.is_empty(),
        "new synchronous #[tauri::command]s run on the main thread; make them async \
         and use spawn_blocking for file/DB work: {unexpected:?}"
    );

    let stale: Vec<&str> = SYNC_COMMAND_ALLOWLIST
        .iter()
        .copied()
        .filter(|name| !found.iter().any(|(found, _)| found == name))
        .collect();
    assert!(
        stale.is_empty(),
        "these commands are no longer synchronous; remove them from the allowlist: {stale:?}"
    );
}

#[test]
fn heavy_commands_are_async() {
    let commands = all_commands();
    for name in [
        "sync_session_usage",
        "install_skills_from_zip",
        "scan_unmanaged_skills",
        "import_skills_from_apps",
        "switch_provider",
        "get_usage_summary",
        "get_request_logs",
    ] {
        let command = commands
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("command {name} not found in src/"));
        assert!(command.is_async, "{name} must not run on the main thread");
    }
}
