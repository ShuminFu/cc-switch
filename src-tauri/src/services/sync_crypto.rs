//! End-to-end encryption for sync payloads (FEAT-02).
//!
//! The `db.sql` sync artifact contains every provider API key. When the user
//! sets a sync passphrase it is encrypted before upload, so the WebDAV/S3
//! server only ever stores ciphertext.
//!
//! Format: `MAGIC (8) | salt (16) | nonce (24) | XChaCha20-Poly1305 ciphertext`
//! Key: Argon2id(passphrase, salt), 32 bytes.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand_core::{OsRng, RngCore};

use crate::error::AppError;

pub(crate) const MAGIC: &[u8; 8] = b"CCSENC1\0";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const HEADER_LEN: usize = MAGIC.len() + SALT_LEN + NONCE_LEN;

fn err(key: &'static str, message: String) -> AppError {
    AppError::localized(key, message)
}

fn derive_key(passphrase: &str, salt: &[u8]) -> Result<[u8; 32], AppError> {
    // 19 MiB / 2 iterations: OWASP's recommended Argon2id baseline
    let params = Params::new(19 * 1024, 2, 1, Some(32)).map_err(|e| {
        AppError::from(crate::domain_err!(
            crate::services::error::ServiceErrorKind::Crypto,
            "sync.keyDerivationFailed",
            e
        ))
    })?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| {
            AppError::from(crate::domain_err!(
                crate::services::error::ServiceErrorKind::Crypto,
                "sync.keyDerivationFailed",
                e
            ))
        })?;
    Ok(key)
}

/// Whether the payload was produced by [`encrypt`].
pub(crate) fn is_encrypted(bytes: &[u8]) -> bool {
    bytes.len() >= MAGIC.len() && &bytes[..MAGIC.len()] == MAGIC
}

pub(crate) fn encrypt(plaintext: &[u8], passphrase: &str) -> Result<Vec<u8>, AppError> {
    if passphrase.is_empty() {
        return Err(err(
            "sync.crypto.empty_passphrase",
            crate::tr!("sync.crypto.emptyPassphrase"),
        ));
    }
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce);
    let key = derive_key(passphrase, &salt)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    let ciphertext = cipher
        .encrypt(XNonce::from_slice(&nonce), plaintext)
        .map_err(|_| {
            AppError::from(crate::domain_err!(
                crate::services::error::ServiceErrorKind::Crypto,
                "sync.encryptFailed"
            ))
        })?;
    let mut out = Vec::with_capacity(HEADER_LEN + ciphertext.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub(crate) fn decrypt(payload: &[u8], passphrase: Option<&str>) -> Result<Vec<u8>, AppError> {
    if !is_encrypted(payload) || payload.len() < HEADER_LEN {
        return Err(err(
            "sync.crypto.not_encrypted",
            crate::tr!("sync.crypto.notEncrypted"),
        ));
    }
    let Some(passphrase) = passphrase.filter(|p| !p.is_empty()) else {
        return Err(err(
            "sync.crypto.passphrase_required",
            crate::tr!("sync.crypto.passphraseRequired"),
        ));
    };
    let salt = &payload[MAGIC.len()..MAGIC.len() + SALT_LEN];
    let nonce = &payload[MAGIC.len() + SALT_LEN..HEADER_LEN];
    let key = derive_key(passphrase, salt)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    cipher
        .decrypt(XNonce::from_slice(nonce), &payload[HEADER_LEN..])
        .map_err(|_| {
            err(
                "sync.crypto.wrong_passphrase",
                crate::tr!("sync.crypto.wrongPassphrase"),
            )
        })
}

/// Prepare a downloaded artifact: decrypt when encrypted, pass through legacy
/// plaintext payloads unchanged.
pub(crate) fn open_payload(bytes: Vec<u8>, passphrase: Option<&str>) -> Result<Vec<u8>, AppError> {
    if is_encrypted(&bytes) {
        decrypt(&bytes, passphrase)
    } else {
        if passphrase.is_some_and(|p| !p.is_empty()) {
            log::warn!("[Sync] 远端快照未加密（旧版本上传），仍按明文导入；下次上传将加密");
        }
        Ok(bytes)
    }
}

/// Prepare an artifact for upload: encrypt when a passphrase is configured.
pub(crate) fn seal_payload(bytes: Vec<u8>, passphrase: Option<&str>) -> Result<Vec<u8>, AppError> {
    match passphrase.filter(|p| !p.is_empty()) {
        Some(p) => encrypt(&bytes, p),
        None => Ok(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let data = b"-- CC Switch SQLite \xe5\xaf\xbc\xe5\x87\xba\nINSERT INTO providers VALUES ('sk-secret');";
        let sealed = encrypt(data, "correct horse").unwrap();
        assert!(is_encrypted(&sealed));
        assert!(!sealed.windows(9).any(|w| w == b"sk-secret"));
        assert_eq!(decrypt(&sealed, Some("correct horse")).unwrap(), data);
    }

    #[test]
    fn wrong_or_missing_passphrase_fails_cleanly() {
        let sealed = encrypt(b"x", "a").unwrap();
        assert!(decrypt(&sealed, Some("b")).is_err());
        assert!(decrypt(&sealed, None).is_err());
        let mut tampered = sealed.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(decrypt(&tampered, Some("a")).is_err());
    }

    #[test]
    fn legacy_plaintext_passes_through() {
        let plain = b"-- CC Switch".to_vec();
        assert_eq!(open_payload(plain.clone(), Some("p")).unwrap(), plain);
        assert_eq!(seal_payload(plain.clone(), None).unwrap(), plain);
        assert!(is_encrypted(&seal_payload(plain, Some("p")).unwrap()));
    }
}
