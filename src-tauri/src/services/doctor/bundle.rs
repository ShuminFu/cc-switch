//! Diagnostics bundle export (PLAT-F1).
//!
//! One zip with the current and previous logs, `crash.log`, app / OS / schema
//! versions, the tool version report, the Doctor report (which includes the
//! masked env-conflict report) and redacted settings. Every text entry goes
//! through [`super::redact_text`] (secret patterns + home directory as `~`);
//! settings additionally have every secret-looking field blanked.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zip::write::SimpleFileOptions;

/// Most bytes kept from the end of each log file.
const LOG_TAIL_BYTES: u64 = 5 * 1024 * 1024;
const CRASH_TAIL_BYTES: u64 = 1024 * 1024;

/// What goes into a bundle; gathered by the command layer.
pub struct BundleInputs {
    pub log_dir: PathBuf,
    /// Directory holding `crash.log` (the app config directory).
    pub crash_dir: PathBuf,
    pub system: Value,
    pub report: Option<super::DoctorReport>,
    pub settings: Value,
    pub tool_versions: Option<Value>,
}

/// What was written (shown in the success toast).
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BundleSummary {
    pub path: String,
    pub entries: Vec<String>,
}

const README: &str = "CC Switch diagnostics bundle\n\
\n\
Secrets (API keys, tokens, passwords, e-mail addresses) were replaced with\n\
[REDACTED] placeholders and your home directory with ~. Please still look\n\
through the files before sharing them.\n\
\n\
- system.json        app, OS and database schema versions\n\
- doctor.json        Doctor checks, config locations, masked env conflicts\n\
- tool-versions.json installed / latest CLI tool versions\n\
- settings.json      app settings with secret fields removed\n\
- logs/              current, previous and rotated app logs (tail)\n\
- crash.log          panic reports, if any\n";

/// Settings as JSON with every secret-looking field replaced.
pub fn redact_settings(mut settings: Value) -> Value {
    crate::services::sync_secrets::redact_value(&mut settings);
    let text = settings
        .to_string()
        .replace(crate::services::sync_secrets::MARKER, "[REDACTED]");
    let text = super::redact_text(&text);
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

fn pretty(value: &Value) -> String {
    let text = serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".into());
    super::redact_text(&text)
}

/// Log files to include: the current and previous logs plus rotated ones.
fn log_files(log_dir: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(log_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = read
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|ext| ext == "log"))
        .collect();
    files.sort();
    files
}

fn add_text<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    entries: &mut Vec<String>,
    name: &str,
    text: &str,
) -> Result<(), String> {
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file(name, options)
        .map_err(|e| format!("zip {name}: {e}"))?;
    zip.write_all(text.as_bytes())
        .map_err(|e| format!("zip {name}: {e}"))?;
    entries.push(name.to_string());
    Ok(())
}

fn add_file_tail<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    entries: &mut Vec<String>,
    name: &str,
    path: &Path,
    max: u64,
) -> Result<(), String> {
    let Ok((text, truncated)) = super::logs::read_tail(path, max) else {
        return Ok(());
    };
    let mut body = String::new();
    if truncated {
        body.push_str("[… earlier content omitted …]\n");
    }
    body.push_str(&super::redact_text(&text));
    add_text(zip, entries, name, &body)
}

/// Write the bundle to `out`.
pub fn write_bundle(out: &Path, inputs: &BundleInputs) -> Result<BundleSummary, String> {
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let mut entries = Vec::new();

    add_text(&mut zip, &mut entries, "README.txt", README)?;
    add_text(
        &mut zip,
        &mut entries,
        "system.json",
        &pretty(&inputs.system),
    )?;
    if let Some(report) = &inputs.report {
        let value = serde_json::to_value(report).unwrap_or(Value::Null);
        add_text(&mut zip, &mut entries, "doctor.json", &pretty(&value))?;
    }
    if let Some(tools) = &inputs.tool_versions {
        add_text(&mut zip, &mut entries, "tool-versions.json", &pretty(tools))?;
    }
    let settings = redact_settings(inputs.settings.clone());
    add_text(&mut zip, &mut entries, "settings.json", &pretty(&settings))?;

    for path in log_files(&inputs.log_dir) {
        let name = format!(
            "logs/{}",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        add_file_tail(&mut zip, &mut entries, &name, &path, LOG_TAIL_BYTES)?;
    }
    for name in ["crash.log", "crash.log.old"] {
        let path = inputs.crash_dir.join(name);
        if path.is_file() {
            add_file_tail(&mut zip, &mut entries, name, &path, CRASH_TAIL_BYTES)?;
        }
    }

    zip.finish().map_err(|e| format!("zip: {e}"))?;
    Ok(BundleSummary {
        path: out.to_string_lossy().to_string(),
        entries,
    })
}

/// App, OS and schema versions for `system.json`.
pub fn system_info(db_schema_version: Option<i64>) -> Value {
    serde_json::json!({
        "appVersion": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "osFamily": std::env::consts::FAMILY,
        "arch": std::env::consts::ARCH,
        "osVersion": os_version(),
        "schemaVersion": crate::database::SCHEMA_VERSION,
        "databaseUserVersion": db_schema_version,
        "portable": std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|d| d.join("portable.ini").is_file()))
            .unwrap_or(false),
        "generatedAt": chrono::Local::now().to_rfc3339(),
    })
}

/// Best-effort OS version string.
fn os_version() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/etc/os-release").ok()?;
        text.lines()
            .find_map(|l| l.strip_prefix("PRETTY_NAME="))
            .map(|v| v.trim_matches('"').to_string())
    }
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()?;
        Some(format!(
            "macOS {}",
            String::from_utf8_lossy(&out.stdout).trim()
        ))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn read_zip(path: &Path) -> std::collections::BTreeMap<String, String> {
        let file = std::fs::File::open(path).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut out = std::collections::BTreeMap::new();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let mut text = String::new();
            entry.read_to_string(&mut text).unwrap();
            out.insert(entry.name().unwrap().to_string(), text);
        }
        out
    }

    #[test]
    fn settings_secrets_are_removed() {
        let value = serde_json::json!({
            "language": "en",
            "webdavSync": { "username": "me", "password": "hunter2-very-secret" },
            "s3Sync": { "secretAccessKey": "AKIAREALSECRETVALUE", "bucket": "b" },
            "note": "uses sk-ant-abcdefghijklmnopqrstuvwxyz in a string",
        });
        let redacted = redact_settings(value).to_string();
        assert!(!redacted.contains("hunter2"), "{redacted}");
        assert!(!redacted.contains("AKIAREALSECRETVALUE"), "{redacted}");
        assert!(!redacted.contains("sk-ant-abcdefghij"), "{redacted}");
        assert!(redacted.contains("\"language\":\"en\""));
        assert!(redacted.contains("\"bucket\":\"b\""));
    }

    #[test]
    fn bundle_contains_logs_crash_and_metadata_all_redacted() {
        let dir = tempfile::tempdir().unwrap();
        let log_dir = dir.path().join("logs");
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::write(
            log_dir.join("cc-switch.log"),
            "[2026-12-01][10:00:00][INFO][x] key sk-ant-abcdefghijklmnopqrstuvwxyz used\n",
        )
        .unwrap();
        std::fs::write(log_dir.join("cc-switch.prev.log"), "previous run\n").unwrap();
        std::fs::write(log_dir.join("notes.txt"), "not a log").unwrap();
        std::fs::write(
            dir.path().join("crash.log"),
            "panic: Authorization: Bearer abcdefghijklmnopqrstuvwxyz0123\n",
        )
        .unwrap();

        let out = dir.path().join("out").join("bundle.zip");
        let summary = write_bundle(
            &out,
            &BundleInputs {
                log_dir: log_dir.clone(),
                crash_dir: dir.path().to_path_buf(),
                system: system_info(Some(19)),
                report: None,
                settings: serde_json::json!({ "apiKey": "plain-secret-value" }),
                tool_versions: Some(serde_json::json!([{ "name": "claude", "version": "1.0" }])),
            },
        )
        .unwrap();
        assert_eq!(
            summary.entries,
            vec![
                "README.txt",
                "system.json",
                "tool-versions.json",
                "settings.json",
                "logs/cc-switch.log",
                "logs/cc-switch.prev.log",
                "crash.log",
            ]
        );

        let files = read_zip(&out);
        let all: String = files.values().cloned().collect();
        assert!(!all.contains("sk-ant-abcdefghij"), "{all}");
        assert!(!all.contains("abcdefghijklmnopqrstuvwxyz0123"), "{all}");
        assert!(!all.contains("plain-secret-value"), "{all}");
        assert!(files["system.json"].contains(env!("CARGO_PKG_VERSION")));
        assert!(files["system.json"].contains("\"schemaVersion\""));
        assert!(files["logs/cc-switch.prev.log"].contains("previous run"));
    }

    #[test]
    fn large_logs_keep_only_the_tail() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("big.log");
        let line = "x".repeat(99) + "\n";
        let mut text = line.repeat((LOG_TAIL_BYTES / 100 + 10) as usize);
        text.push_str("THE END\n");
        std::fs::write(&log, &text).unwrap();
        let out = dir.path().join("b.zip");
        write_bundle(
            &out,
            &BundleInputs {
                log_dir: dir.path().to_path_buf(),
                crash_dir: dir.path().join("none"),
                system: Value::Null,
                report: None,
                settings: Value::Null,
                tool_versions: None,
            },
        )
        .unwrap();
        let files = read_zip(&out);
        let body = &files["logs/big.log"];
        assert!(body.starts_with("[… earlier content omitted …]"));
        assert!(body.ends_with("THE END\n"));
        assert!(body.len() as u64 <= LOG_TAIL_BYTES + 64);
    }
}
