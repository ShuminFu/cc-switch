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

fn takeover_check(app: &AppType, taken_over: bool, proxy_running: bool) -> HealthCheck {
    let id = format!("takeover.{}", app.as_str());
    if taken_over && !proxy_running {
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
    }
}

fn proxy_running_check(proxy_running: bool) -> HealthCheck {
    if proxy_running {
        HealthCheck::new("proxy.running", CheckStatus::Ok, "running")
    } else {
        HealthCheck::new("proxy.running", CheckStatus::Skipped, "not running")
    }
}

fn env_conflict_check(
    app: &str,
    result: Result<Vec<crate::services::env_checker::EnvConflict>, String>,
) -> HealthCheck {
    let id = format!("env.{app}");
    match result {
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
    }
}

/// Full `PRAGMA integrity_check` (not `quick_check`): also verifies index
/// contents and UNIQUE / NOT NULL constraints. Returns "ok" or the problems.
fn database_integrity(conn: &rusqlite::Connection) -> Result<String, String> {
    let rows: Vec<String> = conn
        .prepare("PRAGMA integrity_check(20)")
        .map_err(|e| e.to_string())?
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows.join("; "))
}

fn integrity_check_result(result: Result<String, String>) -> HealthCheck {
    match result {
        Ok(result) if result == "ok" => {
            HealthCheck::new("database.integrity", CheckStatus::Ok, "ok")
        }
        Ok(result) => HealthCheck::new("database.integrity", CheckStatus::Error, result),
        Err(e) => HealthCheck::new("database.integrity", CheckStatus::Error, e),
    }
}

/// Proxy port: when the proxy runs it must accept connections on its port;
/// when it does not, the configured port must be free so it can start.
fn check_proxy_port(proxy_running: bool, address: &str, port: u16) -> HealthCheck {
    const ID: &str = "proxy.port";
    let host = if address == "0.0.0.0" || address.is_empty() {
        "127.0.0.1"
    } else if address == "::" {
        "::1"
    } else {
        address
    };
    let target = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    if proxy_running {
        let reachable = std::net::ToSocketAddrs::to_socket_addrs(&target)
            .ok()
            .and_then(|mut addrs| addrs.next())
            .map(|addr| {
                std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(2))
                    .is_ok()
            })
            .unwrap_or(false);
        if reachable {
            HealthCheck::new(ID, CheckStatus::Ok, format!("{target} accepts connections"))
        } else {
            HealthCheck::new(
                ID,
                CheckStatus::Error,
                format!("proxy reports running but {target} is not reachable"),
            )
        }
    } else if port == 0 {
        HealthCheck::new(ID, CheckStatus::Ok, "ephemeral port")
    } else {
        let bind_target = if address.contains(':') {
            format!("[{address}]:{port}")
        } else {
            format!("{address}:{port}")
        };
        match std::net::TcpListener::bind(&bind_target) {
            Ok(listener) => {
                drop(listener);
                HealthCheck::new(ID, CheckStatus::Ok, format!("{bind_target} is free"))
            }
            Err(e) => HealthCheck::new(
                ID,
                CheckStatus::Warn,
                format!("{bind_target} is in use by another program: {e}"),
            ),
        }
    }
}

/// CLI tools whose versions the report lists.
const CLI_TOOLS: [(&str, &str); 3] = [
    ("cli.claude", "claude"),
    ("cli.codex", "codex"),
    ("cli.gemini", "gemini"),
];

/// First line of `--version` output that contains a digit, trimmed.
fn parse_version_output(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .map(str::trim)
        .find(|l| l.chars().any(|c| c.is_ascii_digit()))
        .map(|l| l.chars().take(120).collect())
}

/// Outcome of running `<tool> --version`.
#[derive(Debug)]
enum CliProbe {
    NotInstalled,
    Output { success: bool, stdout: String },
    Failed(String),
}

fn cli_version_check(id: &str, probe: CliProbe) -> HealthCheck {
    match probe {
        CliProbe::NotInstalled => HealthCheck::new(id, CheckStatus::Skipped, "not installed"),
        CliProbe::Output {
            success: true,
            stdout,
        } => match parse_version_output(&stdout) {
            Some(v) => HealthCheck::new(id, CheckStatus::Ok, v),
            None => HealthCheck::new(id, CheckStatus::Warn, "installed, version unknown"),
        },
        CliProbe::Output { success: false, .. } => {
            HealthCheck::new(id, CheckStatus::Warn, "installed but `--version` failed")
        }
        CliProbe::Failed(e) => HealthCheck::new(id, CheckStatus::Warn, e),
    }
}

/// Run `<program> --version` with a timeout (blocking; call off the async runtime).
fn probe_cli(program: &str, timeout: std::time::Duration) -> CliProbe {
    use std::process::{Command, Stdio};
    #[cfg(windows)]
    let mut cmd = {
        // npm installs .cmd shims that CreateProcess does not resolve directly.
        let mut c = Command::new("cmd");
        c.args(["/C", program, "--version"]);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new(program);
        c.arg("--version");
        c
    };
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return CliProbe::NotInstalled,
        Err(e) => return CliProbe::Failed(format!("cannot run: {e}")),
    };
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout = String::new();
                if let Some(mut out) = child.stdout.take() {
                    if let Err(e) = std::io::Read::read_to_string(&mut out, &mut stdout) {
                        return CliProbe::Failed(format!("cannot read output: {e}"));
                    }
                }
                // `cmd /C missing` exits 1 with "is not recognized" on stderr.
                if cfg!(windows) && !status.success() && stdout.trim().is_empty() {
                    return CliProbe::NotInstalled;
                }
                return CliProbe::Output {
                    success: status.success(),
                    stdout,
                };
            }
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Ok(None) => {
                if let Err(e) = child.kill() {
                    log::debug!("failed to kill {program} --version: {e}");
                }
                // Reap the killed child; its exit status is irrelevant.
                let _ = child.wait();
                return CliProbe::Failed(format!(
                    "`{program} --version` timed out after {}s",
                    timeout.as_secs()
                ));
            }
            Err(e) => return CliProbe::Failed(e.to_string()),
        }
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
        let taken_over = state
            .proxy_service
            .detect_takeover_in_live_config_for_app(&app);
        checks.push(takeover_check(&app, taken_over, proxy_running));
    }

    // 3. Proxy status, reachability / port availability
    checks.push(proxy_running_check(proxy_running));
    let (address, port) = if proxy_running {
        match state.proxy_service.get_status().await {
            Ok(status) => (status.address, status.port),
            Err(_) => ("127.0.0.1".to_string(), 0),
        }
    } else {
        match state.db.get_proxy_config().await {
            Ok(config) => (config.listen_address, config.listen_port),
            Err(_) => ("127.0.0.1".to_string(), 0),
        }
    };
    checks.push(
        tokio::task::spawn_blocking(move || check_proxy_port(proxy_running, &address, port))
            .await
            .unwrap_or_else(|e| HealthCheck::new("proxy.port", CheckStatus::Error, e.to_string())),
    );

    // 4. Environment variable conflicts
    for app in ["claude", "codex", "gemini"] {
        checks.push(env_conflict_check(
            app,
            crate::services::env_checker::check_env_conflicts(app),
        ));
    }

    // 5. Database integrity (full integrity_check)
    let db = state.db.clone();
    let integrity = tokio::task::spawn_blocking(move || {
        let conn = db.conn.lock().map_err(|e| e.to_string())?;
        database_integrity(&conn)
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    checks.push(integrity_check_result(integrity));

    // 6. Secret file permissions
    for (id, path) in secret_files() {
        checks.push(check_private_permissions(id, &path));
    }

    // 7. CLI tool versions (probed in parallel, 5 s each at most)
    let probes = CLI_TOOLS.map(|(id, program)| {
        tokio::task::spawn_blocking(move || {
            cli_version_check(id, probe_cli(program, std::time::Duration::from_secs(5)))
        })
    });
    for (probe, (id, _)) in probes.into_iter().zip(CLI_TOOLS) {
        checks.push(
            probe
                .await
                .unwrap_or_else(|e| HealthCheck::new(id, CheckStatus::Warn, e.to_string())),
        );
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

    #[test]
    fn takeover_check_flags_placeholder_without_proxy() {
        let c = takeover_check(&AppType::Claude, true, false);
        assert_eq!(c.id, "takeover.claude");
        assert_eq!(c.status, CheckStatus::Error);
        assert_eq!(c.fix.as_deref(), Some("startProxy"));
        assert_eq!(
            takeover_check(&AppType::Codex, true, true).status,
            CheckStatus::Ok
        );
        let c = takeover_check(&AppType::Gemini, false, false);
        assert_eq!(c.status, CheckStatus::Ok);
        assert!(c.fix.is_none());
    }

    #[test]
    fn proxy_running_check_reports_state() {
        assert_eq!(proxy_running_check(true).status, CheckStatus::Ok);
        assert_eq!(proxy_running_check(false).status, CheckStatus::Skipped);
    }

    #[test]
    fn env_conflict_check_lists_overrides_redacted() {
        use crate::services::env_checker::EnvConflict;
        assert_eq!(
            env_conflict_check("claude", Ok(vec![])).status,
            CheckStatus::Ok
        );
        let c = env_conflict_check(
            "claude",
            Ok(vec![EnvConflict {
                var_name: "ANTHROPIC_API_KEY".into(),
                var_value: "sk-ant-api03-SECRETSECRETSECRET".into(),
                source_type: "file".into(),
                source_path: "/home/u/.zshrc:3".into(),
            }]),
        );
        assert_eq!(c.id, "env.claude");
        assert_eq!(c.status, CheckStatus::Warn);
        assert!(c.detail.contains("ANTHROPIC_API_KEY"));
        assert!(!c.detail.contains("SECRETSECRET"));
        assert_eq!(
            env_conflict_check("codex", Err("boom".into())).status,
            CheckStatus::Warn
        );
    }

    #[test]
    fn integrity_check_runs_full_pragma() {
        let db = crate::database::Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        let result = database_integrity(&conn);
        assert_eq!(result.as_deref(), Ok("ok"));
        assert_eq!(integrity_check_result(result).status, CheckStatus::Ok);
        let src = include_str!("health_check.rs");
        let pragma = ["PRAGMA", "quick_check"].join(" ");
        assert!(
            !src.contains(&pragma),
            "use integrity_check, not quick_check"
        );
    }

    #[test]
    fn integrity_check_detects_index_corruption() {
        // Point an index at a different column behind SQLite's back: the
        // index entries no longer match the rows, which integrity_check
        // reports (quick_check does not verify index contents).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("corrupt.db");
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE t (a INTEGER, b INTEGER); CREATE INDEX t_a ON t(a);
                 INSERT INTO t VALUES (1, 30), (2, 20), (3, 10);
                 PRAGMA writable_schema = ON;
                 UPDATE sqlite_master SET sql = 'CREATE INDEX t_a ON t(b)' WHERE name = 't_a';
                 PRAGMA writable_schema = OFF;",
            )
            .unwrap();
        }
        let conn = rusqlite::Connection::open(&path).unwrap();
        let result = database_integrity(&conn).unwrap();
        assert_ne!(result, "ok");
        let c = integrity_check_result(Ok(result));
        assert_eq!(c.status, CheckStatus::Error);
        assert_eq!(
            integrity_check_result(Err("disk I/O error".into())).status,
            CheckStatus::Error
        );
    }

    #[test]
    fn proxy_port_check_free_in_use_and_reachable() {
        // Port held by someone else while the proxy is stopped: warn.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let busy = check_proxy_port(false, "127.0.0.1", port);
        assert_eq!(busy.id, "proxy.port");
        assert_eq!(busy.status, CheckStatus::Warn, "{}", busy.detail);

        // Proxy running and listening there: reachable.
        let ok = check_proxy_port(true, "127.0.0.1", port);
        assert_eq!(ok.status, CheckStatus::Ok, "{}", ok.detail);
        let any = check_proxy_port(true, "0.0.0.0", port);
        assert_eq!(any.status, CheckStatus::Ok, "{}", any.detail);

        drop(listener);

        // Nobody listening: free when stopped, error when "running". Use a
        // port that never accepted a connection: the one above can sit in
        // TIME_WAIT after the reachability probes, and then bind() fails.
        let free_port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert_eq!(
            check_proxy_port(false, "127.0.0.1", free_port).status,
            CheckStatus::Ok
        );
        assert_eq!(
            check_proxy_port(true, "127.0.0.1", free_port).status,
            CheckStatus::Error
        );
        assert_eq!(
            check_proxy_port(false, "127.0.0.1", 0).status,
            CheckStatus::Ok
        );
    }

    #[test]
    fn cli_version_check_outcomes() {
        assert_eq!(
            parse_version_output("Claude Code\n2.1.7 (Claude Code)\n").as_deref(),
            Some("2.1.7 (Claude Code)")
        );
        assert_eq!(parse_version_output("no digits here"), None);

        let ok = cli_version_check(
            "cli.codex",
            CliProbe::Output {
                success: true,
                stdout: "codex-cli 0.98.0\n".into(),
            },
        );
        assert_eq!(ok.status, CheckStatus::Ok);
        assert_eq!(ok.detail, "codex-cli 0.98.0");
        assert_eq!(
            cli_version_check("cli.claude", CliProbe::NotInstalled).status,
            CheckStatus::Skipped
        );
        assert_eq!(
            cli_version_check(
                "cli.gemini",
                CliProbe::Output {
                    success: false,
                    stdout: String::new()
                }
            )
            .status,
            CheckStatus::Warn
        );
        assert_eq!(
            cli_version_check("cli.gemini", CliProbe::Failed("timeout".into())).status,
            CheckStatus::Warn
        );
    }

    #[cfg(unix)]
    #[test]
    fn probe_cli_runs_real_programs() {
        assert!(matches!(
            probe_cli(
                "cc-switch-definitely-missing-tool",
                std::time::Duration::from_secs(2)
            ),
            CliProbe::NotInstalled
        ));
        // `sh --version` may fail on dash; any non-NotInstalled answer proves
        // the probe ran the binary.
        assert!(!matches!(
            probe_cli("sh", std::time::Duration::from_secs(5)),
            CliProbe::NotInstalled
        ));
    }

    #[test]
    fn every_check_id_has_an_english_label() {
        let en: serde_json::Value =
            serde_json::from_str(include_str!("../../../src/i18n/locales/en.json")).unwrap();
        let checks = &en["settings"]["health"]["checks"];
        let mut ids: Vec<String> = vec![
            "liveConfig.claude".into(),
            "liveConfig.claudeMcp".into(),
            "liveConfig.codex".into(),
            "liveConfig.codexAuth".into(),
            "liveConfig.gemini".into(),
            "proxy.running".into(),
            "proxy.port".into(),
            "database.integrity".into(),
        ];
        for app in ["claude", "codex", "gemini"] {
            ids.push(format!("takeover.{app}"));
            ids.push(format!("env.{app}"));
        }
        ids.extend(CLI_TOOLS.iter().map(|(id, _)| id.to_string()));
        ids.extend(secret_files().into_iter().map(|(id, _)| id.to_string()));
        for id in ids {
            let mut node = checks;
            for part in id.split('.') {
                node = &node[part];
            }
            assert!(node.is_string(), "missing en label for {id}");
        }
    }
}
