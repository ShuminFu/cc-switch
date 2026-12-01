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
    result: Result<
        Vec<crate::services::env_checker::EnvConflict>,
        crate::services::error::EnvError,
    >,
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
        Err(e) => HealthCheck::new(id, CheckStatus::Warn, e.to_string()),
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
    // (REF-21: the apps with conflicting variables come from the registry)
    for app in crate::app_config::AppType::all()
        .filter(|app| !app.entry().env_conflict_keywords.is_empty())
    {
        let app = app.as_str();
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
mod tests;
