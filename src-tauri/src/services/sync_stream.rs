//! Streaming helpers for sync artifacts (SYNC-10).
//!
//! Large artifacts (`skills.zip`) are uploaded from and downloaded to temp files
//! in fixed-size chunks with an incremental SHA-256, so peak memory stays near
//! the chunk size instead of the artifact size.

use std::path::{Path, PathBuf};

use futures::{Stream, StreamExt};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::AppError;

pub(crate) const CHUNK_SIZE: usize = 64 * 1024;

/// SHA-256 (hex) and size of a file, read in chunks.
pub(crate) fn sha256_file(path: &Path) -> Result<(String, u64), AppError> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| AppError::io(path, e))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut size = 0u64;
    loop {
        let n = file.read(&mut buf).map_err(|e| AppError::io(path, e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        size += n as u64;
    }
    Ok((format!("{:x}", hasher.finalize()), size))
}

/// A request body that streams `path` in chunks; the file is opened lazily so the
/// body can be rebuilt for each retry attempt.
pub(crate) fn file_body(path: &Path) -> reqwest::Body {
    reqwest::Body::wrap_stream(file_chunks(path.to_path_buf()))
}

fn file_chunks(path: PathBuf) -> impl Stream<Item = std::io::Result<Vec<u8>>> + Send + 'static {
    futures::stream::unfold(
        (None::<tokio::fs::File>, path, false),
        |(file, path, done)| async move {
            if done {
                return None;
            }
            let mut file = match file {
                Some(f) => f,
                None => match tokio::fs::File::open(&path).await {
                    Ok(f) => f,
                    Err(e) => return Some((Err(e), (None, path, true))),
                },
            };
            let mut buf = vec![0u8; CHUNK_SIZE];
            match file.read(&mut buf).await {
                Ok(0) => None,
                Ok(n) => {
                    buf.truncate(n);
                    Some((Ok(buf), (Some(file), path, false)))
                }
                Err(e) => Some((Err(e), (None, path, true))),
            }
        },
    )
}

/// Write a response body to `dest` chunk by chunk, enforcing `max_bytes`.
/// Returns the SHA-256 (hex) and size of what was written.
pub(crate) async fn stream_to_file(
    resp: reqwest::Response,
    dest: &Path,
    max_bytes: u64,
    too_large: impl Fn() -> AppError,
) -> Result<(String, u64), AppError> {
    let mut file = tokio::fs::File::create(dest)
        .await
        .map_err(|e| AppError::io(dest, e))?;
    let mut hasher = Sha256::new();
    let mut size = 0u64;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| {
            AppError::localized(
                "sync.response_read_failed",
                format!("读取远端响应失败: {e}"),
                format!("Failed to read remote response: {e}"),
            )
        })?;
        size += chunk.len() as u64;
        if size > max_bytes {
            return Err(too_large());
        }
        hasher.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(|e| AppError::io(dest, e))?;
    }
    file.flush().await.map_err(|e| AppError::io(dest, e))?;
    Ok((format!("{:x}", hasher.finalize()), size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_hash_matches_in_memory_hash() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        let data: Vec<u8> = (0..(CHUNK_SIZE * 3 + 17))
            .map(|i| (i % 251) as u8)
            .collect();
        std::fs::write(&path, &data).unwrap();
        let (hex, size) = sha256_file(&path).unwrap();
        assert_eq!(size, data.len() as u64);
        assert_eq!(hex, crate::services::sync_protocol::sha256_hex(&data));
    }

    #[tokio::test]
    async fn chunk_stream_reproduces_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("b.bin");
        let data: Vec<u8> = (0..(CHUNK_SIZE * 2 + 5)).map(|i| (i % 7) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        let chunks: Vec<_> = file_chunks(path).collect().await;
        assert!(chunks
            .iter()
            .all(|c| c.as_ref().unwrap().len() <= CHUNK_SIZE));
        let joined: Vec<u8> = chunks.into_iter().flat_map(|c| c.unwrap()).collect();
        assert_eq!(joined, data);
    }
}
