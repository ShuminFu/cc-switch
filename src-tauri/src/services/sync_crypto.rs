//! Passphrase encryption for sync artifacts (FEAT-12, SYNC-10).
//!
//! Two formats, both XChaCha20-Poly1305 with a key derived from the passphrase
//! with Argon2id (19 MiB, t=2, p=1, the OWASP baseline) and a fresh salt:
//!
//! - **v1** `CCSENC1\0` | salt (16) | nonce (24) | ciphertext — one AEAD
//!   message, so the whole artifact has to be in memory. Still read; written
//!   only while a sync peer cannot read v2.
//! - **v2** (STREAM construction, SYNC-10) `CCSENC2\0` | salt (16) |
//!   nonce prefix (16) | chunk size (u32 LE) | chunks. The plaintext is cut
//!   into fixed-size chunks (the last one may be shorter or empty); each is
//!   sealed on its own with nonce = prefix ‖ chunk counter (u64 BE) and
//!   AAD = header ‖ final-chunk flag. Reordered, dropped, duplicated or
//!   truncated chunks fail the tag check: a stream that ends before the chunk
//!   marked final (e.g. a dropped last chunk) never authenticates. Encryption
//!   and decryption hold two chunks at a time.
//!
//! A wrong passphrase or tampered data fails the AEAD tag check.

use std::io::{Read, Write};
use std::path::Path;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};

use crate::error::AppError;

const MAGIC: &[u8; 8] = b"CCSENC1\0";
const MAGIC_V2: &[u8; 8] = b"CCSENC2\0";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const PREFIX_LEN: usize = 16;
const TAG_LEN: usize = 16;
const HEADER_V2_LEN: usize = 8 + SALT_LEN + PREFIX_LEN + 4;

/// Plaintext bytes per v2 chunk.
pub(crate) const STREAM_CHUNK_SIZE: usize = 64 * 1024;
/// Chunk sizes a v2 header may declare (the header is untrusted input).
const MIN_CHUNK_SIZE: usize = 16;
const MAX_CHUNK_SIZE: usize = 16 * 1024 * 1024;

/// Manifest marker for v1 (single-message) encrypted artifacts.
pub(crate) const ENCRYPTION_SCHEME: &str = "xchacha20poly1305-argon2id-v1";
/// Manifest marker for v2 (chunked, streaming) encrypted artifacts (SYNC-10).
/// Clients that only know v1 refuse it with `sync.encryption_unsupported`.
pub(crate) const ENCRYPTION_SCHEME_V2: &str = "xchacha20poly1305-argon2id-stream-v2";

/// Which format to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scheme {
    V1,
    V2,
}

impl Scheme {
    pub(crate) fn manifest_value(self) -> &'static str {
        match self {
            Scheme::V1 => ENCRYPTION_SCHEME,
            Scheme::V2 => ENCRYPTION_SCHEME_V2,
        }
    }

    /// The scheme named by a manifest's `encryption` field.
    pub(crate) fn from_manifest(value: &str) -> Option<Self> {
        match value {
            ENCRYPTION_SCHEME => Some(Scheme::V1),
            ENCRYPTION_SCHEME_V2 => Some(Scheme::V2),
            _ => None,
        }
    }
}

fn derive_key(passphrase: &str, salt: &[u8]) -> Result<Key, AppError> {
    let params = Params::new(19 * 1024, 2, 1, Some(32))
        .map_err(|e| AppError::Message(format!("argon2 params: {e}")))?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| AppError::Message(format!("argon2: {e}")))?;
    Ok(*Key::from_slice(&key))
}

fn random<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    chacha20poly1305::aead::rand_core::RngCore::fill_bytes(&mut OsRng, &mut out);
    out
}

fn invalid_payload() -> AppError {
    AppError::localized(
        "sync.encrypted_payload_invalid",
        "同步数据不是有效的加密格式",
        "Sync data is not in a valid encrypted format",
    )
}

fn wrong_passphrase() -> AppError {
    AppError::localized(
        "sync.passphrase_wrong",
        "同步口令错误，或远端数据已损坏",
        "Wrong sync passphrase, or the remote data is corrupted",
    )
}

fn io_err(e: std::io::Error) -> AppError {
    AppError::Message(format!("sync encryption I/O: {e}"))
}

#[cfg(test)]
fn is_encrypted(data: &[u8]) -> bool {
    data.starts_with(MAGIC) || data.starts_with(MAGIC_V2)
}

/// v1: one AEAD message (whole plaintext in memory).
pub(crate) fn encrypt(plaintext: &[u8], passphrase: &str) -> Result<Vec<u8>, AppError> {
    let salt: [u8; SALT_LEN] = random();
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

/// Encrypt bytes in the given format.
pub(crate) fn encrypt_with(
    plaintext: &[u8],
    passphrase: &str,
    scheme: Scheme,
) -> Result<Vec<u8>, AppError> {
    match scheme {
        Scheme::V1 => encrypt(plaintext, passphrase),
        Scheme::V2 => {
            let mut out = Vec::with_capacity(plaintext.len() + HEADER_V2_LEN + TAG_LEN * 2);
            encrypt_stream(plaintext, &mut out, passphrase, STREAM_CHUNK_SIZE)?;
            Ok(out)
        }
    }
}

/// Decrypt bytes in either format (detected from the magic).
pub(crate) fn decrypt(data: &[u8], passphrase: &str) -> Result<Vec<u8>, AppError> {
    if data.starts_with(MAGIC_V2) {
        let mut out = Vec::with_capacity(data.len());
        decrypt_stream(data, &mut out, passphrase)?;
        return Ok(out);
    }
    let header = MAGIC.len() + SALT_LEN + NONCE_LEN;
    if !data.starts_with(MAGIC) || data.len() < header {
        return Err(invalid_payload());
    }
    let salt = &data[MAGIC.len()..MAGIC.len() + SALT_LEN];
    let nonce = XNonce::from_slice(&data[MAGIC.len() + SALT_LEN..header]);
    let key = derive_key(passphrase, salt)?;
    XChaCha20Poly1305::new(&key)
        .decrypt(nonce, &data[header..])
        .map_err(|_| wrong_passphrase())
}

/// Read until `buf` is full or the reader is exhausted; returns the length read.
fn read_full<R: Read>(r: &mut R, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match r.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

fn chunk_nonce(prefix: &[u8], counter: u64) -> XNonce {
    let mut nonce = [0u8; NONCE_LEN];
    nonce[..PREFIX_LEN].copy_from_slice(prefix);
    nonce[PREFIX_LEN..].copy_from_slice(&counter.to_be_bytes());
    *XNonce::from_slice(&nonce)
}

fn chunk_aad(header: &[u8], last: bool) -> Vec<u8> {
    let mut aad = Vec::with_capacity(header.len() + 1);
    aad.extend_from_slice(header);
    aad.push(u8::from(last));
    aad
}

/// v2: encrypt `reader` into `writer` chunk by chunk. Returns the bytes written.
pub(crate) fn encrypt_stream<R: Read, W: Write>(
    mut reader: R,
    mut writer: W,
    passphrase: &str,
    chunk_size: usize,
) -> Result<u64, AppError> {
    if !(MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&chunk_size) {
        return Err(AppError::Message(format!(
            "invalid chunk size {chunk_size}"
        )));
    }
    let salt: [u8; SALT_LEN] = random();
    let prefix: [u8; PREFIX_LEN] = random();
    let mut header = Vec::with_capacity(HEADER_V2_LEN);
    header.extend_from_slice(MAGIC_V2);
    header.extend_from_slice(&salt);
    header.extend_from_slice(&prefix);
    header.extend_from_slice(&(chunk_size as u32).to_le_bytes());
    let cipher = XChaCha20Poly1305::new(&derive_key(passphrase, &salt)?);
    writer.write_all(&header).map_err(io_err)?;
    let mut written = header.len() as u64;

    let mut current = vec![0u8; chunk_size];
    let mut next = vec![0u8; chunk_size];
    let mut current_len = read_full(&mut reader, &mut current).map_err(io_err)?;
    let mut counter: u64 = 0;
    loop {
        // A chunk is final when nothing follows it (read one chunk ahead).
        let next_len = if current_len == chunk_size {
            read_full(&mut reader, &mut next).map_err(io_err)?
        } else {
            0
        };
        let last = next_len == 0;
        let sealed = cipher
            .encrypt(
                &chunk_nonce(&prefix, counter),
                Payload {
                    msg: &current[..current_len],
                    aad: &chunk_aad(&header, last),
                },
            )
            .map_err(|_| AppError::Message("encryption failed".into()))?;
        writer.write_all(&sealed).map_err(io_err)?;
        written += sealed.len() as u64;
        if last {
            break;
        }
        std::mem::swap(&mut current, &mut next);
        current_len = next_len;
        counter = counter
            .checked_add(1)
            .ok_or_else(|| AppError::Message("too many chunks".into()))?;
    }
    writer.flush().map_err(io_err)?;
    Ok(written)
}

/// v2: decrypt `reader` into `writer`. The output is only trustworthy once
/// this returns `Ok` (a later chunk can still fail), so write it somewhere
/// temporary. Returns the plaintext length.
pub(crate) fn decrypt_stream<R: Read, W: Write>(
    mut reader: R,
    mut writer: W,
    passphrase: &str,
) -> Result<u64, AppError> {
    let mut header = [0u8; HEADER_V2_LEN];
    if read_full(&mut reader, &mut header).map_err(io_err)? != HEADER_V2_LEN
        || !header.starts_with(MAGIC_V2)
    {
        return Err(invalid_payload());
    }
    let salt = &header[8..8 + SALT_LEN];
    let prefix = &header[8 + SALT_LEN..8 + SALT_LEN + PREFIX_LEN];
    let mut size_bytes = [0u8; 4];
    size_bytes.copy_from_slice(&header[HEADER_V2_LEN - 4..]);
    let chunk_size = u32::from_le_bytes(size_bytes) as usize;
    if !(MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&chunk_size) {
        return Err(invalid_payload());
    }
    let cipher = XChaCha20Poly1305::new(&derive_key(passphrase, salt)?);
    let sealed_size = chunk_size + TAG_LEN;
    let mut current = vec![0u8; sealed_size];
    let mut next = vec![0u8; sealed_size];
    let mut current_len = read_full(&mut reader, &mut current).map_err(io_err)?;
    let mut counter: u64 = 0;
    let mut plain_len: u64 = 0;
    loop {
        if current_len < TAG_LEN {
            // No chunk at all, or a cut-off one.
            return Err(if counter == 0 && current_len == 0 {
                invalid_payload()
            } else {
                wrong_passphrase()
            });
        }
        let next_len = if current_len == sealed_size {
            read_full(&mut reader, &mut next).map_err(io_err)?
        } else {
            0
        };
        let last = next_len == 0;
        let plain = cipher
            .decrypt(
                &chunk_nonce(prefix, counter),
                Payload {
                    msg: &current[..current_len],
                    aad: &chunk_aad(&header, last),
                },
            )
            .map_err(|_| wrong_passphrase())?;
        writer.write_all(&plain).map_err(io_err)?;
        plain_len += plain.len() as u64;
        if last {
            break;
        }
        std::mem::swap(&mut current, &mut next);
        current_len = next_len;
        counter = counter.checked_add(1).ok_or_else(invalid_payload)?;
    }
    writer.flush().map_err(io_err)?;
    Ok(plain_len)
}

/// Which format a file is in (`None` = not encrypted).
fn file_scheme(path: &Path) -> Result<Option<Scheme>, AppError> {
    let mut magic = [0u8; 8];
    let mut f = std::fs::File::open(path).map_err(|e| AppError::io(path, e))?;
    let n = read_full(&mut f, &mut magic).map_err(|e| AppError::io(path, e))?;
    Ok(match &magic[..n] {
        m if m == MAGIC => Some(Scheme::V1),
        m if m == MAGIC_V2 => Some(Scheme::V2),
        _ => None,
    })
}

/// Write `fill`'s output to a temp file next to `path`, then rename it over
/// `path` (only when `fill` succeeds).
fn replace_via_temp(
    path: &Path,
    fill: impl FnOnce(&mut std::io::BufWriter<&std::fs::File>) -> Result<(), AppError>,
) -> Result<(), AppError> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| AppError::io(dir, e))?;
    {
        let mut out = std::io::BufWriter::new(tmp.as_file());
        fill(&mut out)?;
        out.flush().map_err(io_err)?;
    }
    tmp.persist(path).map_err(|e| AppError::io(path, e.error))?;
    Ok(())
}

/// Encrypt a file in place. v2 streams; v1 needs the file in memory.
pub(crate) fn encrypt_file(path: &Path, passphrase: &str, scheme: Scheme) -> Result<(), AppError> {
    match scheme {
        Scheme::V1 => {
            let plain = std::fs::read(path).map_err(|e| AppError::io(path, e))?;
            let sealed = encrypt(&plain, passphrase)?;
            std::fs::write(path, sealed).map_err(|e| AppError::io(path, e))
        }
        Scheme::V2 => {
            let input = std::fs::File::open(path).map_err(|e| AppError::io(path, e))?;
            replace_via_temp(path, |out| {
                encrypt_stream(
                    std::io::BufReader::new(input),
                    out,
                    passphrase,
                    STREAM_CHUNK_SIZE,
                )
                .map(|_| ())
            })
        }
    }
}

/// Decrypt a file in place; the format is detected from its magic. The file is
/// only replaced after the whole stream authenticated.
pub(crate) fn decrypt_file(path: &Path, passphrase: &str) -> Result<(), AppError> {
    match file_scheme(path)? {
        Some(Scheme::V2) => {
            let input = std::fs::File::open(path).map_err(|e| AppError::io(path, e))?;
            replace_via_temp(path, |out| {
                decrypt_stream(std::io::BufReader::new(input), out, passphrase).map(|_| ())
            })
        }
        Some(Scheme::V1) => {
            let sealed = std::fs::read(path).map_err(|e| AppError::io(path, e))?;
            let plain = decrypt(&sealed, passphrase)?;
            std::fs::write(path, plain).map_err(|e| AppError::io(path, e))
        }
        None => Err(invalid_payload()),
    }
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

    fn seal_v2(data: &[u8], chunk: usize) -> Vec<u8> {
        let mut out = Vec::new();
        encrypt_stream(data, &mut out, "pw", chunk).unwrap();
        out
    }

    fn open_v2(sealed: &[u8]) -> Result<Vec<u8>, AppError> {
        let mut out = Vec::new();
        decrypt_stream(sealed, &mut out, "pw")?;
        Ok(out)
    }

    #[test]
    fn v2_round_trips_every_length_around_chunk_boundaries() {
        let chunk = 64;
        for len in [0usize, 1, 63, 64, 65, 128, 129, 1000] {
            let data: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            let sealed = seal_v2(&data, chunk);
            // Empty input is one empty final chunk; an exact multiple ends
            // with a full final chunk.
            let chunks = if len == 0 { 1 } else { len.div_ceil(chunk) };
            assert_eq!(
                sealed.len(),
                HEADER_V2_LEN + len + chunks * TAG_LEN,
                "len {len}"
            );
            assert_eq!(open_v2(&sealed).unwrap(), data, "len {len}");
            assert_eq!(decrypt(&sealed, "pw").unwrap(), data);
            assert!(decrypt(&sealed, "nope").is_err());
        }
    }

    #[test]
    fn v2_detects_tampering_truncation_and_reordering() {
        let chunk = 64;
        let data: Vec<u8> = (0..200u32).map(|i| i as u8).collect(); // 4 chunks: 64,64,64,8
        let sealed = seal_v2(&data, chunk);
        let body = HEADER_V2_LEN;
        let full = chunk + TAG_LEN;
        assert_eq!(sealed.len(), body + 3 * full + 8 + TAG_LEN);

        // Dropped final chunk: the previous one was not sealed as final.
        assert!(open_v2(&sealed[..body + 3 * full]).is_err());
        // Cut inside a chunk, or down to the header only.
        assert!(open_v2(&sealed[..sealed.len() - 1]).is_err());
        assert!(open_v2(&sealed[..body]).is_err());
        assert!(open_v2(&sealed[..body - 1]).is_err());
        // Flipped bit in the body and in the header (bound through the AAD).
        let mut t = sealed.clone();
        t[body + 10] ^= 1;
        assert!(open_v2(&t).is_err());
        let mut t = sealed.clone();
        t[8 + SALT_LEN] ^= 1;
        assert!(open_v2(&t).is_err());
        // Swapped chunks.
        let mut t = sealed.clone();
        let (a, b) = (body..body + full, body + full..body + 2 * full);
        let first = sealed[a.clone()].to_vec();
        t[a].copy_from_slice(&sealed[b.clone()]);
        t[b].copy_from_slice(&first);
        assert!(open_v2(&t).is_err());
        // Extra garbage after the final chunk.
        let mut t = sealed.clone();
        t.extend_from_slice(&[0u8; TAG_LEN + 1]);
        assert!(open_v2(&t).is_err());
        // Oversized declared chunk size is rejected before any allocation.
        let mut t = sealed.clone();
        t[HEADER_V2_LEN - 4..HEADER_V2_LEN].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(open_v2(&t).is_err());
        // The intact stream still opens.
        assert_eq!(open_v2(&sealed).unwrap(), data);
    }

    /// Records the largest single read / write, to show work happens per chunk.
    struct Probe<T> {
        inner: T,
        max_io: usize,
        calls: usize,
    }

    impl<R: Read> Read for Probe<R> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.max_io = self.max_io.max(buf.len());
            self.calls += 1;
            self.inner.read(buf)
        }
    }

    impl<W: Write> Write for Probe<W> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.max_io = self.max_io.max(buf.len());
            self.calls += 1;
            self.inner.write(buf)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.inner.flush()
        }
    }

    #[test]
    fn v2_streams_large_files_chunk_by_chunk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.sql");
        let len = 5 * STREAM_CHUNK_SIZE + 123;
        let data: Vec<u8> = (0..len).map(|i| (i % 97) as u8).collect();
        std::fs::write(&path, &data).unwrap();

        let mut reader = Probe {
            inner: std::fs::File::open(&path).unwrap(),
            max_io: 0,
            calls: 0,
        };
        let mut writer = Probe {
            inner: Vec::new(),
            max_io: 0,
            calls: 0,
        };
        encrypt_stream(&mut reader, &mut writer, "pw", STREAM_CHUNK_SIZE).unwrap();
        assert!(reader.max_io <= STREAM_CHUNK_SIZE);
        assert!(writer.max_io <= STREAM_CHUNK_SIZE + TAG_LEN);
        // header + 6 chunks
        assert_eq!(writer.calls, 7);
        assert_eq!(writer.inner.len(), HEADER_V2_LEN + len + 6 * TAG_LEN);

        let mut out = Probe {
            inner: Vec::new(),
            max_io: 0,
            calls: 0,
        };
        decrypt_stream(writer.inner.as_slice(), &mut out, "pw").unwrap();
        assert!(out.max_io <= STREAM_CHUNK_SIZE);
        assert_eq!(out.calls, 6);
        assert_eq!(out.inner, data);

        // In-place file helpers: v2 and v1 both round-trip and auto-detect.
        for scheme in [Scheme::V2, Scheme::V1] {
            encrypt_file(&path, "pw", scheme).unwrap();
            assert_eq!(file_scheme(&path).unwrap(), Some(scheme));
            assert!(decrypt_file(&path, "wrong").is_err());
            decrypt_file(&path, "pw").unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), data);
        }
        assert!(
            decrypt_file(&path, "pw").is_err(),
            "plaintext is not a payload"
        );
    }
}
