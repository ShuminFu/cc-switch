//! Remote, signed preset & pricing catalog (FEAT-08).
//!
//! `catalog.json` (vendors' presets + model pricing) is published as a release
//! asset next to `catalog.json.sig`, signed with the same minisign key as the
//! updater (`tauri signer sign`). The app downloads it on a schedule,
//! verifies the signature, caches it under `~/.cc-switch/catalog/` and falls
//! back to the copy bundled in the binary when offline or when verification
//! fails. New pricing rows are added to `model_pricing` (never overwriting
//! user edits); presets are merged into the "add provider" lists by the UI.

use std::path::{Path, PathBuf};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::database::pricing_seed::BuiltinModelPrice;
use crate::error::AppError;

pub const CATALOG_FORMAT: &str = "cc-switch-catalog";
pub const CATALOG_URL: &str =
    "https://github.com/farion1231/cc-switch/releases/latest/download/catalog.json";
/// Refresh at most once a day.
pub const REFRESH_INTERVAL_SECS: u64 = 24 * 60 * 60;
/// Upper bound for a downloaded catalog.
const MAX_CATALOG_BYTES: usize = 8 * 1024 * 1024;

/// The updater's minisign public key (tauri.conf.json `plugins.updater.pubkey`).
pub(crate) const RELEASE_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEM4MDI4QzlBNTczOTI4RTMKUldUaktEbFhtb3dDeUM5US9kT0FmdGR5Ti9vQzcwa2dTMlpibDVDUmQ2M0VGTzVOWnd0SGpFVlEK";

const BUNDLED: &str = include_str!("../resources/catalog.json");

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub format: String,
    pub version: u64,
    pub generated_at: String,
    /// app id -> list of preset objects (same shape as the frontend presets).
    #[serde(default)]
    pub presets: serde_json::Map<String, Value>,
    #[serde(default)]
    pub pricing: Vec<BuiltinModelPrice>,
    /// CA-19: plugins that can be installed from the catalog. Each document
    /// is downloaded from `url` with its signature at `<url>.sig`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<CatalogPlugin>,
}

/// One plugin of the catalog's plugin index (CA-19).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub description: Option<String>,
    /// HTTPS URL of the plugin document.
    pub url: String,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogInfo {
    /// "bundled" or "remote".
    #[cfg_attr(test, ts(type = "\"bundled\" | \"remote\""))]
    pub source: &'static str,
    #[cfg_attr(test, ts(type = "number"))]
    pub version: u64,
    pub generated_at: String,
    /// app id -> preset objects (same shape as the bundled presets).
    #[cfg_attr(test, ts(type = "Record<string, unknown[]>"))]
    pub presets: serde_json::Map<String, Value>,
}

fn decode_b64_text(field: &str, b64: &str) -> Result<String, AppError> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .map_err(|e| AppError::InvalidInput(format!("{field}: invalid base64: {e}")))?;
    String::from_utf8(bytes).map_err(|e| AppError::InvalidInput(format!("{field}: {e}")))
}

/// Check that `pubkey_b64` is a usable minisign public key (base64 of the
/// key file, as `tauri signer generate` prints it).
pub fn validate_public_key(pubkey_b64: &str) -> Result<(), AppError> {
    minisign_verify::PublicKey::decode(&decode_b64_text("pubkey", pubkey_b64)?)
        .map(|_| ())
        .map_err(|e| AppError::InvalidInput(format!("invalid public key: {e}")))
}

/// Verify `data` against a `tauri signer` signature (base64 of a minisign
/// signature file) and public key (base64 of a minisign public key file).
pub fn verify(data: &[u8], signature_b64: &str, pubkey_b64: &str) -> Result<(), AppError> {
    let pk = minisign_verify::PublicKey::decode(&decode_b64_text("pubkey", pubkey_b64)?)
        .map_err(|e| AppError::InvalidInput(format!("invalid catalog public key: {e}")))?;
    let sig = minisign_verify::Signature::decode(&decode_b64_text("signature", signature_b64)?)
        .map_err(|e| AppError::InvalidInput(format!("invalid catalog signature: {e}")))?;
    pk.verify(data, &sig, false).map_err(|e| {
        AppError::localized(
            "catalog.signature_invalid",
            format!("目录签名校验失败: {e}"),
            format!("Catalog signature verification failed: {e}"),
        )
    })
}

/// Parse and validate a catalog document.
pub fn parse(data: &[u8]) -> Result<Catalog, AppError> {
    let catalog: Catalog = serde_json::from_slice(data)
        .map_err(|e| AppError::InvalidInput(format!("invalid catalog: {e}")))?;
    if catalog.format != CATALOG_FORMAT {
        return Err(AppError::InvalidInput(format!(
            "unexpected catalog format '{}'",
            catalog.format
        )));
    }
    for (app, list) in &catalog.presets {
        let Some(items) = list.as_array() else {
            return Err(AppError::InvalidInput(format!(
                "presets.{app} must be a list"
            )));
        };
        for item in items {
            let named = item
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| !n.trim().is_empty());
            let config = item.get("settingsConfig").is_some_and(Value::is_object);
            if !named || !config {
                return Err(AppError::InvalidInput(format!(
                    "presets.{app}: every preset needs a name and a settingsConfig object"
                )));
            }
        }
    }
    for plugin in &catalog.plugins {
        let id_ok = crate::services::declarative_apps::spec::valid_id(&plugin.id);
        if !id_ok || plugin.name.trim().is_empty() || !plugin.url.starts_with("https://") {
            return Err(AppError::InvalidInput(format!(
                "plugins: entry '{}' needs an id, a name and an https URL",
                plugin.id
            )));
        }
    }
    Ok(catalog)
}

pub fn bundled() -> Catalog {
    parse(BUNDLED.as_bytes()).expect("bundled catalog is valid")
}

pub fn cache_dir() -> PathBuf {
    crate::config::get_app_config_dir().join("catalog")
}

/// Load the cached remote catalog from `dir` if its signature verifies;
/// otherwise the bundled one.
pub fn load_from(dir: &Path, pubkey_b64: &str) -> (Catalog, &'static str) {
    let data = std::fs::read(dir.join("catalog.json"));
    let sig = std::fs::read_to_string(dir.join("catalog.json.sig"));
    if let (Ok(data), Ok(sig)) = (data, sig) {
        match verify(&data, &sig, pubkey_b64).and_then(|_| parse(&data)) {
            Ok(cat) if cat.version >= bundled().version => return (cat, "remote"),
            Ok(_) => {}
            Err(e) => log::warn!("[catalog] ignoring cached catalog: {e}"),
        }
    }
    (bundled(), "bundled")
}

/// The current catalog (verified cache or bundled copy).
pub fn current() -> Catalog {
    load_from(&cache_dir(), RELEASE_PUBKEY).0
}

pub fn load() -> CatalogInfo {
    let (cat, source) = load_from(&cache_dir(), RELEASE_PUBKEY);
    CatalogInfo {
        source,
        version: cat.version,
        generated_at: cat.generated_at,
        presets: cat.presets,
    }
}

/// Verify a downloaded catalog and store it in `dir`. Rejects tampered data
/// and downgrades (a lower version than the cached one).
pub fn accept_download(
    dir: &Path,
    data: &[u8],
    signature_b64: &str,
    pubkey_b64: &str,
) -> Result<Catalog, AppError> {
    verify(data, signature_b64, pubkey_b64)?;
    let catalog = parse(data)?;
    let (current, _) = load_from(dir, pubkey_b64);
    if catalog.version < current.version {
        return Err(AppError::InvalidInput(format!(
            "catalog version {} is older than the cached {}",
            catalog.version, current.version
        )));
    }
    crate::config::atomic_write(&dir.join("catalog.json"), data)?;
    crate::config::atomic_write(&dir.join("catalog.json.sig"), signature_b64.as_bytes())?;
    Ok(catalog)
}

fn cache_is_fresh(dir: &Path) -> bool {
    std::fs::metadata(dir.join("catalog.json"))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age.as_secs() < REFRESH_INTERVAL_SECS)
}

pub(crate) async fn fetch(url: &str) -> Result<Vec<u8>, AppError> {
    let resp = crate::proxy::http_client::get()
        .get(url)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| AppError::Message(format!("catalog download failed: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::Message(format!(
            "catalog download failed: HTTP {}",
            resp.status()
        )));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| AppError::Message(format!("catalog download failed: {e}")))?;
    if bytes.len() > MAX_CATALOG_BYTES {
        return Err(AppError::Message("catalog is too large".into()));
    }
    Ok(bytes.to_vec())
}

/// Download, verify, cache and apply the remote catalog. `force` ignores
/// the daily schedule.
pub async fn refresh(db: &crate::database::Database, force: bool) -> Result<CatalogInfo, AppError> {
    let dir = cache_dir();
    if force || !cache_is_fresh(&dir) {
        let data = fetch(CATALOG_URL).await?;
        let sig = fetch(&format!("{CATALOG_URL}.sig")).await?;
        let sig = String::from_utf8(sig)
            .map_err(|e| AppError::InvalidInput(format!("catalog signature: {e}")))?;
        let catalog = accept_download(&dir, &data, &sig, RELEASE_PUBKEY)?;
        let added = db.add_catalog_pricing(&catalog.pricing)?;
        log::info!(
            "[catalog] updated to v{} ({} new price rows)",
            catalog.version,
            added
        );
    }
    Ok(load())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("catalog_fixtures/fixture.json");
    const FIXTURE_SIG: &str = include_str!("catalog_fixtures/fixture.json.sig");
    const TEST_PUBKEY: &str = include_str!("catalog_fixtures/test.key.pub");

    #[test]
    fn bundled_catalog_is_valid() {
        let cat = bundled();
        assert_eq!(cat.format, CATALOG_FORMAT);
    }

    #[test]
    fn release_pubkey_decodes() {
        let text = decode_b64_text("pubkey", RELEASE_PUBKEY).unwrap();
        assert!(minisign_verify::PublicKey::decode(&text).is_ok());
    }

    #[test]
    fn signed_catalog_verifies_and_is_cached() {
        let dir = tempfile::tempdir().unwrap();
        let cat =
            accept_download(dir.path(), FIXTURE.as_bytes(), FIXTURE_SIG, TEST_PUBKEY).unwrap();
        assert_eq!(cat.version, 3);
        assert_eq!(cat.pricing[0].model_id, "example-model-1");
        let (loaded, source) = load_from(dir.path(), TEST_PUBKEY);
        assert_eq!(source, "remote");
        assert_eq!(loaded, cat);
    }

    #[test]
    fn tampered_catalog_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let tampered = FIXTURE.replace("api.vendor.example.com", "evil.example.com");
        let err =
            accept_download(dir.path(), tampered.as_bytes(), FIXTURE_SIG, TEST_PUBKEY).unwrap_err();
        assert_eq!(err.code(), "catalog.signature_invalid");
        assert!(!dir.path().join("catalog.json").exists());
    }

    #[test]
    fn signature_from_another_key_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            accept_download(dir.path(), FIXTURE.as_bytes(), FIXTURE_SIG, RELEASE_PUBKEY).is_err()
        );
    }

    #[test]
    fn tampered_cache_falls_back_to_bundled() {
        let dir = tempfile::tempdir().unwrap();
        accept_download(dir.path(), FIXTURE.as_bytes(), FIXTURE_SIG, TEST_PUBKEY).unwrap();
        std::fs::write(
            dir.path().join("catalog.json"),
            FIXTURE.replace("Example Vendor", "Evil Vendor"),
        )
        .unwrap();
        let (cat, source) = load_from(dir.path(), TEST_PUBKEY);
        assert_eq!(source, "bundled");
        assert_eq!(cat, bundled());
    }

    #[test]
    fn offline_startup_uses_bundled_catalog() {
        let dir = tempfile::tempdir().unwrap();
        let (cat, source) = load_from(&dir.path().join("missing"), TEST_PUBKEY);
        assert_eq!(source, "bundled");
        assert_eq!(cat.version, bundled().version);
    }

    #[test]
    fn invalid_presets_are_rejected() {
        let bad = serde_json::json!({
            "format": CATALOG_FORMAT, "version": 1, "generatedAt": "x",
            "presets": {"claude": [{"name": "no config"}]}
        });
        assert!(parse(bad.to_string().as_bytes()).is_err());
    }

    #[test]
    fn catalog_pricing_adds_new_rows_without_overwriting() {
        let db = crate::database::Database::memory().unwrap();
        let cat = parse(FIXTURE.as_bytes()).unwrap();
        assert_eq!(db.add_catalog_pricing(&cat.pricing).unwrap(), 1);
        assert_eq!(db.add_catalog_pricing(&cat.pricing).unwrap(), 0);
    }
}
