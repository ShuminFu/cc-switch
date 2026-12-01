//! Per-provider outbound proxy and CA bundle (RT-07).
//!
//! By default every upstream request uses the global proxy setting
//! (`http_client::init`) and the built-in trust roots. A provider may
//! instead pin its own upstream proxy (`outboundProxy`: an http/https/socks5
//! URL, or `direct`) and trust extra CA certificates from a PEM file
//! (`caBundle`), so a corporate gateway behind a TLS-inspecting proxy and a
//! public provider can be used side by side. Each distinct setting gets one
//! pooled reqwest client (`http_client::client_for`) and its own raw
//! connection pool key and TLS connector (`hyper_client`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::provider::Provider;
use crate::proxy::ProxyError;

/// Which upstream proxy a request uses.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum ProxyChoice {
    /// The global proxy setting (or the system proxy).
    #[default]
    Global,
    /// No proxy at all, whatever the global setting.
    Direct,
    /// This proxy URL.
    Url(String),
}

/// The outbound network settings of one provider.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct OutboundRoute {
    pub proxy: ProxyChoice,
    /// Path of a PEM bundle with extra trusted CA certificates.
    pub ca_bundle: Option<String>,
}

/// Value of `outboundProxy` that bypasses every proxy.
pub const DIRECT: &str = "direct";

impl OutboundRoute {
    pub fn for_provider(provider: &Provider) -> Self {
        let meta = provider.meta.as_ref();
        let proxy = match meta
            .and_then(|m| m.outbound_proxy.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            None => ProxyChoice::Global,
            Some(s) if s.eq_ignore_ascii_case(DIRECT) => ProxyChoice::Direct,
            Some(url) => ProxyChoice::Url(url.to_string()),
        };
        let ca_bundle = meta
            .and_then(|m| m.ca_bundle.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Self { proxy, ca_bundle }
    }

    /// Global proxy and built-in roots: the shared clients apply.
    pub fn is_default(&self) -> bool {
        self.proxy == ProxyChoice::Global && self.ca_bundle.is_none()
    }

    /// The proxy URL to use (`None` = connect directly).
    pub fn proxy_url(&self) -> Option<String> {
        match &self.proxy {
            ProxyChoice::Global => crate::proxy::http_client::get_current_proxy_url(),
            ProxyChoice::Direct => None,
            ProxyChoice::Url(url) => Some(url.clone()),
        }
    }

    /// SOCKS proxies only work on the reqwest path.
    pub fn is_socks(&self) -> bool {
        self.proxy_url()
            .is_some_and(|u| u.trim_start().to_ascii_lowercase().starts_with("socks5"))
    }
}

/// Validate the RT-07 fields of a provider before it is saved.
pub fn validate(outbound_proxy: Option<&str>, ca_bundle: Option<&str>) -> Result<(), String> {
    if let Some(url) = outbound_proxy.map(str::trim).filter(|s| !s.is_empty()) {
        if !url.eq_ignore_ascii_case(DIRECT) {
            let parsed = url::Url::parse(url).map_err(|e| format!("invalid proxy URL: {e}"))?;
            if !["http", "https", "socks5", "socks5h"].contains(&parsed.scheme()) {
                return Err(format!("unsupported proxy scheme '{}'", parsed.scheme()));
            }
        }
    }
    if let Some(path) = ca_bundle.map(str::trim).filter(|s| !s.is_empty()) {
        load_ca_certs(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Read the certificates of a PEM bundle (DER form).
pub fn load_ca_certs(
    path: &str,
) -> Result<Vec<rustls::pki_types::CertificateDer<'static>>, ProxyError> {
    use rustls::pki_types::pem::PemObject;
    let pem = std::fs::read(path)
        .map_err(|e| ProxyError::ConfigError(format!("cannot read CA bundle {path}: {e}")))?;
    let certs = rustls::pki_types::CertificateDer::pem_slice_iter(&pem)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| ProxyError::ConfigError(format!("invalid CA bundle {path}: {e:?}")))?;
    if certs.is_empty() {
        return Err(ProxyError::ConfigError(format!(
            "CA bundle {path} contains no certificates"
        )));
    }
    Ok(certs)
}

/// rustls connector trusting the built-in roots plus `ca_bundle` (cached per
/// path; the file is read once per process).
pub fn tls_connector(ca_bundle: Option<&str>) -> Result<tokio_rustls::TlsConnector, ProxyError> {
    static CACHE: OnceLock<Mutex<HashMap<String, tokio_rustls::TlsConnector>>> = OnceLock::new();
    let key = ca_bundle.unwrap_or("").to_string();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(connector) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Ok(connector.clone());
    }
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let native = rustls_native_certs::load_native_certs();
    roots.add_parsable_certificates(native.certs);
    if let Some(path) = ca_bundle {
        for cert in load_ca_certs(path)? {
            roots
                .add(cert)
                .map_err(|e| ProxyError::ConfigError(format!("invalid CA certificate: {e}")))?;
        }
    }
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, connector.clone());
    Ok(connector)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::ProviderMeta;

    fn provider(proxy: Option<&str>, ca: Option<&str>) -> Provider {
        let mut p = Provider::with_id("p".into(), "P".into(), serde_json::json!({}), None);
        p.meta = Some(ProviderMeta {
            outbound_proxy: proxy.map(str::to_string),
            ca_bundle: ca.map(str::to_string),
            ..Default::default()
        });
        p
    }

    #[test]
    fn route_reads_provider_meta() {
        assert!(OutboundRoute::for_provider(&provider(None, None)).is_default());
        assert!(OutboundRoute::for_provider(&provider(Some("  "), Some(""))).is_default());
        let direct = OutboundRoute::for_provider(&provider(Some("DIRECT"), None));
        assert_eq!(direct.proxy, ProxyChoice::Direct);
        assert_eq!(direct.proxy_url(), None);
        let socks = OutboundRoute::for_provider(&provider(Some("socks5://h:1"), Some("/ca.pem")));
        assert!(socks.is_socks());
        assert_eq!(socks.ca_bundle.as_deref(), Some("/ca.pem"));
        assert!(!socks.is_default());
    }

    #[test]
    fn validation_rejects_bad_settings() {
        assert!(validate(Some("direct"), None).is_ok());
        assert!(validate(Some("http://proxy.local:8080"), None).is_ok());
        assert!(validate(Some("ftp://x"), None).is_err());
        assert!(validate(Some("not a url"), None).is_err());
        assert!(validate(None, Some("/definitely/missing.pem")).is_err());
        let dir = tempfile::tempdir().unwrap();
        let empty = dir.path().join("empty.pem");
        std::fs::write(&empty, "no certificates here").unwrap();
        assert!(validate(None, Some(empty.to_str().unwrap())).is_err());
        let good = dir.path().join("ca.pem");
        std::fs::write(&good, super::super::e2e_tests::tls_fixture::CERT_PEM).unwrap();
        assert!(validate(None, Some(good.to_str().unwrap())).is_ok());
        assert!(tls_connector(Some(good.to_str().unwrap())).is_ok());
    }
}
