//! One post-switch hook for every entry point (CCS-1201).
//!
//! Every change of an app's current provider or live files ends here: the
//! switch pipeline (`ProviderService::switch_with`) records the history entry
//! under the per-app switch lock and returns a [`SwitchOutcome`]; once the
//! lock is released, [`after_switch`] applies the side effects:
//!
//! * recently used providers (the tray / mini switcher order, CCS-729),
//!   when the provider pointer changed;
//! * the `provider-switched` event with one payload shape for every entry
//!   point (`appType`, `providerId`, `proxyEnabled`, `autoFailoverEnabled`,
//!   `source`). The desktop notification for failover switches is raised by
//!   the frontend from this event's `source`;
//! * the tray menu rebuild.
//!
//! The auto-sync signal needs no call here: every database write of the
//! switch (current pointer, backfill, recents) reaches the database update
//! hook, which schedules the upload.
//!
//! Without a running app (the CLI in direct mode, tests) only the history
//! and the recent providers are written.

use serde_json::Value;

use crate::app_config::AppType;
use crate::services::switch_history::{SwitchHistoryEntry, SwitchSource};
use crate::store::AppState;

/// Name of the event every switch emits.
pub const EVENT_PROVIDER_SWITCHED: &str = "provider-switched";

/// Who asked for a switch, and which operation it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchContext {
    pub source: SwitchSource,
    /// Shared by every entry of one operation (CCS-1304).
    pub group_id: Option<String>,
}

impl SwitchContext {
    pub fn new(source: SwitchSource) -> Self {
        Self {
            source,
            group_id: None,
        }
    }

    pub fn grouped(source: SwitchSource, group_id: &str) -> Self {
        Self {
            source,
            group_id: Some(group_id.to_string()),
        }
    }
}

/// A new id for a group of history entries.
pub fn new_group_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// What a switch did.
#[derive(Debug, Clone)]
pub struct SwitchOutcome {
    pub app: AppType,
    pub from_id: Option<String>,
    pub to_id: Option<String>,
    pub source: SwitchSource,
    /// The proxy owns the live files: only the target changed.
    pub hot: bool,
    pub warnings: Vec<String>,
    /// The recorded history entry (`None`: nothing changed, or a dry run).
    pub entry: Option<SwitchHistoryEntry>,
}

impl SwitchOutcome {
    pub fn pointer_changed(&self) -> bool {
        self.to_id.is_some() && self.from_id != self.to_id
    }
}

/// The side effects [`after_switch`] applied.
#[derive(Debug, Clone, PartialEq)]
pub struct PostSwitchEffects {
    pub app: String,
    pub source: SwitchSource,
    pub history_entry: Option<String>,
    pub recent_recorded: bool,
    /// The `provider-switched` payload (emitted, with a tray rebuild, when
    /// the app runs).
    pub event: Value,
}

/// The `provider-switched` payload: the same shape for every entry point
/// (typed for the generated frontend event map, CCS-1206).
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProviderSwitchedPayload {
    pub app_type: AppType,
    pub provider_id: String,
    pub proxy_enabled: bool,
    pub auto_failover_enabled: bool,
    pub source: SwitchSource,
}

/// The `provider-switched` payload as JSON.
pub fn event_payload(
    state: &AppState,
    app: &AppType,
    provider_id: Option<&str>,
    source: SwitchSource,
) -> Value {
    let (proxy_enabled, auto_failover_enabled) = state.db.get_proxy_flags_sync(app.as_str());
    let provider_id = match provider_id {
        Some(id) => id.to_string(),
        None => crate::settings::get_effective_current_provider(&state.db, app)
            .ok()
            .flatten()
            .unwrap_or_default(),
    };
    serde_json::to_value(ProviderSwitchedPayload {
        app_type: app.clone(),
        provider_id,
        proxy_enabled,
        auto_failover_enabled,
        source,
    })
    .unwrap_or(Value::Null)
}

/// The post-switch hook: recent providers, the event and the tray.
pub fn after_switch(state: &AppState, outcome: &SwitchOutcome) -> PostSwitchEffects {
    let recent_recorded = match outcome.to_id.as_deref() {
        Some(to) if outcome.pointer_changed() => {
            crate::services::quick_switch::record_switch(&state.db, &outcome.app, to);
            true
        }
        _ => false,
    };
    let event = event_payload(
        state,
        &outcome.app,
        outcome.to_id.as_deref(),
        outcome.source,
    );
    let effects = PostSwitchEffects {
        app: outcome.app.as_str().to_string(),
        source: outcome.source,
        history_entry: outcome.entry.as_ref().map(|e| e.id.clone()),
        recent_recorded,
        event,
    };
    deliver(&effects);
    effects
}

/// A switch made by the proxy (failover, auto mode) outside the pipeline:
/// records a pointer-only history entry, then runs the hook.
pub fn after_hot_switch(
    state: &AppState,
    app: &AppType,
    from_id: Option<String>,
    to_id: &str,
    ctx: &SwitchContext,
) -> PostSwitchEffects {
    let none = crate::services::switch_history::FilesState::capture(&[]);
    let entry = crate::services::switch_history::record_change(
        state,
        app,
        crate::services::switch_history::SwitchHistoryKind::Switch,
        ctx,
        from_id.as_deref(),
        Some(to_id),
        &none,
        &none,
    );
    after_switch(
        state,
        &SwitchOutcome {
            app: app.clone(),
            from_id,
            to_id: Some(to_id.to_string()),
            source: ctx.source,
            hot: true,
            warnings: Vec::new(),
            entry,
        },
    )
}

fn deliver(effects: &PostSwitchEffects) {
    // An operation preview (CCS-1303) tells nobody about its switches.
    if crate::dry_run::active() {
        return;
    }
    #[cfg(test)]
    observed::record(effects.clone());
    if let Some(handle) = crate::ui_events::app_handle() {
        use tauri::Emitter;
        if let Err(e) = handle.emit(EVENT_PROVIDER_SWITCHED, effects.event.clone()) {
            log::error!("emit {EVENT_PROVIDER_SWITCHED} failed: {e}");
        }
        crate::tray::refresh_tray_menu(handle);
    }
}

/// The hook's effects as tests observe them. Process-wide (the tray and
/// the watcher switch on worker threads), so tests reading it are serial.
#[cfg(test)]
pub(crate) mod observed {
    use super::PostSwitchEffects;
    use std::sync::Mutex;

    static LOG: Mutex<Vec<PostSwitchEffects>> = Mutex::new(Vec::new());

    pub(super) fn record(effects: PostSwitchEffects) {
        LOG.lock().unwrap_or_else(|e| e.into_inner()).push(effects);
    }

    /// The effects recorded so far, without taking them.
    pub(crate) fn peek() -> Vec<PostSwitchEffects> {
        LOG.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Takes the effects recorded so far.
    pub(crate) fn take() -> Vec<PostSwitchEffects> {
        std::mem::take(&mut *LOG.lock().unwrap_or_else(|e| e.into_inner()))
    }
}
