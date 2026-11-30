//! Remote model-pricing updates (CCS-310).
//!
//! A `pricing.json` (same format as `resources/model_pricing.json`) plus its
//! minisign signature `pricing.json.minisig` are published with each release.
//! The app checks once a day (opt-out: `pricingAutoUpdate: false`):
//!
//! 1. download both files (HTTPS, 10 s timeout, 1 MiB cap);
//! 2. verify the signature with the updater's minisign public key from
//!    `tauri.conf.json` (the same key that signs app updates);
//! 3. apply only when `seedVersion` is newer than both the built-in data and
//!    the last applied remote version;
//! 4. insert new models with `INSERT OR IGNORE` and apply `repairs` only to
//!    rows that still hold the old built-in values — user-edited prices are
//!    never touched.

use std::time::Duration;

use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;

use crate::database::{lock_conn, Database};
use crate::error::AppError;

/// Release asset with the latest pricing table.
pub const PRICING_URL: &str =
    "https://github.com/farion1231/cc-switch/releases/latest/download/pricing.json";
const MAX_PRICING_BYTES: usize = 1024 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// Delay before the first check after start-up, then the check interval.
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(120);
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

const TAURI_CONF: &str = include_str!("../../tauri.conf.json");
const BUILTIN_PRICING: &str = include_str!("../resources/model_pricing.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PricingFile {
    seed_version: u32,
    #[serde(default)]
    models: Vec<ModelPrice>,
    #[serde(default)]
    repairs: Vec<PriceRepair>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PriceRow {
    input: String,
    output: String,
    cache_read: String,
    cache_creation: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelPrice {
    model_id: String,
    display_name: String,
    #[serde(flatten)]
    price: PriceRow,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PriceRepair {
    model_id: String,
    display_name: String,
    to: PriceRow,
    from: PriceRow,
}

/// Outcome of one update check.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum PricingUpdateOutcome {
    Disabled,
    UpToDate {
        seed_version: u32,
    },
    Applied {
        seed_version: u32,
        inserted: usize,
        repaired: usize,
    },
}

fn update_error(msg: impl Into<String>) -> AppError {
    AppError::Message(msg.into())
}

/// The updater's minisign public key from `tauri.conf.json`.
pub fn updater_public_key() -> Result<PublicKey, AppError> {
    let conf: serde_json::Value = serde_json::from_str(TAURI_CONF)
        .map_err(|e| update_error(format!("tauri.conf.json 无效: {e}")))?;
    let encoded = conf
        .pointer("/plugins/updater/pubkey")
        .and_then(|v| v.as_str())
        .ok_or_else(|| update_error("tauri.conf.json 缺少 updater.pubkey"))?;
    decode_public_key(encoded)
}

/// Accepts the updater's format (base64 of the minisign `.pub` file) or the
/// bare key line.
pub fn decode_public_key(encoded: &str) -> Result<PublicKey, AppError> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let text = STANDARD
        .decode(encoded.trim())
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| encoded.to_string());
    let key_line = text
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty() && !line.starts_with("untrusted comment:"))
        .ok_or_else(|| update_error("minisign 公钥为空"))?;
    PublicKey::from_base64(key_line).map_err(|e| update_error(format!("minisign 公钥无效: {e}")))
}

/// Verify `content` against a minisign signature file. Accepts the raw
/// `.minisig` text or its base64 encoding (the `.sig` format written by
/// `tauri signer sign`).
pub fn verify_signature(pk: &PublicKey, content: &[u8], signature: &str) -> Result<(), AppError> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let text = if signature.trim_start().starts_with("untrusted comment:") {
        signature.to_string()
    } else {
        STANDARD
            .decode(signature.trim())
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_else(|| signature.to_string())
    };
    let signature =
        Signature::decode(&text).map_err(|e| update_error(format!("定价签名格式无效: {e}")))?;
    pk.verify(content, &signature, false)
        .map_err(|e| update_error(format!("定价签名校验失败: {e}")))
}

fn builtin_seed_version() -> u32 {
    serde_json::from_str::<PricingFile>(BUILTIN_PRICING)
        .map(|p| p.seed_version)
        .unwrap_or(0)
}

/// Verify and apply a downloaded pricing file. `applied_version` is the last
/// remote version applied on this device.
pub fn apply_signed_pricing(
    db: &Database,
    pk: &PublicKey,
    content: &[u8],
    signature: &str,
    applied_version: Option<u32>,
) -> Result<PricingUpdateOutcome, AppError> {
    verify_signature(pk, content, signature)?;
    // CCS-713: capability fields of verified pricing entries feed the
    // capability table (in memory), whatever the seed version.
    crate::model_capabilities::merge_pricing_document(content);
    let pricing: PricingFile =
        serde_json::from_slice(content).map_err(|e| update_error(format!("定价数据无效: {e}")))?;
    let current = builtin_seed_version().max(applied_version.unwrap_or(0));
    if pricing.seed_version <= current {
        return Ok(PricingUpdateOutcome::UpToDate {
            seed_version: current,
        });
    }

    let mut conn = lock_conn!(db.conn);
    let tx = conn
        .transaction()
        .map_err(|e| AppError::Database(e.to_string()))?;
    let mut inserted = 0;
    let mut repaired = 0;
    for m in &pricing.models {
        inserted += tx
            .execute(
                "INSERT OR IGNORE INTO model_pricing (
                    model_id, display_name, input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![
                    m.model_id,
                    m.display_name,
                    m.price.input,
                    m.price.output,
                    m.price.cache_read,
                    m.price.cache_creation
                ],
            )
            .map_err(|e| AppError::Database(format!("插入模型定价失败: {e}")))?;
    }
    for fix in &pricing.repairs {
        // Only rows still holding the previous built-in values are updated.
        repaired += tx
            .execute(
                "UPDATE model_pricing SET
                    display_name = ?2,
                    input_cost_per_million = ?3,
                    output_cost_per_million = ?4,
                    cache_read_cost_per_million = ?5,
                    cache_creation_cost_per_million = ?6
                 WHERE model_id = ?1
                   AND input_cost_per_million = ?7
                   AND output_cost_per_million = ?8
                   AND cache_read_cost_per_million = ?9
                   AND cache_creation_cost_per_million = ?10",
                rusqlite::params![
                    fix.model_id,
                    fix.display_name,
                    fix.to.input,
                    fix.to.output,
                    fix.to.cache_read,
                    fix.to.cache_creation,
                    fix.from.input,
                    fix.from.output,
                    fix.from.cache_read,
                    fix.from.cache_creation
                ],
            )
            .map_err(|e| AppError::Database(format!("修复模型 {} 定价失败: {e}", fix.model_id)))?;
    }
    tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
    Ok(PricingUpdateOutcome::Applied {
        seed_version: pricing.seed_version,
        inserted,
        repaired,
    })
}

async fn fetch_text(url: &str) -> Result<Vec<u8>, AppError> {
    if !url.starts_with("https://") {
        return Err(update_error("定价更新地址必须使用 HTTPS"));
    }
    let resp = crate::proxy::http_client::get()
        .get(url)
        .timeout(FETCH_TIMEOUT)
        .send()
        .await
        .map_err(|e| update_error(format!("下载定价数据失败: {e}")))?;
    if !resp.status().is_success() {
        return Err(update_error(format!(
            "下载定价数据失败: HTTP {}",
            resp.status()
        )));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| update_error(format!("读取定价数据失败: {e}")))?;
    if bytes.len() > MAX_PRICING_BYTES {
        return Err(update_error("定价数据过大"));
    }
    Ok(bytes.to_vec())
}

/// One update check (honours the opt-out setting).
pub async fn check_once(db: &Database) -> Result<PricingUpdateOutcome, AppError> {
    let settings = crate::settings::get_settings();
    if settings.pricing_auto_update == Some(false) {
        return Ok(PricingUpdateOutcome::Disabled);
    }
    let content = fetch_text(PRICING_URL).await?;
    let signature = fetch_text(&format!("{PRICING_URL}.minisig")).await?;
    let signature =
        String::from_utf8(signature).map_err(|_| update_error("定价签名不是 UTF-8 文本"))?;
    let pk = updater_public_key()?;
    let outcome = apply_signed_pricing(
        db,
        &pk,
        &content,
        &signature,
        settings.remote_pricing_seed_version,
    )?;
    if let PricingUpdateOutcome::Applied { seed_version, .. } = &outcome {
        crate::settings::set_remote_pricing_seed_version(*seed_version)?;
        log::info!("[pricing] applied remote pricing seed v{seed_version}");
    }
    Ok(outcome)
}

/// Background task: first check shortly after start-up, then daily.
pub fn spawn_daily_check(db: std::sync::Arc<Database>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        loop {
            match check_once(&db).await {
                Ok(outcome) => log::debug!("[pricing] update check: {outcome:?}"),
                Err(e) => log::info!("[pricing] update check skipped: {e}"),
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestKey {
        pk: PublicKey,
        sk: minisign::SecretKey,
    }

    fn keypair() -> TestKey {
        let minisign::KeyPair { pk, sk } =
            minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let pk = PublicKey::from_base64(&pk.to_base64()).unwrap();
        TestKey { pk, sk }
    }

    fn sign(key: &TestKey, content: &[u8]) -> String {
        let sig = minisign::sign(None, &key.sk, std::io::Cursor::new(content), None, None).unwrap();
        sig.to_string()
    }

    fn pricing(seed: u32) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "seedVersion": seed,
            "models": [
                {"modelId": "new-model-x", "displayName": "New X", "input": "1", "output": "2", "cacheRead": "0.1", "cacheCreation": "1.25"},
                {"modelId": "user-edited", "displayName": "Builtin", "input": "9", "output": "9", "cacheRead": "9", "cacheCreation": "9"}
            ],
            "repairs": [
                {"modelId": "repair-me", "displayName": "Fixed", "to": {"input": "3", "output": "4", "cacheRead": "0.3", "cacheCreation": "3.75"}, "from": {"input": "5", "output": "6", "cacheRead": "0.5", "cacheCreation": "6.25"}},
                {"modelId": "user-repair", "displayName": "Fixed", "to": {"input": "3", "output": "4", "cacheRead": "0.3", "cacheCreation": "3.75"}, "from": {"input": "5", "output": "6", "cacheRead": "0.5", "cacheCreation": "6.25"}}
            ]
        }))
        .unwrap()
    }

    fn price(db: &Database, id: &str) -> Option<String> {
        let conn = db.conn.lock().unwrap();
        conn.query_row(
            "SELECT input_cost_per_million FROM model_pricing WHERE model_id = ?1",
            [id],
            |r| r.get(0),
        )
        .ok()
    }

    fn insert(db: &Database, id: &str, input: &str) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million, cache_read_cost_per_million, cache_creation_cost_per_million) VALUES (?1, 'x', ?2, '6', '0.5', '6.25')",
            [id, input],
        )
        .unwrap();
    }

    #[test]
    fn applies_newer_signed_pricing_without_touching_user_rows() {
        let key = keypair();
        let db = Database::memory().unwrap();
        insert(&db, "user-edited", "42");
        insert(&db, "repair-me", "5");
        insert(&db, "user-repair", "7"); // user changed input → no repair

        let content = pricing(builtin_seed_version() + 1);
        let outcome =
            apply_signed_pricing(&db, &key.pk, &content, &sign(&key, &content), None).unwrap();
        assert!(
            matches!(
                outcome,
                PricingUpdateOutcome::Applied {
                    inserted: 1,
                    repaired: 1,
                    ..
                }
            ),
            "{outcome:?}"
        );
        assert_eq!(price(&db, "new-model-x").as_deref(), Some("1"));
        assert_eq!(price(&db, "user-edited").as_deref(), Some("42"));
        assert_eq!(price(&db, "repair-me").as_deref(), Some("3"));
        assert_eq!(price(&db, "user-repair").as_deref(), Some("7"));
    }

    #[test]
    fn rejects_bad_signatures_and_old_versions() {
        let key = keypair();
        let other = keypair();
        let db = Database::memory().unwrap();
        let content = pricing(builtin_seed_version() + 1);

        // Signed by a different key.
        assert!(
            apply_signed_pricing(&db, &key.pk, &content, &sign(&other, &content), None).is_err()
        );
        // Tampered content.
        let mut tampered = content.clone();
        tampered.push(b' ');
        assert!(
            apply_signed_pricing(&db, &key.pk, &tampered, &sign(&key, &content), None).is_err()
        );
        // base64-wrapped signature (tauri signer format) is accepted.
        {
            use base64::{engine::general_purpose::STANDARD, Engine as _};
            let wrapped = STANDARD.encode(sign(&key, &content));
            assert!(verify_signature(&key.pk, &content, &wrapped).is_ok());
        }
        // Garbage signature.
        assert!(apply_signed_pricing(&db, &key.pk, &content, "nope", None).is_err());
        assert_eq!(price(&db, "new-model-x"), None);

        // Not newer than the built-in data / the last applied version.
        let same = pricing(builtin_seed_version());
        assert!(matches!(
            apply_signed_pricing(&db, &key.pk, &same, &sign(&key, &same), None).unwrap(),
            PricingUpdateOutcome::UpToDate { .. }
        ));
        assert!(matches!(
            apply_signed_pricing(
                &db,
                &key.pk,
                &content,
                &sign(&key, &content),
                Some(builtin_seed_version() + 5)
            )
            .unwrap(),
            PricingUpdateOutcome::UpToDate { .. }
        ));
        assert_eq!(price(&db, "new-model-x"), None);
    }

    #[test]
    fn updater_key_from_tauri_conf_decodes() {
        updater_public_key().expect("updater pubkey must decode");
    }

    /// Fixture produced by `tauri signer generate` / `tauri signer sign`,
    /// the exact tooling release.yml uses: the base64 `.sig` output and the
    /// base64 public key (same format as tauri.conf.json's updater.pubkey).
    #[test]
    fn verifies_signatures_made_by_tauri_signer() {
        const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEM5MDY2ODE2MEY3N0YzREYKUldUZjgzY1BGbWdHeVRSTTgvd2JXUlBYUk9vQk53OGtKdDNtM3lXSy9lTmk5WGhUZ1JFUnFpUzAK";
        const SIG: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUZjgzY1BGbWdHeWFsdEVJbktpRUxUeDBSMnc5TmhGTW10K3E0eHFoWjE4aExJUG1hWHd6YkZBd0ZCNEd0N1AzM1VXcGxUYVBQTEtzTnV3RlNDNTdvTFNoeTkzNVN4YmdnPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk1OTg5NzMyCWZpbGU6Zml4dHVyZS5qc29uCkhPV2NCcUVEMHBoQnozOENPL0F1WE9FbHg0ckI2YytWT0pibTRKU0dnMGRtbVJpRFo0NDR0UzZSM3lQaHdVcmVWNUNSY1pqQ053VDE2R0NVMHFpOERnPT0K";
        const CONTENT: &[u8] = br#"{"seedVersion":99,"models":[],"repairs":[]}"#;
        let pk = decode_public_key(PUBKEY).unwrap();
        verify_signature(&pk, CONTENT, SIG).unwrap();
        assert!(verify_signature(&pk, b"{}", SIG).is_err());
        // The production key must not accept the fixture key's signature.
        assert!(verify_signature(&updater_public_key().unwrap(), CONTENT, SIG).is_err());
    }
}
