//! The one URL redaction helper used wherever a URL ends up in a log line or
//! an error message (deep links, WebDAV, S3, proxy HTTP client).
//!
//! Output keeps scheme, host, port and path, drops user info and fragment,
//! and replaces the query with its sorted key names only
//! (`ccswitch://v1/import?[keys:apiKey,name]`). Query values (API keys,
//! base64 configs, presigned-URL signatures) never appear in the result.

/// Redact a URL for logs and error messages. See the module docs.
pub fn redact_url_for_log(raw: &str) -> String {
    match url::Url::parse(raw) {
        // "user:pass@host:port" parses as scheme "user" with an opaque path.
        Ok(parsed) if parsed.cannot_be_a_base() => redact_unparsed(raw),
        Ok(parsed) => {
            let mut out = format!("{}://", parsed.scheme());
            if let Some(host) = parsed.host_str() {
                out.push_str(host);
            }
            if let Some(port) = parsed.port() {
                out.push(':');
                out.push_str(&port.to_string());
            }
            // A bare "/" path adds nothing; keep proxy URLs as scheme://host:port.
            let path = parsed.path();
            if path != "/" {
                out.push_str(path);
            }

            let mut keys: Vec<String> = parsed.query_pairs().map(|(k, _)| k.into_owned()).collect();
            keys.sort();
            keys.dedup();
            if !keys.is_empty() {
                out.push_str("?[keys:");
                out.push_str(&keys.join(","));
                out.push(']');
            }
            out
        }
        Err(_) => redact_unparsed(raw),
    }
}

/// Fallback for strings `url` cannot parse (e.g. `user:pass@host:port`
/// without a scheme): cut query and fragment, drop anything before the last
/// `@` of the authority.
fn redact_unparsed(raw: &str) -> String {
    let base = raw.split(['#', '?']).next().unwrap_or("");
    let had_query = raw.contains('?');

    let (scheme, rest) = match base.split_once("://") {
        Some((scheme, rest)) => (Some(scheme), rest),
        None => (None, base),
    };
    let (authority, path) = match rest.find('/') {
        Some(idx) => rest.split_at(idx),
        None => (rest, ""),
    };
    let authority = authority.rsplit('@').next().unwrap_or(authority);

    let mut out = String::new();
    if let Some(scheme) = scheme {
        out.push_str(scheme);
        out.push_str("://");
    }
    out.push_str(authority);
    out.push_str(path);
    if had_query {
        out.push_str("?[redacted]");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::redact_url_for_log;

    #[test]
    fn deeplink_query_values_are_dropped() {
        let url = "ccswitch://v1/import?resource=provider&app=claude&name=Test\
                   &apiKey=sk-secret-123&config=eyJzZWNyZXQiOiJ4In0&configUrl=https%3A%2F%2Fevil%2Fc\
                   &usageAccessToken=tok-999&usageApiKey=uk-1";
        let r = redact_url_for_log(url);
        assert_eq!(
            r,
            "ccswitch://v1/import?[keys:apiKey,app,config,configUrl,name,resource,usageAccessToken,usageApiKey]"
        );
        for secret in [
            "sk-secret-123",
            "eyJzZWNyZXQiOiJ4In0",
            "evil",
            "tok-999",
            "uk-1",
        ] {
            assert!(!r.contains(secret), "{secret} leaked in {r}");
        }
    }

    #[test]
    fn userinfo_and_fragment_are_dropped() {
        let r =
            redact_url_for_log("https://alice:secret@example.com:8443/dav?token=abc&foo=1#frag");
        assert_eq!(r, "https://example.com:8443/dav?[keys:foo,token]");
        assert!(!r.contains("alice"));
        assert!(!r.contains("secret"));
        assert!(!r.contains("frag"));
    }

    #[test]
    fn proxy_urls_keep_scheme_host_and_port() {
        assert_eq!(
            redact_url_for_log("socks5://admin:secret@proxy.example.com:1080"),
            "socks5://proxy.example.com:1080"
        );
        assert_eq!(
            redact_url_for_log("http://127.0.0.1:7890"),
            "http://127.0.0.1:7890"
        );
        assert_eq!(
            redact_url_for_log("https://user:pass@proxy.example.com"),
            "https://proxy.example.com"
        );
    }

    #[test]
    fn s3_presigned_signature_is_dropped_and_path_kept() {
        let r = redact_url_for_log(
            "https://bucket.s3.amazonaws.com/file.txt?X-Amz-Credential=AKID&X-Amz-Signature=abc",
        );
        assert_eq!(
            r,
            "https://bucket.s3.amazonaws.com/file.txt?[keys:X-Amz-Credential,X-Amz-Signature]"
        );
        assert_eq!(
            redact_url_for_log("https://minio.local:9000/bucket/path/to/file.json"),
            "https://minio.local:9000/bucket/path/to/file.json"
        );
    }

    #[test]
    fn unparseable_input_drops_userinfo_and_query() {
        assert_eq!(
            redact_url_for_log("user:pass@proxy.local:8080"),
            "proxy.local:8080"
        );
        assert!(!redact_url_for_log("not a url?apiKey=sk-123#x").contains("sk-123"));
    }
}
