//! Local automation API (PL-02).
//!
//! Newline-delimited JSON-RPC 2.0 over a Unix domain socket (macOS / Linux)
//! or a named pipe (Windows), used by the `cc-switch-cli` companion (PL-01)
//! and launcher scripts (PL-04).
//!
//! * **Access**: the socket lives in a `0700` directory and is itself `0600`;
//!   the pipe's DACL grants only the current user (and rejects remote
//!   clients). On top of that every connection must start with
//!   `{"method":"auth","params":{"token":…}}`.
//! * **Token**: random per install, kept in the OS keychain through
//!   [`crate::secrets`] (the discovery file only holds a `ccs-secret:v1:`
//!   reference). Without a keychain (headless Linux, portable mode) the token
//!   sits in the `0600` discovery file, like other secrets in `settings.json`.
//! * **Discovery**: `local-api.json` in the CC Switch data dir names the
//!   endpoint, the token (or its reference), the app's pid and the database
//!   folder.
//! * **Methods** ([`spec`] lists them, [`methods`] / [`methods_v2`] serve
//!   them): read APIs plus a vetted set of mutations (switch provider,
//!   activate project, MCP / prompt toggles, proxy start / stop, project
//!   pins). Mutations call the same services as the UI and emit the same
//!   events and refresh the tray, so an open window updates.
//! * **Events** (v2, [`events`]): `events.subscribe` turns a connection into
//!   a subscriber that also receives JSON-RPC notifications
//!   (`{"method":"event","params":{"event","data","ts"}}`).

pub mod client;
pub mod events;
pub mod methods;
mod methods_v2;
pub(crate) mod server;
pub mod spec;
mod transport;

#[cfg(test)]
pub(crate) mod spec_tests;
#[cfg(test)]
pub(crate) mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppError;
use crate::store::AppState;

pub use methods::{dispatch, ApiContext};

/// Discovery file name inside [`crate::config::cc_switch_data_dir`].
pub const DISCOVERY_FILE: &str = "local-api.json";
/// Keychain account that holds the token.
const TOKEN_ACCOUNT: &str = "local-api/token";
/// Wire protocol version (bumped when methods or message kinds are added).
/// v2 (EX-05): MCP / prompt / proxy / budget / pin methods and events.
pub const PROTOCOL_VERSION: u32 = 2;
/// Oldest protocol whose clients still work unchanged (v1 methods and
/// replies are kept as they were; notifications only go to subscribers).
pub const MIN_PROTOCOL_VERSION: u32 = 1;

/// Where UI-visible side effects of a mutation go.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
    /// Rebuild the tray menu (current provider / project changed).
    fn refresh_tray(&self);
}

/// No UI attached (the CLI working directly on the database).
pub struct NoEvents;

impl EventSink for NoEvents {
    fn emit(&self, _event: &str, _payload: Value) {}
    fn refresh_tray(&self) {}
}

impl EventSink for tauri::AppHandle {
    fn emit(&self, event: &str, payload: Value) {
        if let Err(e) = tauri::Emitter::emit(self, event, payload) {
            log::error!("emit {event} failed: {e}");
        }
    }
    fn refresh_tray(&self) {
        crate::tray::refresh_tray_menu(self);
    }
}

/// Contents of `local-api.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Discovery {
    /// Protocol version the app speaks.
    pub version: u32,
    /// Oldest client protocol it still serves (absent before v2: 1).
    #[serde(default = "min_version_default")]
    pub min_version: u32,
    /// Socket path (Unix) or pipe name (Windows).
    pub endpoint: String,
    /// The token, or a keychain reference to it.
    pub token: String,
    pub pid: u32,
    /// The app's database folder (honours the user's data-dir override).
    pub data_dir: String,
    pub app_version: String,
}

fn min_version_default() -> u32 {
    1
}

pub fn discovery_path() -> PathBuf {
    crate::config::cc_switch_data_dir().join(DISCOVERY_FILE)
}

/// Read the discovery file; the token is resolved from the keychain.
pub fn read_discovery_at(path: &Path) -> Option<Discovery> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut d: Discovery = serde_json::from_str(&text).ok()?;
    d.token = crate::secrets::reveal_str(&d.token);
    Some(d)
}

fn generate_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// Reuse the token of the previous run when it can still be read (so a
/// keychain prompt is not repeated on every start), otherwise make a new one.
fn load_or_create_token(path: &Path) -> String {
    read_discovery_at(path)
        .map(|d| d.token)
        .filter(|t| t.len() >= 32 && !crate::secrets::is_ref(t))
        .unwrap_or_else(generate_token)
}

fn write_discovery(path: &Path, endpoint: &str, token: &str) -> Result<(), AppError> {
    let discovery = Discovery {
        version: PROTOCOL_VERSION,
        min_version: MIN_PROTOCOL_VERSION,
        endpoint: endpoint.to_string(),
        token: crate::secrets::protect_str(TOKEN_ACCOUNT, token),
        pid: std::process::id(),
        data_dir: crate::config::get_app_config_dir()
            .to_string_lossy()
            .into_owned(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    };
    let json = serde_json::to_vec_pretty(&discovery)
        .map_err(|e| AppError::Message(format!("serialize local API discovery: {e}")))?;
    // atomic_write creates new files with 0600.
    crate::config::atomic_write(path, &json)?;
    crate::config::tighten_secret_file_permissions(path);
    Ok(())
}

/// Remove the discovery file and socket when the app exits (best effort).
pub fn cleanup() {
    let path = discovery_path();
    if let Some(d) = read_discovery_at(&path) {
        if d.pid == std::process::id() {
            let _ = crate::config::delete_file(&path);
            transport::cleanup_endpoint(&d.endpoint);
        }
    }
}

/// Start the API in the background. Never blocks startup; failures are
/// logged and the app works without it.
pub fn start(state: AppState, events: Arc<dyn EventSink>) {
    tauri::async_runtime::spawn(async move {
        let data_dir = crate::config::cc_switch_data_dir();
        let endpoint = transport::endpoint_for(&data_dir);
        let listener = match transport::Listener::bind(&endpoint).await {
            Ok(l) => l,
            Err(e) => {
                log::warn!("[local-api] not started: {e}");
                return;
            }
        };
        // Keychain calls block; keep them off the async workers.
        let ep = endpoint.clone();
        let token = tokio::task::spawn_blocking(move || {
            let path = discovery_path();
            let token = load_or_create_token(&path);
            write_discovery(&path, &ep, &token).map(|()| token)
        })
        .await;
        let token = match token {
            Ok(Ok(token)) => token,
            Ok(Err(e)) => {
                log::warn!("[local-api] discovery file not written: {e}");
                return;
            }
            Err(e) => {
                log::warn!("[local-api] discovery task failed: {e}");
                return;
            }
        };
        log::info!("[local-api] listening");
        let ctx = ApiContext { state, events };
        server::serve(listener, ctx, Arc::new(token)).await;
    });
}

/// Write a discovery file without starting a server (portable-mode test).
#[cfg(test)]
pub fn write_discovery_for_tests() -> Result<(), AppError> {
    let endpoint = transport::endpoint_for(&crate::config::cc_switch_data_dir());
    write_discovery(&discovery_path(), &endpoint, &generate_token())
}

#[cfg(test)]
pub fn write_discovery_for(endpoint: &str, token: &str) -> Result<(), AppError> {
    write_discovery(&discovery_path(), endpoint, token)
}
