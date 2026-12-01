//! Signed team bundles of providers, MCP servers and prompts (CCS-723).
//!
//! A team bundle is a selection of entities, serialized as JSON (`payload`)
//! and signed with the device's minisign key. The signed file carries the
//! signer's public key; importing verifies the signature over the exact
//! payload bytes (a tampered bundle is rejected), shows whether the signer
//! is this device or a trusted key, and goes through the same review as a
//! deep-link import (CCS-407): every MCP command, argument and environment
//! variable, plus consent for unusual environment variables.
//!
//! Secrets (provider API keys, MCP env / header values) are left out unless
//! the exporter opts in. The signing key is generated on demand; its secret
//! half lives in the OS keychain (file fallback, 0600), its public half in
//! `settings.json`. Imported MCP servers are not started by health checks
//! until approved (CCS-720).

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::app_config::{AppType, McpServer};
use crate::auth::SecureTokenStore;
use crate::error::AppError;
use crate::prompt::Prompt;
use crate::provider::Provider;
use crate::store::AppState;

pub const SIGNED_FORMAT: &str = "cc-switch-signed-team-bundle";
pub const PAYLOAD_FORMAT: &str = "cc-switch-team-bundle";
pub const VERSION: u32 = 1;
/// Largest bundle file accepted.
pub const MAX_BUNDLE_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct BundleProvider {
    pub app: String,
    pub provider: Provider,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct BundlePrompt {
    pub app: String,
    pub prompt: Prompt,
}

/// The signed content.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TeamBundle {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub created_at: String,
    pub secrets_included: bool,
    #[serde(default)]
    pub providers: Vec<BundleProvider>,
    #[serde(default)]
    pub mcp_servers: Vec<McpServer>,
    #[serde(default)]
    pub prompts: Vec<BundlePrompt>,
}

/// The file written to disk.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignedTeamBundle {
    pub format: String,
    /// `TeamBundle` JSON; the signature covers exactly these bytes.
    pub payload: String,
    /// Signer's minisign public key (base64).
    pub public_key: String,
    /// minisign signature (text form).
    pub signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct EntityRef {
    pub app: String,
    pub id: String,
}

/// What to put in (or take from) a bundle.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct BundleSelection {
    #[serde(default)]
    pub providers: Vec<EntityRef>,
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    #[serde(default)]
    pub prompts: Vec<EntityRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SigningKeyInfo {
    pub public_key: String,
    pub key_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TeamBundlePreview {
    pub key_id: String,
    pub public_key: String,
    /// Signed by this device's own key.
    pub own_key: bool,
    /// Signed by a key in the trusted list.
    pub trusted: bool,
    pub bundle: TeamBundle,
    /// Environment variables that need explicit consent (CCS-407).
    pub unusual_env_keys: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TeamBundleImportResult {
    pub providers: usize,
    pub mcp_servers: usize,
    pub prompts: usize,
}

fn err(key: &'static str, zh: impl Into<String>, en: impl Into<String>) -> AppError {
    AppError::localized(key, zh, en)
}

// ---- keys ------------------------------------------------------------------

fn key_store() -> Arc<dyn SecureTokenStore> {
    crate::auth::open_secret_store(
        "team-bundle-signing-key",
        crate::config::get_app_config_dir().join("team-bundle-signing-key.json"),
    )
}

fn key_id_of(public_key: &str) -> Result<String, AppError> {
    let pk = minisign::PublicKey::from_base64(public_key).map_err(|e| {
        err(
            "team_bundle.bad_public_key",
            format!("公钥无效: {e}"),
            format!("Invalid public key: {e}"),
        )
    })?;
    Ok(pk
        .keynum()
        .iter()
        .rev()
        .map(|b| format!("{b:02X}"))
        .collect())
}

/// This device's signing key, if one was generated.
pub fn signing_key() -> Option<SigningKeyInfo> {
    let public_key = crate::settings::get_settings().team_bundle_public_key?;
    let key_id = key_id_of(&public_key).ok()?;
    Some(SigningKeyInfo { public_key, key_id })
}

/// Generates (or replaces) this device's signing key.
pub fn generate_signing_key() -> Result<SigningKeyInfo, AppError> {
    let pair = minisign::KeyPair::generate_unencrypted_keypair()
        .map_err(|e| AppError::Message(format!("minisign: {e}")))?;
    let secret = pair
        .sk
        .to_box(Some("cc-switch team bundle signing key"))
        .map_err(|e| AppError::Message(format!("minisign: {e}")))?
        .into_string();
    key_store()
        .save(&secret)
        .map_err(|e| AppError::Message(format!("cannot store the signing key: {e}")))?;
    let public_key = pair.pk.to_base64();
    crate::settings::set_team_bundle_public_key(Some(public_key.clone()))?;
    Ok(SigningKeyInfo {
        key_id: key_id_of(&public_key)?,
        public_key,
    })
}

fn load_secret_key() -> Result<minisign::SecretKey, AppError> {
    let text = key_store()
        .load()
        .map_err(|e| AppError::Message(format!("cannot read the signing key: {e}")))?
        .ok_or_else(|| {
            err(
                "team_bundle.no_signing_key",
                "尚未生成签名密钥",
                "No signing key has been generated yet",
            )
        })?;
    minisign::SecretKeyBox::from_string(&text)
        .and_then(|b| b.into_secret_key(None))
        .map_err(|e| AppError::Message(format!("minisign: {e}")))
}

/// Signs `payload` with `sk` / `pk` (base64).
pub fn sign_payload(
    payload: &str,
    sk: &minisign::SecretKey,
    public_key: &str,
) -> Result<SignedTeamBundle, AppError> {
    let pk = minisign::PublicKey::from_base64(public_key)
        .map_err(|e| AppError::Message(format!("minisign: {e}")))?;
    let signature = minisign::sign(
        Some(&pk),
        sk,
        std::io::Cursor::new(payload.as_bytes()),
        Some("cc-switch team bundle"),
        None,
    )
    .map_err(|e| AppError::Message(format!("minisign: {e}")))?
    .into_string();
    Ok(SignedTeamBundle {
        format: SIGNED_FORMAT.to_string(),
        payload: payload.to_string(),
        public_key: public_key.to_string(),
        signature,
    })
}

/// Verifies the signature and parses the payload. A modified payload, key
/// or signature fails here.
pub fn verify(signed: &SignedTeamBundle) -> Result<TeamBundle, AppError> {
    if signed.format != SIGNED_FORMAT {
        return Err(err(
            "team_bundle.not_a_bundle",
            "不是 cc-switch 团队配置包",
            "Not a cc-switch team bundle",
        ));
    }
    let invalid = |detail: String| {
        err(
            "team_bundle.bad_signature",
            format!("签名校验失败，配置包可能被篡改: {detail}"),
            format!(
                "Signature verification failed; the bundle may have been tampered with: {detail}"
            ),
        )
    };
    let pk =
        minisign::PublicKey::from_base64(&signed.public_key).map_err(|e| invalid(e.to_string()))?;
    let sig = minisign::SignatureBox::from_string(&signed.signature)
        .map_err(|e| invalid(e.to_string()))?;
    minisign::verify(
        &pk,
        &sig,
        std::io::Cursor::new(signed.payload.as_bytes()),
        true,
        false,
        false,
    )
    .map_err(|e| invalid(e.to_string()))?;
    let bundle: TeamBundle =
        serde_json::from_str(&signed.payload).map_err(|e| invalid(format!("payload: {e}")))?;
    if bundle.format != PAYLOAD_FORMAT || bundle.version != VERSION {
        return Err(err(
            "team_bundle.unsupported_version",
            format!("不支持的配置包版本: {} v{}", bundle.format, bundle.version),
            format!(
                "Unsupported bundle version: {} v{}",
                bundle.format, bundle.version
            ),
        ));
    }
    Ok(bundle)
}

// ---- secrets ---------------------------------------------------------------

fn blank_json_path(value: &mut Value, path: &[&str]) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut node = value;
    for key in parents {
        match node.get_mut(*key) {
            Some(next) => node = next,
            None => return,
        }
    }
    if let Some(field) = node.get_mut(*last) {
        if field.is_string() {
            *field = Value::String(String::new());
        }
    }
}

/// Removes provider API keys (JSON fields and inline TOML secrets).
pub fn strip_provider_secrets(app: &str, settings: &mut Value) {
    for path in crate::auth::provider_keys::secret_fields(app) {
        blank_json_path(settings, path);
    }
    if let Some(config) = settings.get("config").and_then(Value::as_str) {
        if let Ok(mut doc) = config.parse::<toml_edit::DocumentMut>() {
            let paths = crate::auth::provider_keys::toml_secret_paths(app, &doc);
            if !paths.is_empty() {
                for path in paths {
                    let mut item = doc.as_item_mut();
                    for key in &path {
                        item = &mut item[key.as_str()];
                    }
                    *item = toml_edit::value("");
                }
                settings["config"] = Value::String(doc.to_string());
            }
        }
    }
}

/// Blanks MCP environment and header values (names stay for review).
pub fn strip_mcp_secrets(spec: &mut Value) {
    for field in ["env", "headers"] {
        if let Some(map) = spec.get_mut(field).and_then(Value::as_object_mut) {
            for value in map.values_mut() {
                *value = Value::String(String::new());
            }
        }
    }
}

// ---- export ----------------------------------------------------------------

/// Builds the bundle of `selection` from the database.
pub fn build(
    state: &AppState,
    name: &str,
    selection: &BundleSelection,
    include_secrets: bool,
) -> Result<TeamBundle, AppError> {
    let mut providers = Vec::new();
    for entry in &selection.providers {
        let app: AppType = entry.app.parse()?;
        let mut provider = state
            .db
            .get_provider_by_id(&entry.id, app.as_str())?
            .ok_or_else(|| AppError::Message(format!("provider {} not found", entry.id)))?;
        if !include_secrets {
            strip_provider_secrets(app.as_str(), &mut provider.settings_config);
        }
        providers.push(BundleProvider {
            app: app.as_str().to_string(),
            provider,
        });
    }
    let all_mcp = state.db.get_all_mcp_servers()?;
    let mut mcp_servers = Vec::new();
    for id in &selection.mcp_servers {
        let mut server = all_mcp
            .get(id)
            .cloned()
            .ok_or_else(|| AppError::Message(format!("MCP server {id} not found")))?;
        server
            .tags
            .retain(|t| t != crate::services::mcp_health::UNAPPROVED_TAG);
        if !include_secrets {
            strip_mcp_secrets(&mut server.server);
        }
        mcp_servers.push(server);
    }
    let mut prompts = Vec::new();
    for entry in &selection.prompts {
        let app: AppType = entry.app.parse()?;
        let prompt = state
            .db
            .get_prompts(app.as_str())?
            .shift_remove(&entry.id)
            .ok_or_else(|| AppError::Message(format!("prompt {} not found", entry.id)))?;
        prompts.push(BundlePrompt {
            app: app.as_str().to_string(),
            prompt,
        });
    }
    Ok(TeamBundle {
        format: PAYLOAD_FORMAT.to_string(),
        version: VERSION,
        name: name.to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        secrets_included: include_secrets,
        providers,
        mcp_servers,
        prompts,
    })
}

/// Builds, signs and writes the bundle to `path`.
pub fn export_to_file(
    state: &AppState,
    path: &str,
    name: &str,
    selection: &BundleSelection,
    include_secrets: bool,
) -> Result<SigningKeyInfo, AppError> {
    let key = signing_key().ok_or_else(|| {
        err(
            "team_bundle.no_signing_key",
            "尚未生成签名密钥",
            "No signing key has been generated yet",
        )
    })?;
    let bundle = build(state, name, selection, include_secrets)?;
    let payload =
        serde_json::to_string_pretty(&bundle).map_err(|e| AppError::JsonSerialize { source: e })?;
    let signed = sign_payload(&payload, &load_secret_key()?, &key.public_key)?;
    let json =
        serde_json::to_vec_pretty(&signed).map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write_with_mode(&PathBuf::from(path), &json, 0o600)?;
    Ok(key)
}

// ---- import ----------------------------------------------------------------

pub fn read_file(path: &str) -> Result<SignedTeamBundle, AppError> {
    let path = PathBuf::from(path);
    let size = std::fs::metadata(&path)
        .map_err(|e| AppError::io(&path, e))?
        .len();
    if size > MAX_BUNDLE_BYTES {
        return Err(err(
            "team_bundle.too_large",
            "配置包过大",
            "The bundle file is too large",
        ));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?;
    serde_json::from_str(&text).map_err(|e| {
        err(
            "team_bundle.not_a_bundle",
            format!("不是 cc-switch 团队配置包: {e}"),
            format!("Not a cc-switch team bundle: {e}"),
        )
    })
}

fn is_trusted(public_key: &str) -> bool {
    crate::settings::get_settings()
        .trusted_bundle_keys
        .iter()
        .any(|k| k.public_key == public_key)
}

fn unusual_env_keys(bundle: &TeamBundle, selection: Option<&BundleSelection>) -> Vec<String> {
    let mut keys = Vec::new();
    for entry in &bundle.providers {
        if selection.is_some_and(|s| {
            !s.providers
                .iter()
                .any(|r| r.app == entry.app && r.id == entry.provider.id)
        }) {
            continue;
        }
        if let Some(env) = entry
            .provider
            .settings_config
            .get("env")
            .and_then(Value::as_object)
        {
            keys.extend(crate::deeplink::unusual_provider_env_keys(env));
        }
    }
    let mut servers = Map::new();
    for server in &bundle.mcp_servers {
        if selection.is_some_and(|s| !s.mcp_servers.contains(&server.id)) {
            continue;
        }
        servers.insert(server.id.clone(), server.server.clone());
    }
    keys.extend(crate::deeplink::unusual_mcp_env_keys(&servers));
    keys.sort();
    keys.dedup();
    keys
}

/// Verifies and describes a bundle for review.
pub fn preview(signed: &SignedTeamBundle) -> Result<TeamBundlePreview, AppError> {
    let bundle = verify(signed)?;
    let own_key = signing_key().is_some_and(|k| k.public_key == signed.public_key);
    Ok(TeamBundlePreview {
        key_id: key_id_of(&signed.public_key)?,
        public_key: signed.public_key.clone(),
        own_key,
        trusted: own_key || is_trusted(&signed.public_key),
        unusual_env_keys: unusual_env_keys(&bundle, None),
        bundle,
    })
}

/// Imports the selected entities. The signature is verified again; an
/// untrusted signer needs `trust_signer` (which adds the key to the trusted
/// list) and unusual environment variables need `allow_unusual_env`.
pub fn import(
    state: &AppState,
    signed: &SignedTeamBundle,
    selection: &BundleSelection,
    trust_signer: bool,
    allow_unusual_env: bool,
) -> Result<TeamBundleImportResult, AppError> {
    let preview = preview(signed)?;
    if !preview.trusted && !trust_signer {
        return Err(err(
            "team_bundle.untrusted_signer",
            format!("签名者 {} 不在信任列表中", preview.key_id),
            format!("The signer {} is not trusted", preview.key_id),
        ));
    }
    if !unusual_env_keys(&preview.bundle, Some(selection)).is_empty() && !allow_unusual_env {
        return Err(err(
            "team_bundle.unusual_env_consent",
            "配置包包含需要确认的环境变量",
            "The bundle sets environment variables that need your consent",
        ));
    }
    let bundle = preview.bundle;
    let mut result = TeamBundleImportResult::default();
    for entry in bundle.providers {
        if !selection
            .providers
            .iter()
            .any(|r| r.app == entry.app && r.id == entry.provider.id)
        {
            continue;
        }
        let app: AppType = entry.app.parse()?;
        state.db.save_provider(app.as_str(), &entry.provider)?;
        result.providers += 1;
    }
    for mut server in bundle.mcp_servers {
        if !selection.mcp_servers.contains(&server.id) {
            continue;
        }
        if !server
            .tags
            .iter()
            .any(|t| t == crate::services::mcp_health::UNAPPROVED_TAG)
        {
            server
                .tags
                .push(crate::services::mcp_health::UNAPPROVED_TAG.to_string());
        }
        crate::services::McpService::upsert_server(state, server)?;
        result.mcp_servers += 1;
    }
    for entry in bundle.prompts {
        if !selection
            .prompts
            .iter()
            .any(|r| r.app == entry.app && r.id == entry.prompt.id)
        {
            continue;
        }
        let app: AppType = entry.app.parse()?;
        let mut prompt = entry.prompt;
        // Enabling a prompt rewrites the app's prompt file: leave that to
        // the user.
        prompt.enabled = false;
        state.db.save_prompt(app.as_str(), &prompt)?;
        result.prompts += 1;
    }
    if !preview.trusted && trust_signer {
        let mut keys = crate::settings::get_settings().trusted_bundle_keys;
        keys.push(crate::settings::TrustedBundleKey {
            key_id: preview.key_id.clone(),
            public_key: preview.public_key.clone(),
        });
        crate::settings::set_trusted_bundle_keys(keys)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn keypair() -> (minisign::SecretKey, String) {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        (pair.sk, pair.pk.to_base64())
    }

    fn sample() -> TeamBundle {
        TeamBundle {
            format: PAYLOAD_FORMAT.into(),
            version: VERSION,
            name: "team".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            secrets_included: false,
            providers: vec![BundleProvider {
                app: "claude".into(),
                provider: Provider::with_id(
                    "p".into(),
                    "P".into(),
                    json!({"env": {"ANTHROPIC_BASE_URL": "https://relay.test"}}),
                    None,
                ),
            }],
            mcp_servers: Vec::new(),
            prompts: Vec::new(),
        }
    }

    #[test]
    fn signature_is_verified_and_tampering_is_rejected() {
        let (sk, pk) = keypair();
        let payload = serde_json::to_string(&sample()).unwrap();
        let signed = sign_payload(&payload, &sk, &pk).unwrap();
        assert_eq!(
            serde_json::to_value(verify(&signed).unwrap()).unwrap(),
            serde_json::to_value(sample()).unwrap()
        );

        // Changed payload (e.g. the base URL pointed elsewhere).
        let mut tampered = signed.clone();
        tampered.payload = tampered.payload.replace("relay.test", "evil.test");
        assert!(verify(&tampered).is_err());

        // Re-signed by another key but claiming the original key.
        let (other_sk, other_pk) = keypair();
        let forged = sign_payload(&tampered.payload, &other_sk, &other_pk).unwrap();
        let mut swapped = forged.clone();
        swapped.public_key = pk.clone();
        assert!(verify(&swapped).is_err());
        // The forged bundle itself verifies, but under a different key id.
        assert!(verify(&forged).is_ok());
        assert_ne!(key_id_of(&other_pk).unwrap(), key_id_of(&pk).unwrap());

        // Garbage signature / wrong format.
        let mut broken = signed.clone();
        broken.signature = "untrusted comment: x\nAAAA\n".into();
        assert!(verify(&broken).is_err());
        let mut wrong = signed;
        wrong.format = "something-else".into();
        assert!(verify(&wrong).is_err());
    }

    #[test]
    fn secrets_are_stripped() {
        let mut claude =
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-1", "ANTHROPIC_BASE_URL": "u"}});
        strip_provider_secrets("claude", &mut claude);
        assert_eq!(claude["env"]["ANTHROPIC_AUTH_TOKEN"], "");
        assert_eq!(claude["env"]["ANTHROPIC_BASE_URL"], "u");

        let mut codex = json!({
            "auth": {"OPENAI_API_KEY": "sk-2"},
            "config": "model_provider = \"r\"\n[model_providers.r]\nbase_url = \"u\"\nexperimental_bearer_token = \"sk-3\"\n"
        });
        strip_provider_secrets("codex", &mut codex);
        assert_eq!(codex["auth"]["OPENAI_API_KEY"], "");
        let config = codex["config"].as_str().unwrap();
        assert!(!config.contains("sk-3"), "{config}");
        assert!(config.contains("base_url = \"u\""));

        let mut mcp = json!({"command": "x", "env": {"TOKEN": "s"}, "headers": {"Authorization": "Bearer s"}});
        strip_mcp_secrets(&mut mcp);
        assert_eq!(mcp["env"]["TOKEN"], "");
        assert_eq!(mcp["headers"]["Authorization"], "");
        assert_eq!(mcp["command"], "x");
    }
}
