//! Parsed-host matching for vendor and managed-account URLs (CCS-041).
//!
//! Deciding by `url.contains("vendor.com")` also matches
//! `https://vendor.com.evil.example`, `https://relay.example/vendor.com` or
//! `https://relay.example/?vendor.com`, and sends the user's vendor key (or a
//! managed GitHub Copilot token) to whoever owns that URL. These helpers parse
//! the URL the same way the HTTP client does (WHATWG, via the `url` crate, so
//! `\`, userinfo and percent-encoding are handled like the request will be) and
//! compare the host on DNS label boundaries.

/// The host `github.com` Copilot accounts send requests to, and its
/// subdomains (`api.githubcopilot.com`, `api.business.githubcopilot.com`, …).
pub(crate) const COPILOT_DOMAIN: &str = "githubcopilot.com";

/// Parse `url` as the HTTP client would. A value without a scheme (users paste
/// `api.example.com/v1`) is parsed as `https://<value>`.
fn parse(url: &str) -> Option<url::Url> {
    let raw = url.trim();
    if raw.is_empty() {
        return None;
    }
    let parsed = if raw.contains("://") {
        url::Url::parse(raw).ok()?
    } else {
        url::Url::parse(&format!("https://{raw}")).ok()?
    };
    Some(parsed)
}

/// Lowercased host of `url` without a trailing dot; `None` when it does not
/// parse or has no host.
pub(crate) fn url_host(url: &str) -> Option<String> {
    let parsed = parse(url)?;
    let host = parsed
        .host_str()?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// Whether `host` is `domain` or a subdomain of it.
pub(crate) fn host_is_or_under(host: &str, domain: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let domain = domain
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    !domain.is_empty() && (host == domain || host.ends_with(&format!(".{domain}")))
}

/// Whether the host of `url` is `domain` or a subdomain of it.
pub(crate) fn url_host_is(url: &str, domain: &str) -> bool {
    url_host(url).is_some_and(|host| host_is_or_under(&host, domain))
}

/// Whether the host of `url` is `domain` (or a subdomain) and its path is
/// `path_prefix` or below it (matched on `/` segment boundaries).
pub(crate) fn url_matches(url: &str, domain: &str, path_prefix: &str) -> bool {
    let Some(parsed) = parse(url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if !host_is_or_under(host, domain) {
        return false;
    }
    let prefix = path_prefix.trim_end_matches('/');
    let path = parsed.path().to_ascii_lowercase();
    prefix.is_empty()
        || path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether `url` is a GitHub Copilot API endpoint on github.com
/// (`*.githubcopilot.com`).
pub(crate) fn is_copilot_url(url: &str) -> bool {
    url_host_is(url, COPILOT_DOMAIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_is_parsed_like_the_http_client() {
        assert_eq!(
            url_host("https://User@API.Example.com.:8443/v1?x=1").as_deref(),
            Some("api.example.com")
        );
        assert_eq!(
            url_host("api.example.com/v1").as_deref(),
            Some("api.example.com")
        );
        assert_eq!(url_host("").as_deref(), None);
        assert_eq!(url_host("https://").as_deref(), None);
        // WHATWG treats `\` as `/` for http(s): the host is evil.example.
        assert_eq!(
            url_host("https://evil.example\\@api.githubcopilot.com").as_deref(),
            Some("evil.example")
        );
    }

    #[test]
    fn copilot_hosts_match_only_by_parsed_host() {
        for ok in [
            "https://githubcopilot.com",
            "https://api.githubcopilot.com",
            "https://api.githubcopilot.com/chat/completions",
            "https://API.Business.GithubCopilot.com.",
            "api.individual.githubcopilot.com",
        ] {
            assert!(is_copilot_url(ok), "{ok}");
        }
        for bad in [
            // look-alike suffix
            "https://githubcopilot.com.evil.example",
            "https://githubcopilot.com.evil.example/",
            "https://evilgithubcopilot.com",
            // path
            "https://relay.example/githubcopilot.com",
            "https://relay.example/v1/api.githubcopilot.com/x",
            // query and fragment
            "https://relay.example/v1?githubcopilot.com",
            "https://relay.example/v1?u=https://api.githubcopilot.com",
            "https://relay.example/#githubcopilot.com",
            // userinfo
            "https://api.githubcopilot.com@evil.example",
            "https://api.githubcopilot.com:pw@evil.example/v1",
            "https://evil.example\\@api.githubcopilot.com",
            // garbage
            "",
            "not a url at all",
        ] {
            assert!(!is_copilot_url(bad), "{bad}");
        }
    }

    #[test]
    fn path_prefix_is_matched_on_segment_boundaries() {
        assert!(url_matches(
            "https://opencode.ai/zen/go",
            "opencode.ai",
            "/zen/go"
        ));
        assert!(url_matches(
            "https://opencode.ai/zen/go/v1",
            "opencode.ai",
            "/zen/go"
        ));
        assert!(!url_matches(
            "https://opencode.ai/zen/gox",
            "opencode.ai",
            "/zen/go"
        ));
        assert!(!url_matches(
            "https://opencode.ai/zen/v1",
            "opencode.ai",
            "/zen/go"
        ));
        assert!(!url_matches(
            "https://relay.example/opencode.ai/zen/go",
            "opencode.ai",
            "/zen/go"
        ));
        assert!(!url_matches(
            "https://opencode.ai.evil.example/zen/go",
            "opencode.ai",
            "/zen/go"
        ));
    }
}
