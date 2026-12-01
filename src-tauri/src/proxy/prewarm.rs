//! Upstream connection pre-warming (PX-13).
//!
//! The first request to a provider used to pay TCP + TLS setup. When the
//! proxy starts, and after the routing configuration changes (provider switch,
//! failover toggle, queue edits), we open one pooled connection per provider
//! that the app can route to:
//!
//! * Anthropic-format Claude providers use the header-case preserving raw
//!   HTTP/1.1 path: an idle connection is put into its pool directly.
//! * Every other provider goes through the shared reqwest client: a
//!   credential-less `HEAD` on the base URL leaves a keep-alive connection in
//!   reqwest's pool (same cost model as the FEAT-03 health probe).
//!
//! HTTP/2 was evaluated and not adopted; see `docs/dev/architecture.md`.

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use crate::app_config::AppType;
use crate::database::Database;
use crate::provider::Provider;
use crate::proxy::providers::{get_adapter, get_claude_api_format};

const PREWARM_TIMEOUT: Duration = Duration::from_secs(5);

/// Apps whose traffic goes through the local proxy.
const PROXY_APPS: [AppType; 5] = [
    AppType::Claude,
    AppType::ClaudeDesktop,
    AppType::Codex,
    AppType::Gemini,
    AppType::GrokBuild,
];

#[cfg(test)]
static DISABLED_FOR_TESTS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Turn pre-warming off in tests that need a cold baseline.
#[cfg(test)]
pub(crate) fn set_disabled_for_tests(disabled: bool) {
    DISABLED_FOR_TESTS.store(disabled, std::sync::atomic::Ordering::SeqCst);
}

fn disabled() -> bool {
    #[cfg(test)]
    {
        DISABLED_FOR_TESTS.load(std::sync::atomic::Ordering::SeqCst)
    }
    #[cfg(not(test))]
    {
        false
    }
}

/// Providers the app may route to right now: the failover queue when
/// failover is on, else the current provider.
async fn routable_providers(db: &Database, app: &AppType) -> Vec<Provider> {
    let app_str = app.as_str();
    let Ok(config) = db.get_proxy_config_for_app(app_str).await else {
        return Vec::new();
    };
    if !config.enabled {
        return Vec::new();
    }
    let ids: Vec<String> = if config.auto_failover_enabled {
        db.get_failover_queue(app_str)
            .map(|q| q.into_iter().map(|i| i.provider_id).collect())
            .unwrap_or_default()
    } else {
        crate::settings::get_effective_current_provider(db, app)
            .ok()
            .flatten()
            .or_else(|| db.get_current_provider(app_str).ok().flatten())
            .into_iter()
            .collect()
    };
    let all = db.get_all_providers(app_str).unwrap_or_default();
    ids.into_iter()
        .filter_map(|id| all.get(&id).cloned())
        .collect()
}

/// Whether requests to `provider` use the raw (header-case preserving) path.
fn uses_raw_path(app: &AppType, provider: &Provider, base_url: &str) -> bool {
    if !matches!(app, AppType::Claude | AppType::ClaudeDesktop) {
        return false;
    }
    let is_copilot = provider
        .meta
        .as_ref()
        .and_then(|m| m.provider_type.as_deref())
        == Some("github_copilot")
        || base_url.contains("githubcopilot.com");
    !is_copilot && !provider.is_codex_oauth() && get_claude_api_format(provider) == "anthropic"
}

async fn prewarm_provider(app: &AppType, provider: &Provider) -> bool {
    let adapter = get_adapter(app);
    let Ok(base_url) = adapter.extract_base_url(provider) else {
        return false;
    };
    // RT-07: the provider's own proxy / CA bundle, as the forwarder uses it.
    let route = crate::proxy::outbound_route::OutboundRoute::for_provider(provider);
    let proxy_url = route.proxy_url();
    if !route.is_socks() && uses_raw_path(app, provider, &base_url) {
        let Ok(uri) = base_url.parse::<http::Uri>() else {
            return false;
        };
        return matches!(
            tokio::time::timeout(
                PREWARM_TIMEOUT,
                crate::proxy::hyper_client::prewarm_raw_connection_with_ca(
                    &uri,
                    proxy_url.as_deref(),
                    route.ca_bundle.as_deref(),
                ),
            )
            .await,
            Ok(Ok(true))
        );
    }
    let Ok(client) = crate::proxy::http_client::client_for(&route) else {
        return false;
    };
    client
        .head(&base_url)
        .timeout(PREWARM_TIMEOUT)
        .send()
        .await
        .is_ok()
}

/// Pre-warm every provider `app` can route to. Returns how many connections
/// were opened.
pub async fn prewarm_app(db: &Database, app: &AppType) -> usize {
    if disabled() {
        return 0;
    }
    let providers = routable_providers(db, app).await;
    let mut opened = 0;
    for provider in &providers {
        if prewarm_provider(app, provider).await {
            opened += 1;
        }
    }
    if opened > 0 {
        log::debug!(
            "[Prewarm] {}: opened {opened} upstream connection(s)",
            app.as_str()
        );
    }
    opened
}

/// Pre-warm all proxied apps in the background.
pub fn spawn_all(db: Arc<Database>) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    handle.spawn(async move {
        for app in PROXY_APPS {
            prewarm_app(&db, &app).await;
        }
    });
}

/// Pre-warm one app (by id string) in the background, e.g. after a switch.
pub fn spawn_app(db: Arc<Database>, app_type: &str) {
    let Ok(app) = AppType::from_str(app_type) else {
        return;
    };
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    handle.spawn(async move {
        prewarm_app(&db, &app).await;
    });
}
