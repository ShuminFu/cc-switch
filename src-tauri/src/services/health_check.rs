//! Configuration health check / doctor (FEAT-08).
//!
//! Runs non-destructive checks across live CLI configs, the proxy, the local
//! database and file permissions, and produces a redacted report that users
//! can paste into bug reports.

use serde::Serialize;
use std::path::Path;

use crate::app_config::AppType;
use crate::store::AppState;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Ok,
    Warn,
    Error,
    Skipped,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthCheck {
    /// Stable identifier, also used as the i18n key suffix on the frontend
    pub id: String,
    pub status: CheckStatus,
    /// Short human-readable detail (already redacted)
    pub detail: String,
    /// A fix the frontend can offer, if any
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl HealthCheck {
    fn new(id: impl Into<String>, status: CheckStatus, detail: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            status,
            detail: crate::log_redact::redact_for_log(&detail.into()),
            fix: None,
        }
    }
    fn with_fix(mut self, fix: &str) -> Self {
        self.fix = Some(fix.to_string());
        self
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthReport {
    pub app_version: String,
    pub os: String,
    pub generated_at: String,
    pub checks: Vec<HealthCheck>,
}

impl HealthReport {
    /// Plain-text report for bug reports (all details already redacted).
    pub fn to_text(&self) -> String {
        let mut out = format!(
            "CC Switch {} · {} · {}\n",
            self.app_version, self.os, self.generated_at
        );
        for c in &self.checks {
            let mark = match c.status {
                CheckStatus::Ok => "OK  ",
                CheckStatus::Warn => "WARN",
                CheckStatus::Error => "ERR ",
                CheckStatus::Skipped => "SKIP",
            };
            out.push_str(&format!("[{mark}] {}: {}\n", c.id, c.detail));
        }
        out
    }
}

fn check_json_file(id: &str, path: &Path) -> HealthCheck {
    if !path.exists() {
        return HealthCheck::new(id, CheckStatus::Skipped, "not present");
    }
    match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => HealthCheck::new(id, CheckStatus::Ok, "empty"),
        Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(_) => HealthCheck::new(id, CheckStatus::Ok, "valid JSON"),
            Err(e) => HealthCheck::new(id, CheckStatus::Error, format!("invalid JSON: {e}")),
        },
        Err(e) => HealthCheck::new(id, CheckStatus::Error, format!("cannot read: {e}")),
    }
}

fn check_toml_file(id: &str, path: &Path) -> HealthCheck {
    if !path.exists() {
        return HealthCheck::new(id, CheckStatus::Skipped, "not present");
    }
    match std::fs::read_to_string(path) {
        Ok(text) => match text.parse::<toml_edit::DocumentMut>() {
            Ok(_) => HealthCheck::new(id, CheckStatus::Ok, "valid TOML"),
            Err(e) => HealthCheck::new(id, CheckStatus::Error, format!("invalid TOML: {e}")),
        },
        Err(e) => HealthCheck::new(id, CheckStatus::Error, format!("cannot read: {e}")),
    }
}

/// Secret-bearing files should not be readable by other users.
#[cfg(unix)]
fn check_private_permissions(id: &str, path: &Path) -> HealthCheck {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(meta) => {
            let mode = meta.permissions().mode() & 0o777;
            if mode & 0o077 == 0 {
                HealthCheck::new(id, CheckStatus::Ok, format!("mode {mode:o}"))
            } else {
                HealthCheck::new(
                    id,
                    CheckStatus::Warn,
                    format!("mode {mode:o}: readable by other users"),
                )
                .with_fix("fixPermissions")
            }
        }
        Err(_) => HealthCheck::new(id, CheckStatus::Skipped, "not present"),
    }
}

#[cfg(not(unix))]
fn check_private_permissions(id: &str, _path: &Path) -> HealthCheck {
    HealthCheck::new(id, CheckStatus::Skipped, "not applicable on this OS")
}

/// Files whose permissions the doctor checks and can tighten.
pub fn secret_files() -> Vec<(&'static str, std::path::PathBuf)> {
    vec![
        (
            "permissions.ccSwitchSettings",
            crate::settings::settings_file_path(),
        ),
        (
            "permissions.claudeSettings",
            crate::config::get_claude_settings_path(),
        ),
        (
            "permissions.codexAuth",
            crate::codex_config::get_codex_auth_path(),
        ),
        (
            "permissions.geminiEnv",
            crate::gemini_config::get_gemini_env_path(),
        ),
    ]
}

/// Tighten secret-bearing files to 0600 (unix only). Returns how many changed.
pub fn fix_permissions() -> Result<usize, String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut changed = 0;
        for (_, path) in secret_files() {
            if let Ok(meta) = std::fs::metadata(&path) {
                if meta.permissions().mode() & 0o077 != 0 {
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    changed += 1;
                }
            }
        }
        Ok(changed)
    }
    #[cfg(not(unix))]
    {
        Ok(0)
    }
}

pub async fn run(state: &AppState) -> HealthReport {
    // 1. Live configs parse
    let mut checks = vec![
        check_json_file(
            "liveConfig.claude",
            &crate::config::get_claude_settings_path(),
        ),
        check_json_file(
            "liveConfig.claudeMcp",
            &crate::config::get_claude_mcp_path(),
        ),
        check_toml_file(
            "liveConfig.codex",
            &crate::codex_config::get_codex_config_path(),
        ),
        check_json_file(
            "liveConfig.codexAuth",
            &crate::codex_config::get_codex_auth_path(),
        ),
        check_json_file(
            "liveConfig.gemini",
            &crate::gemini_config::get_gemini_settings_path(),
        ),
    ];

    // 2. Takeover placeholders left behind while the proxy is stopped
    let proxy_running = state.proxy_service.is_running().await;
    for app in [AppType::Claude, AppType::Codex, AppType::Gemini] {
        let id = format!("takeover.{}", app.as_str());
        let taken_over = state
            .proxy_service
            .detect_takeover_in_live_config_for_app(&app);
        let check = if taken_over && !proxy_running {
            HealthCheck::new(
                id,
                CheckStatus::Error,
                "live config points at the local proxy but the proxy is not running",
            )
            .with_fix("startProxy")
        } else if taken_over {
            HealthCheck::new(id, CheckStatus::Ok, "taken over by the running proxy")
        } else {
            HealthCheck::new(id, CheckStatus::Ok, "not taken over")
        };
        checks.push(check);
    }

    // 3. Proxy status
    checks.push(if proxy_running {
        HealthCheck::new("proxy.running", CheckStatus::Ok, "running")
    } else {
        HealthCheck::new("proxy.running", CheckStatus::Skipped, "not running")
    });

    // 4. Environment variable conflicts
    for app in ["claude", "codex", "gemini"] {
        let id = format!("env.{app}");
        checks.push(
            match crate::services::env_checker::check_env_conflicts(app) {
                Ok(conflicts) if conflicts.is_empty() => {
                    HealthCheck::new(id, CheckStatus::Ok, "no conflicting variables")
                }
                Ok(conflicts) => HealthCheck::new(
                    id,
                    CheckStatus::Warn,
                    format!(
                        "overridden by: {}",
                        conflicts
                            .iter()
                            .map(|c| format!("{} ({})", c.var_name, c.source_path))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ),
                Err(e) => HealthCheck::new(id, CheckStatus::Warn, e),
            },
        );
    }

    // 5. Database integrity
    let db = state.db.clone();
    let integrity = tokio::task::spawn_blocking(move || db.quick_check())
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
    checks.push(match integrity {
        Ok(result) if result == "ok" => {
            HealthCheck::new("database.integrity", CheckStatus::Ok, "ok")
        }
        Ok(result) => HealthCheck::new("database.integrity", CheckStatus::Error, result),
        Err(e) => HealthCheck::new("database.integrity", CheckStatus::Error, e),
    });

    // 6. Secret file permissions
    for (id, path) in secret_files() {
        checks.push(check_private_permissions(id, &path));
    }

    HealthReport {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        generated_at: chrono::Utc::now().to_rfc3339(),
        checks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_and_toml_checks() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("a.json");
        std::fs::write(&good, "{\"a\":1}").unwrap();
        let bad = dir.path().join("b.json");
        std::fs::write(&bad, "{nope").unwrap();
        assert_eq!(check_json_file("x", &good).status, CheckStatus::Ok);
        assert_eq!(check_json_file("x", &bad).status, CheckStatus::Error);
        assert_eq!(
            check_json_file("x", &dir.path().join("missing.json")).status,
            CheckStatus::Skipped
        );
        let toml = dir.path().join("c.toml");
        std::fs::write(&toml, "model = \"x\"\n").unwrap();
        assert_eq!(check_toml_file("x", &toml).status, CheckStatus::Ok);
        std::fs::write(&toml, "model = ").unwrap();
        assert_eq!(check_toml_file("x", &toml).status, CheckStatus::Error);
    }

    #[cfg(unix)]
    #[test]
    fn permission_check_flags_world_readable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("auth.json");
        std::fs::write(&f, "{}").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        let c = check_private_permissions("p", &f);
        assert_eq!(c.status, CheckStatus::Warn);
        assert_eq!(c.fix.as_deref(), Some("fixPermissions"));
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(check_private_permissions("p", &f).status, CheckStatus::Ok);
    }

    #[test]
    fn report_text_is_redacted() {
        let report = HealthReport {
            app_version: "1".into(),
            os: "linux".into(),
            generated_at: "now".into(),
            checks: vec![HealthCheck::new(
                "env.claude",
                CheckStatus::Warn,
                "overridden by ANTHROPIC_API_KEY=sk-ant-api03-SECRETSECRET",
            )],
        };
        let text = report.to_text();
        assert!(!text.contains("SECRETSECRET"));
        assert!(text.contains("[WARN] env.claude"));
    }
}
