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
    "update_endpoint_last_used",
    "update_profile",
    "update_provider",
    "update_providers_sort_order",
    "upsert_universal_provider",
];

fn non_async_commands() -> Vec<(String, String)> {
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
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read source");
            let lines: Vec<&str> = text.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                if !line.trim_start().starts_with("#[tauri::command") {
                    continue;
                }
                // Skip further attributes, doc comments and blank lines.
                let Some(signature) = lines[i + 1..]
                    .iter()
                    .map(|l| l.trim())
                    .find(|l| !(l.is_empty() || l.starts_with("#[") || l.starts_with("//")))
                else {
                    continue;
                };
                let rest = signature
                    .strip_prefix("pub(crate) ")
                    .or_else(|| signature.strip_prefix("pub "))
                    .unwrap_or(signature);
                if let Some(name) = rest.strip_prefix("fn ") {
                    let name: String = name
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    let file = path
                        .strip_prefix(&root)
                        .unwrap_or(&path)
                        .display()
                        .to_string();
                    found.push((name, file));
                }
            }
        }
    }
    found.sort();
    found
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
    let found = non_async_commands();
    for name in [
        "sync_session_usage",
        "install_skills_from_zip",
        "scan_unmanaged_skills",
        "import_skills_from_apps",
        "switch_provider",
        "get_usage_summary",
        "get_request_logs",
    ] {
        assert!(
            !found.iter().any(|(found, _)| found == name),
            "{name} must not run on the main thread"
        );
    }
}
