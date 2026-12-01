//! Remote access settings (MO-03, MO-05, MO-06): client keys, the web
//! dashboard switch and phone pairing.

use serde::Serialize;
use tauri::State;

use crate::database::dao::client_keys::ClientKeyRecord;
use crate::error::AppError;
use crate::proxy::client_keys::{self, CreatedClientKey};
use crate::store::AppState;

#[tauri::command]
pub async fn list_client_keys(
    state: State<'_, AppState>,
) -> Result<Vec<ClientKeyRecord>, AppError> {
    client_keys::list_keys(&state.db)
}

#[tauri::command]
pub async fn create_client_key(
    state: State<'_, AppState>,
    name: String,
    scopes: Vec<String>,
) -> Result<CreatedClientKey, AppError> {
    client_keys::create_key(&state.db, &name, &scopes)
}

#[tauri::command]
pub async fn revoke_client_key(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    client_keys::revoke_key(&state.db, &id)
}

#[tauri::command]
pub async fn get_web_dashboard_enabled(state: State<'_, AppState>) -> Result<bool, AppError> {
    Ok(crate::proxy::remote::dashboard_enabled(&state.db))
}

#[tauri::command]
pub async fn set_web_dashboard_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), AppError> {
    crate::proxy::remote::set_dashboard_enabled(&state.db, enabled)
}

/// A pairing QR code (MO-06).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingInfo {
    /// `http://<lan-ip>:<port>/ui/login#key=…` (the key is in the fragment,
    /// which browsers never send to a server).
    pub url: String,
    /// The QR code as an SVG document.
    pub svg: String,
    pub key: ClientKeyRecord,
}

/// The address phones should use: the configured listen address, or this
/// machine's LAN address when the proxy listens on every interface.
fn lan_host(listen_address: &str) -> Result<String, AppError> {
    let trimmed = listen_address
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']');
    if crate::proxy::access::is_loopback_listen_address(trimmed) {
        return Err(AppError::localized(
            "remote.pairing_needs_lan",
            "代理只监听本机地址，手机无法连接；请先把监听地址改为 0.0.0.0 或局域网地址",
            "The proxy only listens on this machine, so a phone cannot reach it; set the listen address to 0.0.0.0 or a LAN address first",
        ));
    }
    let ip: Option<std::net::IpAddr> = trimmed.parse().ok();
    match ip {
        Some(ip) if !ip.is_unspecified() => Ok(format_host(ip)),
        Some(_) | None => local_lan_ip().map(format_host).ok_or_else(|| {
            AppError::localized(
                "remote.no_lan_address",
                "找不到本机的局域网地址",
                "Could not find this machine's LAN address",
            )
        }),
    }
}

fn format_host(ip: std::net::IpAddr) -> String {
    match ip {
        std::net::IpAddr::V6(v6) => format!("[{v6}]"),
        std::net::IpAddr::V4(v4) => v4.to_string(),
    }
}

/// The source address of the default route (no packet is sent).
fn local_lan_ip() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

pub(crate) fn pairing_url(host: &str, port: u16, key: &str) -> String {
    format!("http://{host}:{port}/ui/login#key={key}")
}

pub(crate) fn qr_svg(text: &str) -> Result<String, AppError> {
    let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M)
        .map_err(|e| AppError::Message(format!("QR code: {e}")))?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(true)
        .build())
}

/// MO-06: turn the dashboard on and make a short-lived `read` key, shown
/// as a QR code with the dashboard URL.
#[tauri::command]
pub async fn create_pairing_qr(state: State<'_, AppState>) -> Result<PairingInfo, AppError> {
    let config = state.db.get_proxy_config().await?;
    let status = state
        .proxy_service
        .get_status()
        .await
        .map_err(AppError::Message)?;
    let host = lan_host(&config.listen_address)?;
    let port = if status.running && status.port > 0 {
        status.port
    } else {
        config.listen_port
    };
    crate::proxy::remote::set_dashboard_enabled(&state.db, true)?;
    let created = client_keys::create_pairing_key(&state.db)?;
    let url = pairing_url(&host, port, &created.key);
    Ok(PairingInfo {
        svg: qr_svg(&url)?,
        url,
        key: created.record,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_needs_a_lan_address() {
        assert!(lan_host("127.0.0.1").is_err());
        assert!(lan_host("localhost").is_err());
        assert_eq!(lan_host("192.168.1.7").unwrap(), "192.168.1.7");
        assert_eq!(lan_host("fd00::7").unwrap(), "[fd00::7]");
    }

    #[test]
    fn pairing_qr_encodes_the_url_with_the_key_in_the_fragment() {
        let url = pairing_url("192.168.1.7", 15721, "ccsk_abc");
        assert_eq!(url, "http://192.168.1.7:15721/ui/login#key=ccsk_abc");
        let svg = qr_svg(&url).unwrap();
        assert!(svg.starts_with("<?xml") || svg.starts_with("<svg"));
        assert!(svg.contains("<svg"));
    }
}
