//! End-to-end encryption of sync artifacts (CCS-301).
//!
//! * Key derivation: Argon2id over the user's sync passphrase with a random
//!   per-remote salt; salt and cost parameters live in the manifest's
//!   `encryption` block so every device derives the same key.
//! * Cipher: XChaCha20-Poly1305 per artifact. Wire format of an encrypted
//!   artifact: `b"CCSE1" || nonce (24 bytes) || ciphertext+tag`; the artifact
//!   name is bound as associated data so artifacts cannot be swapped.
//! * `keyCheck` in the manifest is an encryption of a constant, used to reject
//!   a wrong passphrase *before* anything is downloaded or applied.
//! * Authenticated manifests (CCS-403, manifest v4): the associated data of
//!   every artifact is `snapshot_id ‖ name ‖ format version`, and the whole
//!   manifest carries an HMAC-SHA256 under a key derived from the Argon2id
//!   master key with HKDF (`cc-switch/manifest`), verified before any
//!   artifact is fetched. v3 manifests (AAD = name only) are still read.
//! * The passphrase itself is kept in the OS keychain (CCS-304) with the
//!   usual 0600 file fallback.

use std::sync::Arc;

use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::auth::SecureTokenStore;
use crate::error::AppError;

const MAGIC: &[u8] = b"CCSE1";
const NONCE_LEN: usize = 24;
const KEY_CHECK_PLAINTEXT: &[u8] = b"cc-switch-sync-key-check-v1";
const KEY_CHECK_AAD: &[u8] = b"key-check";
pub(crate) const KDF_ARGON2ID: &str = "argon2id";
pub(crate) const CIPHER_XCHACHA: &str = "xchacha20poly1305";
const MIN_PASSPHRASE_CHARS: usize = 8;
/// HKDF label of the manifest MAC key.
const MANIFEST_KEY_LABEL: &[u8] = b"cc-switch/manifest";

/// Default Argon2id cost (OWASP baseline: 19 MiB, 2 passes, 1 lane).
const DEFAULT_M_COST_KIB: u32 = 19 * 1024;
const DEFAULT_T_COST: u32 = 2;
const DEFAULT_P_COST: u32 = 1;
/// Lower bounds accepted from a remote manifest (CCS-914): a tampered
/// manifest must not weaken the key derivation. Unit tests derive with cheap
/// parameters, so their floor is lower.
#[cfg(not(test))]
const MIN_M_COST_KIB: u32 = DEFAULT_M_COST_KIB;
#[cfg(not(test))]
const MIN_T_COST: u32 = DEFAULT_T_COST;
#[cfg(test)]
const MIN_M_COST_KIB: u32 = 64;
#[cfg(test)]
const MIN_T_COST: u32 = 1;
const MIN_P_COST: u32 = 1;
/// Upper bounds accepted from a remote manifest (DoS guard).
const MAX_M_COST_KIB: u32 = 1024 * 1024;
const MAX_T_COST: u32 = 10;
const MAX_P_COST: u32 = 8;

/// `encryption` block of a v3 manifest.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EncryptionInfo {
    pub kdf: String,
    pub cipher: String,
    /// base64 salt
    pub salt: String,
    pub m_cost: u32,
    pub t_cost: u32,
    pub p_cost: u32,
    /// base64 `MAGIC || nonce || ciphertext` of a fixed plaintext
    pub key_check: String,
}

/// A derived sync key together with the manifest block that describes it.
pub(crate) struct SyncCrypto {
    key: Zeroizing<[u8; 32]>,
    manifest_key: Zeroizing<[u8; 32]>,
    pub info: EncryptionInfo,
}

type HmacSha256 = Hmac<Sha256>;

fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(key).expect("HMAC accepts any key length");
    for part in parts {
        mac.update(part);
    }
    mac.finalize().into_bytes().into()
}

/// HKDF-SHA256 (RFC 5869) with an all-zero salt, one 32-byte output block.
fn hkdf_sha256(ikm: &[u8], info: &[u8]) -> Zeroizing<[u8; 32]> {
    let prk = Zeroizing::new(hmac_sha256(&[0u8; 32], &[ikm]));
    Zeroizing::new(hmac_sha256(prk.as_ref(), &[info, &[1u8]]))
}

/// Associated data of an artifact for a given manifest version: v3 binds
/// only the name; later versions bind `snapshot_id ‖ name ‖ version` so a
/// file cannot be moved between snapshots.
pub(crate) fn artifact_aad(manifest_version: u32, snapshot_id: &str, name: &str) -> Vec<u8> {
    if manifest_version <= super::sync_protocol::LEGACY_ENCRYPTED_MANIFEST_VERSION {
        return name.as_bytes().to_vec();
    }
    let mut aad = Vec::with_capacity(snapshot_id.len() + name.len() + 16);
    aad.extend_from_slice(snapshot_id.as_bytes());
    aad.push(0);
    aad.extend_from_slice(name.as_bytes());
    aad.push(0);
    aad.extend_from_slice(manifest_version.to_string().as_bytes());
    aad
}

impl std::fmt::Debug for SyncCrypto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncCrypto")
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

fn crypto_error(key: &'static str, zh: &str, en: &str) -> AppError {
    AppError::localized(key, zh.to_string(), en.to_string())
}

fn derive_key(
    passphrase: &str,
    salt: &[u8],
    m_cost: u32,
    t_cost: u32,
    p_cost: u32,
) -> Result<Zeroizing<[u8; 32]>, AppError> {
    let too_weak = m_cost < MIN_M_COST_KIB || t_cost < MIN_T_COST || p_cost < MIN_P_COST;
    if too_weak || m_cost > MAX_M_COST_KIB || t_cost > MAX_T_COST || p_cost > MAX_P_COST {
        return Err(crypto_error(
            "sync.encryption_params_invalid",
            "远端加密参数超出允许范围",
            "Remote encryption parameters are out of range.",
        ));
    }
    let params = Params::new(m_cost, t_cost, p_cost, Some(32)).map_err(|e| {
        AppError::localized(
            "sync.encryption_params_invalid",
            format!("远端加密参数无效: {e}"),
            format!("Remote encryption parameters are invalid: {e}"),
        )
    })?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
        .map_err(|e| {
            AppError::localized(
                "sync.encryption_kdf_failed",
                format!("派生同步密钥失败: {e}"),
                format!("Failed to derive the sync key: {e}"),
            )
        })?;
    Ok(key)
}

fn seal(key: &[u8; 32], plaintext: &[u8], aad: &[u8]) -> Result<Vec<u8>, AppError> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| {
            crypto_error(
                "sync.encrypt_failed",
                "加密同步数据失败",
                "Failed to encrypt sync data.",
            )
        })?;
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn open(key: &[u8; 32], sealed: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
    let body = sealed.strip_prefix(MAGIC)?;
    if body.len() < NONCE_LEN {
        return None;
    }
    let (nonce, ciphertext) = body.split_at(NONCE_LEN);
    XChaCha20Poly1305::new(key.into())
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .ok()
}

impl SyncCrypto {
    /// Fresh key material (new random salt) for `passphrase`.
    pub(crate) fn create(passphrase: &str) -> Result<Self, AppError> {
        Self::create_with_cost(
            passphrase,
            DEFAULT_M_COST_KIB,
            DEFAULT_T_COST,
            DEFAULT_P_COST,
        )
    }

    pub(crate) fn create_with_cost(
        passphrase: &str,
        m_cost: u32,
        t_cost: u32,
        p_cost: u32,
    ) -> Result<Self, AppError> {
        let mut salt = [0u8; 16];
        use chacha20poly1305::aead::rand_core::RngCore;
        OsRng.fill_bytes(&mut salt);
        let key = derive_key(passphrase, &salt, m_cost, t_cost, p_cost)?;
        let key_check = B64.encode(seal(&key, KEY_CHECK_PLAINTEXT, KEY_CHECK_AAD)?);
        let manifest_key = hkdf_sha256(key.as_ref(), MANIFEST_KEY_LABEL);
        Ok(Self {
            key,
            manifest_key,
            info: EncryptionInfo {
                kdf: KDF_ARGON2ID.to_string(),
                cipher: CIPHER_XCHACHA.to_string(),
                salt: B64.encode(salt),
                m_cost,
                t_cost,
                p_cost,
                key_check,
            },
        })
    }

    /// Derive the key described by a remote `encryption` block and verify the
    /// passphrase against its key check. A wrong passphrase is reported here,
    /// before any artifact is downloaded or applied.
    pub(crate) fn unlock(passphrase: &str, info: &EncryptionInfo) -> Result<Self, AppError> {
        if info.kdf != KDF_ARGON2ID || info.cipher != CIPHER_XCHACHA {
            return Err(AppError::localized(
                "sync.encryption_unsupported",
                format!("不支持的远端加密方式: {}/{}", info.kdf, info.cipher),
                format!(
                    "Unsupported remote encryption scheme: {}/{}",
                    info.kdf, info.cipher
                ),
            ));
        }
        let salt = B64.decode(&info.salt).map_err(|_| {
            crypto_error(
                "sync.encryption_params_invalid",
                "远端加密参数无效",
                "Remote encryption parameters are invalid.",
            )
        })?;
        let key = derive_key(passphrase, &salt, info.m_cost, info.t_cost, info.p_cost)?;
        let check = B64.decode(&info.key_check).unwrap_or_default();
        if open(&key, &check, KEY_CHECK_AAD).as_deref() != Some(KEY_CHECK_PLAINTEXT) {
            return Err(wrong_passphrase_error());
        }
        let manifest_key = hkdf_sha256(key.as_ref(), MANIFEST_KEY_LABEL);
        Ok(Self {
            key,
            manifest_key,
            info: info.clone(),
        })
    }

    /// Encrypt with the legacy (v3) associated data: the artifact name only.
    #[cfg(test)]
    pub(crate) fn encrypt_artifact(
        &self,
        name: &str,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, AppError> {
        seal(&self.key, plaintext, name.as_bytes())
    }

    /// Decrypt with the legacy (v3) associated data: the artifact name only.
    #[cfg(test)]
    pub(crate) fn decrypt_artifact(&self, name: &str, sealed: &[u8]) -> Result<Vec<u8>, AppError> {
        self.decrypt_with_aad(name, sealed, name.as_bytes())
    }

    /// Encrypt artifact `name` of snapshot `snapshot_id` for a manifest of
    /// `manifest_version`.
    pub(crate) fn seal_artifact(
        &self,
        manifest_version: u32,
        snapshot_id: &str,
        name: &str,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, AppError> {
        seal(
            &self.key,
            plaintext,
            &artifact_aad(manifest_version, snapshot_id, name),
        )
    }

    pub(crate) fn open_artifact(
        &self,
        manifest_version: u32,
        snapshot_id: &str,
        name: &str,
        sealed: &[u8],
    ) -> Result<Vec<u8>, AppError> {
        self.decrypt_with_aad(
            name,
            sealed,
            &artifact_aad(manifest_version, snapshot_id, name),
        )
    }

    /// HMAC-SHA256 (hex) of canonical manifest bytes.
    pub(crate) fn manifest_mac(&self, canonical: &[u8]) -> String {
        hmac_sha256(self.manifest_key.as_ref(), &[canonical])
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// Constant-time check of a manifest MAC.
    pub(crate) fn verify_manifest_mac(&self, canonical: &[u8], mac_hex: &str) -> bool {
        let Some(expected) = decode_hex(mac_hex) else {
            return false;
        };
        let mut mac = <HmacSha256 as Mac>::new_from_slice(self.manifest_key.as_ref())
            .expect("HMAC accepts any key length");
        mac.update(canonical);
        mac.verify_slice(&expected).is_ok()
    }

    fn decrypt_with_aad(&self, name: &str, sealed: &[u8], aad: &[u8]) -> Result<Vec<u8>, AppError> {
        open(&self.key, sealed, aad).ok_or_else(|| {
            AppError::localized(
                "sync.decrypt_failed",
                format!("解密同步数据 {name} 失败（口令错误或数据被篡改）"),
                format!(
                    "Failed to decrypt sync artifact {name} (wrong passphrase or tampered data)."
                ),
            )
        })
    }
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

pub(crate) fn wrong_passphrase_error() -> AppError {
    crypto_error(
        "sync.wrong_passphrase",
        "同步加密口令错误，未应用任何远端数据",
        "Wrong sync encryption passphrase; no remote data was applied.",
    )
}

pub(crate) fn passphrase_required_error() -> AppError {
    crypto_error(
        "sync.passphrase_required",
        "远端同步数据已加密，请先设置同步加密口令",
        "The remote sync data is encrypted; set the sync encryption passphrase first.",
    )
}

/// The local passphrase does not unlock the remote (CCS-404). Uploading
/// would re-key the remote and lock out every other device, so this needs an
/// explicit "re-initialise remote" from the user.
pub(crate) fn passphrase_mismatch_error() -> AppError {
    crypto_error(
        "sync.passphrase_mismatch",
        "本机的同步加密口令无法解锁远端数据，已停止上传，远端未作任何修改。如确需改用本机口令，请选择「重新初始化远端」（其他设备需要改用新口令）。",
        "This device's sync passphrase does not unlock the remote data; nothing was uploaded and the remote is unchanged. To switch the remote to this passphrase, choose \"Re-initialise remote\" (other devices will need the new passphrase).",
    )
}

/// A passphrase is set locally but the remote is plaintext (CCS-403).
pub(crate) fn remote_unencrypted_error() -> AppError {
    crypto_error(
        "sync.remote_unencrypted",
        "已设置同步加密口令，但远端数据未加密，已拒绝下载。请选择「重新初始化远端」以加密方式重新上传本机数据。",
        "A sync passphrase is set but the remote data is not encrypted; the download was refused. Choose \"Re-initialise remote\" to upload this device's data encrypted.",
    )
}

// ─── Passphrase storage ──────────────────────────────────────

fn passphrase_store() -> Arc<dyn SecureTokenStore> {
    crate::auth::open_secret_store(
        "sync-passphrase",
        crate::config::get_app_config_dir().join("sync_passphrase"),
    )
}

#[cfg(test)]
static TEST_PASSPHRASE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The configured sync passphrase, if any.
pub(crate) fn load_passphrase() -> Result<Option<Zeroizing<String>>, AppError> {
    #[cfg(test)]
    {
        Ok(TEST_PASSPHRASE.lock().unwrap().clone().map(Zeroizing::new))
    }
    #[cfg(not(test))]
    {
        passphrase_store()
            .load()
            .map(|v| v.filter(|s| !s.is_empty()).map(Zeroizing::new))
            .map_err(|e| AppError::Message(format!("读取同步口令失败: {e}")))
    }
}

pub(crate) fn validate_passphrase(passphrase: &str) -> Result<(), AppError> {
    if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(AppError::localized(
            "sync.passphrase_too_short",
            format!("同步加密口令至少需要 {MIN_PASSPHRASE_CHARS} 个字符"),
            format!(
                "The sync encryption passphrase needs at least {MIN_PASSPHRASE_CHARS} characters."
            ),
        ));
    }
    Ok(())
}

pub(crate) fn save_passphrase(passphrase: &str) -> Result<(), AppError> {
    validate_passphrase(passphrase)?;
    #[cfg(test)]
    {
        *TEST_PASSPHRASE.lock().unwrap() = Some(passphrase.to_string());
        Ok(())
    }
    #[cfg(not(test))]
    {
        passphrase_store()
            .save(passphrase)
            .map_err(|e| AppError::Message(format!("保存同步口令失败: {e}")))
    }
}

pub(crate) fn clear_passphrase() -> Result<(), AppError> {
    #[cfg(test)]
    {
        *TEST_PASSPHRASE.lock().unwrap() = None;
        Ok(())
    }
    #[cfg(not(test))]
    {
        passphrase_store()
            .delete()
            .map_err(|e| AppError::Message(format!("清除同步口令失败: {e}")))
    }
}

/// Backend used for the passphrase, for the settings UI.
pub(crate) fn passphrase_backend() -> &'static str {
    if cfg!(test) {
        return "file";
    }
    passphrase_store().backend()
}

/// Key material for an upload.
///
/// * no local passphrase: plaintext (encryption turned off on purpose);
/// * remote encrypted: reuse its salt/params when the local passphrase
///   unlocks it so every device keeps working; a mismatch is an error
///   (CCS-404) unless `reinitialize` is set, which mints a fresh salt;
/// * remote plaintext or empty: fresh salt.
pub(crate) fn for_upload(
    remote_encryption: Option<&EncryptionInfo>,
    reinitialize: bool,
) -> Result<Option<SyncCrypto>, AppError> {
    let Some(passphrase) = load_passphrase()? else {
        // Encryption was turned off on this device: upload in plaintext
        // (the settings UI states that later uploads are unencrypted).
        return Ok(None);
    };
    if let Some(info) = remote_encryption {
        if !reinitialize {
            return SyncCrypto::unlock(&passphrase, info)
                .map(Some)
                .map_err(|e| match e {
                    AppError::Localized {
                        key: "sync.wrong_passphrase",
                        ..
                    } => passphrase_mismatch_error(),
                    other => other,
                });
        }
    }
    SyncCrypto::create(&passphrase).map(Some)
}

/// Key material for a download of a manifest with the given `encryption`
/// block (`None` for plaintext remotes).
pub(crate) fn for_download(
    remote_encryption: Option<&EncryptionInfo>,
) -> Result<Option<SyncCrypto>, AppError> {
    let Some(info) = remote_encryption else {
        return Ok(None);
    };
    let passphrase = load_passphrase()?.ok_or_else(passphrase_required_error)?;
    SyncCrypto::unlock(&passphrase, info).map(Some)
}

#[cfg(test)]
pub(crate) fn set_test_passphrase(passphrase: Option<&str>) {
    *TEST_PASSPHRASE.lock().unwrap() = passphrase.map(str::to_string);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fast(passphrase: &str) -> SyncCrypto {
        SyncCrypto::create_with_cost(passphrase, 64, 1, 1).unwrap()
    }

    #[test]
    fn round_trip_and_artifact_binding() {
        let crypto = fast("correct horse battery");
        let sealed = crypto
            .encrypt_artifact("db.sql", b"INSERT secret sk-abc")
            .unwrap();
        assert!(sealed.starts_with(MAGIC));
        assert!(!sealed.windows(6).any(|w| w == b"sk-abc"));
        assert_eq!(
            crypto.decrypt_artifact("db.sql", &sealed).unwrap(),
            b"INSERT secret sk-abc"
        );
        // Swapping artifacts is detected via the AAD.
        assert!(crypto.decrypt_artifact("skills.zip", &sealed).is_err());
        // Tampering is detected.
        let mut tampered = sealed.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(crypto.decrypt_artifact("db.sql", &tampered).is_err());
    }

    #[test]
    fn unlock_verifies_passphrase() {
        let crypto = fast("correct horse battery");
        let sealed = crypto.encrypt_artifact("db.sql", b"data").unwrap();
        let again = SyncCrypto::unlock("correct horse battery", &crypto.info).unwrap();
        assert_eq!(again.decrypt_artifact("db.sql", &sealed).unwrap(), b"data");
        let err = SyncCrypto::unlock("wrong passphrase", &crypto.info).unwrap_err();
        assert!(matches!(err, AppError::Localized { key, .. } if key == "sync.wrong_passphrase"));
    }

    #[test]
    fn rejects_hostile_parameters() {
        let mut info = fast("correct horse battery").info;
        info.m_cost = u32::MAX;
        assert!(SyncCrypto::unlock("correct horse battery", &info).is_err());
        let mut info = fast("correct horse battery").info;
        info.kdf = "scrypt".into();
        assert!(SyncCrypto::unlock("correct horse battery", &info).is_err());
    }

    /// CCS-914: a manifest that lowers the KDF cost below the floor is
    /// rejected before any key is derived.
    #[test]
    fn rejects_weakened_kdf_parameters() {
        let mut info = fast("correct horse battery").info;
        info.m_cost = 8;
        let err = SyncCrypto::unlock("correct horse battery", &info).unwrap_err();
        assert!(err.to_string().contains("out of range"), "{err}");
        let mut info = fast("correct horse battery").info;
        info.t_cost = 0;
        assert!(SyncCrypto::unlock("correct horse battery", &info).is_err());
        let mut info = fast("correct horse battery").info;
        info.p_cost = 0;
        assert!(SyncCrypto::unlock("correct horse battery", &info).is_err());
    }

    /// The production floor equals the defaults every version has written.
    #[test]
    fn production_kdf_floor_matches_the_defaults() {
        assert_eq!(DEFAULT_M_COST_KIB, 19 * 1024);
        assert_eq!(DEFAULT_T_COST, 2);
    }

    #[test]
    fn authenticated_aad_binds_snapshot_and_version() {
        let crypto = fast("correct horse battery");
        let sealed = crypto
            .seal_artifact(4, "snap-a", "bundle.json", b"data")
            .unwrap();
        assert_eq!(
            crypto
                .open_artifact(4, "snap-a", "bundle.json", &sealed)
                .unwrap(),
            b"data"
        );
        // Moved to another snapshot, renamed, or read as another format.
        assert!(crypto
            .open_artifact(4, "snap-b", "bundle.json", &sealed)
            .is_err());
        assert!(crypto
            .open_artifact(4, "snap-a", "db.sql", &sealed)
            .is_err());
        assert!(crypto
            .open_artifact(3, "snap-a", "bundle.json", &sealed)
            .is_err());
        // v3 artifacts keep the legacy AAD (dual-read).
        let legacy = crypto.encrypt_artifact("bundle.json", b"old").unwrap();
        assert_eq!(
            crypto
                .open_artifact(3, "ignored", "bundle.json", &legacy)
                .unwrap(),
            b"old"
        );
    }

    #[test]
    fn manifest_mac_is_keyed_and_verified() {
        let crypto = fast("correct horse battery");
        let mac = crypto.manifest_mac(b"manifest");
        assert!(crypto.verify_manifest_mac(b"manifest", &mac));
        assert!(!crypto.verify_manifest_mac(b"manifest2", &mac));
        assert!(!crypto.verify_manifest_mac(b"manifest", "zz"));
        // Same passphrase and salt: same key; another salt: another key.
        let again = SyncCrypto::unlock("correct horse battery", &crypto.info).unwrap();
        assert!(again.verify_manifest_mac(b"manifest", &mac));
        let other = fast("correct horse battery");
        assert!(!other.verify_manifest_mac(b"manifest", &mac));
    }

    #[test]
    fn short_passphrases_are_rejected() {
        assert!(validate_passphrase("short").is_err());
        assert!(validate_passphrase("long enough").is_ok());
    }
}
