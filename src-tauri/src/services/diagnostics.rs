//! FEAT-12: the "Export diagnostics" bundle.
//!
//! One zip a user can attach to a bug report:
//!
//! - `health-report.txt` — the FEAT-08 health report (already redacted);
//! - `versions.json` — app version, OS, architecture, build profile;
//! - `logs/cc-switch.log.tail.txt` and `logs/cc-switch.prev.log.tail.txt` —
//!   the last [`LOG_TAIL_BYTES`] of the current and the previous run's log;
//! - `crash-summary.txt` — the newest crash.log entries.
//!
//! Every text goes through [`redact_diagnostic_text`] before it is written:
//! the SEC-06 secret patterns plus credential-looking `key = value` pairs and
//! the user's home directory. The zip is written owner-only.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use once_cell::sync::Lazy;
use regex::Regex;

use crate::error::AppError;

/// Bytes kept from the end of each log file.
pub const LOG_TAIL_BYTES: u64 = 512 * 1024;

/// Credential-looking assignments the SEC-06 patterns miss: env-style names
/// (`ANTHROPIC_AUTH_TOKEN=…`, `"OPENAI_API_KEY": "…"`) and header lines
/// (`x-api-key: …`, `Authorization: Basic …`, `cookie: …`).
static CREDENTIAL_ASSIGNMENT: Lazy<Option<Regex>> = Lazy::new(|| {
    Regex::new(
        r#"(?i)(["']?[A-Za-z0-9_\-]*(?:api[_-]?key|token|secret|password|passwd|authorization|cookie|credential)[A-Za-z0-9_\-]*["']?\s*[:=]\s*["']?)(?:(?:bearer|basic)\s+)?[^\s"',;}]{4,}"#,
    )
    .ok()
});

/// Bare tokens recognisable by their shape alone, wherever they appear (not
/// only after a `key =`): CC Switch's own proxy tokens — the install token
/// (`PROXY_MANAGED-…`), client tokens (`ccs-client-…`) and the Claude
/// Desktop gateway token (`ccs-<uuid>`) — and GitHub tokens (`ghp_…`,
/// `gho_…`, `ghu_…`, `ghs_…`, `ghr_…`, `github_pat_…`).
static BARE_TOKENS: Lazy<Vec<(Regex, &'static str)>> = Lazy::new(|| {
    [
        (r"PROXY_MANAGED-[A-Za-z0-9_\-]{6,}", "PROXY_MANAGED-***"),
        (r"ccs-client-[A-Za-z0-9_\-]{6,}", "ccs-client-***"),
        (
            r"\bccs-(?:[0-9a-fA-F]{32}|[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})\b",
            "ccs-***",
        ),
        (r"\bgh[pousr]_[A-Za-z0-9]{16,}", "gh*_***"),
        (r"\bgithub_pat_[A-Za-z0-9_]{16,}", "github_pat_***"),
    ]
    .into_iter()
    .filter_map(|(pattern, replacement)| Some((Regex::new(pattern).ok()?, replacement)))
    .collect()
});

/// Redact a diagnostics text: SEC-06 secrets, bare proxy / GitHub tokens,
/// credential assignments and the home directory (which usually contains the
/// user's name).
pub fn redact_diagnostic_text(input: &str) -> String {
    let mut out = crate::log_redact::redact_secrets(input);
    for (re, replacement) in BARE_TOKENS.iter() {
        out = re.replace_all(&out, *replacement).into_owned();
    }
    if let Some(re) = CREDENTIAL_ASSIGNMENT.as_ref() {
        out = re.replace_all(&out, "${1}***").into_owned();
    }
    if let Some(home) = dirs::home_dir() {
        let home = home.to_string_lossy().to_string();
        if home.len() > 1 {
            out = out.replace(&home, "~");
        }
    }
    out
}

/// The last `max` bytes of a file (starting at a line boundary), or `None`
/// when it does not exist.
pub fn read_tail(path: &Path, max: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(max);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if start > 0 {
        // Drop the partial first line.
        if let Some(pos) = text.find('\n') {
            return Some(text[pos + 1..].to_string());
        }
    }
    Some(text)
}

/// Where the diagnostics read their inputs from.
pub struct DiagnosticsSources {
    pub log_dir: PathBuf,
    pub crash_log: PathBuf,
}

impl DiagnosticsSources {
    pub fn current() -> Self {
        Self {
            log_dir: crate::panic_hook::get_log_dir(),
            crash_log: crate::panic_hook::crash_log_path(),
        }
    }
}

fn versions_json() -> String {
    let value = serde_json::json!({
        "app": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "osFamily": std::env::consts::FAMILY,
        "arch": std::env::consts::ARCH,
        "debugBuild": cfg!(debug_assertions),
        "generatedAt": chrono::Utc::now().to_rfc3339(),
    });
    serde_json::to_string_pretty(&value).unwrap_or_default()
}

/// The (name, redacted text) files of a bundle.
pub fn bundle_files(health_report: &str, sources: &DiagnosticsSources) -> Vec<(String, String)> {
    let mut files = vec![
        (
            "health-report.txt".to_string(),
            redact_diagnostic_text(health_report),
        ),
        ("versions.json".to_string(), versions_json()),
    ];
    for name in [
        crate::bootstrap::logging::LOG_FILE_NAME,
        crate::bootstrap::logging::PREV_LOG_FILE_NAME,
    ] {
        if let Some(tail) = read_tail(&sources.log_dir.join(name), LOG_TAIL_BYTES) {
            files.push((
                format!("logs/{name}.tail.txt"),
                redact_diagnostic_text(&tail),
            ));
        }
    }
    let crash = std::fs::read(&sources.crash_log)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let entries = crate::panic_hook::split_crash_entries(&crash);
    let summary = if entries.is_empty() {
        "No crashes recorded.\n".to_string()
    } else {
        format!(
            "{} crash entr{} (newest last):\n{}",
            entries.len(),
            if entries.len() == 1 { "y" } else { "ies" },
            entries.concat()
        )
    };
    files.push((
        "crash-summary.txt".to_string(),
        redact_diagnostic_text(&summary),
    ));
    files
}

/// Write the diagnostics zip to `dest` (owner-only).
pub fn write_bundle(
    dest: &Path,
    health_report: &str,
    sources: &DiagnosticsSources,
) -> Result<(), AppError> {
    let files = bundle_files(health_report, sources);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(dest).map_err(|e| AppError::io(dest, e))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o600);
    let zip_err = |e: zip::result::ZipError| AppError::io(dest, std::io::Error::other(e));
    for (name, text) in files {
        zip.start_file(name, opts).map_err(zip_err)?;
        zip.write_all(text.as_bytes())
            .map_err(|e| AppError::io(dest, e))?;
    }
    zip.finish().map_err(zip_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    const SECRETS: &[&str] = &[
        "sk-ant-api03-DIAGsecretKEY0123456789",
        "DIAGbearerTOKEN0123456789",
        "AIzaSyDIAGgoogleKEY0123456789abcdef",
        "DIAGauthTOKENvalue987654",
        "DIAGxapikeyVALUE123456",
        "DIAGpasswordVALUE123",
        // FEAT-12: bare tokens, not after a `key =`.
        "PROXY_MANAGED-DIAGinstall0123456789",
        "ccs-client-0123456789abcdef0123456789abcdef",
        "ccs-fedcba9876543210fedcba9876543210",
        "ccs-12345678-9abc-4def-8123-456789abcdef",
        "ghp_DIAGgithubTOKEN0123456789abcdefABCD",
        "gho_DIAGgithubOAUTH0123456789abcdef",
        "ghs_DIAGgithubSERVER0123456789abcdef",
        "github_pat_DIAG0123456789_abcdefghijklmnop",
    ];

    fn planted_text() -> String {
        format!(
            "INFO request with key {}\n\
             DEBUG Authorization: Bearer {}\n\
             WARN url https://g.example/v1?key={}\n\
             DEBUG env ANTHROPIC_AUTH_TOKEN={}\n\
             DEBUG header x-api-key: {}\n\
             DEBUG config {{\"password\": \"{}\"}}\n\
             INFO takeover wrote {} for claude\n\
             INFO client ({}) connected\n\
             INFO desktop gateway {} / {}\n\
             WARN gh auth {} {} {} {}\n",
            SECRETS[0],
            SECRETS[1],
            SECRETS[2],
            SECRETS[3],
            SECRETS[4],
            SECRETS[5],
            SECRETS[6],
            SECRETS[7],
            SECRETS[8],
            SECRETS[9],
            SECRETS[10],
            SECRETS[11],
            SECRETS[12],
            SECRETS[13]
        )
    }

    /// FEAT-12 AC: the bundle contains no secrets — none of the planted
    /// credentials in the logs, the previous log, crash.log or the health
    /// report survive into any file of the zip.
    #[test]
    fn bundle_contains_no_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let log_dir = dir.path().join("logs");
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::write(
            log_dir.join(crate::bootstrap::logging::LOG_FILE_NAME),
            planted_text(),
        )
        .unwrap();
        std::fs::write(
            log_dir.join(crate::bootstrap::logging::PREV_LOG_FILE_NAME),
            planted_text(),
        )
        .unwrap();
        let crash_log = dir.path().join("crash.log");
        let sep = "=".repeat(80);
        std::fs::write(
            &crash_log,
            format!(
                "\n{sep}\n[CRASH REPORT] now\n{sep}\nMessage: {}\n{sep}\n",
                planted_text()
            ),
        )
        .unwrap();
        let sources = DiagnosticsSources { log_dir, crash_log };
        let dest = dir.path().join("out").join("diagnostics.zip");
        write_bundle(&dest, &planted_text(), &sources).unwrap();

        let mut archive = zip::ZipArchive::new(std::fs::File::open(&dest).unwrap()).unwrap();
        let mut names = Vec::new();
        let mut all = String::new();
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).unwrap();
            names.push(f.name().unwrap().to_string());
            let mut text = String::new();
            f.read_to_string(&mut text).unwrap();
            all.push_str(&text);
        }
        for expected in [
            "health-report.txt",
            "versions.json",
            "logs/cc-switch.log.tail.txt",
            "logs/cc-switch.prev.log.tail.txt",
            "crash-summary.txt",
        ] {
            assert!(
                names.iter().any(|n| n == expected),
                "{expected} missing: {names:?}"
            );
        }
        for secret in SECRETS {
            assert!(!all.contains(secret), "secret leaked: {secret}\n{all}");
        }
        assert!(all.contains("1 crash entry"));
        assert!(all.contains(env!("CARGO_PKG_VERSION")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dest).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn read_tail_starts_at_a_line_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.log");
        std::fs::write(&path, "first line\nsecond line\nthird\n").unwrap();
        assert_eq!(read_tail(&path, 10).unwrap(), "third\n");
        assert_eq!(
            read_tail(&path, 1000).unwrap(),
            "first line\nsecond line\nthird\n"
        );
        assert!(read_tail(&dir.path().join("missing"), 10).is_none());
    }
}
