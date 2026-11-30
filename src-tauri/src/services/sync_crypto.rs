//! Passphrase encryption for sync artifacts (FEAT-12).
//!
//! Format: `CCSENC1\0` | salt (16) | nonce (24) | XChaCha20-Poly1305 ciphertext.
//! The key is derived from the passphrase with Argon2id (19 MiB, t=2, p=1,
//! the OWASP baseline). A wrong passphrase or tampered data fails the AEAD tag check.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};

use crate::error::AppError;

const MAGIC: &[u8; 8] = b"CCSENC1\0";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;

/// Manifest marker for encrypted artifacts.
pub(crate) const ENCRYPTION_SCHEME: &str = "xchacha20poly1305-argon2id-v1";

fn derive_key(passphrase: &str, salt: &[u8]) -> Result<Key, AppError> {
    let params = Params::new(19 * 1024, 2, 1, Some(32))
        .map_err(|e| AppError::Message(format!("argon2 params: {e}")))?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| AppError::Message(format!("argon2: {e}")))?;
    Ok(*Key::from_slice(&key))
}

pub(crate) fn is_encrypted(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}

pub(crate) fn encrypt(plaintext: &[u8], passphrase: &str) -> Result<Vec<u8>, AppError> {
    let mut salt = [0u8; SALT_LEN];
    chacha20poly1305::aead::rand_core::RngCore::fill_bytes(&mut OsRng, &mut salt);
    let key = derive_key(passphrase, &salt)?;
    let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
    let ciphertext = XChaCha20Poly1305::new(&key)
        .encrypt(&nonce, plaintext)
        .map_err(|_| AppError::Message("encryption failed".into()))?;
    let mut out = Vec::with_capacity(MAGIC.len() + SALT_LEN + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub(crate) fn decrypt(data: &[u8], passphrase: &str) -> Result<Vec<u8>, AppError> {
    let header = MAGIC.len() + SALT_LEN + NONCE_LEN;
    if !is_encrypted(data) || data.len() < header {
        return Err(AppError::localized(
            "sync.encrypted_payload_invalid",
            "同步数据不是有效的加密格式",
            "Sync data is not in a valid encrypted format",
        ));
    }
    let salt = &data[MAGIC.len()..MAGIC.len() + SALT_LEN];
    let nonce = XNonce::from_slice(&data[MAGIC.len() + SALT_LEN..header]);
    let key = derive_key(passphrase, salt)?;
    XChaCha20Poly1305::new(&key)
        .decrypt(nonce, &data[header..])
        .map_err(|_| {
            AppError::localized(
                "sync.passphrase_wrong",
                "同步口令错误，或远端数据已损坏",
                "Wrong sync passphrase, or the remote data is corrupted",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_a_wrong_passphrase() {
        let data = b"INSERT INTO providers VALUES ('sk-secret');".repeat(100);
        let sealed = encrypt(&data, "correct horse").unwrap();
        assert!(is_encrypted(&sealed));
        assert!(
            !sealed.windows(9).any(|w| w == b"sk-secret"),
            "plaintext must not leak"
        );
        assert_eq!(decrypt(&sealed, "correct horse").unwrap(), data);
        assert!(decrypt(&sealed, "wrong").is_err());

        // Fresh salt + nonce every time.
        assert_ne!(sealed, encrypt(&data, "correct horse").unwrap());

        // Tampering is detected.
        let mut tampered = sealed.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(decrypt(&tampered, "correct horse").is_err());
        assert!(decrypt(b"plain", "x").is_err());
    }
}
