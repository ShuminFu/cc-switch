//! Team join links (CL-04):
//! `ccswitch://v1/team?url=<bundle URL>&pubkey=<team public key>&name=<team>`.
//!
//! The link only opens the subscribe dialog with the bundle diff; nothing
//! is subscribed or applied without the member confirming. The bundle URL
//! must be HTTPS (a `file:` URL or absolute path is accepted in development
//! builds only), and the public key must be a valid minisign key (the base64
//! of a minisign public key file, as `tauri signer generate` prints it).
//! Like every link, it may carry an SR-03 `sig`.

use std::collections::HashMap;

use url::Url;

use super::DeepLinkImportRequest;
use crate::error::AppError;

const MAX_NAME_CHARS: usize = 100;

fn invalid(msg: impl Into<String>) -> AppError {
    let msg = msg.into();
    AppError::localized(
        "deeplink.team_invalid",
        format!("团队加入链接无效: {msg}"),
        format!("Invalid team join link: {msg}"),
    )
}

/// Validate the bundle URL of a join link.
pub(crate) fn validate_bundle_url(raw: &str, allow_file: bool) -> Result<String, AppError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(invalid("missing 'url'"));
    }
    if allow_file && (raw.starts_with('/') || std::path::Path::new(raw).is_absolute()) {
        return Ok(raw.to_string());
    }
    let url = Url::parse(raw).map_err(|e| invalid(format!("url: {e}")))?;
    match url.scheme() {
        "https" if url.host_str().is_some_and(|h| !h.is_empty()) => Ok(url.to_string()),
        "file" if allow_file => Ok(url.to_string()),
        other => Err(invalid(format!(
            "the bundle URL must use https (got '{other}')"
        ))),
    }
}

/// Validate a minisign public key (base64 of the key file).
pub(crate) fn validate_public_key(raw: &str) -> Result<String, AppError> {
    // `+` arrives as a space when the link was not percent-encoded.
    let key: String = raw.trim().replace(' ', "+");
    if key.is_empty() {
        return Err(invalid("missing 'pubkey'"));
    }
    crate::services::catalog::validate_public_key(&key)
        .map_err(|e| invalid(format!("pubkey: {e}")))?;
    Ok(key)
}

pub(crate) fn parse_team_deeplink(
    params: &HashMap<String, String>,
    version: String,
    allow_file: bool,
) -> Result<DeepLinkImportRequest, AppError> {
    let url = validate_bundle_url(
        params.get("url").map(String::as_str).unwrap_or_default(),
        allow_file,
    )?;
    let key = validate_public_key(params.get("pubkey").map(String::as_str).unwrap_or_default())?;
    let name = params
        .get("name")
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());
    if name
        .as_ref()
        .is_some_and(|n| n.chars().count() > MAX_NAME_CHARS || n.chars().any(char::is_control))
    {
        return Err(invalid("name is too long or contains control characters"));
    }
    Ok(DeepLinkImportRequest {
        version,
        resource: "team".into(),
        name,
        team_url: Some(url),
        public_key: Some(key),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deeplink::parse_deeplink_url_with_keys;

    const PUBKEY: &str = include_str!("../services/team_fixtures/team.key.pub");

    fn link(url: &str, key: &str, name: &str) -> String {
        let mut u = Url::parse("ccswitch://v1/team").unwrap();
        u.query_pairs_mut()
            .append_pair("url", url)
            .append_pair("pubkey", key)
            .append_pair("name", name);
        u.to_string()
    }

    #[test]
    fn parses_a_valid_join_link() {
        let req = parse_deeplink_url_with_keys(
            &link(
                "https://example.com/team/bundle.json",
                PUBKEY.trim(),
                "Acme",
            ),
            &[],
        )
        .unwrap();
        assert_eq!(req.resource, "team");
        assert_eq!(req.name.as_deref(), Some("Acme"));
        assert_eq!(
            req.team_url.as_deref(),
            Some("https://example.com/team/bundle.json")
        );
        assert_eq!(req.public_key.as_deref(), Some(PUBKEY.trim()));
        assert_eq!(
            req.signature_status,
            Some(crate::deeplink::signature::SignatureStatus::Unsigned)
        );
    }

    #[test]
    fn unencoded_plus_signs_in_the_key_are_restored() {
        let raw = format!(
            "ccswitch://v1/team?url=https%3A%2F%2Fexample.com%2Fb.json&pubkey={}",
            PUBKEY.trim()
        );
        let req = parse_deeplink_url_with_keys(&raw, &[]).unwrap();
        assert_eq!(req.public_key.as_deref(), Some(PUBKEY.trim()));
        assert_eq!(req.name, None);
    }

    #[test]
    fn rejects_non_https_urls() {
        for url in [
            "http://example.com/bundle.json",
            "ftp://example.com/bundle.json",
            "javascript:alert(1)",
            "https://",
            "",
            "not a url",
        ] {
            let err = parse_deeplink_url_with_keys(&link(url, PUBKEY.trim(), "x"), &[])
                .err()
                .unwrap_or_else(|| panic!("{url} was accepted"));
            assert_eq!(err.code(), "deeplink.team_invalid", "{url}");
        }
    }

    #[test]
    fn file_urls_only_in_dev_builds() {
        assert!(validate_bundle_url("file:///tmp/bundle.json", false).is_err());
        assert!(validate_bundle_url("/tmp/bundle.json", false).is_err());
        assert!(validate_bundle_url("file:///tmp/bundle.json", true).is_ok());
        assert!(validate_bundle_url("/tmp/bundle.json", true).is_ok());
        // The parser follows the build type.
        let result =
            parse_deeplink_url_with_keys(&link("file:///tmp/bundle.json", PUBKEY.trim(), "x"), &[]);
        assert_eq!(result.is_ok(), cfg!(debug_assertions));
    }

    #[test]
    fn rejects_malformed_keys() {
        let raw_line = "RWQevbvEEFvtxdP4xJh/3hwz/mBKBH6wk1JFBwdD2zoy/y02oWDYk1DX";
        let truncated = &PUBKEY.trim()[..40];
        for key in ["", "not-base64!!", "aGVsbG8gd29ybGQ=", truncated, raw_line] {
            let err =
                parse_deeplink_url_with_keys(&link("https://example.com/b.json", key, "x"), &[])
                    .err()
                    .unwrap_or_else(|| panic!("{key} was accepted"));
            assert_eq!(err.code(), "deeplink.team_invalid", "{key}");
        }
    }

    #[test]
    fn rejects_overlong_names() {
        let name = "x".repeat(MAX_NAME_CHARS + 1);
        assert!(parse_deeplink_url_with_keys(
            &link("https://example.com/b.json", PUBKEY.trim(), &name),
            &[]
        )
        .is_err());
    }
}
