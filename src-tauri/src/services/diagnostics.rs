//! Redacted environment report for bug reports ("Copy diagnostics").
//!
//! Privacy model: the report is built only from an allowlist of plain fields
//! collected into [`DiagnosticsInput`]. API keys, tokens, env values, full
//! URLs (userinfo / path / query), sync credentials and the upstream proxy URL
//! are never read into it: endpoints go through [`endpoint_host`], paths
//! through [`tilde_home`], and sync / upstream proxy settings are reduced to
//! booleans. The UI shows the exact text before the user copies it.

use std::fmt::Write as _;
use std::path::Path;

use indexmap::IndexMap;

use crate::app_config::AppType;
use crate::provider::Provider;
use crate::proxy::providers::get_adapter;
use crate::settings::AppSettings;
use crate::store::AppState;

/// Provider summary of one app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppDiagnostics {
    pub app: String,
    pub provider_count: usize,
    pub current_provider_name: Option<String>,
    pub category: Option<String>,
    pub api_format: Option<String>,
    /// `scheme://host[:port]` of the current provider's endpoint.
    pub endpoint_host: Option<String>,
}

/// Local proxy takeover / failover flags of one app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProxyAppFlags {
    pub app: String,
    pub takeover: bool,
    pub failover: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProxyDiagnostics {
    pub running: bool,
    pub listen_port: Option<u16>,
    pub apps: Vec<ProxyAppFlags>,
}

/// Runtime state of the local proxy, read on the async side before collecting.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProxyRuntime {
    pub running: bool,
    pub listen_port: Option<u16>,
}

/// Everything the diagnostics report may contain. Only plain, non-secret data.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiagnosticsInput {
    pub version: String,
    pub os: String,
    pub arch: String,
    pub portable: bool,
    pub language: Option<String>,
    pub visible_apps: Vec<String>,
    pub schema_version: i32,
    pub apps: Vec<AppDiagnostics>,
    pub proxy: ProxyDiagnostics,
    pub mcp_server_count: usize,
    pub skill_count: usize,
    pub prompt_count: usize,
    /// `(app, directory)` pairs, home directory already replaced with `~`.
    pub dir_overrides: Vec<(String, String)>,
    pub webdav_enabled: bool,
    pub s3_enabled: bool,
    pub upstream_proxy_configured: bool,
}

/// Reduces a URL to `scheme://host[:port]`, dropping userinfo, path, query
/// and fragment. Returns `None` when the text is not an absolute URL with a host.
pub fn endpoint_host(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    let host = parsed.host_str().filter(|h| !h.is_empty())?;
    Some(match parsed.port() {
        Some(port) => format!("{}://{host}:{port}", parsed.scheme()),
        None => format!("{}://{host}", parsed.scheme()),
    })
}

/// Replaces the home directory in `path` with `~` so the report does not
/// reveal the user name.
pub fn tilde_home(path: &str, home: &Path) -> String {
    let home_str = home.to_string_lossy();
    let home_str = home_str.trim_end_matches(['/', '\\']);
    if home_str.is_empty() {
        return path.to_string();
    }
    match Path::new(path).strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) => format!("~/{}", rest.to_string_lossy()),
        Err(_) => path.replace(home_str, "~"),
    }
}

/// Builds the provider summary of one app from its providers and the id of
/// the current one. Only the name, category, API format and endpoint host are
/// kept from the current provider.
pub fn summarize_app(
    app: &AppType,
    providers: &IndexMap<String, Provider>,
    current_id: Option<&str>,
) -> AppDiagnostics {
    let current = current_id.and_then(|id| providers.get(id));
    AppDiagnostics {
        app: app.as_str().to_string(),
        provider_count: providers.len(),
        current_provider_name: current.map(|p| p.name.clone()),
        category: current.and_then(|p| p.category.clone()),
        api_format: current.and_then(|p| p.meta.as_ref()?.api_format.clone()),
        endpoint_host: current
            .and_then(|p| provider_base_url(app, p))
            .and_then(|url| endpoint_host(&url)),
    }
}

fn provider_base_url(app: &AppType, provider: &Provider) -> Option<String> {
    if let Ok(url) = get_adapter(app).extract_base_url(provider) {
        return Some(url);
    }
    let config = &provider.settings_config;
    config
        .get("baseUrl")
        .or_else(|| config.get("options").and_then(|o| o.get("baseURL")))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

/// Directory overrides from settings (plus the app config dir override), with
/// the home directory replaced by `~`.
pub fn dir_overrides(
    settings: &AppSettings,
    app_config_dir_override: Option<&Path>,
    home: &Path,
) -> Vec<(String, String)> {
    let app_dirs = [
        ("claude", &settings.claude_config_dir),
        ("codex", &settings.codex_config_dir),
        ("gemini", &settings.gemini_config_dir),
        ("grokbuild", &settings.grok_config_dir),
        ("opencode", &settings.opencode_config_dir),
        ("openclaw", &settings.openclaw_config_dir),
        ("hermes", &settings.hermes_config_dir),
    ];
    let mut out: Vec<(String, String)> = app_config_dir_override
        .map(|dir| {
            (
                "cc-switch".to_string(),
                tilde_home(&dir.to_string_lossy(), home),
            )
        })
        .into_iter()
        .collect();
    out.extend(app_dirs.iter().filter_map(|(app, dir)| {
        let dir = dir.as_deref()?.trim();
        (!dir.is_empty()).then(|| (app.to_string(), tilde_home(dir, home)))
    }));
    out
}

/// Gathers the report input from the database and settings.
pub fn collect_diagnostics(state: &AppState, proxy: ProxyRuntime) -> DiagnosticsInput {
    let db = &state.db;
    let settings = crate::settings::get_settings();
    let visible = settings.visible_apps.clone().unwrap_or_default();

    let apps = AppType::all()
        .map(|app| {
            let providers = db.get_all_providers(app.as_str()).unwrap_or_else(|e| {
                log::warn!(
                    "diagnostics: failed to read {} providers: {e}",
                    app.as_str()
                );
                IndexMap::new()
            });
            summarize_app(
                &app,
                &providers,
                current_provider_id(state, &app, &providers).as_deref(),
            )
        })
        .collect();

    let proxy_apps = [
        AppType::Claude,
        AppType::Codex,
        AppType::Gemini,
        AppType::GrokBuild,
    ]
    .iter()
    .map(|app| {
        let (takeover, failover) = db.get_proxy_flags_sync(app.as_str());
        ProxyAppFlags {
            app: app.as_str().to_string(),
            takeover,
            failover,
        }
    })
    .collect();

    let prompt_count = AppType::all()
        .map(|app| db.get_prompts(app.as_str()).map(|p| p.len()).unwrap_or(0))
        .sum();

    let home = crate::config::get_home_dir();
    let app_config_dir_override = crate::app_store::get_app_config_dir_override();

    DiagnosticsInput {
        version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        portable: is_portable_install(),
        language: settings.language.clone(),
        visible_apps: AppType::all()
            .filter(|app| visible.is_visible(app))
            .map(|app| app.as_str().to_string())
            .collect(),
        schema_version: crate::database::SCHEMA_VERSION,
        apps,
        proxy: ProxyDiagnostics {
            running: proxy.running,
            listen_port: proxy.listen_port,
            apps: proxy_apps,
        },
        mcp_server_count: db.get_all_mcp_servers().map(|m| m.len()).unwrap_or(0),
        skill_count: db.get_all_installed_skills().map(|s| s.len()).unwrap_or(0),
        prompt_count,
        dir_overrides: dir_overrides(&settings, app_config_dir_override.as_deref(), &home),
        webdav_enabled: settings.webdav_sync.as_ref().is_some_and(|s| s.enabled),
        s3_enabled: settings.s3_sync.as_ref().is_some_and(|s| s.enabled),
        upstream_proxy_configured: db
            .get_global_proxy_url()
            .ok()
            .flatten()
            .is_some_and(|url| !url.trim().is_empty()),
    }
}

/// Current provider id of `app`, read without side effects: the device-local
/// setting when it still exists, else the database flag. Additive-mode apps
/// (OpenCode, OpenClaw, Hermes) have no current provider, like
/// `ProviderService::current`, so a stale flag is not reported for them.
fn current_provider_id(
    state: &AppState,
    app: &AppType,
    providers: &IndexMap<String, Provider>,
) -> Option<String> {
    if app.is_additive_mode() {
        return None;
    }
    crate::settings::get_current_provider(app)
        .filter(|id| providers.contains_key(id))
        .or_else(|| state.db.get_current_provider(app.as_str()).ok().flatten())
}

/// Same rule as the `is_portable_mode` command: a `portable.ini` next to the executable.
fn is_portable_install() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("portable.ini").is_file()))
        .unwrap_or(false)
}

fn yes_no(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "no"
    }
}

/// Escapes text for a Markdown table cell and keeps it on one line.
fn cell(value: Option<&str>) -> String {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => v
            .replace('\\', "\\\\")
            .replace('|', "\\|")
            .replace(['\r', '\n'], " "),
        None => "-".to_string(),
    }
}

fn list_or_none(items: &[&str]) -> String {
    if items.is_empty() {
        "none".to_string()
    } else {
        items.join(", ")
    }
}

/// Renders the Markdown report. Pure: the output only depends on `input`.
pub fn build_diagnostics_report(input: &DiagnosticsInput) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "## CC Switch diagnostics");
    let _ = writeln!(out);
    let _ = writeln!(out, "- Version: {}", input.version);
    let _ = writeln!(out, "- OS: {} ({})", input.os, input.arch);
    let _ = writeln!(out, "- Portable: {}", yes_no(input.portable));
    let _ = writeln!(
        out,
        "- Language: {}",
        input.language.as_deref().unwrap_or("default")
    );
    let _ = writeln!(out, "- Database schema: v{}", input.schema_version);
    let visible: Vec<&str> = input.visible_apps.iter().map(String::as_str).collect();
    let _ = writeln!(out, "- Visible apps: {}", list_or_none(&visible));

    let _ = writeln!(out);
    let _ = writeln!(out, "### Providers");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "| App | Providers | Current | Category | API format | Endpoint |"
    );
    let _ = writeln!(out, "| --- | --- | --- | --- | --- | --- |");
    for app in &input.apps {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} |",
            app.app,
            app.provider_count,
            cell(app.current_provider_name.as_deref()),
            cell(app.category.as_deref()),
            cell(app.api_format.as_deref()),
            cell(app.endpoint_host.as_deref()),
        );
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "### Proxy");
    let _ = writeln!(out);
    match (input.proxy.running, input.proxy.listen_port) {
        (true, Some(port)) => {
            let _ = writeln!(out, "- Running: yes (port {port})");
        }
        (running, _) => {
            let _ = writeln!(out, "- Running: {}", yes_no(running));
        }
    }
    let takeover: Vec<&str> = input
        .proxy
        .apps
        .iter()
        .filter(|a| a.takeover)
        .map(|a| a.app.as_str())
        .collect();
    let failover: Vec<&str> = input
        .proxy
        .apps
        .iter()
        .filter(|a| a.failover)
        .map(|a| a.app.as_str())
        .collect();
    let _ = writeln!(out, "- Takeover: {}", list_or_none(&takeover));
    let _ = writeln!(out, "- Auto failover: {}", list_or_none(&failover));
    let _ = writeln!(
        out,
        "- Upstream proxy configured: {}",
        yes_no(input.upstream_proxy_configured)
    );

    let _ = writeln!(out);
    let _ = writeln!(out, "### Resources");
    let _ = writeln!(out);
    let _ = writeln!(out, "- MCP servers: {}", input.mcp_server_count);
    let _ = writeln!(out, "- Skills: {}", input.skill_count);
    let _ = writeln!(out, "- Prompts: {}", input.prompt_count);

    let _ = writeln!(out);
    let _ = writeln!(out, "### Sync & directories");
    let _ = writeln!(out);
    let _ = writeln!(out, "- WebDAV sync: {}", yes_no(input.webdav_enabled));
    let _ = writeln!(out, "- S3 sync: {}", yes_no(input.s3_enabled));
    if input.dir_overrides.is_empty() {
        let _ = writeln!(out, "- Directory overrides: none");
    } else {
        let _ = writeln!(out, "- Directory overrides:");
        for (app, dir) in &input.dir_overrides {
            let _ = writeln!(out, "  - {app}: {dir}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use crate::provider::ProviderMeta;
    use crate::settings::{S3SyncSettings, WebDavSyncSettings};
    use serde_json::json;
    use std::path::PathBuf;
    use std::sync::Arc;

    #[test]
    fn endpoint_host_keeps_only_scheme_host_and_port() {
        let cases = [
            (
                "https://user:pw@api.example.com:8443/v1?key=abc",
                Some("https://api.example.com:8443"),
            ),
            (
                "https://api.example.com/v1/",
                Some("https://api.example.com"),
            ),
            (
                "https://api.example.com:443/x",
                Some("https://api.example.com"),
            ),
            ("http://127.0.0.1:15721", Some("http://127.0.0.1:15721")),
            ("http://[::1]:8080/a#frag", Some("http://[::1]:8080")),
            (
                "  https://API.Example.com  ",
                Some("https://api.example.com"),
            ),
            ("api.example.com/v1", None),
            ("not a url", None),
            ("", None),
            ("file:///etc/passwd", None),
        ];
        for (input, expected) in cases {
            assert_eq!(endpoint_host(input).as_deref(), expected, "{input}");
        }
    }

    #[test]
    fn tilde_home_replaces_home_and_never_leaves_it_literal() {
        let home = PathBuf::from("/home/alice");
        assert_eq!(tilde_home("/home/alice", &home), "~");
        assert_eq!(tilde_home("/home/alice/.claude", &home), "~/.claude");
        assert_eq!(tilde_home("/home/alice/a/b", &home), "~/a/b");
        assert_eq!(
            tilde_home("/home/alice/a/b", Path::new("/home/alice/")),
            "~/a/b"
        );
        assert_eq!(tilde_home("/opt/claude", &home), "/opt/claude");
        // Not under home, but still containing the home path: masked anyway.
        assert_eq!(tilde_home("/mnt/home/alice/x", &home), "/mnt~/x");
        assert!(!tilde_home("/home/alicex/a", &home).contains("/home/alice"));
        assert_eq!(tilde_home("/home/alice/x", Path::new("")), "/home/alice/x");
    }

    fn secret_provider() -> Provider {
        let mut provider = Provider::with_id(
            "p1".to_string(),
            "Work | Relay".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_AUTH_TOKEN": "sk-secret-123",
                    "ANTHROPIC_BASE_URL": "https://user:pw@api.example.com:8443/v1?key=abc"
                }
            }),
            Some("https://example.com/dashboard?token=web-secret".to_string()),
        );
        provider.category = Some("third_party".to_string());
        provider.notes = Some("note-secret".to_string());
        provider.meta = Some(ProviderMeta {
            api_format: Some("openai_chat".to_string()),
            ..Default::default()
        });
        provider
    }

    fn secret_settings(home: &Path) -> AppSettings {
        AppSettings {
            claude_config_dir: Some(home.join("work/.claude").to_string_lossy().to_string()),
            codex_config_dir: Some("  ".to_string()),
            webdav_sync: Some(WebDavSyncSettings {
                enabled: true,
                base_url: "https://dav-user:dav-pass@dav.example.com/remote.php".to_string(),
                username: "dav-user".to_string(),
                password: "webdav-pass-456".to_string(),
                ..WebDavSyncSettings::default()
            }),
            s3_sync: Some(S3SyncSettings {
                enabled: false,
                access_key_id: "AKIA-secret".to_string(),
                secret_access_key: "s3-secret-789".to_string(),
                ..S3SyncSettings::default()
            }),
            ..AppSettings::default()
        }
    }

    #[test]
    fn report_from_secret_bearing_sources_leaks_nothing() {
        let home = PathBuf::from("/home/alice");
        let mut providers = IndexMap::new();
        providers.insert("p1".to_string(), secret_provider());
        let settings = secret_settings(&home);
        let upstream_proxy = "http://u:p@proxy:8080";

        let input = DiagnosticsInput {
            version: "1.2.3".to_string(),
            os: "linux".to_string(),
            arch: "x86_64".to_string(),
            language: Some("en".to_string()),
            visible_apps: vec!["claude".to_string(), "codex".to_string()],
            schema_version: 15,
            apps: vec![
                summarize_app(&AppType::Claude, &providers, Some("p1")),
                summarize_app(&AppType::Codex, &IndexMap::new(), None),
            ],
            proxy: ProxyDiagnostics {
                running: true,
                listen_port: Some(15721),
                apps: vec![ProxyAppFlags {
                    app: "claude".to_string(),
                    takeover: true,
                    failover: false,
                }],
            },
            mcp_server_count: 3,
            skill_count: 2,
            prompt_count: 1,
            dir_overrides: dir_overrides(&settings, Some(&home.join(".cc-switch-alt")), &home),
            webdav_enabled: settings.webdav_sync.as_ref().is_some_and(|s| s.enabled),
            s3_enabled: settings.s3_sync.as_ref().is_some_and(|s| s.enabled),
            upstream_proxy_configured: !upstream_proxy.is_empty(),
            ..DiagnosticsInput::default()
        };
        let report = build_diagnostics_report(&input);

        for secret in [
            "sk-secret-123",
            "user:pw",
            "pw@",
            "/v1",
            "key=abc",
            "web-secret",
            "note-secret",
            "webdav-pass-456",
            "dav-user",
            "dav.example.com",
            "AKIA-secret",
            "s3-secret-789",
            "u:p@",
            "proxy:8080",
            "/home/alice",
        ] {
            assert!(
                !report.contains(secret),
                "report leaks {secret:?}:\n{report}"
            );
        }

        for expected in [
            "## CC Switch diagnostics",
            "### Providers",
            "### Proxy",
            "### Resources",
            "### Sync & directories",
            "- Version: 1.2.3",
            "- OS: linux (x86_64)",
            "| claude | 1 | Work \\| Relay | third_party | openai_chat | https://api.example.com:8443 |",
            "| codex | 0 | - | - | - | - |",
            "- Running: yes (port 15721)",
            "- Takeover: claude",
            "- Auto failover: none",
            "- Upstream proxy configured: yes",
            "- WebDAV sync: yes",
            "- S3 sync: no",
            "  - cc-switch: ~/.cc-switch-alt",
            "  - claude: ~/work/.claude",
        ] {
            assert!(report.contains(expected), "missing {expected:?}:\n{report}");
        }
        assert!(!report.contains("  - codex:"), "blank override is skipped");
    }

    #[test]
    #[serial_test::serial]
    fn collect_diagnostics_smoke_test_with_memory_db() {
        let dir = tempfile::tempdir().expect("tempdir");
        let original: Vec<_> = ["CC_SWITCH_TEST_HOME", "HOME"]
            .into_iter()
            .map(|key| (key, std::env::var_os(key)))
            .collect();
        for (key, _) in &original {
            std::env::set_var(key, dir.path());
        }

        let db = Arc::new(Database::memory().expect("memory db"));
        db.save_provider("claude", &secret_provider())
            .expect("save provider");
        db.set_current_provider("claude", "p1")
            .expect("set current provider");
        // A stale `is_current` flag on an additive-mode app must not be reported.
        db.save_provider("opencode", &secret_provider())
            .expect("save opencode provider");
        db.set_current_provider("opencode", "p1")
            .expect("flag opencode provider");
        let state = AppState::new(db);

        let input = collect_diagnostics(&state, ProxyRuntime::default());

        for (key, value) in original {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }

        assert_eq!(input.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(input.schema_version, crate::database::SCHEMA_VERSION);
        assert_eq!(input.apps.len(), AppType::all().count());
        let claude = &input.apps[0];
        assert_eq!(claude.app, "claude");
        assert_eq!(claude.provider_count, 1);
        assert_eq!(
            claude.current_provider_name.as_deref(),
            Some("Work | Relay")
        );
        assert_eq!(
            claude.endpoint_host.as_deref(),
            Some("https://api.example.com:8443")
        );
        let opencode = input
            .apps
            .iter()
            .find(|a| a.app == "opencode")
            .expect("opencode row");
        assert_eq!(opencode.provider_count, 1);
        assert_eq!(opencode.current_provider_name, None);
        assert_eq!(opencode.endpoint_host, None);
        assert!(!input.proxy.running);
        assert!(!input.upstream_proxy_configured);

        let report = build_diagnostics_report(&input);
        assert!(!report.contains("sk-secret-123"));
        assert!(!report.contains(&dir.path().to_string_lossy().to_string()));
    }
}
