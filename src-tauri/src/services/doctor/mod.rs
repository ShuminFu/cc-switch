//! Doctor / diagnostics (UX-F6, LIVE-F4, PLAT-F1/F2/F3/F6).
//!
//! One place that collects the app's scattered health signals into a list of
//! checks, each with a severity and the fixes the UI can offer:
//!
//! - [`locations`]: where each app's config lives and why, symlinks,
//!   permissions, BOM/CRLF and whether the files parse (LIVE-F4);
//! - [`startup`]: auto-launch registration, single-instance bus, writable log
//!   directory and an off-screen window (PLAT-F6);
//! - runtime signals gathered by [`collect_runtime_checks`]: broken takeover,
//!   Claude Desktop profile drift, OpenClaw health, env conflicts, unhealthy
//!   providers and session-scan failures (UX-F6 / PLAT-F3);
//! - [`logs`]: a redacted log tail for the in-app viewer (PLAT-F2);
//! - [`bundle`]: a redacted diagnostics zip (PLAT-F1).
//!
//! Every text that leaves this module (check details, log lines, bundle
//! entries) goes through [`redact_text`], so secrets never reach the UI or an
//! exported bundle.

pub mod bundle;
pub mod locations;
pub mod logs;
pub mod startup;

use serde::{Deserialize, Serialize};

use crate::services::env_checker::EnvConflict;

/// How serious a check result is. `Ok` and `Info` keep the overall status green.
#[derive(
    Debug, Clone, Copy, Serialize, Deserialize, specta::Type, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "lowercase")]
pub enum DoctorSeverity {
    Ok,
    Info,
    Warning,
    Error,
}

/// Group a check is shown under.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DoctorCategory {
    Config,
    Environment,
    Proxy,
    Integration,
    Sessions,
    Startup,
}

/// A one-click fix offered for a check.
///
/// Backend fixes go through `apply_doctor_fix`; `startProxy`, `removeEnvVars`,
/// `reapplyProvider` and `openApp` are carried out by the UI with existing
/// commands (and a confirmation where they change anything).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DoctorFix {
    /// Restrict a config file to its owner (Unix `chmod 600`).
    Chmod600,
    /// Strip a UTF-8 BOM and convert CRLF to LF (a backup copy is kept).
    NormalizeText,
    /// Open the file in the system's default editor.
    OpenFile,
    /// Open the containing folder.
    OpenFolder,
    /// Re-register auto-launch for the current executable.
    RepairAutoLaunch,
    /// Move the main window back onto the primary monitor.
    CenterWindow,
    /// Replace plaintext keys in old backups with keychain references (FEAT-12).
    ScrubBackups,
    StartProxy,
    RemoveEnvVars,
    ReapplyProvider,
    OpenApp,
}

/// One check result.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DoctorCheck {
    /// Stable id, unique within a report.
    pub id: String,
    pub category: DoctorCategory,
    pub severity: DoctorSeverity,
    /// Message code; the UI translates `doctor.codes.<code>`.
    pub code: String,
    /// App the check is about (`claude`, `codex`, …).
    pub app: Option<String>,
    /// Path (or other target) the fixes act on.
    pub target: Option<String>,
    /// Extra, already redacted detail (an error message, variable names, …).
    pub detail: Option<String>,
    pub fixes: Vec<DoctorFix>,
}

impl DoctorCheck {
    pub fn new(
        id: impl Into<String>,
        category: DoctorCategory,
        severity: DoctorSeverity,
        code: &str,
    ) -> Self {
        Self {
            id: id.into(),
            category,
            severity,
            code: code.to_string(),
            app: None,
            target: None,
            detail: None,
            fixes: Vec::new(),
        }
    }

    pub fn app(mut self, app: impl Into<String>) -> Self {
        self.app = Some(app.into());
        self
    }

    pub fn target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    pub fn detail(mut self, detail: impl AsRef<str>) -> Self {
        self.detail = Some(redact_text(detail.as_ref()));
        self
    }

    pub fn fixes(mut self, fixes: &[DoctorFix]) -> Self {
        self.fixes = fixes.to_vec();
        self
    }
}

/// Env conflicts of one app (values masked), for the "remove variables" fix.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AppEnvConflicts {
    pub app: String,
    pub conflicts: Vec<EnvConflict>,
}

/// Everything the Doctor panel shows.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    /// RFC 3339 time the report was made.
    pub generated_at: String,
    pub overall: DoctorSeverity,
    pub checks: Vec<DoctorCheck>,
    pub locations: Vec<locations::ConfigLocation>,
    pub env_conflicts: Vec<AppEnvConflicts>,
}

/// Worst severity among the checks (`Info` counts as `Ok`).
pub fn overall_severity(checks: &[DoctorCheck]) -> DoctorSeverity {
    match checks.iter().map(|c| c.severity).max() {
        Some(DoctorSeverity::Error) => DoctorSeverity::Error,
        Some(DoctorSeverity::Warning) => DoctorSeverity::Warning,
        _ => DoctorSeverity::Ok,
    }
}

/// Redact secrets and replace the home directory with `~`.
///
/// Used for every string the Doctor shows or exports.
pub fn redact_text(text: &str) -> String {
    let redacted = crate::session_manager::redact::redact_secrets(text);
    replace_home(&redacted, &crate::config::get_home_dir())
}

/// Replace occurrences of `home` with `~` (both slash styles on Windows paths).
pub fn replace_home(text: &str, home: &std::path::Path) -> String {
    let home = home.to_string_lossy();
    let home = home.trim_end_matches(['/', '\\']);
    // A bare "/" or "." home would mangle every path: leave the text alone.
    if home.len() < 2 {
        return text.to_string();
    }
    let mut out = text.replace(home, "~");
    let alt = if home.contains('\\') {
        home.replace('\\', "/")
    } else {
        home.replace('/', "\\")
    };
    if alt != home && alt.len() > 1 {
        out = out.replace(&alt, "~");
    }
    out
}

/// Env-conflict apps (the ones `env_checker` has keywords for).
pub const ENV_CONFLICT_APPS: [&str; 3] = ["claude", "codex", "gemini"];

/// Masked env conflicts per app, and one check per app that has any.
pub fn collect_env_checks() -> (Vec<AppEnvConflicts>, Vec<DoctorCheck>) {
    let mut all = Vec::new();
    let mut checks = Vec::new();
    for app in ENV_CONFLICT_APPS {
        let found = match crate::services::env_checker::check_env_conflicts(app) {
            Ok(found) => crate::services::env_checker::masked(found),
            Err(e) => {
                log::debug!("[Doctor] env conflict check for {app} failed: {e}");
                continue;
            }
        };
        if found.is_empty() {
            continue;
        }
        let mut names: Vec<&str> = found.iter().map(|c| c.var_name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        checks.push(
            DoctorCheck::new(
                format!("env.{app}"),
                DoctorCategory::Environment,
                DoctorSeverity::Warning,
                "envConflict",
            )
            .app(app)
            .detail(names.join(", "))
            .fixes(&[DoctorFix::RemoveEnvVars]),
        );
        all.push(AppEnvConflicts {
            app: app.to_string(),
            conflicts: found,
        });
    }
    (all, checks)
}

/// Inputs for the runtime checks, gathered by the command layer.
pub struct RuntimeInputs {
    pub proxy_running: bool,
    pub takeover: Option<crate::proxy::types::ProxyTakeoverStatus>,
    pub claude_desktop: Option<crate::claude_desktop_config::ClaudeDesktopStatus>,
    pub openclaw_warnings: Vec<crate::openclaw_config::OpenClawHealthWarning>,
    pub unhealthy_providers: Vec<UnhealthyProvider>,
    pub session_scan_issues: Vec<crate::session_manager::ProviderScanIssue>,
    /// Old backups / `config.json.migrated` that still hold plaintext keys
    /// while keychain mode is on: (file, secret count). FEAT-12.
    pub archived_plaintext_secrets: Vec<(String, usize)>,
    /// Where the secret vault keeps values (FEAT-12).
    pub secret_storage: SecretStorageInputs,
}

/// Secret vault state for the Doctor (FEAT-12).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SecretStorageInputs {
    /// "Store API keys in the system keychain" is on.
    pub keychain_mode: bool,
    pub backend: Option<crate::services::secret_backends::SecretBackend>,
    /// The encrypted file.
    pub file_path: Option<String>,
    /// Values in the encrypted file.
    pub file_entries: usize,
    /// Why the encrypted file cannot be read.
    pub file_error: Option<String>,
}

/// A provider whose circuit breaker considers it unhealthy.
#[derive(Debug, Clone, PartialEq)]
pub struct UnhealthyProvider {
    pub app: String,
    pub name: String,
    pub consecutive_failures: u32,
    pub last_error: Option<String>,
}

/// Apps whose takeover can break when the proxy is not running.
const TAKEOVER_APPS: [crate::app_config::AppType; 7] = [
    crate::app_config::AppType::Claude,
    crate::app_config::AppType::Codex,
    crate::app_config::AppType::Gemini,
    crate::app_config::AppType::GrokBuild,
    crate::app_config::AppType::OpenCode,
    crate::app_config::AppType::OpenClaw,
    crate::app_config::AppType::Hermes,
];

fn trim_url(url: &str) -> &str {
    url.trim_end_matches('/')
}

/// Turn runtime signals into checks (pure, so it is unit-tested directly).
pub fn collect_runtime_checks(inputs: &RuntimeInputs) -> Vec<DoctorCheck> {
    use crate::provider::ClaudeDesktopMode;
    use DoctorCategory as C;
    use DoctorSeverity as S;

    let mut checks = Vec::new();

    // Takeover enabled while the proxy is stopped: every request of that app fails.
    if let Some(takeover) = &inputs.takeover {
        if !inputs.proxy_running {
            for app in TAKEOVER_APPS {
                if takeover.is_taken_over(&app) {
                    checks.push(
                        DoctorCheck::new(
                            format!("proxy.takeover.{}", app.as_str()),
                            C::Proxy,
                            S::Error,
                            "takeoverBroken",
                        )
                        .app(app.as_str())
                        .fixes(&[DoctorFix::StartProxy]),
                    );
                }
            }
        }
    }

    if let Some(status) = &inputs.claude_desktop {
        if status.supported && status.configured {
            let app = "claude-desktop";
            if matches!(status.mode, Some(ClaudeDesktopMode::Proxy)) && !status.proxy_running {
                checks.push(
                    DoctorCheck::new(
                        "integration.claudeDesktop.proxyStopped",
                        C::Integration,
                        S::Error,
                        "claudeDesktopProxyStopped",
                    )
                    .app(app)
                    .fixes(&[DoctorFix::StartProxy]),
                );
            }
            if status.stale_raw_models {
                checks.push(
                    DoctorCheck::new(
                        "integration.claudeDesktop.staleModels",
                        C::Integration,
                        S::Warning,
                        "claudeDesktopStaleModels",
                    )
                    .app(app)
                    .fixes(&[DoctorFix::ReapplyProvider]),
                );
            }
            if status.missing_route_mappings {
                checks.push(
                    DoctorCheck::new(
                        "integration.claudeDesktop.missingRoutes",
                        C::Integration,
                        S::Warning,
                        "claudeDesktopMissingRoutes",
                    )
                    .app(app)
                    .fixes(&[DoctorFix::OpenApp]),
                );
            }
            if matches!(status.mode, Some(ClaudeDesktopMode::Proxy))
                && !status.gateway_token_configured
            {
                checks.push(
                    DoctorCheck::new(
                        "integration.claudeDesktop.gatewayToken",
                        C::Integration,
                        S::Warning,
                        "claudeDesktopGatewayToken",
                    )
                    .app(app)
                    .fixes(&[DoctorFix::ReapplyProvider]),
                );
            }
            if let (Some(expected), Some(actual)) =
                (&status.expected_base_url, &status.actual_base_url)
            {
                if trim_url(expected) != trim_url(actual) {
                    checks.push(
                        DoctorCheck::new(
                            "integration.claudeDesktop.baseUrl",
                            C::Integration,
                            S::Warning,
                            "claudeDesktopBaseUrlMismatch",
                        )
                        .app(app)
                        .detail(format!("{} → {}", trim_url(actual), trim_url(expected)))
                        .fixes(&[DoctorFix::ReapplyProvider]),
                    );
                }
            }
        }
    }

    for (i, warning) in inputs.openclaw_warnings.iter().enumerate() {
        let mut check = DoctorCheck::new(
            format!("integration.openclaw.{i}.{}", warning.code),
            C::Integration,
            S::Warning,
            "openclawHealth",
        )
        .app("openclaw")
        .detail(&warning.message)
        .fixes(&[DoctorFix::OpenApp]);
        if let Some(path) = &warning.path {
            check = check.target(path.clone());
        }
        checks.push(check);
    }

    for p in &inputs.unhealthy_providers {
        let mut detail = format!("{} ({}×)", p.name, p.consecutive_failures);
        if let Some(err) = &p.last_error {
            detail.push_str(": ");
            detail.push_str(err);
        }
        checks.push(
            DoctorCheck::new(
                format!("proxy.health.{}.{}", p.app, p.name),
                C::Proxy,
                S::Warning,
                "providerUnhealthy",
            )
            .app(p.app.clone())
            .detail(detail)
            .fixes(&[DoctorFix::OpenApp]),
        );
    }

    if !inputs.archived_plaintext_secrets.is_empty() {
        let secrets: usize = inputs
            .archived_plaintext_secrets
            .iter()
            .map(|(_, n)| n)
            .sum();
        let files = inputs
            .archived_plaintext_secrets
            .iter()
            .map(|(file, n)| format!("{file} ({n})"))
            .collect::<Vec<_>>()
            .join(", ");
        checks.push(
            DoctorCheck::new(
                "config.backups.plaintextSecrets",
                C::Config,
                S::Warning,
                "backupPlaintextSecrets",
            )
            .detail(format!("{secrets}: {files}"))
            .fixes(&[DoctorFix::ScrubBackups]),
        );
    }

    let vault = &inputs.secret_storage;
    if let Some(error) = &vault.file_error {
        let mut check = DoctorCheck::new(
            "config.secrets.vaultUnreadable",
            C::Config,
            S::Error,
            "secretVaultUnreadable",
        )
        .detail(error);
        if let Some(path) = &vault.file_path {
            check = check.target(path.clone()).fixes(&[DoctorFix::OpenFolder]);
        }
        checks.push(check);
    } else if vault.keychain_mode
        && vault.backend == Some(crate::services::secret_backends::SecretBackend::EncryptedFile)
    {
        let mut check = DoctorCheck::new(
            "config.secrets.fileFallback",
            C::Config,
            S::Info,
            "secretStorageFileFallback",
        )
        .detail(vault.file_entries.to_string());
        if let Some(path) = &vault.file_path {
            check = check.target(path.clone()).fixes(&[DoctorFix::OpenFolder]);
        }
        checks.push(check);
    }

    for issue in &inputs.session_scan_issues {
        checks.push(
            DoctorCheck::new(
                format!("sessions.scan.{}", issue.provider_id),
                C::Sessions,
                S::Warning,
                "sessionScanFailed",
            )
            .app(issue.provider_id.clone())
            .detail(match &issue.error {
                Some(error) => error.clone(),
                None => format!(
                    "{} session file(s) could not be parsed and were skipped",
                    issue.skipped_files
                ),
            }),
        );
    }

    checks
}

/// Providers marked unhealthy by the circuit breaker (read straight from the
/// `provider_health` table; names looked up for display).
pub fn unhealthy_providers(db: &crate::database::Database) -> Vec<UnhealthyProvider> {
    let rows: Vec<(String, String, u32, Option<String>)> = {
        let Ok(conn) = db.conn.lock() else {
            return Vec::new();
        };
        db.apply_pending_health(&conn);
        let Ok(mut stmt) = conn.prepare(
            "SELECT provider_id, app_type, consecutive_failures, last_error
             FROM provider_health WHERE is_healthy = 0
             ORDER BY app_type, provider_id LIMIT 50",
        ) else {
            return Vec::new();
        };
        let mapped = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?.max(0) as u32,
                row.get::<_, Option<String>>(3)?,
            ))
        });
        match mapped {
            Ok(iter) => iter.filter_map(Result::ok).collect(),
            Err(_) => Vec::new(),
        }
    };
    rows.into_iter()
        .map(|(id, app, failures, last_error)| {
            let name = db
                .get_provider_by_id(&id, &app)
                .ok()
                .flatten()
                .map(|p| p.name)
                .unwrap_or(id);
            UnhealthyProvider {
                app,
                name,
                consecutive_failures: failures,
                last_error,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::types::ProxyTakeoverStatus;

    fn empty_inputs() -> RuntimeInputs {
        RuntimeInputs {
            proxy_running: false,
            takeover: None,
            claude_desktop: None,
            openclaw_warnings: Vec::new(),
            unhealthy_providers: Vec::new(),
            session_scan_issues: Vec::new(),
            archived_plaintext_secrets: Vec::new(),
            secret_storage: SecretStorageInputs::default(),
        }
    }

    #[test]
    fn secret_storage_backend_is_reported() {
        use crate::services::secret_backends::SecretBackend;
        let mut inputs = empty_inputs();
        inputs.secret_storage = SecretStorageInputs {
            keychain_mode: true,
            backend: Some(SecretBackend::Keychain),
            file_path: None,
            file_entries: 0,
            file_error: None,
        };
        assert!(collect_runtime_checks(&inputs).is_empty());

        inputs.secret_storage.backend = Some(SecretBackend::EncryptedFile);
        inputs.secret_storage.file_path = Some("/home/u/.cc-switch/secret-vault.bin".into());
        inputs.secret_storage.file_entries = 4;
        let checks = collect_runtime_checks(&inputs);
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].code, "secretStorageFileFallback");
        assert_eq!(checks[0].severity, DoctorSeverity::Info);
        assert_eq!(checks[0].detail.as_deref(), Some("4"));
        assert_eq!(
            checks[0].target.as_deref(),
            Some("/home/u/.cc-switch/secret-vault.bin")
        );

        // Mode off: the fallback is not news, but a broken file always is.
        inputs.secret_storage.keychain_mode = false;
        assert!(collect_runtime_checks(&inputs).is_empty());
        inputs.secret_storage.file_error = Some("corrupted".into());
        let checks = collect_runtime_checks(&inputs);
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].code, "secretVaultUnreadable");
        assert_eq!(checks[0].severity, DoctorSeverity::Error);
    }

    #[test]
    fn plaintext_in_old_backups_is_one_fixable_warning() {
        let mut inputs = empty_inputs();
        assert!(collect_runtime_checks(&inputs).is_empty());
        inputs.archived_plaintext_secrets = vec![
            ("backups/db_backup_1.db".into(), 3),
            ("config.json.migrated".into(), 2),
        ];
        let checks = collect_runtime_checks(&inputs);
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].code, "backupPlaintextSecrets");
        assert_eq!(checks[0].severity, DoctorSeverity::Warning);
        assert_eq!(checks[0].fixes, vec![DoctorFix::ScrubBackups]);
        assert_eq!(
            checks[0].detail.as_deref(),
            Some("5: backups/db_backup_1.db (3), config.json.migrated (2)")
        );
    }

    fn takeover(claude: bool, codex: bool) -> ProxyTakeoverStatus {
        ProxyTakeoverStatus {
            claude,
            codex,
            gemini: false,
            grokbuild: false,
            opencode: false,
            openclaw: false,
            hermes: false,
        }
    }

    #[test]
    fn overall_ignores_info_and_takes_the_worst() {
        let info = DoctorCheck::new("a", DoctorCategory::Config, DoctorSeverity::Info, "x");
        let warn = DoctorCheck::new("b", DoctorCategory::Config, DoctorSeverity::Warning, "x");
        let err = DoctorCheck::new("c", DoctorCategory::Config, DoctorSeverity::Error, "x");
        assert_eq!(overall_severity(&[]), DoctorSeverity::Ok);
        assert_eq!(
            overall_severity(std::slice::from_ref(&info)),
            DoctorSeverity::Ok
        );
        assert_eq!(
            overall_severity(&[info.clone(), warn.clone()]),
            DoctorSeverity::Warning
        );
        assert_eq!(overall_severity(&[warn, err, info]), DoctorSeverity::Error);
    }

    #[test]
    fn broken_takeover_is_reported_only_when_proxy_is_stopped() {
        let mut inputs = empty_inputs();
        inputs.takeover = Some(takeover(true, true));
        let checks = collect_runtime_checks(&inputs);
        let broken: Vec<_> = checks
            .iter()
            .filter(|c| c.code == "takeoverBroken")
            .map(|c| c.app.clone().unwrap())
            .collect();
        assert_eq!(broken, vec!["claude", "codex"]);
        assert!(checks
            .iter()
            .all(|c| c.fixes == vec![DoctorFix::StartProxy]));

        inputs.proxy_running = true;
        assert!(collect_runtime_checks(&inputs).is_empty());
    }

    #[test]
    fn claude_desktop_drift_maps_to_fixable_checks() {
        use crate::claude_desktop_config::ClaudeDesktopStatus;
        use crate::provider::ClaudeDesktopMode;
        let mut inputs = empty_inputs();
        inputs.claude_desktop = Some(ClaudeDesktopStatus {
            supported: true,
            configured: true,
            applied_id: None,
            profile_path: None,
            config_library_path: None,
            mode: Some(ClaudeDesktopMode::Proxy),
            expected_base_url: Some("http://127.0.0.1:15721/".into()),
            actual_base_url: Some("http://127.0.0.1:9999".into()),
            proxy_running: false,
            stale_raw_models: true,
            missing_route_mappings: false,
            gateway_token_configured: true,
        });
        let codes: Vec<_> = collect_runtime_checks(&inputs)
            .into_iter()
            .map(|c| c.code)
            .collect();
        assert_eq!(
            codes,
            vec![
                "claudeDesktopProxyStopped",
                "claudeDesktopStaleModels",
                "claudeDesktopBaseUrlMismatch"
            ]
        );

        // Trailing slashes alone are not a mismatch; unsupported platforms are skipped.
        let status = inputs.claude_desktop.as_mut().unwrap();
        status.actual_base_url = Some("http://127.0.0.1:15721".into());
        status.proxy_running = true;
        status.stale_raw_models = false;
        assert!(collect_runtime_checks(&inputs).is_empty());
        inputs.claude_desktop.as_mut().unwrap().supported = false;
        inputs.claude_desktop.as_mut().unwrap().stale_raw_models = true;
        assert!(collect_runtime_checks(&inputs).is_empty());
    }

    #[test]
    fn details_are_redacted() {
        let mut inputs = empty_inputs();
        inputs.unhealthy_providers.push(UnhealthyProvider {
            app: "claude".into(),
            name: "Relay".into(),
            consecutive_failures: 3,
            last_error: Some("401 for key sk-ant-abcdefghijklmnopqrstuvwxyz0123".into()),
        });
        inputs
            .session_scan_issues
            .push(crate::session_manager::ProviderScanIssue {
                provider_id: "codex".into(),
                error: Some("token=supersecretvalue123 failed".into()),
                skipped_files: 0,
            });
        let checks = collect_runtime_checks(&inputs);
        let joined: String = checks.iter().filter_map(|c| c.detail.clone()).collect();
        assert!(!joined.contains("sk-ant-abcdef"), "{joined}");
        assert!(!joined.contains("supersecretvalue123"), "{joined}");
        assert!(joined.contains("Relay (3×)"));
    }

    #[test]
    fn replace_home_handles_both_separators() {
        let home = std::path::Path::new("/home/alice");
        assert_eq!(
            replace_home("/home/alice/.claude/settings.json", home),
            "~/.claude/settings.json"
        );
        assert_eq!(replace_home("nothing here", home), "nothing here");
        let win = std::path::Path::new(r"C:\Users\Bob");
        assert_eq!(
            replace_home(r"C:\Users\Bob\.codex and C:/Users/Bob/.codex", win),
            r"~\.codex and ~/.codex"
        );
        // A degenerate home must not rewrite every slash.
        assert_eq!(
            replace_home("/etc/hosts", std::path::Path::new("/")),
            "/etc/hosts"
        );
    }
}
