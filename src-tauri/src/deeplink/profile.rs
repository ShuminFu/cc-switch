//! Project bundle sharing over deep links (FEAT-07).
//!
//! `ccswitch://v1/import?resource=profile&config=<base64 bundle JSON>` carries a
//! secrets-stripped project bundle (see `services/profile_bundle.rs`). The
//! confirmation dialog shows the project name; importing goes through the same
//! `import_bundle` as a bundle file, so nothing touches live configs and MCP
//! servers arrive disabled.

use super::utils::decode_base64_param;
use super::{DeepLinkImportRequest, DeepLinkResource};
use crate::error::AppError;
use crate::services::profile_bundle::{ProfileBundle, BUNDLE_FORMAT};
use base64::Engine;
use std::collections::HashMap;

/// Largest bundle accepted in (or produced for) a link. Links are pasted into chats
/// and browsers; larger projects should be shared as a bundle file instead.
pub const MAX_PROFILE_BUNDLE_BYTES: usize = 64 * 1024;

pub(super) fn parse_profile_deeplink(
    params: &HashMap<String, String>,
    version: String,
    resource: DeepLinkResource,
) -> Result<DeepLinkImportRequest, AppError> {
    let config = params
        .get("config")
        .ok_or_else(|| AppError::InvalidInput("Missing 'config' parameter".to_string()))?;
    let bundle = decode_profile_bundle(config)?;
    Ok(DeepLinkImportRequest {
        version,
        resource,
        name: Some(bundle.name),
        config: Some(config.clone()),
        ..Default::default()
    })
}

/// Decode and sanity-check a bundle carried in a link.
pub fn decode_profile_bundle(raw: &str) -> Result<ProfileBundle, AppError> {
    let bytes = decode_base64_param("config", raw)?;
    if bytes.len() > MAX_PROFILE_BUNDLE_BYTES {
        return Err(AppError::InvalidInput(format!(
            "Profile bundle is too large for a link ({} bytes, limit {MAX_PROFILE_BUNDLE_BYTES})",
            bytes.len()
        )));
    }
    let bundle: ProfileBundle = serde_json::from_slice(&bytes)
        .map_err(|e| AppError::InvalidInput(format!("Invalid profile bundle: {e}")))?;
    if bundle.format != BUNDLE_FORMAT {
        return Err(AppError::InvalidInput(
            "Not a CC Switch profile bundle".to_string(),
        ));
    }
    Ok(bundle)
}

/// Build a share link for an (already secrets-stripped) bundle.
pub fn profile_share_link(bundle: &ProfileBundle) -> Result<String, AppError> {
    let json = serde_json::to_vec(bundle).map_err(|e| AppError::JsonSerialize { source: e })?;
    if json.len() > MAX_PROFILE_BUNDLE_BYTES {
        return Err(AppError::InvalidInput(format!(
            "This project is too large to share as a link ({} bytes, limit {MAX_PROFILE_BUNDLE_BYTES}); export a bundle file instead",
            json.len()
        )));
    }
    let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json);
    let mut url = url::Url::parse("ccswitch://v1/import").expect("static URL parses");
    url.query_pairs_mut()
        .append_pair("resource", "profile")
        .append_pair("config", &encoded);
    Ok(url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::profile::ProfilePayload;
    use crate::services::profile_bundle::BUNDLE_VERSION;

    fn bundle(name: &str) -> ProfileBundle {
        ProfileBundle {
            format: BUNDLE_FORMAT.to_string(),
            version: BUNDLE_VERSION,
            name: name.to_string(),
            payload: ProfilePayload::default(),
            providers: vec![],
            mcp_servers: vec![],
            prompts: vec![],
            skills: vec![],
        }
    }

    #[test]
    fn share_link_round_trips_through_the_parser() {
        let link = profile_share_link(&bundle("Work 项目")).unwrap();
        assert!(link.starts_with("ccswitch://v1/import?resource=profile&config="));
        let request = crate::deeplink::parse_deeplink_url(&link).unwrap();
        assert_eq!(request.resource, DeepLinkResource::Profile);
        assert_eq!(request.name.as_deref(), Some("Work 项目"));
        let decoded = decode_profile_bundle(request.config.as_deref().unwrap()).unwrap();
        assert_eq!(decoded.name, "Work 项目");
    }

    #[test]
    fn rejects_non_bundles_and_oversized_payloads() {
        let not_bundle = base64::engine::general_purpose::STANDARD
            .encode(br#"{"format":"x","version":1,"name":"n","payload":{}}"#);
        assert!(decode_profile_bundle(&not_bundle).is_err());

        let mut big = bundle("big");
        big.name = "x".repeat(MAX_PROFILE_BUNDLE_BYTES + 1);
        assert!(profile_share_link(&big).is_err(), "too large to share");
        let raw =
            base64::engine::general_purpose::STANDARD.encode(serde_json::to_vec(&big).unwrap());
        assert!(decode_profile_bundle(&raw).is_err(), "too large to import");
    }
}
