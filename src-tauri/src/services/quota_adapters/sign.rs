//! Built-in request signers for quota adapters.
//!
//! Volcengine OpenAPI signature V4 (AK/SK), the Volcengine variant of AWS
//! SigV4 (see the official `volc-openapi-demos/signature/java/Sign.java`). Two
//! differences make the standard SigV4 (as in `s3.rs`) fail:
//!   1. canonical headers and `SignedHeaders` use the **fixed** order
//!      `host;x-date;x-content-sha256;content-type` (not alphabetical);
//!   2. the algorithm is `HMAC-SHA256` (no `AWS4` prefix), the credential
//!      scope ends in `request` (not `aws4_request`) and the signing key starts
//!      from `HMAC(SK, date)` (no `AWS4` prefix on the secret).
//!
//! The canonical query is sorted by key, as in standard SigV4.

pub(super) const VOLCENGINE_CONTENT_TYPE: &str = "application/json; charset=utf-8";
const VOLCENGINE_SIGNED_HEADERS: &str = "host;x-date;x-content-sha256;content-type";

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    use hmac::{Hmac, Mac};
    type HmacSha256 = Hmac<sha2::Sha256>;
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(data))
}

/// Percent-encode everything outside RFC 3986 unreserved characters.
pub(super) fn uri_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => {
                use std::fmt::Write;
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// Query string sorted by key and encoded; used both for signing and for the
/// request URL, so the two always match.
pub(super) fn canonical_query<'a>(pairs: impl IntoIterator<Item = (&'a str, String)>) -> String {
    let mut pairs: Vec<(&str, String)> = pairs.into_iter().collect();
    pairs.sort_by(|a, b| a.0.cmp(b.0));
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", uri_encode(k), uri_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

pub(super) struct VolcengineRequest<'a> {
    pub access_key_id: &'a str,
    pub secret_access_key: &'a str,
    pub region: &'a str,
    pub service: &'a str,
    pub method: &'a str,
    pub host: &'a str,
    pub path: &'a str,
    pub canonical_query: &'a str,
    pub body: &'a [u8],
}

/// Returns `(Authorization, X-Date, X-Content-Sha256)`. `now` is a parameter
/// so tests are deterministic.
pub(super) fn volcengine_sign(
    req: &VolcengineRequest<'_>,
    now: chrono::DateTime<chrono::Utc>,
) -> (String, String, String) {
    let x_date = now.format("%Y%m%dT%H%M%SZ").to_string();
    let short_date = now.format("%Y%m%d").to_string();
    let x_content_sha256 = sha256_hex(req.body);

    let canonical_headers = format!(
        "host:{}\nx-date:{x_date}\nx-content-sha256:{x_content_sha256}\ncontent-type:{VOLCENGINE_CONTENT_TYPE}\n",
        req.host
    );
    let canonical_request = format!(
        "{}\n{}\n{}\n{canonical_headers}\n{VOLCENGINE_SIGNED_HEADERS}\n{x_content_sha256}",
        req.method, req.path, req.canonical_query
    );

    let credential_scope = format!("{short_date}/{}/{}/request", req.region, req.service);
    let string_to_sign = format!(
        "HMAC-SHA256\n{x_date}\n{credential_scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );

    let k_date = hmac_sha256(req.secret_access_key.as_bytes(), short_date.as_bytes());
    let k_region = hmac_sha256(&k_date, req.region.as_bytes());
    let k_service = hmac_sha256(&k_region, req.service.as_bytes());
    let k_signing = hmac_sha256(&k_service, b"request");
    let signature: String = hmac_sha256(&k_signing, string_to_sign.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();

    let authorization = format!(
        "HMAC-SHA256 Credential={}/{credential_scope}, SignedHeaders={VOLCENGINE_SIGNED_HEADERS}, Signature={signature}",
        req.access_key_id
    );
    (authorization, x_date, x_content_sha256)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ts: &str) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339(ts)
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    fn request<'a>(query: &'a str, region: &'a str) -> VolcengineRequest<'a> {
        VolcengineRequest {
            access_key_id: "AKLTtest",
            secret_access_key: "c2VjcmV0",
            region,
            service: "ark",
            method: "POST",
            host: "open.volcengineapi.com",
            path: "/",
            canonical_query: query,
            body: b"",
        }
    }

    #[test]
    fn canonical_query_is_sorted_and_encoded() {
        let q = canonical_query([
            ("Version", "2024-01-01".to_string()),
            ("Action", "GetAFPUsage".to_string()),
            ("Region", "cn-beijing".to_string()),
        ]);
        assert_eq!(q, "Action=GetAFPUsage&Region=cn-beijing&Version=2024-01-01");
        assert_eq!(uri_encode("a b/c~"), "a%20b%2Fc~");
    }

    /// Recorded from the hand-written signer before FEAT-15 replaced it (also
    /// pinned in the golden tests).
    #[test]
    fn signature_matches_recorded_vector() {
        let q = "Action=GetAFPUsage&Region=cn-beijing&Version=2024-01-01";
        let (auth, x_date, x_content) =
            volcengine_sign(&request(q, "cn-beijing"), at("2024-06-21T08:09:10Z"));
        assert_eq!(x_date, "20240621T080910Z");
        assert_eq!(
            x_content,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            auth,
            "HMAC-SHA256 Credential=AKLTtest/20240621/cn-beijing/ark/request, SignedHeaders=host;x-date;x-content-sha256;content-type, Signature=602b958f5ff7bee6bc1771e72a5a3f093c108d61d1d06270cae59f8f60d9135f"
        );
        // any input change changes the signature
        let (other, _, _) = volcengine_sign(&request(q, "cn-shanghai"), at("2024-06-21T08:09:10Z"));
        assert_ne!(auth, other);
    }
}
