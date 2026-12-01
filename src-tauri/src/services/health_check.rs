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

/// Format of a live config file, as far as the doctor parses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LiveFormat {
    Json,
    /// JSON5 / JSONC (OpenCode, OpenClaw)
    Json5,
    Toml,
    Yaml,
    /// `KEY=VALUE` lines (Gemini `.env`)
    Dotenv,
    /// A directory of JSON files (Claude Desktop config library)
    JsonDir,
}

impl LiveFormat {
    fn label(self) -> &'static str {
        match self {
            LiveFormat::Json | LiveFormat::JsonDir => "JSON",
            LiveFormat::Json5 => "JSON5",
            LiveFormat::Toml => "TOML",
            LiveFormat::Yaml => "YAML",
            LiveFormat::Dotenv => ".env",
        }
    }

    fn parse(self, text: &str) -> Result<(), String> {
        match self {
            LiveFormat::Json | LiveFormat::JsonDir => {
                serde_json::from_str::<serde_json::Value>(text)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            }
            LiveFormat::Json5 => json5::from_str::<serde_json::Value>(text)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            LiveFormat::Toml => text
                .parse::<toml_edit::DocumentMut>()
                .map(|_| ())
                .map_err(|e| e.to_string()),
            // Same healing of duplicate top-level keys the Hermes reader applies.
            LiveFormat::Yaml => serde_yaml::from_str::<serde_yaml::Value>(
                &crate::hermes_config::deduplicate_top_level_keys(text),
            )
            .map(|_| ())
            .map_err(|e| e.to_string()),
            LiveFormat::Dotenv => crate::gemini_config::parse_env_file_strict(text)
                .map(|_| ())
                .map_err(|e| e.to_string()),
        }
    }
}

fn not_present(id: &str) -> HealthCheck {
    HealthCheck::new(
        id,
        CheckStatus::Skipped,
        crate::tr!("healthCheck.notPresent"),
    )
}

fn check_live_file(id: &str, path: &Path, format: LiveFormat) -> HealthCheck {
    if format == LiveFormat::JsonDir {
        return check_json_dir(id, path);
    }
    if !path.exists() {
        return not_present(id);
    }
    let kind = format.label();
    match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => {
            HealthCheck::new(id, CheckStatus::Ok, crate::tr!("healthCheck.empty"))
        }
        Ok(text) => match format.parse(&text) {
            Ok(()) => HealthCheck::new(
                id,
                CheckStatus::Ok,
                crate::tr!("healthCheck.validFormat", kind = kind),
            ),
            Err(e) => HealthCheck::new(
                id,
                CheckStatus::Error,
                crate::tr!("healthCheck.invalidFormat", kind = kind, e = e),
            ),
        },
        Err(e) => HealthCheck::new(
            id,
            CheckStatus::Error,
            crate::tr!("healthCheck.cannotRead", e),
        ),
    }
}

#[cfg(test)]
fn check_json_file(id: &str, path: &Path) -> HealthCheck {
    check_live_file(id, path, LiveFormat::Json)
}

#[cfg(test)]
fn check_toml_file(id: &str, path: &Path) -> HealthCheck {
    check_live_file(id, path, LiveFormat::Toml)
}

/// Every `*.json` file in `dir` must parse (Claude Desktop config library).
fn check_json_dir(id: &str, dir: &Path) -> HealthCheck {
    if !dir.is_dir() {
        return not_present(id);
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            return HealthCheck::new(
                id,
                CheckStatus::Error,
                crate::tr!("healthCheck.cannotRead", e),
            )
        }
    };
    let mut files: Vec<std::path::PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    files.sort();
    for file in &files {
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let result = std::fs::read_to_string(file)
            .map_err(|e| e.to_string())
            .and_then(|text| LiveFormat::Json.parse(&text));
        if let Err(e) = result {
            return HealthCheck::new(
                id,
                CheckStatus::Error,
                crate::tr!("healthCheck.invalidFileInDir", file = name, e = e),
            );
        }
    }
    HealthCheck::new(
        id,
        CheckStatus::Ok,
        crate::tr!("healthCheck.jsonFilesValid", count = files.len()),
    )
}

/// Check id of one live config file of `app` (stable: used for UI labels).
fn live_config_id(app: &AppType, path: &Path) -> String {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    // `claude-desktop` → `claudeDesktop` (i18n label keys are camelCase).
    let mut base = String::new();
    let mut upper = false;
    for c in app.as_str().chars() {
        if c == '-' {
            upper = true;
        } else if upper {
            base.extend(c.to_uppercase());
            upper = false;
        } else {
            base.push(c);
        }
    }
    let suffix = app
        .entry()
        .doctor
        .file_id_suffixes
        .iter()
        .find(|(file, _)| *file == name)
        .map_or("", |(_, suffix)| *suffix);
    format!("liveConfig.{base}{suffix}")
}

/// How the doctor parses one live config file of `app`.
fn live_format(app: &AppType, path: &Path) -> LiveFormat {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name == ".env" {
        return LiveFormat::Dotenv;
    }
    match path.extension().and_then(|e| e.to_str()) {
        Some("json") if app.entry().doctor.json_is_json5 => LiveFormat::Json5,
        Some("json") => LiveFormat::Json,
        Some("json5" | "jsonc") => LiveFormat::Json5,
        Some("toml") => LiveFormat::Toml,
        Some("yaml" | "yml") => LiveFormat::Yaml,
        _ => LiveFormat::JsonDir,
    }
}

/// Parse checks for every live config file of every app in the registry
/// (REF-01), plus Claude Code's MCP file which the registry does not list.
fn live_config_checks() -> Vec<HealthCheck> {
    let mut checks = Vec::new();
    for entry in crate::services::app_registry::all() {
        let app = entry.app();
        match entry.paths() {
            Ok(paths) => {
                for file in &paths.files {
                    checks.push(check_live_file(
                        &live_config_id(&app, file),
                        file,
                        live_format(&app, file),
                    ));
                }
            }
            Err(e) => checks.push(HealthCheck::new(
                live_config_id(&app, Path::new("")),
                CheckStatus::Skipped,
                crate::tr!("healthCheck.unavailable", e),
            )),
        }
        for (id, path) in app.entry().doctor.extra_json_files {
            checks.push(check_live_file(id, &path(), LiveFormat::Json));
        }
    }
    checks
}

/// Secret-bearing files should not be readable by other users.
#[cfg(unix)]
fn check_private_permissions(id: &str, path: &Path) -> HealthCheck {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(meta) => {
            let mode = meta.permissions().mode() & 0o777;
            if mode & 0o077 == 0 {
                HealthCheck::new(
                    id,
                    CheckStatus::Ok,
                    crate::tr!("healthCheck.mode", mode = format!("{mode:o}")),
                )
            } else {
                HealthCheck::new(
                    id,
                    CheckStatus::Warn,
                    crate::tr!("healthCheck.modeTooOpen", mode = format!("{mode:o}")),
                )
                .with_fix("fixPermissions")
            }
        }
        Err(_) => not_present(id),
    }
}

/// SEC-12 on Windows: report ACL entries that give broad groups (Everyone, Users,
/// Authenticated Users) access. Report only: ACLs are not changed automatically.
#[cfg(windows)]
fn check_private_permissions(id: &str, path: &Path) -> HealthCheck {
    if !path.exists() {
        return not_present(id);
    }
    let mut cmd = std::process::Command::new("icacls");
    cmd.arg(path);
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout);
            let broad = broad_acl_entries(&text);
            if broad.is_empty() {
                HealthCheck::new(id, CheckStatus::Ok, crate::tr!("healthCheck.aclOwnerOnly"))
            } else {
                HealthCheck::new(
                    id,
                    CheckStatus::Warn,
                    crate::tr!("healthCheck.aclTooOpen", entries = broad.join(", ")),
                )
            }
        }
        _ => HealthCheck::new(
            id,
            CheckStatus::Skipped,
            crate::tr!("healthCheck.notApplicableOs"),
        ),
    }
}

#[cfg(all(not(unix), not(windows)))]
fn check_private_permissions(id: &str, _path: &Path) -> HealthCheck {
    HealthCheck::new(
        id,
        CheckStatus::Skipped,
        crate::tr!("healthCheck.notApplicableOs"),
    )
}

/// ACL entries in `icacls` output that grant access to groups other users belong to
/// (matched by English name or well-known SID).
#[cfg_attr(not(windows), allow(dead_code))]
fn broad_acl_entries(icacls_output: &str) -> Vec<String> {
    const BROAD: &[&str] = &[
        "Everyone:",
        "BUILTIN\\Users:",
        "NT AUTHORITY\\Authenticated Users:",
        "*S-1-1-0:",
        "*S-1-5-11:",
        "*S-1-5-32-545:",
    ];
    let mut out = Vec::new();
    for line in icacls_output.lines() {
        for principal in BROAD {
            if let Some(pos) = line.find(principal) {
                let entry = line[pos..].trim().to_string();
                if !out.contains(&entry) {
                    out.push(entry);
                }
            }
        }
    }
    out
}

/// Files and directories whose permissions the doctor checks and can tighten
/// (SEC-12 adds CC Switch's own data: the config dir, database, vault, backups,
/// logs and crash log).
pub fn secret_files() -> Vec<(&'static str, std::path::PathBuf)> {
    let app_dir = crate::config::get_app_config_dir();
    let db = app_dir.join("cc-switch.db");
    let sibling = |suffix: &str| {
        let mut p = db.as_os_str().to_owned();
        p.push(suffix);
        std::path::PathBuf::from(p)
    };
    vec![
        ("permissions.appConfigDir", app_dir.clone()),
        ("permissions.database", db.clone()),
        ("permissions.databaseWal", sibling("-wal")),
        ("permissions.databaseShm", sibling("-shm")),
        ("permissions.secretVault", app_dir.join("secrets.vault")),
        ("permissions.backups", app_dir.join("backups")),
        ("permissions.logs", crate::panic_hook::get_log_dir()),
        ("permissions.crashLog", app_dir.join("crash.log")),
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

/// Tighten secret-bearing files to owner-only (unix only): files lose group/other
/// bits (0600 at most), directories become 0700. Returns how many changed.
pub fn fix_permissions() -> Result<usize, String> {
    fix_permissions_of(&secret_files())
}

fn fix_permissions_of(items: &[(&'static str, std::path::PathBuf)]) -> Result<usize, String> {
    let mut changed = 0;
    for (_, path) in items {
        if crate::config::restrict_to_owner(path).map_err(|e| format!("{}: {e}", path.display()))? {
            changed += 1;
        }
    }
    Ok(changed)
}

fn takeover_check(app: &AppType, taken_over: bool, proxy_running: bool) -> HealthCheck {
    let id = format!("takeover.{}", app.as_str());
    if taken_over && !proxy_running {
        HealthCheck::new(
            id,
            CheckStatus::Error,
            crate::tr!("healthCheck.takeoverProxyStopped"),
        )
        .with_fix("startProxy")
    } else if taken_over {
        HealthCheck::new(id, CheckStatus::Ok, crate::tr!("healthCheck.takenOver"))
    } else {
        HealthCheck::new(id, CheckStatus::Ok, crate::tr!("healthCheck.notTakenOver"))
    }
}

fn proxy_running_check(proxy_running: bool) -> HealthCheck {
    if proxy_running {
        HealthCheck::new(
            "proxy.running",
            CheckStatus::Ok,
            crate::tr!("healthCheck.proxyRunning"),
        )
    } else {
        HealthCheck::new(
            "proxy.running",
            CheckStatus::Skipped,
            crate::tr!("healthCheck.proxyNotRunning"),
        )
    }
}

fn env_conflict_check(
    app: &str,
    result: Result<Vec<crate::services::env_checker::EnvConflict>, String>,
) -> HealthCheck {
    let id = format!("env.{app}");
    match result {
        Ok(conflicts) if conflicts.is_empty() => HealthCheck::new(
            id,
            CheckStatus::Ok,
            crate::tr!("healthCheck.noEnvConflicts"),
        ),
        Ok(conflicts) => HealthCheck::new(
            id,
            CheckStatus::Warn,
            crate::tr!(
                "healthCheck.envOverridden",
                vars = conflicts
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
        Ok(result) if result == "ok" => HealthCheck::new(
            "database.integrity",
            CheckStatus::Ok,
            crate::tr!("healthCheck.integrityOk"),
        ),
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
            HealthCheck::new(
                ID,
                CheckStatus::Ok,
                crate::tr!("healthCheck.portReachable", target = target),
            )
        } else {
            HealthCheck::new(
                ID,
                CheckStatus::Error,
                crate::tr!("healthCheck.portUnreachable", target = target),
            )
        }
    } else if port == 0 {
        HealthCheck::new(ID, CheckStatus::Ok, crate::tr!("healthCheck.portEphemeral"))
    } else {
        let bind_target = if address.contains(':') {
            format!("[{address}]:{port}")
        } else {
            format!("{address}:{port}")
        };
        match std::net::TcpListener::bind(&bind_target) {
            Ok(listener) => {
                drop(listener);
                HealthCheck::new(
                    ID,
                    CheckStatus::Ok,
                    crate::tr!("healthCheck.portFree", target = bind_target),
                )
            }
            Err(e) => HealthCheck::new(
                ID,
                CheckStatus::Warn,
                crate::tr!("healthCheck.portInUse", target = bind_target, e = e),
            ),
        }
    }
}

/// CLI tools whose versions the report lists: every tool CC Switch manages
/// (install / update / version lifecycle), as `(check id, program)`.
fn cli_tools() -> Vec<(String, &'static str)> {
    crate::commands::VALID_TOOLS
        .iter()
        .map(|tool| (format!("cli.{tool}"), *tool))
        .collect()
}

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
        CliProbe::NotInstalled => HealthCheck::new(
            id,
            CheckStatus::Skipped,
            crate::tr!("healthCheck.cliNotInstalled"),
        ),
        CliProbe::Output {
            success: true,
            stdout,
        } => match parse_version_output(&stdout) {
            Some(v) => HealthCheck::new(id, CheckStatus::Ok, v),
            None => HealthCheck::new(
                id,
                CheckStatus::Warn,
                crate::tr!("healthCheck.cliVersionUnknown"),
            ),
        },
        CliProbe::Output { success: false, .. } => HealthCheck::new(
            id,
            CheckStatus::Warn,
            crate::tr!("healthCheck.cliVersionFailed"),
        ),
        CliProbe::Failed(e) => HealthCheck::new(id, CheckStatus::Warn, e),
    }
}

/// Bytes of `--version` output kept; the rest is drained and dropped.
const MAX_PROBE_OUTPUT_BYTES: u64 = 64 * 1024;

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
        Err(e) => return CliProbe::Failed(crate::tr!("healthCheck.cliCannotRun", e)),
    };
    // PERF-09: drain stdout on its own thread while waiting. Reading only
    // after exit deadlocks once the output fills the pipe buffer: the child
    // blocks on write and never exits.
    let reader = child.stdout.take().map(|out| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let mut limited = std::io::Read::take(out, MAX_PROBE_OUTPUT_BYTES);
            std::io::Read::read_to_end(&mut limited, &mut bytes).map(|_| {
                // Keep draining past the cap so the child is never blocked.
                let mut rest = limited.into_inner();
                let _ = std::io::copy(&mut rest, &mut std::io::sink());
                String::from_utf8_lossy(&bytes).into_owned()
            })
        })
    });
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = match reader.map(|r| r.join()) {
                    None => String::new(),
                    Some(Ok(Ok(text))) => text,
                    Some(Ok(Err(e))) => {
                        return CliProbe::Failed(crate::tr!("healthCheck.cliCannotReadOutput", e));
                    }
                    Some(Err(_)) => {
                        return CliProbe::Failed(crate::tr!(
                            "healthCheck.cliCannotReadOutput",
                            e = "panic"
                        ));
                    }
                };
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
                return CliProbe::Failed(crate::tr!(
                    "healthCheck.cliTimedOut",
                    program = program,
                    secs = timeout.as_secs()
                ));
            }
            Err(e) => return CliProbe::Failed(e.to_string()),
        }
    }
}

/// One takeover check per app whose live config the proxy can take over.
fn takeover_checks(
    svc: &crate::services::proxy::ProxyService,
    proxy_running: bool,
) -> Vec<HealthCheck> {
    crate::services::app_registry::all()
        .filter(|entry| entry.takeover().is_some())
        .map(|entry| {
            let app = entry.app();
            takeover_check(&app, entry.is_taken_over(svc), proxy_running)
        })
        .collect()
}

pub async fn run(state: &AppState) -> HealthReport {
    // 1. Live configs parse (every app in the registry)
    let mut checks = tokio::task::spawn_blocking(live_config_checks)
        .await
        .unwrap_or_default();

    // 2. Takeover placeholders left behind while the proxy is stopped, for
    //    every app the proxy can take over (registry-driven).
    let proxy_running = state.proxy_service.is_running().await;
    checks.extend(takeover_checks(&state.proxy_service, proxy_running));

    // 3. Proxy status, reachability / port availability
    checks.push(proxy_running_check(proxy_running));
    let (address, port) = if proxy_running {
        match state.proxy_service.get_status().await {
            Ok(status) => (status.address, status.port),
            Err(_) => ("127.0.0.1".to_string(), 0),
        }
    } else {
        match crate::commands::run_blocking(|| state.db.get_proxy_config()) {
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

    // 5. Database integrity (full integrity_check). PERF-09: on a pooled
    //    read-only connection, so a multi-second check never holds the writer.
    let db = state.db.clone();
    let integrity = tokio::task::spawn_blocking(move || {
        let conn = db.read_conn().map_err(|e| e.to_string())?;
        database_integrity(&conn)
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    checks.push(integrity_check_result(integrity));

    // 5b. SEC-14: traffic capture writes request bodies to disk.
    if let Some(dir) = crate::proxy::bridge_capture::capture_dir() {
        checks.push(HealthCheck::new(
            "proxy.capture",
            CheckStatus::Warn,
            crate::tr!("healthCheck.captureActive", dir = dir.display()),
        ));
    }

    // 6. Secret file permissions
    for (id, path) in secret_files() {
        checks.push(check_private_permissions(id, &path));
    }

    // 7. CLI tool versions (probed in parallel, 5 s each at most)
    let tools = cli_tools();
    let probes: Vec<_> = tools
        .iter()
        .cloned()
        .map(|(id, program)| {
            tokio::task::spawn_blocking(move || {
                cli_version_check(&id, probe_cli(program, std::time::Duration::from_secs(5)))
            })
        })
        .collect();
    for (probe, (id, _)) in probes.into_iter().zip(tools) {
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

    /// SEC-12: the doctor lists CC Switch's own data and fixes files and dirs.
    #[test]
    fn sec12_secret_files_cover_db_vault_logs_and_crash_log() {
        let ids: Vec<&str> = secret_files().iter().map(|(id, _)| *id).collect();
        for id in [
            "permissions.appConfigDir",
            "permissions.database",
            "permissions.databaseWal",
            "permissions.databaseShm",
            "permissions.secretVault",
            "permissions.backups",
            "permissions.logs",
            "permissions.crashLog",
        ] {
            assert!(ids.contains(&id), "{id} missing");
        }
    }

    #[cfg(unix)]
    #[test]
    fn sec12_fix_permissions_tightens_files_and_directories() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir(&data).unwrap();
        let db = data.join("cc-switch.db");
        let log = data.join("crash.log");
        std::fs::write(&db, b"x").unwrap();
        std::fs::write(&log, b"x").unwrap();
        std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o666)).unwrap();
        let items = vec![
            ("permissions.appConfigDir", data.clone()),
            ("permissions.database", db.clone()),
            ("permissions.crashLog", log.clone()),
            ("permissions.secretVault", data.join("missing.vault")),
        ];
        for (id, path) in &items[..3] {
            assert_eq!(
                check_private_permissions(id, path).status,
                CheckStatus::Warn
            );
        }
        assert_eq!(
            check_private_permissions("permissions.secretVault", &items[3].1).status,
            CheckStatus::Skipped
        );

        assert_eq!(fix_permissions_of(&items).unwrap(), 3);
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&data), 0o700);
        assert_eq!(mode(&db), 0o600);
        assert_eq!(mode(&log), 0o600);
        for (id, path) in &items[..3] {
            assert_eq!(check_private_permissions(id, path).status, CheckStatus::Ok);
        }
        assert_eq!(fix_permissions_of(&items).unwrap(), 0, "idempotent");
    }

    #[test]
    fn sec12_broad_windows_acl_entries_are_reported() {
        let out = "C:\\Users\\a\\.cc-switch\\cc-switch.db BUILTIN\\Users:(I)(RX)\n                                 NT AUTHORITY\\SYSTEM:(I)(F)\n                                 HOST\\a:(I)(F)\n                                 Everyone:(R)\n";
        let broad = broad_acl_entries(out);
        assert_eq!(broad, vec!["BUILTIN\\Users:(I)(RX)", "Everyone:(R)"]);
        assert!(broad_acl_entries("C:\\x HOST\\a:(F)\n NT AUTHORITY\\SYSTEM:(F)").is_empty());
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
        // Parallel tests open many listeners, so a port released here can be
        // taken again before the check runs: retry with fresh ports until one
        // is still free, then check both directions on it.
        let mut verified = false;
        for _ in 0..20 {
            let free_port = std::net::TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
                .port();
            if check_proxy_port(false, "127.0.0.1", free_port).status != CheckStatus::Ok {
                continue; // someone grabbed it meanwhile
            }
            if check_proxy_port(true, "127.0.0.1", free_port).status == CheckStatus::Error {
                verified = true;
                break;
            }
        }
        assert!(verified, "no free port behaved as free and unreachable");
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

    /// PERF-09: a `--version` that prints far more than a pipe buffer must
    /// not deadlock the probe (it used to read stdout only after exit).
    #[cfg(unix)]
    #[test]
    fn probe_cli_survives_huge_version_output() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("chatty-tool");
        std::fs::write(
            &script,
            "#!/bin/sh\nhead -c 2000000 /dev/zero | tr '\\0' 'v'\necho\necho 1.2.3\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let started = std::time::Instant::now();
        match probe_cli(script.to_str().unwrap(), std::time::Duration::from_secs(10)) {
            CliProbe::Output { success, stdout } => {
                assert!(success);
                assert_eq!(stdout.len() as u64, MAX_PROBE_OUTPUT_BYTES);
            }
            other => panic!("expected output, got {other:?}"),
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    /// Run `f` with `CC_SWITCH_TEST_HOME` pointing at a fresh directory.
    fn with_home<T>(f: impl FnOnce(&Path) -> T) -> T {
        let home = tempfile::tempdir().unwrap();
        let prev = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let out = f(home.path());
        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        out
    }

    fn find<'a>(checks: &'a [HealthCheck], id: &str) -> &'a HealthCheck {
        checks
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("missing check {id}: {checks:?}"))
    }

    #[test]
    #[serial_test::serial]
    fn live_config_checks_cover_every_registry_app() {
        with_home(|_| {
            let checks = live_config_checks();
            for entry in crate::services::app_registry::all() {
                let app = entry.app();
                let files = entry.paths().map(|p| p.files).unwrap_or_default();
                if files.is_empty() {
                    let prefix = live_config_id(&app, Path::new(""));
                    assert!(
                        checks.iter().any(|c| c.id == prefix),
                        "no live config check for {app:?}"
                    );
                }
                for file in files {
                    find(&checks, &live_config_id(&app, &file));
                }
            }
            for id in [
                "liveConfig.claude",
                "liveConfig.claudeMcp",
                "liveConfig.claudeDesktop",
                "liveConfig.codex",
                "liveConfig.codexAuth",
                "liveConfig.gemini",
                "liveConfig.geminiEnv",
                "liveConfig.grokbuild",
                "liveConfig.opencode",
                "liveConfig.openclaw",
                "liveConfig.hermes",
            ] {
                // Nothing exists in the empty home: every check is skipped.
                assert_eq!(find(&checks, id).status, CheckStatus::Skipped, "{id}");
            }
        });
    }

    #[test]
    #[serial_test::serial]
    fn grok_build_live_config_is_parsed() {
        with_home(|_| {
            let path = crate::grok_config::get_grok_config_path();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "[models]\ndefault = \"g\"\n").unwrap();
            assert_eq!(
                find(&live_config_checks(), "liveConfig.grokbuild").status,
                CheckStatus::Ok
            );
            std::fs::write(&path, "[models\ndefault = ").unwrap();
            let c = live_config_checks();
            let c = find(&c, "liveConfig.grokbuild");
            assert_eq!(c.status, CheckStatus::Error);
            assert!(c.detail.contains("TOML"), "{}", c.detail);
        });
    }

    #[test]
    #[serial_test::serial]
    fn opencode_and_openclaw_live_configs_accept_json5() {
        with_home(|_| {
            for (id, path) in [
                (
                    "liveConfig.opencode",
                    crate::opencode_config::get_opencode_config_path(),
                ),
                (
                    "liveConfig.openclaw",
                    crate::openclaw_config::get_openclaw_config_path(),
                ),
            ] {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                // Comments and trailing commas are valid JSON5.
                std::fs::write(&path, "{\n  // comment\n  \"provider\": {},\n}\n").unwrap();
                assert_eq!(find(&live_config_checks(), id).status, CheckStatus::Ok);
                std::fs::write(&path, "{ \"provider\": ").unwrap();
                assert_eq!(find(&live_config_checks(), id).status, CheckStatus::Error);
            }
        });
    }

    #[test]
    #[serial_test::serial]
    fn hermes_live_config_is_parsed_as_yaml() {
        with_home(|_| {
            let path = crate::hermes_config::get_hermes_config_path();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            // Duplicate top-level keys are healed by the Hermes reader, so
            // they are not reported as broken.
            std::fs::write(&path, "model:\n  default: a\nmodel:\n  default: b\n").unwrap();
            assert_eq!(
                find(&live_config_checks(), "liveConfig.hermes").status,
                CheckStatus::Ok
            );
            std::fs::write(&path, "model: [unclosed\n").unwrap();
            assert_eq!(
                find(&live_config_checks(), "liveConfig.hermes").status,
                CheckStatus::Error
            );
        });
    }

    #[test]
    fn claude_desktop_config_library_checks_every_json_file() {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("configLibrary");
        assert_eq!(
            check_live_file("liveConfig.claudeDesktop", &lib, LiveFormat::JsonDir).status,
            CheckStatus::Skipped
        );
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("a.json"), "{}").unwrap();
        std::fs::write(lib.join("notes.txt"), "not json").unwrap();
        let ok = check_live_file("liveConfig.claudeDesktop", &lib, LiveFormat::JsonDir);
        assert_eq!(ok.status, CheckStatus::Ok);
        std::fs::write(lib.join("b.json"), "{oops").unwrap();
        let bad = check_live_file("liveConfig.claudeDesktop", &lib, LiveFormat::JsonDir);
        assert_eq!(bad.status, CheckStatus::Error);
        assert!(bad.detail.contains("b.json"), "{}", bad.detail);
        assert_eq!(
            live_format(&AppType::ClaudeDesktop, &lib),
            LiveFormat::JsonDir
        );
    }

    #[test]
    fn gemini_env_file_is_checked() {
        let dir = tempfile::tempdir().unwrap();
        let env = dir.path().join(".env");
        assert_eq!(live_format(&AppType::Gemini, &env), LiveFormat::Dotenv);
        assert_eq!(
            live_config_id(&AppType::Gemini, &env),
            "liveConfig.geminiEnv"
        );
        std::fs::write(&env, "# c\nGEMINI_API_KEY=x\n").unwrap();
        assert_eq!(
            check_live_file("e", &env, LiveFormat::Dotenv).status,
            CheckStatus::Ok
        );
        std::fs::write(&env, "NOT A PAIR\n").unwrap();
        assert_eq!(
            check_live_file("e", &env, LiveFormat::Dotenv).status,
            CheckStatus::Error
        );
    }

    #[test]
    #[serial_test::serial]
    fn takeover_checks_follow_the_registry_including_grok_build() {
        with_home(|_| {
            let db = std::sync::Arc::new(crate::database::Database::memory().unwrap());
            let svc = crate::services::proxy::ProxyService::new(db);
            let checks = takeover_checks(&svc, false);
            let expected: Vec<String> = crate::services::app_registry::all()
                .filter(|e| e.takeover().is_some())
                .map(|e| format!("takeover.{}", e.app().as_str()))
                .collect();
            let ids: Vec<&str> = checks.iter().map(|c| c.id.as_str()).collect();
            assert_eq!(ids, expected);
            assert!(ids.contains(&"takeover.grokbuild"));
            assert!(checks.iter().all(|c| c.status == CheckStatus::Ok));

            // A Grok Build live config pointing at the proxy while the proxy
            // is stopped is an error with the "start proxy" fix.
            let path = crate::grok_config::get_grok_config_path();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(
                &path,
                "[models]\ndefault = \"g\"\n\n[model.\"g\"]\nmodel = \"g\"\nbase_url = \"http://127.0.0.1:15721/v1\"\nname = \"g\"\napi_key = \"PROXY_MANAGED\"\napi_backend = \"responses\"\ncontext_window = 1000\n",
            )
            .unwrap();
            let checks = takeover_checks(&svc, false);
            let grok = find(&checks, "takeover.grokbuild");
            assert_eq!(grok.status, CheckStatus::Error, "{}", grok.detail);
            assert_eq!(grok.fix.as_deref(), Some("startProxy"));
        });
    }

    #[test]
    fn cli_checks_cover_every_managed_tool() {
        let ids: Vec<String> = cli_tools().into_iter().map(|(id, _)| id).collect();
        for tool in crate::commands::VALID_TOOLS {
            assert!(ids.contains(&format!("cli.{tool}")), "{tool}");
        }
        for id in [
            "cli.claude",
            "cli.codex",
            "cli.gemini",
            "cli.grok",
            "cli.opencode",
            "cli.openclaw",
            "cli.hermes",
        ] {
            assert!(ids.iter().any(|i| i == id), "{id}");
        }
    }

    #[test]
    fn check_details_are_localized() {
        use crate::i18n::{with_lang, Lang};
        let en = with_lang(Lang::En, || {
            takeover_check(&AppType::GrokBuild, true, false)
        });
        let zh = with_lang(Lang::Zh, || {
            takeover_check(&AppType::GrokBuild, true, false)
        });
        let ja = with_lang(Lang::Ja, || {
            takeover_check(&AppType::GrokBuild, true, false)
        });
        assert!(en.detail.contains("proxy is not running"), "{}", en.detail);
        assert_ne!(en.detail, zh.detail);
        assert_ne!(en.detail, ja.detail);
        let en = with_lang(Lang::En, || {
            cli_version_check("cli.grok", CliProbe::NotInstalled)
        });
        assert_eq!(en.detail, "not installed");
        let zh_tw = with_lang(Lang::ZhTw, || proxy_running_check(true));
        assert_ne!(zh_tw.detail, "running");
        // No check detail falls back to the raw catalog key.
        for lang in Lang::ALL {
            let details = with_lang(lang, || {
                vec![
                    proxy_running_check(false).detail,
                    takeover_check(&AppType::Claude, false, false).detail,
                    env_conflict_check("claude", Ok(vec![])).detail,
                    cli_version_check(
                        "cli.codex",
                        CliProbe::Output {
                            success: false,
                            stdout: String::new(),
                        },
                    )
                    .detail,
                ]
            });
            for d in details {
                assert!(!d.starts_with("healthCheck."), "{lang:?}: {d}");
            }
        }
    }

    #[test]
    fn health_check_catalog_keys_exist_in_every_backend_locale() {
        let src = include_str!("health_check.rs");
        let keys: std::collections::BTreeSet<&str> = src
            .match_indices("\"healthCheck.")
            .map(|(i, _)| {
                let rest = &src[i + 1..];
                &rest[..rest.find('"').unwrap()]
            })
            .filter(|k| k.len() > "healthCheck.".len())
            .collect();
        assert!(keys.len() > 10);
        for (name, catalog) in [
            ("zh", include_str!("../../locales/zh.json")),
            ("zh-TW", include_str!("../../locales/zh-TW.json")),
            ("en", include_str!("../../locales/en.json")),
            ("ja", include_str!("../../locales/ja.json")),
        ] {
            let map: serde_json::Value = serde_json::from_str(catalog).unwrap();
            for key in &keys {
                assert!(map[*key].is_string(), "{name} is missing {key}");
            }
        }
    }

    #[test]
    #[serial_test::serial]
    fn every_check_id_has_an_english_label() {
        let mut ids: Vec<String> = vec![
            "proxy.running".into(),
            "proxy.port".into(),
            "database.integrity".into(),
        ];
        with_home(|_| {
            ids.extend(live_config_checks().into_iter().map(|c| c.id));
        });
        for entry in crate::services::app_registry::all() {
            if entry.takeover().is_some() {
                ids.push(format!("takeover.{}", entry.app().as_str()));
            }
        }
        for app in ["claude", "codex", "gemini"] {
            ids.push(format!("env.{app}"));
        }
        ids.extend(cli_tools().into_iter().map(|(id, _)| id));
        ids.extend(secret_files().into_iter().map(|(id, _)| id.to_string()));
        for (lang, src) in [
            ("en", include_str!("../../../src/i18n/locales/en.json")),
            ("zh", include_str!("../../../src/i18n/locales/zh.json")),
            (
                "zh-TW",
                include_str!("../../../src/i18n/locales/zh-TW.json"),
            ),
            ("ja", include_str!("../../../src/i18n/locales/ja.json")),
        ] {
            let catalog: serde_json::Value = serde_json::from_str(src).unwrap();
            let checks = &catalog["settings"]["health"]["checks"];
            for id in &ids {
                let mut node = checks;
                for part in id.split('.') {
                    node = &node[part];
                }
                assert!(node.is_string(), "missing {lang} label for {id}");
            }
        }
    }
}
