//! SEC-09: optional self-signed TLS listener for LAN clients.
//!
//! Taken-over CLIs on this machine keep talking plain HTTP to the loopback
//! listener; other devices can use a second, TLS-only listener instead. Its
//! certificate is generated once and stored (0600) in the config directory;
//! devices pin it by the fingerprints shown in the UI.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;

use base64::Engine;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::database::Database;
use crate::error::AppError;

/// Settings key: whether the TLS listener runs (with LAN clients allowed).
pub(crate) const TLS_ENABLED_KEY: &str = "proxy_lan_tls_enabled";
/// Settings key: the TLS listener's port (default: proxy port + 1).
pub(crate) const TLS_PORT_KEY: &str = "proxy_lan_tls_port";
const CERT_FILE: &str = "lan-tls-cert.pem";
const KEY_FILE: &str = "lan-tls-key.pem";

/// Port the running TLS listener is bound to (0 = not running).
static ACTIVE_PORT: AtomicU16 = AtomicU16::new(0);

/// What the UI shows so other devices can pin the certificate.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LanTlsInfo {
    pub enabled: bool,
    /// Port the TLS listener is (or will be) bound to.
    pub port: u16,
    /// Whether the listener is running right now.
    pub running: bool,
    /// SHA-256 of the DER certificate, colon-separated upper-case hex.
    pub cert_sha256: Option<String>,
    /// `sha256//<base64>` of the public key (curl `--pinnedpubkey`).
    pub spki_sha256: Option<String>,
    pub cert_path: Option<String>,
}

pub(crate) fn tls_dir() -> PathBuf {
    crate::config::get_app_config_dir().join("proxy-tls")
}

pub fn is_enabled(db: &Database) -> bool {
    matches!(db.get_setting(TLS_ENABLED_KEY), Ok(Some(v)) if v == "true")
}

/// The TLS port for a proxy listening on `listen_port` (0 stays ephemeral).
pub fn port(db: &Database, listen_port: u16) -> u16 {
    db.get_setting(TLS_PORT_KEY)
        .ok()
        .flatten()
        .and_then(|v| v.trim().parse::<u16>().ok())
        .unwrap_or(if listen_port == 0 {
            0
        } else {
            listen_port.saturating_add(1)
        })
}

/// Turn the TLS listener on or off (applies when the proxy next starts). The
/// certificate is created when it is first turned on.
pub fn set_enabled(db: &Database, enabled: bool) -> Result<(), AppError> {
    if enabled {
        load_or_create(&tls_dir())?;
    }
    db.set_setting(TLS_ENABLED_KEY, if enabled { "true" } else { "false" })
}

pub(crate) fn set_active_port(port: u16) {
    ACTIVE_PORT.store(port, Ordering::Release);
}

pub(crate) fn active_port() -> u16 {
    ACTIVE_PORT.load(Ordering::Acquire)
}

/// A stored certificate and key.
pub(crate) struct LanCert {
    pub cert_pem: String,
    pub key_pem: String,
}

impl LanCert {
    fn cert_der(&self) -> Result<rustls::pki_types::CertificateDer<'static>, AppError> {
        use rustls::pki_types::pem::PemObject;
        rustls::pki_types::CertificateDer::from_pem_slice(self.cert_pem.as_bytes())
            .map_err(|e| AppError::Message(crate::tr!("proxy.lanTlsCertInvalid", e)))
    }

    /// SHA-256 of the DER certificate (`AA:BB:…`).
    pub fn cert_sha256(&self) -> Result<String, AppError> {
        let digest = Sha256::digest(self.cert_der()?.as_ref());
        Ok(digest
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":"))
    }

    /// `sha256//<base64 SHA-256 of the SubjectPublicKeyInfo>`.
    pub fn spki_sha256(&self) -> Result<String, AppError> {
        let key = rcgen::KeyPair::from_pem(&self.key_pem)
            .map_err(|e| AppError::Message(crate::tr!("proxy.lanTlsCertInvalid", e)))?;
        let digest = Sha256::digest(key.public_key_der());
        Ok(format!(
            "sha256//{}",
            base64::engine::general_purpose::STANDARD.encode(digest)
        ))
    }

    /// rustls server configuration serving this certificate.
    pub fn server_config(&self) -> Result<Arc<rustls::ServerConfig>, AppError> {
        use rustls::pki_types::pem::PemObject;
        let key = rustls::pki_types::PrivateKeyDer::from_pem_slice(self.key_pem.as_bytes())
            .map_err(|e| AppError::Message(crate::tr!("proxy.lanTlsCertInvalid", e)))?;
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .and_then(|b| {
            b.with_no_client_auth().with_single_cert(
                vec![self
                    .cert_der()
                    .map_err(|_| rustls::Error::General("certificate".to_string()))?],
                key,
            )
        })
        .map_err(|e| AppError::Message(crate::tr!("proxy.lanTlsCertInvalid", e)))?;
        Ok(Arc::new(config))
    }
}

/// Names the certificate is valid for: localhost, this machine's primary LAN
/// address (if any) and its host name.
fn subject_alt_names() -> Vec<String> {
    let mut names = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    // A UDP "connect" sends nothing; it only picks the outbound interface.
    if let Ok(socket) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("192.0.2.1:9").is_ok() {
            if let Ok(addr) = socket.local_addr() {
                if !addr.ip().is_unspecified() && !addr.ip().is_loopback() {
                    names.push(addr.ip().to_string());
                }
            }
        }
    }
    if let Ok(host) = std::env::var("HOSTNAME").or_else(|_| std::env::var("COMPUTERNAME")) {
        let host = host.trim().to_ascii_lowercase();
        if !host.is_empty() && !names.contains(&host) {
            names.push(host.clone());
            names.push(format!("{host}.local"));
        }
    }
    names
}

fn write_private(path: &Path, data: &str) -> Result<(), AppError> {
    crate::config::atomic_write_private(path, data.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| AppError::io(path, e))?;
    }
    Ok(())
}

/// Load the certificate from `dir`, generating (and storing) one if missing.
pub(crate) fn load_or_create(dir: &Path) -> Result<LanCert, AppError> {
    let (cert_path, key_path) = (dir.join(CERT_FILE), dir.join(KEY_FILE));
    if let (Ok(cert_pem), Ok(key_pem)) = (
        std::fs::read_to_string(&cert_path),
        std::fs::read_to_string(&key_path),
    ) {
        let cert = LanCert { cert_pem, key_pem };
        if cert.cert_der().is_ok() {
            return Ok(cert);
        }
        log::warn!("[SEC-09] stored LAN TLS certificate is invalid; generating a new one");
    }
    std::fs::create_dir_all(dir).map_err(|e| AppError::io(dir, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    let generated = rcgen::generate_simple_self_signed(subject_alt_names())
        .map_err(|e| AppError::Message(crate::tr!("proxy.lanTlsCertInvalid", e)))?;
    let cert = LanCert {
        cert_pem: generated.cert.pem(),
        key_pem: generated.key_pair.serialize_pem(),
    };
    write_private(&key_path, &cert.key_pem)?;
    write_private(&cert_path, &cert.cert_pem)?;
    log::info!(
        "[SEC-09] generated LAN TLS certificate in {}",
        dir.display()
    );
    Ok(cert)
}

/// Current TLS settings and certificate fingerprints, for the UI.
pub fn info(db: &Database, listen_port: u16) -> Result<LanTlsInfo, AppError> {
    let enabled = is_enabled(db);
    let dir = tls_dir();
    let cert_path = dir.join(CERT_FILE);
    let cert = if cert_path.exists() {
        Some(load_or_create(&dir)?)
    } else {
        None
    };
    let running = active_port();
    Ok(LanTlsInfo {
        enabled,
        port: if running != 0 {
            running
        } else {
            port(db, listen_port)
        },
        running: running != 0,
        cert_sha256: cert.as_ref().map(LanCert::cert_sha256).transpose()?,
        spki_sha256: cert.as_ref().map(LanCert::spki_sha256).transpose()?,
        cert_path: cert.map(|_| cert_path.display().to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn certificate_is_created_once_with_private_files() {
        let dir = tempfile::tempdir().unwrap();
        let first = load_or_create(dir.path()).unwrap();
        let again = load_or_create(dir.path()).unwrap();
        assert_eq!(first.cert_pem, again.cert_pem, "reused, not regenerated");
        let fingerprint = first.cert_sha256().unwrap();
        assert_eq!(fingerprint.split(':').count(), 32);
        assert!(first.spki_sha256().unwrap().starts_with("sha256//"));
        #[cfg(unix)]
        for file in [CERT_FILE, KEY_FILE] {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join(file))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "{file}");
        }
        first.server_config().expect("usable by rustls");
    }

    #[test]
    fn tls_port_defaults_to_proxy_port_plus_one() {
        let db = Database::memory().unwrap();
        assert_eq!(port(&db, 15721), 15722);
        assert_eq!(port(&db, 0), 0);
        db.set_setting(TLS_PORT_KEY, "18443").unwrap();
        assert_eq!(port(&db, 15721), 18443);
    }
}
