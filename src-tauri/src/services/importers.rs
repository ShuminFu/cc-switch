//! Importers for providers configured outside CC Switch (TS-08, used by the
//! UX-02 onboarding wizard), plus offline CLI detection.
//!
//! Sources: the process environment (`ANTHROPIC_*`, `OPENAI_*`, `GEMINI_*`),
//! `.env` files, and the CLIs' native configs (TS-08): Claude Code's
//! `settings.json` `env` block, Codex `auth.json` + `config.toml` and Gemini
//! CLI's `~/.gemini/.env`. Native configs are mapped onto the same variable
//! names, so the preview and de-duplication rules are shared.
//!
//! The scan returns *candidates* without secrets (keys are masked). Applying
//! re-reads the sources and creates providers through `ProviderService::add`,
//! whose DAO moves secrets into the OS keychain when secure storage is on.
//! Duplicates are detected by normalised base URL + SHA-256 of the key, both
//! against existing providers and between sources. Nothing here touches the
//! network.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::ProviderService;
use crate::store::AppState;

/// A provider that can be imported.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct ImportCandidate {
    /// Stable id used to select the candidate when applying.
    pub key: String,
    pub app: String,
    /// `env` or the `.env` file path.
    pub source: String,
    pub name: String,
    pub base_url: Option<String>,
    pub api_key_masked: String,
    pub model: Option<String>,
    /// Existing provider with the same base URL and key, if any.
    pub duplicate_of: Option<String>,
}

/// Outcome of [`apply`].
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct ImportApplyResult {
    pub created: Vec<String>,
    pub skipped: Vec<String>,
}

/// One supported CLI on this machine (UX-02).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct DetectedCli {
    pub app: String,
    /// Executable found on `PATH`.
    pub binary_path: Option<String>,
    /// The CLI's config directory exists.
    pub config_dir_exists: bool,
    /// Providers CC Switch already has for this app.
    pub provider_count: usize,
}

struct Draft {
    candidate: ImportCandidate,
    provider: Provider,
}

fn key_hash(key: &str) -> String {
    let digest = Sha256::digest(key.trim().as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_ascii_lowercase()
}

fn mask(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 8 {
        return "••••".to_string();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}••••{tail}")
}

fn get<'a>(vars: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    vars.get(name).map(|v| v.trim()).filter(|v| !v.is_empty())
}

/// Build provider drafts from one set of variables.
fn drafts_from_vars(vars: &HashMap<String, String>, source: &str) -> Vec<Draft> {
    let mut out = Vec::new();
    let label = if source == "env" {
        "Environment".to_string()
    } else if let Some(native) = native_label(source) {
        native.to_string()
    } else {
        Path::new(source)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| source.to_string())
    };

    // Claude: ANTHROPIC_AUTH_TOKEN preferred, ANTHROPIC_API_KEY otherwise.
    let claude_key = get(vars, "ANTHROPIC_AUTH_TOKEN")
        .map(|k| ("ANTHROPIC_AUTH_TOKEN", k))
        .or_else(|| get(vars, "ANTHROPIC_API_KEY").map(|k| ("ANTHROPIC_API_KEY", k)));
    if let Some((key_name, key)) = claude_key {
        let base_url = get(vars, "ANTHROPIC_BASE_URL").map(str::to_string);
        let model = get(vars, "ANTHROPIC_MODEL").map(str::to_string);
        let mut env = serde_json::Map::new();
        env.insert(key_name.to_string(), json!(key));
        if let Some(url) = &base_url {
            env.insert("ANTHROPIC_BASE_URL".into(), json!(url));
        }
        if let Some(m) = &model {
            env.insert("ANTHROPIC_MODEL".into(), json!(m));
        }
        out.push(draft(
            AppType::Claude,
            source,
            &label,
            key,
            base_url,
            model,
            json!({ "env": env }),
        ));
    }

    // Codex: OPENAI_API_KEY (+ OPENAI_BASE_URL, OPENAI_MODEL).
    if let Some(key) = get(vars, "OPENAI_API_KEY") {
        let base_url = get(vars, "OPENAI_BASE_URL")
            .or_else(|| get(vars, "OPENAI_API_BASE"))
            .map(str::to_string);
        let model = get(vars, "OPENAI_MODEL").map(str::to_string);
        let url = base_url
            .clone()
            .unwrap_or_else(|| "https://api.openai.com/v1".to_string());
        let mut config = String::from("model_provider = \"custom\"\n");
        if let Some(m) = &model {
            config.push_str(&format!("model = {}\n", toml_string(m)));
        }
        config.push_str(&format!(
            "\n[model_providers.custom]\nname = \"custom\"\nbase_url = {}\nwire_api = \"responses\"\nrequires_openai_auth = true\n",
            toml_string(&url)
        ));
        out.push(draft(
            AppType::Codex,
            source,
            &label,
            key,
            base_url,
            model,
            json!({ "auth": { "OPENAI_API_KEY": key }, "config": config }),
        ));
    }

    // Gemini: GEMINI_API_KEY or GOOGLE_API_KEY (+ GOOGLE_GEMINI_BASE_URL, GEMINI_MODEL).
    if let Some(key) = get(vars, "GEMINI_API_KEY").or_else(|| get(vars, "GOOGLE_API_KEY")) {
        let base_url = get(vars, "GOOGLE_GEMINI_BASE_URL").map(str::to_string);
        let model = get(vars, "GEMINI_MODEL").map(str::to_string);
        let mut env = serde_json::Map::new();
        env.insert("GEMINI_API_KEY".into(), json!(key));
        if let Some(url) = &base_url {
            env.insert("GOOGLE_GEMINI_BASE_URL".into(), json!(url));
        }
        if let Some(m) = &model {
            env.insert("GEMINI_MODEL".into(), json!(m));
        }
        out.push(draft(
            AppType::Gemini,
            source,
            &label,
            key,
            base_url,
            model,
            json!({ "env": env, "config": {} }),
        ));
    }
    out
}

/// Readable label for a native CLI config path.
fn native_label(source: &str) -> Option<&'static str> {
    let p = source.replace('\\', "/");
    if p.ends_with(".claude/settings.json") {
        Some("Claude Code settings")
    } else if p.ends_with(".codex/auth.json") {
        Some("Codex config")
    } else if p.ends_with(".gemini/.env") {
        Some("Gemini CLI config")
    } else {
        None
    }
}

fn toml_string(s: &str) -> String {
    toml_edit::Value::from(s).to_string()
}

fn draft(
    app: AppType,
    source: &str,
    label: &str,
    key: &str,
    base_url: Option<String>,
    model: Option<String>,
    settings: Value,
) -> Draft {
    let identity = format!(
        "{}|{}|{}",
        app.as_str(),
        base_url.as_deref().map(normalize_url).unwrap_or_default(),
        key_hash(key)
    );
    let id = format!("import-{}-{}", app.as_str(), &key_hash(&identity)[..10]);
    let name = format!("{} ({label})", app_display(&app));
    let mut provider = Provider::with_id(id, name.clone(), settings, None);
    provider.category = Some("custom".to_string());
    provider.created_at = Some(chrono::Utc::now().timestamp_millis());
    Draft {
        candidate: ImportCandidate {
            key: identity,
            app: app.as_str().to_string(),
            source: source.to_string(),
            name,
            base_url,
            api_key_masked: mask(key),
            model,
            duplicate_of: None,
        },
        provider,
    }
}

fn app_display(app: &AppType) -> &'static str {
    match app {
        AppType::Claude => "Claude",
        AppType::Codex => "Codex",
        AppType::Gemini => "Gemini",
        _ => "Provider",
    }
}

/// (normalised base URL, key hash) of an existing provider, when known.
fn identity_of(app: &AppType, provider: &Provider) -> Option<String> {
    let cfg = &provider.settings_config;
    let (key, url) = match app {
        AppType::Claude => (
            cfg.pointer("/env/ANTHROPIC_AUTH_TOKEN")
                .or_else(|| cfg.pointer("/env/ANTHROPIC_API_KEY"))
                .and_then(Value::as_str)?,
            cfg.pointer("/env/ANTHROPIC_BASE_URL")
                .and_then(Value::as_str)
                .map(str::to_string),
        ),
        AppType::Codex => (
            cfg.pointer("/auth/OPENAI_API_KEY")
                .and_then(Value::as_str)?,
            cfg.get("config")
                .and_then(Value::as_str)
                .and_then(crate::codex_config::extract_codex_base_url),
        ),
        AppType::Gemini => (
            cfg.pointer("/env/GEMINI_API_KEY").and_then(Value::as_str)?,
            cfg.pointer("/env/GOOGLE_GEMINI_BASE_URL")
                .and_then(Value::as_str)
                .map(str::to_string),
        ),
        _ => return None,
    };
    // An OpenAI key without base URL targets the default endpoint.
    let url = match (app, url) {
        (AppType::Codex, None) => Some("https://api.openai.com/v1".to_string()),
        (_, u) => u,
    };
    Some(format!(
        "{}|{}|{}",
        app.as_str(),
        url.as_deref().map(normalize_url).unwrap_or_default(),
        key_hash(key)
    ))
}

/// Variables from Claude Code's `settings.json` (`env` block).
fn claude_native_vars(path: &Path) -> Option<HashMap<String, String>> {
    let text = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let env = v.get("env")?.as_object()?;
    Some(
        env.iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
            .collect(),
    )
}

/// Variables from Codex `auth.json` + `config.toml` (base URL of the active
/// `model_provider`, `model`).
fn codex_native_vars(auth_path: &Path, config_path: &Path) -> Option<HashMap<String, String>> {
    let auth: Value = serde_json::from_str(&std::fs::read_to_string(auth_path).ok()?).ok()?;
    let key = auth.get("OPENAI_API_KEY")?.as_str()?.to_string();
    let mut vars = HashMap::new();
    vars.insert("OPENAI_API_KEY".to_string(), key);
    if let Ok(config) = std::fs::read_to_string(config_path) {
        if let Some(url) = crate::codex_config::extract_codex_base_url(&config) {
            vars.insert("OPENAI_BASE_URL".to_string(), url);
        }
        if let Some(model) = config
            .parse::<toml_edit::DocumentMut>()
            .ok()
            .and_then(|d| d.get("model").and_then(|m| m.as_str()).map(str::to_string))
        {
            vars.insert("OPENAI_MODEL".to_string(), model);
        }
    }
    Some(vars)
}

fn env_file_vars(path: &Path) -> Option<HashMap<String, String>> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(
        crate::gemini_config::parse_env_file(&text)
            .into_iter()
            .map(|(k, v)| (k.trim_start_matches("export ").trim().to_string(), v))
            .collect(),
    )
}

/// TS-08: the CLIs' own configs on this machine.
pub fn native_sources() -> Vec<(String, HashMap<String, String>)> {
    native_sources_at(
        &crate::config::get_claude_settings_path(),
        &crate::codex_config::get_codex_auth_path(),
        &crate::codex_config::get_codex_config_path(),
        &crate::gemini_config::get_gemini_env_path(),
    )
}

fn native_sources_at(
    claude_settings: &Path,
    codex_auth: &Path,
    codex_config: &Path,
    gemini_env: &Path,
) -> Vec<(String, HashMap<String, String>)> {
    let mut out = Vec::new();
    if let Some(vars) = claude_native_vars(claude_settings) {
        out.push((claude_settings.display().to_string(), vars));
    }
    if let Some(vars) = codex_native_vars(codex_auth, codex_config) {
        out.push((codex_auth.display().to_string(), vars));
    }
    if let Some(vars) = env_file_vars(gemini_env) {
        out.push((gemini_env.display().to_string(), vars));
    }
    out
}

/// Read variables from the environment and the given `.env` files.
fn collect_sources(
    env: &HashMap<String, String>,
    env_files: &[PathBuf],
) -> Vec<(String, HashMap<String, String>)> {
    let mut sources = vec![("env".to_string(), env.clone())];
    for path in env_files {
        if let Some(vars) = env_file_vars(path) {
            sources.push((path.display().to_string(), vars));
        }
    }
    sources
}

/// Default `.env` locations: `~/.env`.
pub fn default_env_files() -> Vec<PathBuf> {
    vec![crate::config::get_home_dir().join(".env")]
}

#[cfg(test)]
fn build(
    state: &AppState,
    env: &HashMap<String, String>,
    env_files: &[PathBuf],
) -> Result<Vec<Draft>, AppError> {
    build_from(state, collect_sources(env, env_files))
}

fn build_from(
    state: &AppState,
    sources: Vec<(String, HashMap<String, String>)>,
) -> Result<Vec<Draft>, AppError> {
    let mut existing: HashMap<String, String> = HashMap::new();
    for app in [AppType::Claude, AppType::Codex, AppType::Gemini] {
        for (id, p) in state.db.get_all_providers(app.as_str())? {
            if let Some(identity) = identity_of(&app, &p) {
                existing.entry(identity).or_insert(id);
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut drafts = Vec::new();
    for (source, vars) in sources {
        for mut d in drafts_from_vars(&vars, &source) {
            if !seen.insert(d.candidate.key.clone()) {
                continue; // same provider from another source
            }
            d.candidate.duplicate_of = existing.get(&d.candidate.key).cloned();
            drafts.push(d);
        }
    }
    Ok(drafts)
}

#[cfg(test)]
/// Candidates from `env` and `env_files` (no secrets in the result).
pub fn scan_with(
    state: &AppState,
    env: &HashMap<String, String>,
    env_files: &[PathBuf],
) -> Result<Vec<ImportCandidate>, AppError> {
    Ok(build(state, env, env_files)?
        .into_iter()
        .map(|d| d.candidate)
        .collect())
}

#[cfg(test)]
/// Create providers for the selected candidate keys. Duplicates of existing
/// providers are skipped.
pub fn apply_with(
    state: &AppState,
    env: &HashMap<String, String>,
    env_files: &[PathBuf],
    keys: &[String],
) -> Result<ImportApplyResult, AppError> {
    apply_drafts(state, build(state, env, env_files)?, keys)
}

fn apply_drafts(
    state: &AppState,
    drafts: Vec<Draft>,
    keys: &[String],
) -> Result<ImportApplyResult, AppError> {
    let mut result = ImportApplyResult::default();
    for d in drafts {
        if !keys.contains(&d.candidate.key) {
            continue;
        }
        if d.candidate.duplicate_of.is_some() {
            result.skipped.push(d.candidate.key);
            continue;
        }
        let app: AppType = d.candidate.app.parse()?;
        let id = d.provider.id.clone();
        ProviderService::add(state, app, d.provider, false)?;
        result.created.push(id);
    }
    Ok(result)
}

fn process_env() -> HashMap<String, String> {
    std::env::vars().collect()
}

fn all_sources(extra_files: &[PathBuf]) -> Vec<(String, HashMap<String, String>)> {
    let mut files = default_env_files();
    files.extend(extra_files.iter().cloned());
    let mut sources = collect_sources(&process_env(), &files);
    sources.extend(native_sources());
    sources
}

pub fn scan(state: &AppState, extra_files: &[PathBuf]) -> Result<Vec<ImportCandidate>, AppError> {
    Ok(build_from(state, all_sources(extra_files))?
        .into_iter()
        .map(|d| d.candidate)
        .collect())
}

pub fn apply(
    state: &AppState,
    extra_files: &[PathBuf],
    keys: &[String],
) -> Result<ImportApplyResult, AppError> {
    apply_drafts(state, build_from(state, all_sources(extra_files))?, keys)
}

// ---- CLI detection ------------------------------------------------------------

fn find_on_path(name: &str, path_var: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let path_var = path_var?;
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat", ""]
    } else {
        &[""]
    };
    for dir in std::env::split_paths(path_var) {
        for ext in exts {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Which CLIs are installed. Only looks at `PATH` and config directories;
/// runs no processes and needs no network.
pub fn detect_clis(state: &AppState) -> Vec<DetectedCli> {
    let path_var = std::env::var_os("PATH");
    let tools: [(AppType, &str, PathBuf); 7] = [
        (
            AppType::Claude,
            "claude",
            crate::config::get_claude_config_dir(),
        ),
        (
            AppType::Codex,
            "codex",
            crate::codex_config::get_codex_config_dir(),
        ),
        (
            AppType::Gemini,
            "gemini",
            crate::gemini_config::get_gemini_dir(),
        ),
        (
            AppType::GrokBuild,
            "grok",
            crate::grok_config::get_grok_config_dir(),
        ),
        (
            AppType::OpenCode,
            "opencode",
            crate::opencode_config::get_opencode_dir(),
        ),
        (
            AppType::OpenClaw,
            "openclaw",
            crate::openclaw_config::get_openclaw_dir(),
        ),
        (
            AppType::Hermes,
            "hermes",
            crate::hermes_config::get_hermes_dir(),
        ),
    ];
    tools
        .into_iter()
        .map(|(app, bin, dir)| DetectedCli {
            app: app.as_str().to_string(),
            binary_path: find_on_path(bin, path_var.as_deref()).map(|p| p.display().to_string()),
            config_dir_exists: dir.is_dir(),
            provider_count: state
                .db
                .get_all_providers(app.as_str())
                .map(|m| m.len())
                .unwrap_or(0),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use serial_test::serial;
    use std::sync::Arc;

    fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    struct Home {
        dir: tempfile::TempDir,
        old: Option<std::ffi::OsString>,
    }
    impl Home {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let old = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self { dir, old }
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            match self.old.take() {
                Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    #[test]
    fn builds_providers_for_each_family() {
        let d = drafts_from_vars(
            &vars(&[
                ("ANTHROPIC_AUTH_TOKEN", "sk-ant-123456789"),
                ("ANTHROPIC_BASE_URL", "https://relay.example/"),
                ("OPENAI_API_KEY", "sk-openai-abcdefgh"),
                ("GEMINI_API_KEY", "AIza-xyz-1234567"),
                ("UNRELATED", "x"),
            ]),
            "env",
        );
        let apps: Vec<&str> = d.iter().map(|d| d.candidate.app.as_str()).collect();
        assert_eq!(apps, vec!["claude", "codex", "gemini"]);
        let claude = &d[0];
        assert_eq!(
            claude.provider.settings_config["env"]["ANTHROPIC_BASE_URL"],
            "https://relay.example/"
        );
        assert_eq!(claude.candidate.api_key_masked, "sk-a••••6789");
        let codex_cfg = d[1].provider.settings_config["config"].as_str().unwrap();
        assert!(codex_cfg.contains("base_url = \"https://api.openai.com/v1\""));
        // Candidates never carry the key.
        let json =
            serde_json::to_string(&d.iter().map(|d| &d.candidate).collect::<Vec<_>>()).unwrap();
        assert!(!json.contains("sk-ant-123456789"));
    }

    #[test]
    #[serial]
    fn dedupes_against_existing_and_between_sources_then_imports() {
        let home = Home::new();
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        let existing = Provider::with_id(
            "mine".into(),
            "Mine".into(),
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-same", "ANTHROPIC_BASE_URL": "https://relay.example"}}),
            None,
        );
        ProviderService::add(&state, AppType::Claude, existing, false).unwrap();

        let env_file = home.dir.path().join("project.env");
        std::fs::write(
            &env_file,
            "export GEMINI_API_KEY=gem-key-123456\nANTHROPIC_AUTH_TOKEN=sk-same\nANTHROPIC_BASE_URL=https://RELAY.example/\n",
        )
        .unwrap();
        let env = vars(&[("GEMINI_API_KEY", "gem-key-123456")]);
        let files = vec![env_file.clone()];

        let candidates = scan_with(&state, &env, &files).unwrap();
        // Gemini appears once (env + file), Claude is a duplicate of "mine".
        assert_eq!(candidates.len(), 2);
        let claude = candidates.iter().find(|c| c.app == "claude").unwrap();
        assert_eq!(claude.duplicate_of.as_deref(), Some("mine"));
        let gemini = candidates.iter().find(|c| c.app == "gemini").unwrap();
        assert_eq!(gemini.source, "env");
        assert!(gemini.duplicate_of.is_none());

        let keys: Vec<String> = candidates.iter().map(|c| c.key.clone()).collect();
        let result = apply_with(&state, &env, &files, &keys).unwrap();
        assert_eq!(result.created.len(), 1);
        assert_eq!(result.skipped.len(), 1);
        let gem = state.db.get_all_providers("gemini").unwrap();
        assert_eq!(gem.len(), 1);
        assert_eq!(
            gem.values().next().unwrap().settings_config["env"]["GEMINI_API_KEY"],
            "gem-key-123456"
        );

        // Re-scanning now marks the imported provider as a duplicate.
        let again = scan_with(&state, &env, &files).unwrap();
        assert!(again.iter().all(|c| c.duplicate_of.is_some()));
    }

    #[test]
    #[serial]
    fn native_cli_configs_become_candidates_with_dedup() {
        let home = Home::new();
        crate::secrets::install_memory_for_tests();
        let root = home.dir.path();
        std::fs::create_dir_all(root.join(".claude")).unwrap();
        std::fs::create_dir_all(root.join(".codex")).unwrap();
        std::fs::create_dir_all(root.join(".gemini")).unwrap();
        let claude = root.join(".claude/settings.json");
        std::fs::write(
            &claude,
            r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"sk-native-claude-1","ANTHROPIC_BASE_URL":"https://relay.native"}}"#,
        )
        .unwrap();
        let auth = root.join(".codex/auth.json");
        std::fs::write(&auth, r#"{"OPENAI_API_KEY":"sk-native-codex-1"}"#).unwrap();
        let config = root.join(".codex/config.toml");
        std::fs::write(
            &config,
            "model_provider = \"relay\"\nmodel = \"gpt-5\"\n\n[model_providers.relay]\nname = \"relay\"\nbase_url = \"https://codex.relay/v1\"\n",
        )
        .unwrap();
        let gemini = root.join(".gemini/.env");
        std::fs::write(&gemini, "GEMINI_API_KEY=gem-native-123456\n").unwrap();

        let sources = native_sources_at(&claude, &auth, &config, &gemini);
        assert_eq!(sources.len(), 3);
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        // The same Claude key also arrives through the environment: one candidate.
        let mut all = vec![(
            "env".to_string(),
            vars(&[
                ("ANTHROPIC_AUTH_TOKEN", "sk-native-claude-1"),
                ("ANTHROPIC_BASE_URL", "https://relay.native/"),
            ]),
        )];
        all.extend(sources.clone());
        let drafts = build_from(&state, all).unwrap();
        assert_eq!(drafts.len(), 3);
        let codex = drafts.iter().find(|d| d.candidate.app == "codex").unwrap();
        assert_eq!(
            codex.candidate.base_url.as_deref(),
            Some("https://codex.relay/v1")
        );
        assert_eq!(codex.candidate.model.as_deref(), Some("gpt-5"));
        assert_eq!(codex.candidate.name, "Codex (Codex config)");
        let preview =
            serde_json::to_string(&drafts.iter().map(|d| &d.candidate).collect::<Vec<_>>())
                .unwrap();
        assert!(!preview.contains("sk-native"), "preview has no secrets");

        // Apply: secrets go to the keychain, then everything is a duplicate.
        let keys: Vec<String> = drafts.iter().map(|d| d.candidate.key.clone()).collect();
        let res = apply_drafts(&state, drafts, &keys).unwrap();
        assert_eq!(res.created.len(), 3);
        let raw: String = {
            let conn = state.db.conn.lock().unwrap();
            conn.query_row(
                "SELECT settings_config FROM providers WHERE app_type = 'claude'",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert!(!raw.contains("sk-native-claude-1"));
        assert!(raw.contains(crate::secrets::REF_PREFIX));
        let again = build_from(&state, sources).unwrap();
        assert!(again.iter().all(|d| d.candidate.duplicate_of.is_some()));
    }

    #[test]
    #[serial]
    fn detects_clis_offline() {
        let home = Home::new();
        std::fs::create_dir_all(home.dir.path().join(".codex")).unwrap();
        let bin = home.dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = if cfg!(windows) {
            "claude.exe"
        } else {
            "claude"
        };
        std::fs::write(bin.join(exe), b"").unwrap();
        assert!(find_on_path("claude", Some(bin.as_os_str())).is_some());
        assert!(find_on_path("codex", Some(bin.as_os_str())).is_none());

        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        let detected = detect_clis(&state);
        assert_eq!(detected.len(), 7);
        let codex = detected.iter().find(|d| d.app == "codex").unwrap();
        assert!(codex.config_dir_exists);
    }
}
