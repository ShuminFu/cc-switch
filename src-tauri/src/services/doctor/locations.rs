//! Config-location doctor (LIVE-F4).
//!
//! For each app: the resolved config directory and why (settings override,
//! the CLI's environment variable, or the default), whether it is a symlink
//! and where it points, and for each live file its permissions, BOM / CRLF and
//! whether it parses. Problems become [`DoctorCheck`]s with fix buttons.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{DoctorCategory, DoctorCheck, DoctorFix, DoctorSeverity};

/// Why a directory was chosen (LIVE-14 resolution order).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DirSource {
    Override,
    Env,
    Default,
}

/// How a live file is parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    Json,
    /// JSON with comments / trailing commas (JSONC, JSON5).
    Json5,
    Toml,
    Yaml,
    Dotenv,
}

/// State of one live config file.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFileStatus {
    pub path: String,
    pub exists: bool,
    /// Where the file points when it is a symlink.
    pub symlink_target: Option<String>,
    /// Symlink whose target does not exist.
    pub broken_symlink: bool,
    /// Unix permission bits (`0o644`, …); `None` on Windows or when unknown.
    pub mode: Option<u32>,
    /// Readable or writable by group / others although it may hold API keys.
    pub too_permissive: bool,
    pub has_bom: bool,
    pub has_crlf: bool,
    /// `None` when the file is missing or unreadable.
    pub parses: Option<bool>,
    /// Redacted parse error.
    pub parse_error: Option<String>,
}

/// Resolved config location of one app.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConfigLocation {
    pub app: String,
    pub dir: String,
    pub source: DirSource,
    /// Environment variable that chose the directory, when `source` is `env`.
    pub env_var: Option<String>,
    pub dir_exists: bool,
    pub dir_symlink_target: Option<String>,
    pub files: Vec<ConfigFileStatus>,
}

/// Pick the source the same way the app resolvers do: override, then env, then default.
pub fn resolve_source(has_override: bool, env_var: Option<&str>) -> (DirSource, Option<String>) {
    if has_override {
        (DirSource::Override, None)
    } else if let Some(var) = env_var {
        (DirSource::Env, Some(var.to_string()))
    } else {
        (DirSource::Default, None)
    }
}

fn env_dir_var(var: &'static str) -> Option<&'static str> {
    crate::config::cli_dir_from_env(var).map(|_| var)
}

fn hermes_env_var() -> Option<&'static str> {
    std::env::var_os("HERMES_HOME")
        .filter(|v| !v.to_string_lossy().trim().is_empty())
        .map(|_| "HERMES_HOME")
}

/// Directory and files to inspect for one app.
struct AppSpec {
    app: &'static str,
    dir: PathBuf,
    has_override: bool,
    env_var: Option<&'static str>,
    files: Vec<(PathBuf, FileFormat)>,
}

fn app_specs() -> Vec<AppSpec> {
    use crate::settings as s;
    let claude_dir = crate::config::get_claude_config_dir();
    let codex_dir = crate::codex_config::get_codex_config_dir();
    let gemini_dir = crate::gemini_config::get_gemini_dir();
    let hermes_dir = crate::hermes_config::get_hermes_dir();
    let mut specs = vec![
        AppSpec {
            app: "claude",
            files: vec![
                (crate::config::get_claude_settings_path(), FileFormat::Json),
                (crate::config::get_claude_mcp_path(), FileFormat::Json),
            ],
            dir: claude_dir,
            has_override: s::get_claude_override_dir().is_some(),
            env_var: env_dir_var("CLAUDE_CONFIG_DIR"),
        },
        AppSpec {
            app: "codex",
            files: vec![
                (codex_dir.join("config.toml"), FileFormat::Toml),
                (codex_dir.join("auth.json"), FileFormat::Json),
            ],
            dir: codex_dir,
            has_override: s::get_codex_override_dir().is_some(),
            env_var: env_dir_var("CODEX_HOME"),
        },
        AppSpec {
            app: "gemini",
            files: vec![
                (gemini_dir.join(".env"), FileFormat::Dotenv),
                (gemini_dir.join("settings.json"), FileFormat::Json5),
            ],
            dir: gemini_dir,
            has_override: s::get_gemini_override_dir().is_some(),
            env_var: None,
        },
        AppSpec {
            app: "grokbuild",
            dir: crate::grok_config::get_grok_config_dir(),
            has_override: s::get_grok_override_dir().is_some(),
            env_var: None,
            files: vec![(crate::grok_config::get_grok_config_path(), FileFormat::Toml)],
        },
        AppSpec {
            app: "opencode",
            dir: crate::opencode_config::get_opencode_dir(),
            has_override: s::get_opencode_override_dir().is_some(),
            env_var: env_dir_var("XDG_CONFIG_HOME"),
            files: vec![(
                crate::opencode_config::get_opencode_config_path(),
                FileFormat::Json5,
            )],
        },
        AppSpec {
            app: "openclaw",
            dir: crate::openclaw_config::get_openclaw_dir(),
            has_override: s::get_openclaw_override_dir().is_some(),
            env_var: None,
            files: vec![(
                crate::openclaw_config::get_openclaw_config_path(),
                FileFormat::Json5,
            )],
        },
        AppSpec {
            app: "hermes",
            files: vec![
                (hermes_dir.join("config.yaml"), FileFormat::Yaml),
                (hermes_dir.join(".env"), FileFormat::Dotenv),
            ],
            dir: hermes_dir,
            has_override: s::get_hermes_override_dir().is_some(),
            env_var: hermes_env_var(),
        },
    ];
    if let Ok(dir) = crate::claude_desktop_config::get_config_library_path() {
        specs.insert(
            1,
            AppSpec {
                app: "claude-desktop",
                dir,
                has_override: false,
                env_var: None,
                files: Vec::new(),
            },
        );
    }
    specs
}

/// Resolve and inspect every app's config location.
pub fn collect_locations() -> Vec<ConfigLocation> {
    app_specs()
        .into_iter()
        .map(|spec| {
            let (source, env_var) = resolve_source(spec.has_override, spec.env_var);
            let dir_symlink_target = symlink_target(&spec.dir);
            ConfigLocation {
                app: spec.app.to_string(),
                dir: spec.dir.to_string_lossy().to_string(),
                source,
                env_var,
                dir_exists: spec.dir.is_dir(),
                dir_symlink_target: dir_symlink_target.map(|p| p.to_string_lossy().to_string()),
                files: spec
                    .files
                    .iter()
                    .map(|(path, format)| inspect_file(path, *format))
                    .collect(),
            }
        })
        .collect()
}

/// Every live file the Doctor knows about. Fixes that touch files are only
/// allowed on these paths, so the webview cannot chmod or rewrite anything else.
pub fn known_files() -> Vec<PathBuf> {
    app_specs()
        .into_iter()
        .flat_map(|spec| spec.files.into_iter().map(|(p, _)| p))
        .collect()
}

/// Known config directories (for "open folder").
pub fn known_dirs() -> Vec<PathBuf> {
    app_specs().into_iter().map(|spec| spec.dir).collect()
}

fn symlink_target(path: &Path) -> Option<PathBuf> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_symlink() {
        return None;
    }
    std::fs::read_link(path).ok()
}

#[cfg(unix)]
fn file_mode(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .ok()
        .map(|m| m.permissions().mode() & 0o777)
}

#[cfg(not(unix))]
fn file_mode(_path: &Path) -> Option<u32> {
    None
}

/// Parse `content` (BOM already stripped) in `format`; `Err` holds the message.
pub fn parse_content(content: &str, format: FileFormat) -> Result<(), String> {
    if content.trim().is_empty() {
        return Ok(());
    }
    match format {
        FileFormat::Json => serde_json::from_str::<serde_json::Value>(content)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        FileFormat::Json5 => crate::config::parse_json_lenient(content).map(|_| ()),
        FileFormat::Toml => content
            .parse::<toml_edit::DocumentMut>()
            .map(|_| ())
            .map_err(|e| e.to_string()),
        FileFormat::Yaml => serde_yaml::from_str::<serde_yaml::Value>(content)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        FileFormat::Dotenv => crate::gemini_config::parse_env_file_strict(content)
            .map(|_| ())
            .map_err(|e| e.to_string()),
    }
}

/// Inspect one file: symlink, permissions, BOM / CRLF and parse status.
pub fn inspect_file(path: &Path, format: FileFormat) -> ConfigFileStatus {
    let link = symlink_target(path);
    let exists = path.exists();
    let mut status = ConfigFileStatus {
        path: path.to_string_lossy().to_string(),
        exists,
        broken_symlink: link.is_some() && !exists,
        symlink_target: link.map(|p| p.to_string_lossy().to_string()),
        mode: None,
        too_permissive: false,
        has_bom: false,
        has_crlf: false,
        parses: None,
        parse_error: None,
    };
    if !exists {
        return status;
    }
    status.mode = file_mode(path);
    status.too_permissive = status.mode.is_some_and(|m| m & 0o077 != 0);
    let Ok(bytes) = std::fs::read(path) else {
        return status;
    };
    status.has_bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
    status.has_crlf = bytes.windows(2).any(|w| w == b"\r\n");
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    match parse_content(text, format) {
        Ok(()) => status.parses = Some(true),
        Err(e) => {
            status.parses = Some(false);
            status.parse_error = Some(super::redact_text(&e));
        }
    }
    status
}

/// Checks for the problems found in `locations`.
pub fn location_checks(locations: &[ConfigLocation]) -> Vec<DoctorCheck> {
    use DoctorCategory::Config as C;
    use DoctorSeverity as S;
    let mut checks = Vec::new();
    for loc in locations {
        let app = loc.app.as_str();
        if loc.source == DirSource::Env {
            checks.push(
                DoctorCheck::new(format!("config.{app}.dirFromEnv"), C, S::Info, "dirFromEnv")
                    .app(app)
                    .target(loc.dir.clone())
                    .detail(loc.env_var.clone().unwrap_or_default())
                    .fixes(&[DoctorFix::OpenFolder]),
            );
        }
        if loc.dir_symlink_target.is_some() && !loc.dir_exists {
            checks.push(
                DoctorCheck::new(
                    format!("config.{app}.dirSymlinkBroken"),
                    C,
                    S::Error,
                    "dirSymlinkBroken",
                )
                .app(app)
                .target(loc.dir.clone())
                .detail(loc.dir_symlink_target.clone().unwrap_or_default()),
            );
        }
        for file in &loc.files {
            let id = |code: &str| format!("config.{app}.{}.{code}", file_name(&file.path));
            if file.broken_symlink {
                checks.push(
                    DoctorCheck::new(id("symlink"), C, S::Error, "fileSymlinkBroken")
                        .app(app)
                        .target(file.path.clone())
                        .detail(file.symlink_target.clone().unwrap_or_default()),
                );
                continue;
            }
            if !file.exists {
                continue;
            }
            if file.parses == Some(false) {
                checks.push(
                    DoctorCheck::new(id("parse"), C, S::Error, "fileParseError")
                        .app(app)
                        .target(file.path.clone())
                        .detail(file.parse_error.clone().unwrap_or_default())
                        .fixes(&[DoctorFix::OpenFile, DoctorFix::OpenFolder]),
                );
            }
            if file.too_permissive {
                checks.push(
                    DoctorCheck::new(id("mode"), C, S::Warning, "filePermissive")
                        .app(app)
                        .target(file.path.clone())
                        .detail(format!("{:o}", file.mode.unwrap_or(0)))
                        .fixes(&[DoctorFix::Chmod600]),
                );
            }
            if file.has_bom {
                checks.push(
                    DoctorCheck::new(id("bom"), C, S::Warning, "fileBom")
                        .app(app)
                        .target(file.path.clone())
                        .fixes(&[DoctorFix::NormalizeText]),
                );
            } else if file.has_crlf {
                // CRLF is preserved on write (LIVE-15), so it is informational only.
                checks.push(
                    DoctorCheck::new(id("crlf"), C, S::Info, "fileCrlf")
                        .app(app)
                        .target(file.path.clone())
                        .fixes(&[DoctorFix::NormalizeText]),
                );
            }
        }
    }
    checks
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

/// Restrict `path` to its owner (Unix `chmod 600`).
#[cfg(unix)]
pub fn chmod_600(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("chmod 600 {}: {e}", path.display()))
}

#[cfg(not(unix))]
pub fn chmod_600(_path: &Path) -> Result<(), String> {
    Err("chmod is only available on macOS and Linux".to_string())
}

/// Strip a UTF-8 BOM and convert CRLF to LF. A copy of the original is kept
/// next to the file as `<name>.doctor-backup` (with the same permissions).
/// Returns the backup path, or `None` when nothing had to change.
pub fn normalize_text_file(path: &Path) -> Result<Option<PathBuf>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let text = std::str::from_utf8(body).map_err(|_| "file is not valid UTF-8".to_string())?;
    let normalized = text.replace("\r\n", "\n");
    if normalized.as_bytes() == bytes.as_slice() {
        return Ok(None);
    }
    let mut backup = path.as_os_str().to_owned();
    backup.push(".doctor-backup");
    let backup = PathBuf::from(backup);
    std::fs::copy(path, &backup).map_err(|e| format!("backup {}: {e}", backup.display()))?;
    crate::config::atomic_write(path, normalized.as_bytes()).map_err(|e| e.to_string())?;
    Ok(Some(backup))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_follows_override_env_default_order() {
        assert_eq!(
            resolve_source(true, Some("CODEX_HOME")),
            (DirSource::Override, None)
        );
        assert_eq!(
            resolve_source(false, Some("CODEX_HOME")),
            (DirSource::Env, Some("CODEX_HOME".into()))
        );
        assert_eq!(resolve_source(false, None), (DirSource::Default, None));
    }

    #[test]
    fn parse_content_per_format() {
        assert!(parse_content("{\"a\":1}", FileFormat::Json).is_ok());
        assert!(parse_content("{a:1,}", FileFormat::Json).is_err());
        assert!(parse_content("{a:1, // c\n}", FileFormat::Json5).is_ok());
        assert!(parse_content("model = \"x\"", FileFormat::Toml).is_ok());
        assert!(parse_content("model = ", FileFormat::Toml).is_err());
        assert!(parse_content("a: [1, 2]", FileFormat::Yaml).is_ok());
        assert!(parse_content("a: [1, 2", FileFormat::Yaml).is_err());
        assert!(parse_content("KEY=value\n# c\n", FileFormat::Dotenv).is_ok());
        assert!(parse_content("   \n", FileFormat::Json).is_ok());
    }

    #[test]
    fn inspect_detects_bom_crlf_and_parse_errors() {
        let dir = tempfile::tempdir().unwrap();
        let ok = dir.path().join("ok.json");
        std::fs::write(&ok, b"\xEF\xBB\xBF{\r\n  \"a\": 1\r\n}\r\n").unwrap();
        let s = inspect_file(&ok, FileFormat::Json);
        assert!(s.exists && s.has_bom && s.has_crlf);
        assert_eq!(s.parses, Some(true));

        let bad = dir.path().join("bad.toml");
        std::fs::write(
            &bad,
            "api_key = \"sk-ant-abcdefghijklmnopqrstuvwxyz\"\nbroken =\n",
        )
        .unwrap();
        let s = inspect_file(&bad, FileFormat::Toml);
        assert_eq!(s.parses, Some(false));
        let err = s.parse_error.unwrap();
        assert!(!err.contains("sk-ant-abcdefghijkl"), "{err}");

        let missing = inspect_file(&dir.path().join("none.json"), FileFormat::Json);
        assert!(!missing.exists);
        assert_eq!(missing.parses, None);
    }

    #[cfg(unix)]
    #[test]
    fn permissive_files_are_flagged_and_chmod_fixes_them() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("auth.json");
        std::fs::write(&file, "{}").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        let s = inspect_file(&file, FileFormat::Json);
        assert_eq!(s.mode, Some(0o644));
        assert!(s.too_permissive);

        chmod_600(&file).unwrap();
        let s = inspect_file(&file, FileFormat::Json);
        assert_eq!(s.mode, Some(0o600));
        assert!(!s.too_permissive);
    }

    #[cfg(unix)]
    #[test]
    fn broken_symlinks_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("settings.json");
        std::os::unix::fs::symlink(dir.path().join("gone.json"), &link).unwrap();
        let s = inspect_file(&link, FileFormat::Json);
        assert!(s.broken_symlink);
        assert!(!s.exists);
        let loc = ConfigLocation {
            app: "claude".into(),
            dir: dir.path().to_string_lossy().to_string(),
            source: DirSource::Default,
            env_var: None,
            dir_exists: true,
            dir_symlink_target: None,
            files: vec![s],
        };
        let checks = location_checks(&[loc]);
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].code, "fileSymlinkBroken");
        assert_eq!(checks[0].severity, DoctorSeverity::Error);
    }

    #[test]
    fn location_checks_offer_matching_fixes() {
        let file = ConfigFileStatus {
            path: "/x/.codex/config.toml".into(),
            exists: true,
            symlink_target: None,
            broken_symlink: false,
            mode: Some(0o644),
            too_permissive: true,
            has_bom: true,
            has_crlf: true,
            parses: Some(false),
            parse_error: Some("expected value".into()),
        };
        let loc = ConfigLocation {
            app: "codex".into(),
            dir: "/x/.codex".into(),
            source: DirSource::Env,
            env_var: Some("CODEX_HOME".into()),
            dir_exists: true,
            dir_symlink_target: None,
            files: vec![file.clone()],
        };
        let checks = location_checks(std::slice::from_ref(&loc));
        let summary: Vec<_> = checks
            .iter()
            .map(|c| (c.code.as_str(), c.severity, c.fixes.clone()))
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "dirFromEnv",
                    DoctorSeverity::Info,
                    vec![DoctorFix::OpenFolder]
                ),
                (
                    "fileParseError",
                    DoctorSeverity::Error,
                    vec![DoctorFix::OpenFile, DoctorFix::OpenFolder]
                ),
                (
                    "filePermissive",
                    DoctorSeverity::Warning,
                    vec![DoctorFix::Chmod600]
                ),
                (
                    "fileBom",
                    DoctorSeverity::Warning,
                    vec![DoctorFix::NormalizeText]
                ),
            ]
        );
        // CRLF alone is informational.
        let mut crlf_only = loc;
        crlf_only.source = DirSource::Default;
        crlf_only.files = vec![ConfigFileStatus {
            has_bom: false,
            too_permissive: false,
            parses: Some(true),
            ..file
        }];
        let checks = location_checks(&[crlf_only]);
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].code, "fileCrlf");
        assert_eq!(checks[0].severity, DoctorSeverity::Info);
    }

    #[test]
    fn normalize_strips_bom_and_crlf_and_keeps_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let original = b"\xEF\xBB\xBF{\r\n  \"a\": 1\r\n}\r\n";
        std::fs::write(&file, original).unwrap();
        let backup = normalize_text_file(&file).unwrap().expect("changed");
        assert_eq!(std::fs::read(&file).unwrap(), b"{\n  \"a\": 1\n}\n");
        assert_eq!(std::fs::read(&backup).unwrap(), original);
        // Already normal: nothing to do, no new backup.
        std::fs::remove_file(&backup).unwrap();
        assert_eq!(normalize_text_file(&file).unwrap(), None);
        assert!(!backup.exists());
    }

    #[test]
    fn normalize_refuses_non_utf8() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.env");
        std::fs::write(&file, [0xff, 0xfe, b'\r', b'\n']).unwrap();
        assert!(normalize_text_file(&file).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), [0xff, 0xfe, b'\r', b'\n']);
    }
}
