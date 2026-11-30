//! Downloading a pack from a URL (CCS-735): HTTPS only (also for each of at
//! most 3 redirects), no credentials, no local/private hosts (the CCS-311
//! URL rules), 30 s timeout, [`super::MAX_ARCHIVE_BYTES`] cap.

use std::time::Duration;

use futures::StreamExt;

use crate::deeplink::remote_config::validate_config_url;
use crate::error::AppError;

const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: usize = 3;

fn too_large() -> AppError {
    AppError::InvalidInput(format!(
        "Pack exceeds {} MB",
        super::MAX_ARCHIVE_BYTES / 1024 / 1024
    ))
}

pub async fn fetch_pack(raw_url: &str) -> Result<Vec<u8>, AppError> {
    let url = validate_config_url(raw_url)?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error("too many redirects")
            } else if validate_config_url(attempt.url().as_str()).is_err() {
                attempt.error("redirect to a non-HTTPS or local URL")
            } else {
                attempt.follow()
            }
        }))
        .timeout(FETCH_TIMEOUT)
        .build()
        .map_err(|e| AppError::Message(format!("Failed to create HTTP client: {e}")))?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::Message(format!("Failed to download pack: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::Message(format!(
            "Failed to download pack: HTTP {}",
            resp.status()
        )));
    }
    if resp
        .content_length()
        .is_some_and(|len| len as usize > super::MAX_ARCHIVE_BYTES)
    {
        return Err(too_large());
    }
    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|e| AppError::Message(format!("Failed to download pack: {e}")))?;
        if body.len() + chunk.len() > super::MAX_ARCHIVE_BYTES {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn refuses_non_https_and_local_urls() {
        for url in [
            "http://packs.example/a.ccspack",
            "https://127.0.0.1/a.ccspack",
            "https://localhost/a.ccspack",
            "https://user:pw@packs.example/a.ccspack",
        ] {
            assert!(fetch_pack(url).await.is_err(), "{url}");
        }
    }
}
