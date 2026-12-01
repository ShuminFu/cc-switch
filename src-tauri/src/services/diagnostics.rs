//! Diagnostics bundle (CCS-1047).
//!
//! `export_diagnostics` writes one zip with what a bug report needs: recent
//! logs, `crash.log`, app/OS/WebView versions, the schema version, settings,
//! proxy status and recent switch history. Every file passes through
//! [`redact_secrets`] (a port of the frontend's `redactSecrets`, sharing its
//! test vectors in `tests/fixtures/redaction-vectors.json`); JSON documents
//! additionally have the values of secret-looking keys replaced. The zip
//! starts with `manifest.json`, which lists every other file.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;

use crate::error::AppError;

/// Largest slice of one log file that goes into the bundle (its newest bytes).
const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;
const REDACTED: &str = "[REDACTED]";
pub const MANIFEST_FILE: &str = "manifest.json";

/// Same patterns, in the same order, as `SECRET_PATTERNS` in
/// `src/lib/diagnostics.ts`.
static SECRET_PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (r"\b(sk|rk|pk)-[A-Za-z0-9_-]{8,}", "${1}-[REDACTED]"),
        (r"\bgh[pousr]_[A-Za-z0-9]{16,}", "[REDACTED]"),
        (r"\bxox[abprs]-[A-Za-z0-9-]{10,}", "[REDACTED]"),
        (r"\bAKIA[0-9A-Z]{16}\b", "[REDACTED]"),
        (r"\bAIza[0-9A-Za-z_-]{20,}", "[REDACTED]"),
        (
            r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
            "[REDACTED]",
        ),
        (
            r"(?i)\b(Bearer|Basic|Token)\s+[A-Za-z0-9._~+/=-]{8,}",
            "${1} [REDACTED]",
        ),
        (
            r#"(?i)((?:api[_-]?key|apikey|token|secret|password|passwd|authorization|access[_-]?key|auth)["']?\s*[:=]\s*["']?)[^\s"',;&}]{4,}"#,
            "${1}[REDACTED]",
        ),
        (r"(//[^/\s:@]+:)[^/\s@]+@", "${1}[REDACTED]@"),
    ]
    .into_iter()
    .map(|(pattern, replacement)| (Regex::new(pattern).expect("valid pattern"), replacement))
    .collect()
});

/// JSON keys whose string values are always replaced.
static SECRET_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(api[_-]?key|apikey|token|secret|password|passwd|authorization|access[_-]?key|private[_-]?key|credential|cookie)",
    )
    .expect("valid pattern")
});

/// Removes API keys, tokens and passwords from free text.
pub fn redact_secrets(text: &str) -> String {
    let mut out = text.to_string();
    for (pattern, replacement) in SECRET_PATTERNS.iter() {
        if pattern.is_match(&out) {
            out = pattern.replace_all(&out, *replacement).into_owned();
        }
    }
    out
}

/// Replaces the values of secret-looking keys and redacts every string.
pub fn redact_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, v)| {
                    let redacted = match v {
                        Value::String(s) if !s.is_empty() && SECRET_KEY.is_match(key) => {
                            Value::String(REDACTED.to_string())
                        }
                        other => redact_json(other),
                    };
                    (key.clone(), redacted)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact_json).collect()),
        Value::String(s) => Value::String(redact_secrets(s)),
        other => other.clone(),
    }
}

/// What goes into the bundle; gathered by the command, written here.
pub struct DiagnosticsInput {
    pub app_version: String,
    pub webview_version: Option<String>,
    pub schema_version: Option<i32>,
    pub supported_schema_version: i32,
    pub settings: Value,
    pub proxy_status: Option<Value>,
    pub switch_history: Value,
    pub log_dir: PathBuf,
    pub crash_log: PathBuf,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestEntry {
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: u32,
    pub generated_at: String,
    pub app_version: String,
    pub redacted: bool,
    pub files: Vec<ManifestEntry>,
}

/// Reads the newest `max` bytes of a file, lossily as UTF-8.
fn read_tail(path: &Path, max: u64) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut bytes = Vec::new();
    if len > max {
        file.seek(SeekFrom::Start(len - max))?;
        bytes.extend_from_slice(b"[earlier lines omitted]\n");
    }
    file.read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".to_string())
}

/// The redacted files of the bundle, in order, without the manifest.
pub fn collect_files(input: &DiagnosticsInput) -> Vec<(String, String)> {
    let mut files = Vec::new();
    let system = serde_json::json!({
        "appVersion": input.app_version,
        "os": std::env::consts::OS,
        "osFamily": std::env::consts::FAMILY,
        "arch": std::env::consts::ARCH,
        "webviewVersion": input.webview_version,
        "schemaVersion": input.schema_version,
        "supportedSchemaVersion": input.supported_schema_version,
        "logDirBytes": crate::panic_hook::log_dir_size(&input.log_dir),
    });
    files.push(("system.json".to_string(), pretty(&system)));
    files.push(("settings.json".to_string(), pretty(&input.settings)));
    files.push((
        "proxy-status.json".to_string(),
        pretty(input.proxy_status.as_ref().unwrap_or(&Value::Null)),
    ));
    files.push((
        "switch-history.json".to_string(),
        pretty(&input.switch_history),
    ));

    let mut logs: Vec<PathBuf> = std::fs::read_dir(&input.log_dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "log"))
                .collect()
        })
        .unwrap_or_default();
    logs.sort();
    for path in logs {
        if let (Some(name), Ok(text)) = (
            path.file_name().and_then(|n| n.to_str()),
            read_tail(&path, MAX_LOG_BYTES),
        ) {
            files.push((format!("logs/{name}"), text));
        }
    }
    if let Ok(text) = read_tail(&input.crash_log, MAX_LOG_BYTES) {
        files.push(("crash.log".to_string(), text));
    }

    files
        .into_iter()
        .map(|(name, text)| {
            let text = if name.ends_with(".json") {
                serde_json::from_str::<Value>(&text)
                    .map(|v| pretty(&redact_json(&v)))
                    .unwrap_or(text)
            } else {
                text
            };
            (name, redact_secrets(&text))
        })
        .collect()
}

/// Writes the bundle to `out` and returns its manifest.
pub fn write_bundle(input: &DiagnosticsInput, out: &Path) -> Result<Manifest, AppError> {
    let files = collect_files(input);
    let manifest = Manifest {
        format: 1,
        generated_at: chrono::Utc::now().to_rfc3339(),
        app_version: input.app_version.clone(),
        redacted: true,
        files: files
            .iter()
            .map(|(name, text)| ManifestEntry {
                name: name.clone(),
                bytes: text.len() as u64,
                sha256: hex(&Sha256::digest(text.as_bytes())),
            })
            .collect(),
    };

    let io_err = |e: std::io::Error| AppError::io(out, e);
    let zip_err = |e: zip::result::ZipError| AppError::Message(format!("zip: {e}"));
    let file = std::fs::File::create(out).map_err(io_err)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let manifest_json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| AppError::Message(format!("manifest: {e}")))?;
    zip.start_file(MANIFEST_FILE, options).map_err(zip_err)?;
    zip.write_all(manifest_json.as_bytes()).map_err(io_err)?;
    for (name, text) in &files {
        zip.start_file(name.as_str(), options).map_err(zip_err)?;
        zip.write_all(text.as_bytes()).map_err(io_err)?;
    }
    zip.finish().map_err(zip_err)?;
    Ok(manifest)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Vector {
        input: String,
        expected: String,
    }

    /// The frontend's `redactSecrets` passes the same vectors
    /// (tests/lib/diagnostics.test.ts).
    #[test]
    fn redaction_matches_frontend_vectors() {
        let vectors: Vec<Vector> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/redaction-vectors.json"
        ))
        .unwrap();
        assert!(vectors.len() >= 10);
        for v in vectors {
            assert_eq!(redact_secrets(&v.input), v.expected, "input: {}", v.input);
        }
    }

    #[test]
    fn json_secret_keys_are_replaced() {
        let value = serde_json::json!({
            "webdav": {"password": "pw", "username": "me"},
            "providerKeys": [{"apiKey": "x"}],
            "note": "token=abcdefgh",
            "count": 3
        });
        let out = redact_json(&value);
        assert_eq!(out["webdav"]["password"], "[REDACTED]");
        assert_eq!(out["webdav"]["username"], "me");
        assert_eq!(out["providerKeys"][0]["apiKey"], "[REDACTED]");
        assert_eq!(out["note"], "token=[REDACTED]");
        assert_eq!(out["count"], 3);
    }

    const SEEDED_KEY: &str = "sk-ant-api03-SEEDEDdiagnosticsKEY0123456789";
    const SEEDED_PASSWORD: &str = "seeded-webdav-pass-42";

    fn seeded_input(dir: &Path) -> DiagnosticsInput {
        let log_dir = dir.join("logs");
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::write(
            log_dir.join("cc-switch.log"),
            format!("[INFO] using key {SEEDED_KEY}\n[INFO] Authorization: Bearer {SEEDED_KEY}\n"),
        )
        .unwrap();
        std::fs::write(
            log_dir.join("cc-switch.prev.log"),
            format!("[WARN] ANTHROPIC_AUTH_TOKEN={SEEDED_KEY}\n"),
        )
        .unwrap();
        let crash_log = dir.join("crash.log");
        std::fs::write(&crash_log, format!("panic while sending {SEEDED_KEY}\n")).unwrap();
        DiagnosticsInput {
            app_version: "9.9.9".into(),
            webview_version: Some("1.2.3".into()),
            schema_version: Some(21),
            supported_schema_version: 21,
            settings: serde_json::json!({
                "language": "en",
                "webdavSync": {"password": SEEDED_PASSWORD, "baseUrl": format!("https://me:{SEEDED_PASSWORD}@dav.example.com/")},
                "customKey": SEEDED_KEY,
            }),
            proxy_status: Some(
                serde_json::json!({"running": true, "lastError": format!("401 for {SEEDED_KEY}")}),
            ),
            switch_history: serde_json::json!([{"id": "h1", "toName": format!("provider {SEEDED_KEY}")}]),
            log_dir,
            crash_log,
        }
    }

    /// Golden test: a seeded API key and password never reach the bundle,
    /// and the manifest lists every file in it.
    #[test]
    fn bundle_has_manifest_and_no_seeded_secret() {
        let dir = tempfile::tempdir().unwrap();
        let input = seeded_input(dir.path());
        let out = dir.path().join("diagnostics.zip");
        let manifest = write_bundle(&input, &out).unwrap();

        let mut archive = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut names = Vec::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).unwrap();
            let name = entry.name().unwrap().to_string();
            let mut text = String::new();
            entry.read_to_string(&mut text).unwrap();
            assert!(!text.contains(SEEDED_KEY), "{name} leaks the key");
            assert!(!text.contains("SEEDEDdiagnosticsKEY"), "{name}");
            assert!(!text.contains(SEEDED_PASSWORD), "{name} leaks the password");
            names.push(name);
        }
        assert_eq!(names[0], MANIFEST_FILE);
        let listed: Vec<String> = manifest.files.iter().map(|f| f.name.clone()).collect();
        assert_eq!(listed, names[1..].to_vec(), "manifest lists every file");
        for expected in [
            "system.json",
            "settings.json",
            "proxy-status.json",
            "switch-history.json",
            "logs/cc-switch.log",
            "logs/cc-switch.prev.log",
            "crash.log",
        ] {
            assert!(listed.iter().any(|n| n == expected), "{expected}");
        }
        let manifest_text = {
            let mut entry = archive.by_name(MANIFEST_FILE).unwrap();
            let mut text = String::new();
            entry.read_to_string(&mut text).unwrap();
            text
        };
        let parsed: Value = serde_json::from_str(&manifest_text).unwrap();
        assert_eq!(parsed["files"].as_array().unwrap().len(), listed.len());
        assert_eq!(parsed["appVersion"], "9.9.9");
    }

    #[test]
    fn large_logs_keep_their_newest_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.log");
        let mut text = "old line\n".repeat(10);
        text.push_str("newest line\n");
        std::fs::write(&path, &text).unwrap();
        let tail = read_tail(&path, 20).unwrap();
        assert!(tail.starts_with("[earlier lines omitted]\n"));
        assert!(tail.ends_with("newest line\n"));
    }
}
