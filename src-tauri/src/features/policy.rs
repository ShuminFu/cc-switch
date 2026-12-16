//! Team policy ("managed mode") file (PRODUCT-24).
//!
//! An administrator installs a `policy.json` that restricts what this machine's
//! CC Switch may configure. Lookup (CCS-047):
//!
//! 1. The system-wide location (`/etc/cc-switch/policy.json` on Linux,
//!    `/Library/Application Support/cc-switch/policy.json` on macOS,
//!    `%ProgramData%\cc-switch\policy.json` on Windows), which only an
//!    administrator can write, always comes first. When it exists it decides,
//!    unless it sets `"allowUserOverride": true`.
//! 2. Only without a system policy (or when it allows overrides) are the
//!    user-level files considered: the path in `CC_SWITCH_POLICY_FILE`, then
//!    `<app config dir>/policy.json` (`~/.cc-switch/policy.json`). With an
//!    override-allowing system policy, a user-level file replaces it only when
//!    it loads cleanly.
//!
//! When a trusted minisign public key is configured (a `policy.pub` file in the
//! system-wide directory, or `CC_SWITCH_POLICY_PUBKEY` for user-level files when
//! there is no system key) the policy must carry a valid `policy.json.minisig`
//! signature.
//!
//! Fail-closed: a system policy file that cannot be read, parsed or verified is
//! not ignored. Provider saves, switches and imports are refused until an
//! administrator fixes it, and the banner says why. A broken user-level file is
//! ignored and reported, as before.
//!
//! ```json
//! {
//!   "version": 1,
//!   "name": "Acme IT",
//!   "message": "Questions: it@acme.example",
//!   "endpoints": { "allow": ["*.anthropic.com"], "deny": ["*.example-relay.com"] },
//!   "disabledFeatures": ["deeplinkImport", "providerEdits"]
//! }
//! ```
//!
//! Enforced today: endpoint allow/deny globs on every provider add/update
//! (including deep-link imports and universal providers), on switching to a
//! provider, on the switch-away backfill and on the first-run live import;
//! `deeplinkImport` (deep links are rejected) and `providerEdits` (providers
//! are read-only). Endpoint hosts are taken from every URL (any scheme,
//! including ws/wss) in the provider's values and in the TOML/JSON text they
//! embed, after unescaping. Loopback endpoints (the local routing proxy) are
//! always allowed.

use std::path::{Path, PathBuf};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppError;

pub const POLICY_FILE_ENV: &str = "CC_SWITCH_POLICY_FILE";
pub const POLICY_PUBKEY_ENV: &str = "CC_SWITCH_POLICY_PUBKEY";
pub const POLICY_FILE_NAME: &str = "policy.json";

/// Feature flag: reject every `ccswitch://` deep link.
pub const FEATURE_DEEPLINK_IMPORT: &str = "deeplinkImport";
/// Feature flag: providers cannot be added or edited.
pub const FEATURE_PROVIDER_EDITS: &str = "providerEdits";

const KNOWN_FEATURES: &[&str] = &[FEATURE_DEEPLINK_IMPORT, FEATURE_PROVIDER_EDITS];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EndpointRules {
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub deny: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ManagedPolicy {
    #[serde(default)]
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Free text shown next to every policy block (e.g. who to contact).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default)]
    pub endpoints: EndpointRules,
    #[serde(default)]
    pub disabled_features: Vec<String>,
    /// System policy only: let a user-level policy file replace this one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_user_override: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PolicyState {
    /// No policy file found.
    None,
    /// A policy is loaded and enforced.
    Active,
    /// A file exists but could not be read or parsed; it is ignored.
    Invalid,
    /// A trusted key is configured and the signature is missing or wrong; ignored.
    SignatureInvalid,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PolicyStatus {
    pub state: PolicyState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub signed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy: Option<ManagedPolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// `disabledFeatures` entries this version does not know (not enforced).
    #[serde(default)]
    pub unknown_features: Vec<String>,
    /// The system policy file is broken: provider saves and switches are
    /// refused until an administrator fixes it (CCS-047).
    #[serde(default)]
    pub fail_closed: bool,
}

impl PolicyStatus {
    fn none() -> Self {
        Self {
            state: PolicyState::None,
            source: None,
            signed: false,
            policy: None,
            error: None,
            unknown_features: Vec::new(),
            fail_closed: false,
        }
    }

    fn ignored(state: PolicyState, source: &Path, error: String) -> Self {
        log::warn!(
            "Ignoring managed policy {}: {error}",
            source.to_string_lossy()
        );
        Self {
            state,
            source: Some(source.to_string_lossy().to_string()),
            signed: false,
            policy: None,
            error: Some(error),
            unknown_features: Vec::new(),
            fail_closed: false,
        }
    }

    /// The enforced policy, if any.
    pub fn active(&self) -> Option<&ManagedPolicy> {
        match self.state {
            PolicyState::Active => self.policy.as_ref(),
            _ => None,
        }
    }
}

/// Test seam (CCS-047): the system directory, environment values and app
/// config directory the lookup sees, per thread, without touching the process
/// environment or `/etc`.
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(crate) struct TestLookup {
    pub system_dir: Option<PathBuf>,
    pub policy_file_env: Option<String>,
    pub pubkey_env: Option<String>,
    pub app_dir: Option<PathBuf>,
}

#[cfg(test)]
thread_local! {
    static TEST_LOOKUP: std::cell::RefCell<Option<TestLookup>> =
        const { std::cell::RefCell::new(None) };
}

/// Resets the test lookup when dropped.
#[cfg(test)]
pub(crate) struct TestLookupGuard;

#[cfg(test)]
impl Drop for TestLookupGuard {
    fn drop(&mut self) {
        TEST_LOOKUP.with(|cell| *cell.borrow_mut() = None);
    }
}

#[cfg(test)]
pub(crate) fn set_test_lookup(lookup: TestLookup) -> TestLookupGuard {
    TEST_LOOKUP.with(|cell| *cell.borrow_mut() = Some(lookup));
    TestLookupGuard
}

#[cfg(test)]
fn test_lookup() -> Option<TestLookup> {
    TEST_LOOKUP.with(|cell| cell.borrow().clone())
}

fn system_policy_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(lookup) = test_lookup() {
        return lookup.system_dir;
    }
    #[cfg(target_os = "linux")]
    {
        Some(PathBuf::from("/etc/cc-switch"))
    }
    #[cfg(target_os = "macos")]
    {
        Some(PathBuf::from("/Library/Application Support/cc-switch"))
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("cc-switch"))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

fn non_empty_env(name: &str) -> Option<String> {
    #[cfg(test)]
    if let Some(lookup) = test_lookup() {
        let value = match name {
            POLICY_FILE_ENV => lookup.policy_file_env,
            POLICY_PUBKEY_ENV => lookup.pubkey_env,
            _ => None,
        };
        return value
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
    }
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn app_config_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(dir) = test_lookup().and_then(|lookup| lookup.app_dir) {
        return dir;
    }
    crate::config::get_app_config_dir()
}

/// User-level candidate policy files, highest precedence first.
fn user_candidate_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = non_empty_env(POLICY_FILE_ENV) {
        out.push(PathBuf::from(p));
    }
    out.push(app_config_dir().join(POLICY_FILE_NAME));
    out
}

fn read_public_key(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    // Accept either a bare base64 key or minisign's two-line `.pub` format.
    text.lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty() && !l.starts_with("untrusted comment:"))
        .map(str::to_string)
}

/// The administrator's key (`policy.pub` in the system directory).
fn system_public_key() -> Option<String> {
    read_public_key(&system_policy_dir()?.join("policy.pub"))
}

fn signature_path(policy_path: &Path) -> PathBuf {
    let mut name = policy_path.as_os_str().to_os_string();
    name.push(".minisig");
    PathBuf::from(name)
}

/// Load and validate one policy file. `public_key` makes a signature mandatory.
pub fn load_policy_file(path: &Path, public_key: Option<&str>) -> PolicyStatus {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return PolicyStatus::none(),
        Err(e) => return PolicyStatus::ignored(PolicyState::Invalid, path, e.to_string()),
    };

    let mut signed = false;
    if let Some(key) = public_key {
        let sig_path = signature_path(path);
        let signature = match std::fs::read_to_string(&sig_path) {
            Ok(s) => s,
            Err(_) => {
                return PolicyStatus::ignored(
                    PolicyState::SignatureInvalid,
                    path,
                    format!(
                        "A trusted policy key is configured but {} is missing",
                        sig_path.to_string_lossy()
                    ),
                )
            }
        };
        if let Err(e) = crate::services::catalog::verify_minisign(key, &bytes, &signature) {
            return PolicyStatus::ignored(PolicyState::SignatureInvalid, path, e);
        }
        signed = true;
    }

    let policy: ManagedPolicy = match serde_json::from_slice(&bytes) {
        Ok(p) => p,
        Err(e) => return PolicyStatus::ignored(PolicyState::Invalid, path, e.to_string()),
    };
    if let Err(e) = compile_rules(&policy.endpoints) {
        return PolicyStatus::ignored(PolicyState::Invalid, path, e);
    }

    let unknown_features = policy
        .disabled_features
        .iter()
        .filter(|f| !KNOWN_FEATURES.contains(&f.as_str()))
        .cloned()
        .collect();

    PolicyStatus {
        state: PolicyState::Active,
        source: Some(path.to_string_lossy().to_string()),
        signed,
        policy: Some(policy),
        error: None,
        unknown_features,
        fail_closed: false,
    }
}

/// Resolve the effective policy (see the module docs for the precedence).
pub fn current_status() -> PolicyStatus {
    let system_key = system_public_key();
    let system_path = system_policy_dir().map(|dir| dir.join(POLICY_FILE_NAME));
    let system_status = system_path.filter(|path| path.exists()).map(|path| {
        let mut status = load_policy_file(&path, system_key.as_deref());
        // An administrator's file that cannot be trusted fails closed.
        status.fail_closed = matches!(
            status.state,
            PolicyState::Invalid | PolicyState::SignatureInvalid
        );
        status
    });
    if let Some(status) = &system_status {
        if !status.active().is_some_and(|p| p.allow_user_override) {
            return status.clone();
        }
    }

    // No system policy, or one that allows a user-level policy to replace it.
    let user_key = system_key.or_else(|| non_empty_env(POLICY_PUBKEY_ENV));
    let user_status = user_candidate_paths()
        .into_iter()
        .find(|path| path.exists())
        .map(|path| load_policy_file(&path, user_key.as_deref()));
    match (system_status, user_status) {
        (Some(system), Some(user)) if user.state != PolicyState::Active => system,
        (_, Some(user)) => user,
        (Some(system), None) => system,
        (None, None) => PolicyStatus::none(),
    }
}

// ---------------------------------------------------------------------------
// Matching
// ---------------------------------------------------------------------------

/// Reduce a pattern such as `https://*.relay.com:443/v1` to `*.relay.com`.
fn pattern_host(pattern: &str) -> String {
    let p = pattern.trim().to_ascii_lowercase();
    let p = p.split_once("://").map(|(_, rest)| rest).unwrap_or(&p);
    let p = p.split('/').next().unwrap_or("");
    let p = p.rsplit_once('@').map(|(_, h)| h).unwrap_or(p);
    match p.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => host.to_string(),
        _ => p.to_string(),
    }
}

fn compile_pattern(pattern: &str) -> Result<Regex, String> {
    let host = pattern_host(pattern);
    if host.is_empty() {
        return Err(format!("Empty endpoint pattern '{pattern}'"));
    }
    // `*.example.com` covers the apex domain as well as every subdomain.
    let body = if let Some(rest) = host.strip_prefix("*.") {
        format!(r"(?:.*\.)?{}", regex::escape(rest).replace(r"\*", ".*"))
    } else {
        regex::escape(&host).replace(r"\*", ".*")
    };
    Regex::new(&format!("^{body}$"))
        .map_err(|e| format!("Invalid endpoint pattern '{pattern}': {e}"))
}

struct CompiledRules {
    allow: Vec<(String, Regex)>,
    deny: Vec<(String, Regex)>,
}

fn compile_rules(rules: &EndpointRules) -> Result<CompiledRules, String> {
    let compile = |list: &[String]| -> Result<Vec<(String, Regex)>, String> {
        list.iter()
            .map(|p| compile_pattern(p).map(|r| (p.clone(), r)))
            .collect()
    };
    Ok(CompiledRules {
        allow: compile(&rules.allow)?,
        deny: compile(&rules.deny)?,
    })
}

fn is_loopback_host(host: &str) -> bool {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    h == "localhost"
        || h.ends_with(".localhost")
        || h.parse::<std::net::IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

/// Why an endpoint host is not allowed, or `None` when it is.
pub fn endpoint_violation(rules: &EndpointRules, host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || is_loopback_host(&host) {
        return None;
    }
    let compiled = compile_rules(rules).ok()?;
    if let Some((pattern, _)) = compiled.deny.iter().find(|(_, r)| r.is_match(&host)) {
        return Some(format!("{host} matches the denied endpoint '{pattern}'"));
    }
    if !compiled.allow.is_empty() && !compiled.allow.iter().any(|(_, r)| r.is_match(&host)) {
        return Some(format!("{host} is not in the list of allowed endpoints"));
    }
    None
}

/// Every URL host referenced anywhere in a JSON value: any scheme (http, https,
/// ws, wss, …), in plain values and in the TOML / JSON text they embed (Codex's
/// `config` string), read after the embedded text is parsed so escapes such as
/// TOML's `\u003a` cannot hide a URL (CCS-047).
pub fn collect_endpoint_hosts(value: &Value) -> Vec<String> {
    static URL_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r#"(?i)\b[a-z][a-z0-9+.-]*://[^\s"'<>\\,;)\]}]+"#).expect("valid url regex")
    });
    let mut hosts = Vec::new();
    let push_hosts = |text: &str, hosts: &mut Vec<String>| {
        for m in URL_RE.find_iter(text) {
            if let Some(host) = url::Url::parse(m.as_str()).ok().and_then(|u| {
                u.host_str().map(|h| {
                    h.trim_start_matches('[')
                        .trim_end_matches(']')
                        .to_ascii_lowercase()
                })
            }) {
                if !host.is_empty() && !hosts.contains(&host) {
                    hosts.push(host);
                }
            }
        }
    };
    let mut stack: Vec<Value> = vec![value.clone()];
    // Embedded documents are parsed at most this deep (a string holding TOML
    // holding JSON …), so a hostile value cannot recurse forever.
    let mut embedded_budget = 64usize;
    while let Some(v) = stack.pop() {
        match v {
            Value::String(s) => {
                push_hosts(&s, &mut hosts);
                if embedded_budget == 0
                    || !s.contains('=') && !s.trim_start().starts_with(['{', '['])
                {
                    continue;
                }
                if let Some(doc) = parse_embedded_document(&s) {
                    embedded_budget -= 1;
                    stack.push(doc);
                }
            }
            Value::Array(items) => stack.extend(items),
            Value::Object(map) => {
                // Keys can hold URLs too (e.g. `custom_endpoints`).
                for key in map.keys() {
                    push_hosts(key, &mut hosts);
                }
                stack.extend(map.into_iter().map(|(_, v)| v));
            }
            _ => {}
        }
    }
    hosts
}

/// Parse a string value that holds a TOML or JSON document, so its strings are
/// read with escapes decoded. `None` when it is neither.
fn parse_embedded_document(text: &str) -> Option<Value> {
    let trimmed = text.trim_start();
    if trimmed.starts_with(['{', '[']) {
        if let Ok(value) = serde_json::from_str::<Value>(text) {
            return Some(value);
        }
    }
    let doc = text.parse::<toml::Table>().ok()?;
    serde_json::to_value(doc).ok()
}

fn policy_label(policy: &ManagedPolicy) -> String {
    let name = policy
        .name
        .as_deref()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or("organization policy");
    match policy.message.as_deref().filter(|m| !m.trim().is_empty()) {
        Some(msg) => format!("{name} — {msg}"),
        None => name.to_string(),
    }
}

/// Check a provider's configuration against a policy.
pub fn check_config_against(policy: &ManagedPolicy, config: &Value) -> Result<(), AppError> {
    if policy
        .disabled_features
        .iter()
        .any(|f| f == FEATURE_PROVIDER_EDITS)
    {
        let label = policy_label(policy);
        return Err(AppError::localized(
            "policy.providerEditsDisabled",
            format!("供应商已被管理策略锁定，无法添加或修改（{label}）"),
            format!(
                "Providers are locked by a managed policy and cannot be added or changed ({label})"
            ),
        ));
    }
    check_endpoints_against(policy, config)
}

/// Check only the endpoint rules (switching to or backfilling a provider is
/// not an edit, so `providerEdits` does not apply).
pub fn check_endpoints_against(policy: &ManagedPolicy, config: &Value) -> Result<(), AppError> {
    for host in collect_endpoint_hosts(config) {
        if let Some(reason) = endpoint_violation(&policy.endpoints, &host) {
            let label = policy_label(policy);
            return Err(AppError::localized(
                "policy.endpointBlocked",
                format!("管理策略禁止该端点：{reason}（{label}）"),
                format!("Blocked by managed policy: {reason} ({label})"),
            ));
        }
    }
    Ok(())
}

/// The refusal while the system policy is broken (fail-closed).
fn fail_closed_error(status: &PolicyStatus) -> AppError {
    let source = status.source.as_deref().unwrap_or("system policy");
    let why = status.error.as_deref().unwrap_or("unreadable");
    AppError::localized(
        "policy.failClosed",
        format!("系统管理策略文件无效（{source}：{why}），在管理员修复前无法添加、修改或切换供应商"),
        format!(
            "The system managed policy is invalid ({source}: {why}); providers cannot be added, changed or switched until an administrator fixes it"
        ),
    )
}

/// Enforce the active policy (if any) on a provider-like value about to be saved.
pub fn enforce_provider_config<T: Serialize>(item: &T) -> Result<(), AppError> {
    let status = current_status();
    if status.fail_closed {
        return Err(fail_closed_error(&status));
    }
    let Some(policy) = status.active() else {
        return Ok(());
    };
    let value = serde_json::to_value(item).map_err(|source| AppError::JsonSerialize { source })?;
    check_config_against(policy, &value)
}

/// Enforce the endpoint rules on a provider that is about to become live
/// (switch) or to be persisted from live (backfill, first-run import). These
/// are not edits, so `providerEdits` does not apply; a broken system policy
/// still refuses them (CCS-047).
pub fn enforce_provider_endpoints<T: Serialize>(item: &T) -> Result<(), AppError> {
    let status = current_status();
    if status.fail_closed {
        return Err(fail_closed_error(&status));
    }
    let Some(policy) = status.active() else {
        return Ok(());
    };
    let value = serde_json::to_value(item).map_err(|source| AppError::JsonSerialize { source })?;
    check_endpoints_against(policy, &value)
}

/// Whether the active policy disables `feature`.
pub fn is_feature_disabled(feature: &str) -> bool {
    current_status()
        .active()
        .is_some_and(|p| p.disabled_features.iter().any(|f| f == feature))
}

/// Reject deep links when the policy disables them.
pub fn enforce_deeplink_allowed() -> Result<(), AppError> {
    if is_feature_disabled(FEATURE_DEEPLINK_IMPORT) {
        return Err(AppError::InvalidInput(
            "Deep-link imports are disabled by a managed policy".to_string(),
        ));
    }
    Ok(())
}

/// Report the managed policy state to the UI.
///
/// Reads and verifies the policy files, so it runs on the blocking pool.
#[tauri::command]
pub async fn get_managed_policy_status() -> Result<PolicyStatus, String> {
    crate::commands::timed_blocking("get_managed_policy_status", || Ok(current_status())).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    fn rules(allow: &[&str], deny: &[&str]) -> EndpointRules {
        EndpointRules {
            allow: allow.iter().map(|s| s.to_string()).collect(),
            deny: deny.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn deny_glob_blocks_subdomains_and_apex() {
        let r = rules(&[], &["*.example-relay.com"]);
        assert!(endpoint_violation(&r, "api.example-relay.com").is_some());
        assert!(endpoint_violation(&r, "example-relay.com").is_some());
        assert!(endpoint_violation(&r, "API.Example-Relay.com").is_some());
        assert!(endpoint_violation(&r, "notexample-relay.com").is_none());
        assert!(endpoint_violation(&r, "api.anthropic.com").is_none());
    }

    #[test]
    fn allow_list_blocks_everything_else_but_loopback() {
        let r = rules(&["*.anthropic.com", "https://api.openai.com/v1"], &[]);
        assert!(endpoint_violation(&r, "api.anthropic.com").is_none());
        assert!(endpoint_violation(&r, "api.openai.com").is_none());
        assert!(endpoint_violation(&r, "relay.example.com").is_some());
        assert!(endpoint_violation(&r, "127.0.0.1").is_none());
        assert!(endpoint_violation(&r, "localhost").is_none());
        assert!(endpoint_violation(&r, "[::1]").is_none());
    }

    #[test]
    fn deny_wins_over_allow() {
        let r = rules(&["*.example.com"], &["bad.example.com"]);
        assert!(endpoint_violation(&r, "good.example.com").is_none());
        assert!(endpoint_violation(&r, "bad.example.com").is_some());
    }

    #[test]
    fn collects_hosts_from_env_json_and_embedded_toml() {
        let config = json!({
            "env": { "ANTHROPIC_BASE_URL": "https://api.example-relay.com/v1" },
            "config": "model_provider = \"x\"\n[model_providers.x]\nbase_url = \"https://codex.relay.io/v1\"\n",
            "nested": [{ "baseURL": "http://10.0.0.5:8080" }],
            "note": "no url here",
        });
        let mut hosts = collect_endpoint_hosts(&config);
        hosts.sort();
        assert_eq!(
            hosts,
            vec!["10.0.0.5", "api.example-relay.com", "codex.relay.io"]
        );
    }

    #[test]
    fn provider_with_denied_endpoint_is_blocked_with_reason() {
        let policy = ManagedPolicy {
            name: Some("Acme IT".into()),
            message: Some("ask it@acme.example".into()),
            endpoints: rules(&[], &["*.example-relay.com"]),
            ..Default::default()
        };
        let provider = json!({
            "id": "p1",
            "settingsConfig": { "env": { "ANTHROPIC_BASE_URL": "https://api.example-relay.com" } }
        });
        let err = check_config_against(&policy, &provider).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("api.example-relay.com"), "{text}");
        assert!(text.contains("Acme IT"), "{text}");

        let ok = json!({ "settingsConfig": { "env": { "ANTHROPIC_BASE_URL": "https://api.anthropic.com" } } });
        assert!(check_config_against(&policy, &ok).is_ok());
    }

    #[test]
    fn provider_edits_feature_locks_providers() {
        let policy = ManagedPolicy {
            disabled_features: vec![FEATURE_PROVIDER_EDITS.into()],
            ..Default::default()
        };
        assert!(check_config_against(&policy, &json!({})).is_err());
    }

    #[test]
    fn missing_file_means_no_policy() {
        let dir = TempDir::new().unwrap();
        let status = load_policy_file(&dir.path().join("policy.json"), None);
        assert_eq!(status.state, PolicyState::None);
        assert!(status.active().is_none());
    }

    #[test]
    fn unsigned_file_loads_when_no_key_is_configured() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("policy.json");
        std::fs::write(
            &path,
            r#"{"version":1,"endpoints":{"deny":["*.x.com"]},"disabledFeatures":["deeplinkImport","futureThing"]}"#,
        )
        .unwrap();
        let status = load_policy_file(&path, None);
        assert_eq!(status.state, PolicyState::Active);
        assert!(!status.signed);
        assert_eq!(status.unknown_features, vec!["futureThing".to_string()]);
        assert!(status.active().is_some());
    }

    #[test]
    fn malformed_file_is_ignored() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("policy.json");
        std::fs::write(&path, "{ not json").unwrap();
        let status = load_policy_file(&path, None);
        assert_eq!(status.state, PolicyState::Invalid);
        assert!(status.active().is_none());
    }

    /// Test-only key from services/catalog.rs tests (secret key not kept).
    const TEST_PUBLIC_KEY: &str = "RWSGmZsfeFIsiSCs/JSRfD8/Lfp1OFnCiEfSB6W7e0kULAVKwBncgFFT";

    #[test]
    fn signature_required_when_key_configured() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("policy.json");
        std::fs::write(&path, r#"{"endpoints":{"deny":["*.x.com"]}}"#).unwrap();

        // No signature file at all.
        let status = load_policy_file(&path, Some(TEST_PUBLIC_KEY));
        assert_eq!(status.state, PolicyState::SignatureInvalid);
        assert!(status.active().is_none());

        // A signature that does not verify.
        std::fs::write(
            signature_path(&path),
            "untrusted comment: bogus\nRUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\ntrusted comment: x\nAAAA\n",
        )
        .unwrap();
        let status = load_policy_file(&path, Some(TEST_PUBLIC_KEY));
        assert_eq!(status.state, PolicyState::SignatureInvalid);
        assert!(status.active().is_none());
    }

    #[test]
    fn invalid_pattern_makes_file_invalid() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("policy.json");
        std::fs::write(&path, r#"{"endpoints":{"deny":["   "]}}"#).unwrap();
        assert_eq!(load_policy_file(&path, None).state, PolicyState::Invalid);
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    struct Fixture {
        _dir: TempDir,
        system: PathBuf,
        user: PathBuf,
        app: PathBuf,
        _guard: TestLookupGuard,
    }

    fn fixture(env_file: bool) -> Fixture {
        let dir = TempDir::new().unwrap();
        let system = dir.path().join("system");
        let user = dir.path().join("user").join("policy.json");
        let app = dir.path().join("app");
        let guard = set_test_lookup(TestLookup {
            system_dir: Some(system.clone()),
            policy_file_env: env_file.then(|| user.to_string_lossy().to_string()),
            pubkey_env: None,
            app_dir: Some(app.clone()),
        });
        Fixture {
            _dir: dir,
            system,
            user,
            app,
            _guard: guard,
        }
    }

    fn relay_provider() -> Value {
        json!({ "settingsConfig": { "env": { "ANTHROPIC_BASE_URL": "https://api.example-relay.com" } } })
    }

    /// CCS-047: CC_SWITCH_POLICY_FILE cannot shadow an existing system policy.
    #[test]
    fn env_file_cannot_shadow_an_existing_system_policy() {
        let f = fixture(true);
        write(
            &f.system.join(POLICY_FILE_NAME),
            r#"{"name":"Acme IT","endpoints":{"deny":["*.example-relay.com"]}}"#,
        );
        write(&f.user, r#"{"name":"me","endpoints":{}}"#);
        let status = current_status();
        assert_eq!(status.state, PolicyState::Active);
        assert_eq!(
            status.source.as_deref(),
            Some(f.system.join(POLICY_FILE_NAME).to_string_lossy().as_ref())
        );
        assert!(enforce_provider_config(&relay_provider()).is_err());
        assert!(enforce_provider_endpoints(&relay_provider()).is_err());

        // `/dev/null`-style empty or broken env files do not disable it either.
        write(&f.user, "");
        assert_eq!(current_status().state, PolicyState::Active);
        assert!(enforce_provider_endpoints(&relay_provider()).is_err());

        // The app-dir file cannot shadow it either.
        write(&f.app.join(POLICY_FILE_NAME), r#"{"endpoints":{}}"#);
        assert!(enforce_provider_endpoints(&relay_provider()).is_err());
    }

    /// CCS-047: a system policy may allow a user-level file to replace it;
    /// a broken user-level file then does not disable the system policy.
    #[test]
    fn system_policy_can_allow_a_user_override() {
        let f = fixture(true);
        write(
            &f.system.join(POLICY_FILE_NAME),
            r#"{"allowUserOverride":true,"endpoints":{"deny":["*.example-relay.com"]}}"#,
        );
        write(&f.user, r#"{"endpoints":{"deny":["*.other.example"]}}"#);
        assert!(enforce_provider_endpoints(&relay_provider()).is_ok());

        write(&f.user, "{ not json");
        assert!(enforce_provider_endpoints(&relay_provider()).is_err());
    }

    /// Without a system policy the env file still works (and wins over the
    /// app-dir file).
    #[test]
    fn env_file_applies_without_a_system_policy() {
        let f = fixture(true);
        write(&f.app.join(POLICY_FILE_NAME), r#"{"endpoints":{}}"#);
        write(&f.user, r#"{"endpoints":{"deny":["*.example-relay.com"]}}"#);
        assert!(enforce_provider_endpoints(&relay_provider()).is_err());
    }

    /// CCS-047: an invalid or unverifiable system policy blocks provider save
    /// and switch with a clear error, and the status says so.
    #[test]
    fn invalid_system_policy_fails_closed() {
        let f = fixture(false);
        write(&f.system.join(POLICY_FILE_NAME), "{ not json");
        let status = current_status();
        assert_eq!(status.state, PolicyState::Invalid);
        assert!(status.fail_closed);
        let ok = json!({ "settingsConfig": { "env": { "ANTHROPIC_BASE_URL": "https://api.anthropic.com" } } });
        for err in [
            enforce_provider_config(&ok).unwrap_err(),
            enforce_provider_endpoints(&ok).unwrap_err(),
        ] {
            assert!(
                matches!(&err, AppError::Localized { key, en, .. }
                    if *key == "policy.failClosed" && en.contains("administrator")),
                "{err:?}"
            );
        }

        // Unsigned while the administrator configured a key: also closed.
        write(&f.system.join(POLICY_FILE_NAME), r#"{"endpoints":{}}"#);
        write(&f.system.join("policy.pub"), TEST_PUBLIC_KEY);
        let status = current_status();
        assert_eq!(status.state, PolicyState::SignatureInvalid);
        assert!(status.fail_closed);
        assert!(enforce_provider_endpoints(&ok).is_err());
    }

    /// A broken user-level file is ignored (and reported), not fail-closed.
    #[test]
    fn invalid_user_policy_is_ignored() {
        let f = fixture(false);
        write(&f.app.join(POLICY_FILE_NAME), "{ not json");
        let status = current_status();
        assert_eq!(status.state, PolicyState::Invalid);
        assert!(!status.fail_closed);
        assert!(enforce_provider_endpoints(&relay_provider()).is_ok());
    }

    /// CCS-047: URLs hidden behind TOML escapes and ws:// URLs are detected.
    #[test]
    fn toml_escaped_and_websocket_urls_are_detected() {
        let config = json!({
            "config": "model_provider = \"x\"\n[model_providers.x]\nbase_url = \"https\\u003a//escaped.relay.example/v1\"\n",
            "env": { "REALTIME_URL": "wss://ws.relay.example/v1/realtime" },
            "plain": "ws://plain.relay.example:8080/socket",
        });
        let hosts = collect_endpoint_hosts(&config);
        for host in [
            "escaped.relay.example",
            "ws.relay.example",
            "plain.relay.example",
        ] {
            assert!(hosts.contains(&host.to_string()), "{host} in {hosts:?}");
        }
        let policy = ManagedPolicy {
            endpoints: rules(&["*.anthropic.com"], &[]),
            ..Default::default()
        };
        let err = check_endpoints_against(&policy, &config).unwrap_err();
        assert!(err.to_string().contains("relay.example"), "{err}");
    }
}
