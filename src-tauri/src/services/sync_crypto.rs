//! End-to-end encryption for WebDAV/S3 sync artifacts (FEAT-07).
//!
//! Envelope layout (all versions start with the 7-byte magic):
//!
//! ```text
//! "CCSENC" | version (1 byte) | salt (16) | nonce (24) | ciphertext+tag
//! ```
//!
//! v1: key = Argon2id(passphrase, salt, m=19 MiB, t=2, p=1), cipher =
//! XChaCha20-Poly1305 with the 8-byte header as associated data.
//! Payloads without the magic are legacy plaintext and pass through unchanged.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

use crate::error::AppError;

const MAGIC: &[u8; 6] = b"CCSENC";
const VERSION_V1: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const HEADER_LEN: usize = MAGIC.len() + 1;

/// Whether `data` is an encrypted envelope (any version).
pub fn is_encrypted(data: &[u8]) -> bool {
    data.len() >= HEADER_LEN && data.starts_with(MAGIC)
}

fn derive_key(passphrase: &str, salt: &[u8]) -> Result<[u8; 32], AppError> {
    let params = Params::new(19 * 1024, 2, 1, Some(32))
        .map_err(|e| AppError::Message(format!("argon2 params: {e}")))?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| AppError::Message(format!("argon2: {e}")))?;
    Ok(key)
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    // uuid v4 uses the OS CSPRNG (getrandom); 16 bytes per call.
    for chunk in out.chunks_mut(16) {
        let r = *uuid::Uuid::new_v4().as_bytes();
        chunk.copy_from_slice(&r[..chunk.len()]);
    }
    out
}

/// Encrypt `plain` with `passphrase` into a v1 envelope.
pub fn encrypt(plain: &[u8], passphrase: &str) -> Result<Vec<u8>, AppError> {
    if passphrase.is_empty() {
        return Err(AppError::InvalidInput("sync passphrase is empty".into()));
    }
    let salt = random_bytes::<SALT_LEN>();
    let nonce = random_bytes::<NONCE_LEN>();
    let key = derive_key(passphrase, &salt)?;
    let cipher = XChaCha20Poly1305::new((&key).into());

    let mut header = Vec::with_capacity(HEADER_LEN);
    header.extend_from_slice(MAGIC);
    header.push(VERSION_V1);

    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plain,
                aad: &header,
            },
        )
        .map_err(|_| AppError::Message("sync encryption failed".into()))?;

    let mut out = header;
    out.reserve(SALT_LEN + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypt an envelope. Legacy plaintext (no magic) is returned unchanged.
pub fn decrypt(data: Vec<u8>, passphrase: Option<&str>) -> Result<Vec<u8>, AppError> {
    if !is_encrypted(&data) {
        return Ok(data);
    }
    let version = data[MAGIC.len()];
    if version != VERSION_V1 {
        return Err(AppError::localized(
            "sync.encryption_unsupported_version",
            format!("不支持的同步加密版本 {version}，请升级应用"),
            format!("Unsupported sync encryption version {version}; please update the app"),
        ));
    }
    let passphrase = passphrase.filter(|p| !p.is_empty()).ok_or_else(|| {
        AppError::localized(
            "sync.passphrase_required",
            "远端数据已加密，请先在同步设置中填写加密口令",
            "The remote data is encrypted; enter the sync passphrase in sync settings first",
        )
    })?;
    let body = &data[HEADER_LEN..];
    if body.len() < SALT_LEN + NONCE_LEN + 16 {
        return Err(AppError::Message(
            "encrypted sync payload is truncated".into(),
        ));
    }
    let (salt, rest) = body.split_at(SALT_LEN);
    let (nonce, ciphertext) = rest.split_at(NONCE_LEN);
    let key = derive_key(passphrase, salt)?;
    let cipher = XChaCha20Poly1305::new((&key).into());
    cipher
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad: &data[..HEADER_LEN],
            },
        )
        .map_err(|_| {
            AppError::localized(
                "sync.passphrase_wrong",
                "同步加密口令错误，或远端数据已损坏",
                "Wrong sync passphrase, or the remote data is corrupted",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let plain = b"INSERT INTO providers VALUES ('sk-secret');".to_vec();
        let enc = encrypt(&plain, "correct horse").unwrap();
        assert!(is_encrypted(&enc));
        assert!(!enc.windows(9).any(|w| w == b"sk-secret"));
        assert_eq!(decrypt(enc, Some("correct horse")).unwrap(), plain);
    }

    #[test]
    fn encryption_is_randomized() {
        let a = encrypt(b"same", "p").unwrap();
        let b = encrypt(b"same", "p").unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn wrong_passphrase_gives_clear_error() {
        let enc = encrypt(b"data", "right").unwrap();
        let err = decrypt(enc, Some("wrong")).unwrap_err();
        assert_eq!(err.code(), "sync.passphrase_wrong");
    }

    #[test]
    fn missing_passphrase_is_reported() {
        let enc = encrypt(b"data", "right").unwrap();
        let err = decrypt(enc, None).unwrap_err();
        assert_eq!(err.code(), "sync.passphrase_required");
    }

    #[test]
    fn tampering_is_detected() {
        let mut enc = encrypt(b"data", "p").unwrap();
        let last = enc.len() - 1;
        enc[last] ^= 1;
        assert!(decrypt(enc, Some("p")).is_err());
    }

    #[test]
    fn legacy_plaintext_passes_through() {
        let plain = b"-- plain SQL".to_vec();
        assert_eq!(decrypt(plain.clone(), Some("p")).unwrap(), plain);
        assert_eq!(decrypt(plain.clone(), None).unwrap(), plain);
    }

    #[test]
    fn empty_passphrase_rejected() {
        assert!(encrypt(b"x", "").is_err());
    }
}
