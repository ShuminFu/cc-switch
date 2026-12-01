//! Signing team bundles inside the app (CL-05).
//!
//! A team admin generates an Ed25519 key pair once. The 32-byte secret
//! seed is encrypted with the admin's passphrase (Argon2id +
//! XChaCha20-Poly1305, as sync artifacts) and stored in the OS keychain;
//! `team-signing-key.json` in the app folder holds only the keychain
//! reference, the key id and the public key. Nothing of it is synced.
//!
//! Signatures use the minisign format with the prehashed `ED` algorithm
//! (BLAKE2b-512), so they verify with [`crate::services::catalog::verify`],
//! `minisign -V` and `tauri signer`. Files are written the way `tauri signer
//! sign` writes them: `<bundle>.sig` holds the base64 of the minisign
//! signature file, and the public key is the base64 of the minisign public
//! key file.

use std::path::{Path, PathBuf};

use base64::Engine;
use blake2::Digest;
use ring::rand::SecureRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde::{Deserialize, Serialize};

use crate::error::AppError;

const FILE_NAME: &str = "team-signing-key.json";
const KEYCHAIN_ACCOUNT: &str = "team/signing_key";
const MIN_PASSPHRASE: usize = 8;

/// What the UI shows about the key (never the secret).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct TeamSigningKey {
    /// Base64 of the minisign public key file (what members paste or get
    /// in a join link).
    pub public_key: String,
    /// The `RW…` line of the public key (for `minisign -P`).
    pub public_key_line: String,
    /// Key id as minisign prints it (16 hex digits).
    pub key_id: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredKey {
    #[serde(flatten)]
    info: TeamSigningKey,
    /// Keychain reference to the base64 of the passphrase-encrypted seed
    /// (the encrypted value itself when no keychain is available).
    secret: String,
}

fn path() -> PathBuf {
    crate::config::get_app_config_dir().join(FILE_NAME)
}

fn b64() -> &'static base64::engine::GeneralPurpose {
    &base64::engine::general_purpose::STANDARD
}

fn err(key: &'static str, zh: impl Into<String>, en: impl Into<String>) -> AppError {
    AppError::localized(key, zh, en)
}

fn read_stored() -> Option<StoredKey> {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

pub fn key_info() -> Option<TeamSigningKey> {
    read_stored().map(|k| k.info)
}

/// minisign shows key ids as the little-endian u64 in hex.
fn key_id_hex(id: &[u8; 8]) -> String {
    id.iter().rev().map(|b| format!("{b:02X}")).collect()
}

fn public_key_text(id: &[u8; 8], pk: &[u8]) -> (String, String) {
    let mut bytes = b"Ed".to_vec();
    bytes.extend_from_slice(id);
    bytes.extend_from_slice(pk);
    let line = b64().encode(bytes);
    let file = format!(
        "untrusted comment: minisign public key {}\n{line}\n",
        key_id_hex(id)
    );
    (line, file)
}

/// Create (or, with `replace`, re-create) the team key pair.
pub fn generate(passphrase: &str, replace: bool) -> Result<TeamSigningKey, AppError> {
    if passphrase.chars().count() < MIN_PASSPHRASE {
        return Err(err(
            "team.signing_passphrase_too_short",
            "签名密钥口令至少需要 8 个字符",
            "The signing key passphrase needs at least 8 characters.",
        ));
    }
    if let Some(old) = read_stored() {
        if !replace {
            return Err(err(
                "team.signing_key_exists",
                "已存在团队签名密钥",
                "A team signing key already exists.",
            ));
        }
        crate::secrets::forget(&old.secret);
    }
    let rng = ring::rand::SystemRandom::new();
    let mut seed = [0u8; 32];
    let mut id = [0u8; 8];
    rng.fill(&mut seed)
        .and_then(|_| rng.fill(&mut id))
        .map_err(|_| AppError::Message("no secure random source".into()))?;
    let pair = Ed25519KeyPair::from_seed_unchecked(&seed)
        .map_err(|e| AppError::Message(format!("key generation failed: {e}")))?;
    let (line, file) = public_key_text(&id, pair.public_key().as_ref());
    let mut secret_plain = id.to_vec();
    secret_plain.extend_from_slice(&seed);
    let sealed = super::super::sync_crypto::encrypt(&secret_plain, passphrase)?;
    let secret = crate::secrets::protect_str(KEYCHAIN_ACCOUNT, &b64().encode(sealed));
    let info = TeamSigningKey {
        public_key: b64().encode(file.as_bytes()),
        public_key_line: line,
        key_id: key_id_hex(&id),
        created_at: chrono::Utc::now().timestamp_millis(),
    };
    let stored = StoredKey {
        info: info.clone(),
        secret,
    };
    let json =
        serde_json::to_vec_pretty(&stored).map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write(&path(), &json)?;
    Ok(info)
}

/// Remove the key pair (keychain entry and file).
pub fn delete() -> Result<(), AppError> {
    if let Some(old) = read_stored() {
        crate::secrets::forget(&old.secret);
    }
    match std::fs::remove_file(path()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(AppError::io(path(), e)),
    }
}

fn unlock(passphrase: &str) -> Result<([u8; 8], Ed25519KeyPair), AppError> {
    let stored = read_stored().ok_or_else(|| {
        err(
            "team.signing_key_missing",
            "尚未生成团队签名密钥",
            "No team signing key has been generated yet.",
        )
    })?;
    let sealed = crate::secrets::reveal_str(&stored.secret);
    if crate::secrets::is_ref(&sealed) {
        return Err(err(
            "team.signing_key_unavailable",
            "无法从系统钥匙串读取团队签名密钥",
            "The team signing key could not be read from the keychain.",
        ));
    }
    let sealed = b64()
        .decode(sealed.trim())
        .map_err(|e| AppError::Message(format!("team signing key is damaged: {e}")))?;
    let plain = super::super::sync_crypto::decrypt(sealed, Some(passphrase)).map_err(|_| {
        err(
            "team.signing_passphrase_wrong",
            "签名密钥口令不正确",
            "The signing key passphrase is wrong.",
        )
    })?;
    if plain.len() != 40 {
        return Err(AppError::Message("team signing key is damaged".into()));
    }
    let mut id = [0u8; 8];
    id.copy_from_slice(&plain[..8]);
    let pair = Ed25519KeyPair::from_seed_unchecked(&plain[8..])
        .map_err(|e| AppError::Message(format!("team signing key is damaged: {e}")))?;
    Ok((id, pair))
}

/// The minisign signature file (text) for `data`.
pub(crate) fn sign_text(
    id: &[u8; 8],
    pair: &Ed25519KeyPair,
    data: &[u8],
    file_name: &str,
) -> String {
    let hash = blake2::Blake2b512::digest(data);
    let sig = pair.sign(&hash);
    let mut line = b"ED".to_vec();
    line.extend_from_slice(id);
    line.extend_from_slice(sig.as_ref());
    // Tabs and newlines would break the one-line trusted comment.
    let file_name: String = file_name
        .chars()
        .map(|c| if c.is_control() { '_' } else { c })
        .collect();
    let comment = format!(
        "timestamp:{}\tfile:{file_name}",
        chrono::Utc::now().timestamp()
    );
    let mut global_msg = sig.as_ref().to_vec();
    global_msg.extend_from_slice(comment.as_bytes());
    let global = pair.sign(&global_msg);
    format!(
        "untrusted comment: signature from cc-switch team key {}\n{}\ntrusted comment: {comment}\n{}\n",
        key_id_hex(id),
        b64().encode(line),
        b64().encode(global.as_ref())
    )
}

/// Sign `data`; returns the `.sig` content (base64 of the minisign
/// signature file, like `tauri signer sign`).
pub fn sign(data: &[u8], passphrase: &str, file_name: &str) -> Result<String, AppError> {
    let (id, pair) = unlock(passphrase)?;
    Ok(b64().encode(sign_text(&id, &pair, data, file_name)))
}

/// Write `text` to `path` and its signature to `<path>.sig`.
pub fn write_signed(path: &Path, text: &str, passphrase: &str) -> Result<PathBuf, AppError> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let sig = sign(text.as_bytes(), passphrase, &name)?;
    let mut sig_path = path.as_os_str().to_owned();
    sig_path.push(".sig");
    let sig_path = PathBuf::from(sig_path);
    crate::config::atomic_write(path, text.as_bytes())?;
    crate::config::atomic_write(&sig_path, sig.as_bytes())?;
    Ok(sig_path)
}

/// Sign an existing bundle file (e.g. one an admin edited by hand to add a
/// policy). The file must pass the member-side checks first.
pub fn sign_file(path: &Path, passphrase: &str) -> Result<PathBuf, AppError> {
    let text = std::fs::read_to_string(path).map_err(|e| AppError::io(path, e))?;
    super::parse_bundle(text.as_bytes())?;
    write_signed(path, &text, passphrase)
}
