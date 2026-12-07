//! "Copy diagnostics": a redacted plain-text environment report for bug reports.
//!
//! The report deliberately carries only versions, counts, categories and booleans.
//! It must never contain API keys, tokens, provider names, base URLs, custom
//! endpoints, header or env values, or custom config dir paths (those are
//! reported as booleans only).
//!
//! The collector is split so the redaction tests need no Tauri runtime:
//! [`collect_app_summaries`] reads the database plus a settings snapshot, and
//! [`render_diagnostics`] is a pure formatter.

use std::fmt::Write as _;
use std::path::{Path, PathBuf, MAIN_SEPARATOR};

use tauri::{AppHandle, State};

use crate::app_config::AppType;
use crate::database::{Database, SCHEMA_VERSION};
use crate::error::AppError;
use crate::settings::AppSettings;
use crate::store::AppState;

/// Apps whose traffic the local proxy can take over (mirrors
/// `ProxyService::get_takeover_status`).
const PROXY_APPS: [AppType; 4] = [
    AppType::Claude,
    AppType::Codex,
    AppType::Gemini,
    AppType::GrokBuild,
];

/// Provider categories the UI knows about. Anything else (a hand-edited or
/// imported value) is reported as `other`, so free text never reaches the report.
const KNOWN_CATEGORIES: [&str; 8] = [
    "official",
    "cn_official",
    "cloud_provider",
    "aggregator",
    "third_party",
    "custom",
    "omo",
    "omo-slim",
];

#[derive(Debug, Clone)]
pub(crate) struct AppDiag {
    pub app: AppType,
    /// Whether a custom config dir is set for this app (never the path itself).
    pub custom_dir_set: bool,
    pub provider_count: usize,
    /// Category of the effective current provider: a known category,
    /// `uncategorized` or `other`; `None` when there is no current provider.
    pub current_category: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct ProxyAppDiag {
    pub app: AppType,
    pub takeover: bool,
    pub auto_failover: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ProxyDiag {
    pub running: bool,
    /// `address:port` the proxy listens (or would listen) on. This is the user's
    /// own proxy config, usually `127.0.0.1:<port>`, and carries no secrets.
    pub listen: Option<String>,
    pub per_app: Vec<ProxyAppDiag>,
}

#[derive(Debug, Clone)]
pub(crate) struct DiagnosticsInfo {
    pub app_version: String,
    pub os_arch: String,
    pub portable: bool,
    pub config_dir: PathBuf,
    /// Stored `PRAGMA user_version`; `None` when it could not be read.
    pub db_user_version: Option<i32>,
    pub schema_version: i32,
    pub language: Option<String>,
    pub visible_apps: Vec<AppType>,
    pub apps: Vec<AppDiag>,
    pub proxy: ProxyDiag,
    pub log_enabled: bool,
    pub log_level: String,
    /// Size of `logs/cc-switch.log`; `None` when the file does not exist.
    pub log_file_bytes: Option<u64>,
    /// Size of `logs/cc-switch.prev.log` (the previous session's log).
    pub prev_log_file_bytes: Option<u64>,
}

/// The custom config dir setting of `app`, if the app supports one.
fn custom_dir_setting<'a>(settings: &'a AppSettings, app: &AppType) -> Option<&'a str> {
    match app {
        AppType::Claude => settings.claude_config_dir.as_deref(),
        AppType::ClaudeDesktop => None,
        AppType::Codex => settings.codex_config_dir.as_deref(),
        AppType::Gemini => settings.gemini_config_dir.as_deref(),
        AppType::GrokBuild => settings.grok_config_dir.as_deref(),
        AppType::OpenCode => settings.opencode_config_dir.as_deref(),
        AppType::OpenClaw => settings.openclaw_config_dir.as_deref(),
        AppType::Hermes => settings.hermes_config_dir.as_deref(),
    }
}

fn normalize_category(raw: Option<&str>) -> String {
    match raw.map(str::trim) {
        None | Some("") => "uncategorized".to_string(),
        Some(category) if KNOWN_CATEGORIES.contains(&category) => category.to_string(),
        Some(_) => "other".to_string(),
    }
}

/// Per-app summary: provider count, the current provider's category and whether a
/// custom config dir is set. Reads only counts, ids, categories and booleans; never
/// the provider rows' settings, names, URLs or endpoints.
pub(crate) fn collect_app_summaries(
    db: &Database,
    settings: &AppSettings,
) -> Result<Vec<AppDiag>, AppError> {
    let mut apps = Vec::new();
    for app in AppType::all() {
        let provider_count = db.count_providers(app.as_str())?;
        let current_category = if app.is_additive_mode() {
            // Additive apps write every provider to the live config: no "current".
            None
        } else {
            // Read-only: a stale local id is not cleared here.
            let current = crate::settings::resolve_effective_current_provider(
                db,
                &app,
                settings.current_provider_for(&app).cloned(),
                || {},
            )?;
            match current {
                Some(id) => {
                    let category = db.get_provider_category(&id, app.as_str())?;
                    Some(normalize_category(category.as_deref()))
                }
                None => None,
            }
        };
        let custom_dir_set =
            custom_dir_setting(settings, &app).is_some_and(|dir| !dir.trim().is_empty());
        apps.push(AppDiag {
            app,
            custom_dir_set,
            provider_count,
            current_category,
        });
    }
    Ok(apps)
}

/// Show `path` with the home directory replaced by `~`.
fn display_path(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home {
        // Never treat a filesystem root or an empty path as "home".
        if home.parent().is_some() {
            if let Ok(rest) = path.strip_prefix(home) {
                return if rest.as_os_str().is_empty() {
                    "~".to_string()
                } else {
                    format!("~{MAIN_SEPARATOR}{}", rest.display())
                };
            }
        }
    }
    path.display().to_string()
}

fn yes_no(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "no"
    }
}

fn on_off(value: bool) -> &'static str {
    if value {
        "on"
    } else {
        "off"
    }
}

fn bytes_or_missing(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| "missing".to_string(), |b| format!("{b} bytes"))
}

/// Render the report as a fenced plain-text block. Pure: paths under `home` are
/// rewritten to `~/…`.
pub(crate) fn render_diagnostics(info: &DiagnosticsInfo, home: Option<&Path>) -> String {
    let mut out = String::new();
    // Writing into a String cannot fail; the results are ignored.
    let _ = writeln!(out, "```text");
    let _ = writeln!(out, "CC Switch diagnostics");
    let _ = writeln!(out, "app_version: {}", info.app_version);
    let _ = writeln!(out, "os_arch: {}", info.os_arch);
    let _ = writeln!(out, "portable: {}", yes_no(info.portable));
    let _ = writeln!(out, "config_dir: {}", display_path(&info.config_dir, home));
    let _ = writeln!(
        out,
        "db_user_version: {}",
        info.db_user_version
            .map_or_else(|| "unknown".to_string(), |v| v.to_string())
    );
    let _ = writeln!(out, "schema_version: {}", info.schema_version);
    let _ = writeln!(
        out,
        "language: {}",
        info.language.as_deref().unwrap_or("default")
    );
    let visible: Vec<&str> = info.visible_apps.iter().map(AppType::as_str).collect();
    let _ = writeln!(
        out,
        "visible_apps: {}",
        if visible.is_empty() {
            "none".to_string()
        } else {
            visible.join(", ")
        }
    );

    let _ = writeln!(out);
    let _ = writeln!(out, "[apps]");
    for app in &info.apps {
        let current = if app.app.is_additive_mode() {
            "n/a (additive)"
        } else {
            app.current_category.as_deref().unwrap_or("none")
        };
        let _ = writeln!(
            out,
            "{}: providers={}, current_category={}, custom_dir={}",
            app.app.as_str(),
            app.provider_count,
            current,
            yes_no(app.custom_dir_set)
        );
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "[proxy]");
    let _ = writeln!(out, "running: {}", yes_no(info.proxy.running));
    let _ = writeln!(
        out,
        "listen: {}",
        info.proxy.listen.as_deref().unwrap_or("unknown")
    );
    for entry in &info.proxy.per_app {
        let _ = writeln!(
            out,
            "{}: takeover={}, auto_failover={}",
            entry.app.as_str(),
            on_off(entry.takeover),
            on_off(entry.auto_failover)
        );
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "[logging]");
    let _ = writeln!(out, "log_enabled: {}", yes_no(info.log_enabled));
    let _ = writeln!(out, "log_level: {}", info.log_level);
    let _ = writeln!(out, "log_file: {}", bytes_or_missing(info.log_file_bytes));
    let _ = writeln!(
        out,
        "prev_log_file: {}",
        bytes_or_missing(info.prev_log_file_bytes)
    );
    let _ = write!(out, "```");
    out
}

/// Proxy state: running flag, listen address and per-app takeover/failover.
/// The DAO scopes each DB lock inside its own block, so no lock is held across
/// an `.await`.
async fn collect_proxy_diag(state: &AppState) -> ProxyDiag {
    let status = state.proxy_service.get_status().await.ok();
    let running = status.as_ref().is_some_and(|s| s.running);
    let listen = match status.filter(|s| s.running) {
        Some(s) => Some(format!("{}:{}", s.address, s.port)),
        None => state
            .db
            .get_global_proxy_config()
            .await
            .ok()
            .map(|c| format!("{}:{}", c.listen_address, c.listen_port)),
    };

    let mut per_app = Vec::new();
    for app in PROXY_APPS {
        if let Ok(config) = state.db.get_proxy_config_for_app(app.as_str()).await {
            per_app.push(ProxyAppDiag {
                app,
                takeover: config.enabled,
                auto_failover: config.auto_failover_enabled,
            });
        }
    }

    ProxyDiag {
        running,
        listen,
        per_app,
    }
}

fn file_len(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|m| m.len())
}

/// Build the redacted diagnostics report shown by About → "Copy diagnostics".
#[tauri::command]
pub async fn get_diagnostics_report(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let app_version = app.package_info().version.to_string();

    // Async part first; the synchronous DB reads below hold no lock across `.await`.
    let proxy = collect_proxy_diag(&state).await;

    let settings = crate::settings::get_settings();
    let apps = collect_app_summaries(&state.db, &settings).map_err(|e| e.to_string())?;
    let db_user_version = state.db.user_version().ok();
    let log_config = state.db.get_log_config().unwrap_or_default();

    let visible_apps = {
        let visible = settings.visible_apps.clone().unwrap_or_default();
        AppType::all().filter(|a| visible.is_visible(a)).collect()
    };

    let log_dir = crate::panic_hook::get_log_dir();
    let info = DiagnosticsInfo {
        app_version,
        os_arch: crate::panic_hook::os_arch(),
        portable: super::misc::detect_portable_mode().unwrap_or(false),
        config_dir: crate::config::get_app_config_dir(),
        db_user_version,
        schema_version: SCHEMA_VERSION,
        language: settings.language.clone(),
        visible_apps,
        apps,
        proxy,
        log_enabled: log_config.enabled,
        log_level: log_config.level,
        log_file_bytes: file_len(&log_dir.join(crate::panic_hook::LOG_FILE_NAME)),
        prev_log_file_bytes: file_len(&log_dir.join(crate::panic_hook::PREV_LOG_FILE_NAME)),
    };

    let home = crate::config::get_home_dir();
    Ok(render_diagnostics(&info, Some(&home)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{Provider, ProviderMeta};
    use crate::settings::CustomEndpoint;
    use serde_json::json;

    const SECRET_TOKEN: &str = "sk-ant-diag-secret-token-0123456789";
    const SECRET_BASE_URL: &str = "https://diag-secret-base.example.com/v1";
    const DISTINCTIVE_NAME: &str = "Zyxwvut Distinctive Relay";
    const CUSTOM_ENDPOINT: &str = "https://diag-custom-endpoint.example.org/api";

    fn sample_info(apps: Vec<AppDiag>) -> DiagnosticsInfo {
        DiagnosticsInfo {
            app_version: "3.19.0".to_string(),
            os_arch: "linux (unix) / x86_64".to_string(),
            portable: false,
            config_dir: PathBuf::from("/home/alice/.cc-switch"),
            db_user_version: Some(SCHEMA_VERSION),
            schema_version: SCHEMA_VERSION,
            language: Some("en".to_string()),
            visible_apps: vec![AppType::Claude, AppType::Codex],
            apps,
            proxy: ProxyDiag {
                running: true,
                listen: Some("127.0.0.1:15721".to_string()),
                per_app: vec![ProxyAppDiag {
                    app: AppType::Claude,
                    takeover: true,
                    auto_failover: false,
                }],
            },
            log_enabled: true,
            log_level: "info".to_string(),
            log_file_bytes: Some(4096),
            prev_log_file_bytes: None,
        }
    }

    fn secret_provider() -> Provider {
        let mut provider = Provider::with_id(
            "diag-provider".to_string(),
            DISTINCTIVE_NAME.to_string(),
            json!({
                "env": {
                    "ANTHROPIC_AUTH_TOKEN": SECRET_TOKEN,
                    "ANTHROPIC_BASE_URL": SECRET_BASE_URL,
                }
            }),
            Some(SECRET_BASE_URL.to_string()),
        );
        provider.category = Some("custom".to_string());
        let mut meta = ProviderMeta::default();
        meta.custom_endpoints.insert(
            CUSTOM_ENDPOINT.to_string(),
            CustomEndpoint {
                url: CUSTOM_ENDPOINT.to_string(),
                added_at: 1,
                last_used: None,
            },
        );
        provider.meta = Some(meta);
        provider
    }

    #[test]
    fn render_diagnostics_replaces_home_with_tilde() {
        let info = sample_info(Vec::new());
        let report = render_diagnostics(&info, Some(Path::new("/home/alice")));

        assert!(report.contains(&format!("config_dir: ~{MAIN_SEPARATOR}.cc-switch")));
        assert!(!report.contains("/home/alice"));

        // Outside home the path is shown verbatim (e.g. portable mode).
        let report = render_diagnostics(&info, Some(Path::new("/home/bob")));
        assert!(report.contains("config_dir: /home/alice/.cc-switch"));

        // The home dir itself collapses to `~`; a root "home" is never stripped.
        let mut info = sample_info(Vec::new());
        info.config_dir = PathBuf::from("/home/alice");
        let report = render_diagnostics(&info, Some(Path::new("/home/alice")));
        assert!(report.contains("config_dir: ~\n"));
        let report = render_diagnostics(&info, Some(Path::new("/")));
        assert!(report.contains("config_dir: /home/alice\n"));
    }

    #[test]
    fn render_diagnostics_lists_required_sections() {
        let apps = vec![
            AppDiag {
                app: AppType::Claude,
                custom_dir_set: true,
                provider_count: 3,
                current_category: Some("third_party".to_string()),
            },
            AppDiag {
                app: AppType::OpenCode,
                custom_dir_set: false,
                provider_count: 2,
                current_category: None,
            },
        ];
        let report = render_diagnostics(&sample_info(apps), None);

        assert!(report.starts_with("```text\n"));
        assert!(report.ends_with("```"));
        for needle in [
            "app_version: 3.19.0",
            "os_arch: linux (unix) / x86_64",
            "portable: no",
            "config_dir: ",
            &format!("db_user_version: {SCHEMA_VERSION}"),
            &format!("schema_version: {SCHEMA_VERSION}"),
            "language: en",
            "visible_apps: claude, codex",
            "[apps]",
            "claude: providers=3, current_category=third_party, custom_dir=yes",
            "opencode: providers=2, current_category=n/a (additive), custom_dir=no",
            "[proxy]",
            "running: yes",
            "listen: 127.0.0.1:15721",
            "claude: takeover=on, auto_failover=off",
            "[logging]",
            "log_enabled: yes",
            "log_level: info",
            "log_file: 4096 bytes",
            "prev_log_file: missing",
        ] {
            assert!(report.contains(needle), "missing `{needle}` in:\n{report}");
        }
    }

    #[test]
    fn collect_app_summaries_never_contains_secrets() {
        let db = Database::memory().expect("memory db");
        db.save_provider("claude", &secret_provider())
            .expect("save provider");
        db.set_current_provider("claude", "diag-provider")
            .expect("set current");

        let settings = AppSettings::default();
        let apps = collect_app_summaries(&db, &settings).expect("collect");

        let claude = apps
            .iter()
            .find(|a| a.app == AppType::Claude)
            .expect("claude summary");
        assert_eq!(claude.provider_count, 1);
        assert_eq!(claude.current_category.as_deref(), Some("custom"));
        assert_eq!(apps.len(), AppType::all().count());

        let report = render_diagnostics(&sample_info(apps), None);
        for secret in [
            SECRET_TOKEN,
            SECRET_BASE_URL,
            DISTINCTIVE_NAME,
            CUSTOM_ENDPOINT,
            "diag-secret-base",
            "diag-custom-endpoint",
        ] {
            assert!(
                !report.contains(secret),
                "report leaked `{secret}`:\n{report}"
            );
        }
    }

    #[test]
    fn collect_app_summaries_reports_custom_dir_as_bool_only() {
        let db = Database::memory().expect("memory db");
        let settings = AppSettings {
            claude_config_dir: Some("/home/alice/private-claude-dir".to_string()),
            codex_config_dir: Some("   ".to_string()),
            ..AppSettings::default()
        };

        let apps = collect_app_summaries(&db, &settings).expect("collect");
        let find = |app: AppType| apps.iter().find(|a| a.app == app).cloned().expect("app");
        assert!(find(AppType::Claude).custom_dir_set);
        assert!(!find(AppType::Codex).custom_dir_set);
        assert!(!find(AppType::Gemini).custom_dir_set);
        assert_eq!(find(AppType::Claude).current_category, None);

        let report = render_diagnostics(&sample_info(apps), None);
        assert!(report.contains("claude: providers=0, current_category=none, custom_dir=yes"));
        assert!(!report.contains("private-claude-dir"));
    }

    #[test]
    fn unknown_categories_are_reported_as_other() {
        assert_eq!(normalize_category(Some("official")), "official");
        assert_eq!(normalize_category(Some("omo-slim")), "omo-slim");
        assert_eq!(normalize_category(None), "uncategorized");
        assert_eq!(normalize_category(Some("  ")), "uncategorized");
        assert_eq!(normalize_category(Some("My Secret Relay")), "other");
    }
}
