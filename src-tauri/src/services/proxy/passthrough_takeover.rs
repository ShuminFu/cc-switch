//! Pointing additive providers and declarative apps at their passthrough
//! routes while the proxy runs (RT-01, CA-18, ADR-0020).
//!
//! Only the base URL of the providers the user opted in is rewritten. Before
//! the first write, the files are snapshotted (bytes) into
//! `proxy_live_backup` under `passthrough:<app>`, with the SHA-256 of what we
//! wrote. Restoring writes the snapshot back byte for byte when the files are
//! still exactly what we wrote; when they changed since (the user or the CLI
//! edited them), only the base URLs that still point at the proxy are set
//! back, everything else is left as it is now.

#[allow(unused_imports)]
use super::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::proxy::passthrough::{self, PassthroughEntry, PassthroughSettings};
use crate::services::declarative_apps::{self, AppSpec};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Additive apps with passthrough routes.
pub(crate) const PASSTHROUGH_APPS: [AppType; 3] =
    [AppType::OpenCode, AppType::OpenClaw, AppType::Hermes];

#[derive(Debug, Default, Serialize, Deserialize)]
struct FileSnapshot {
    path: String,
    /// The file before the rewrite (`None`: it did not exist).
    original: Option<String>,
    /// SHA-256 of the file after the rewrite.
    written: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct ProviderSnapshot {
    /// Base URL in the live config before the rewrite.
    live: Option<String>,
    /// Base URL in the database at that time.
    ssot: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct PassthroughBackup {
    files: Vec<FileSnapshot>,
    providers: BTreeMap<String, ProviderSnapshot>,
}

enum Target {
    Additive(AppType),
    Declarative(Box<AppSpec>),
}

fn sha256(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn read_opt(path: &std::path::Path) -> Result<Option<String>, String> {
    if !crate::config::overlay_exists(path) {
        return Ok(None);
    }
    crate::config::read_to_string_overlaid(path)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

impl Target {
    fn app(&self) -> &str {
        match self {
            Target::Additive(app) => app.as_str(),
            Target::Declarative(spec) => &spec.id,
        }
    }

    fn backup_key(&self) -> String {
        format!("passthrough:{}", self.app())
    }

    fn files(&self) -> Vec<PathBuf> {
        match self {
            Target::Additive(AppType::OpenCode) => {
                vec![crate::opencode_config::get_opencode_config_path()]
            }
            Target::Additive(AppType::OpenClaw) => {
                vec![crate::openclaw_config::get_openclaw_config_path()]
            }
            Target::Additive(AppType::Hermes) => {
                vec![crate::hermes_config::get_hermes_config_path()]
            }
            Target::Additive(_) => Vec::new(),
            Target::Declarative(spec) => {
                let mut ids: Vec<&str> = spec
                    .provider
                    .writes
                    .iter()
                    .map(|w| w.file.as_str())
                    .collect();
                ids.sort_unstable();
                ids.dedup();
                ids.into_iter()
                    .filter_map(|id| declarative_apps::engine::resolve_file(spec, id).ok())
                    .collect()
            }
        }
    }
}

/// A provider's entry in an additive app's live config.
fn read_live_entry(app: &AppType, id: &str) -> Result<Option<Value>, String> {
    let entry = match app {
        AppType::OpenCode => crate::opencode_config::get_providers().map(|m| m.get(id).cloned()),
        AppType::OpenClaw => crate::openclaw_config::get_provider(id),
        AppType::Hermes => crate::hermes_config::get_provider(id),
        _ => Ok(None),
    }
    .map_err(|e| e.to_string())?;
    // Hermes' `providers:` dict entries are read-only for CC Switch.
    Ok(entry.filter(|e| {
        e.get(crate::hermes_config::PROVIDER_SOURCE_FIELD)
            .and_then(Value::as_str)
            .is_none_or(|s| s == crate::hermes_config::PROVIDER_SOURCE_CUSTOM_LIST)
    }))
}

fn write_live_entry(app: &AppType, id: &str, entry: Value) -> Result<(), String> {
    match app {
        AppType::OpenCode => crate::opencode_config::set_provider(id, entry),
        AppType::OpenClaw => crate::openclaw_config::set_provider(id, entry).map(|_| ()),
        AppType::Hermes => crate::hermes_config::set_provider(id, entry).map(|_| ()),
        _ => Ok(()),
    }
    .map_err(|e| e.to_string())
}

impl ProxyService {
    fn passthrough_targets(&self) -> Vec<Target> {
        PASSTHROUGH_APPS
            .iter()
            .cloned()
            .map(Target::Additive)
            .chain(
                declarative_apps::proxy_capable(&self.db)
                    .into_iter()
                    .map(|(spec, _)| Target::Declarative(Box::new(spec))),
            )
            .collect()
    }

    fn target_for(&self, app: &str) -> Result<Target, String> {
        if let Some(found) = PASSTHROUGH_APPS.iter().find(|a| a.as_str() == app) {
            return Ok(Target::Additive(found.clone()));
        }
        let spec = declarative_apps::find_spec(&self.db, app).map_err(|e| e.to_string())?;
        if spec.proxy.is_none() {
            return Err(format!("{app} cannot be routed through the proxy"));
        }
        Ok(Target::Declarative(Box::new(spec)))
    }

    async fn load_passthrough_backup(&self, key: &str) -> Option<PassthroughBackup> {
        let backup = self.db.get_live_backup(key).await.ok().flatten()?;
        match serde_json::from_str(&backup.original_config) {
            Ok(b) => Some(b),
            Err(e) => {
                log::warn!("[passthrough] unreadable backup {key}: {e}");
                None
            }
        }
    }

    async fn save_passthrough_backup(
        &self,
        key: &str,
        b: &PassthroughBackup,
    ) -> Result<(), String> {
        let text = serde_json::to_string(b).map_err(|e| e.to_string())?;
        self.db
            .save_live_backup(key, &text)
            .await
            .map_err(|e| e.to_string())
    }

    /// Point the target's opted-in providers at the proxy (restoring any
    /// earlier rewrite first, e.g. after a port change).
    async fn apply_target(&self, target: &Target, origin: &str) -> Result<(), String> {
        let app = target.app().to_string();
        let _guard = self.switch_locks.lock_for_app(&app).await;
        self.restore_target_locked(target).await?;
        let settings = PassthroughSettings::load(&self.db, &app);

        let mut backup = PassthroughBackup::default();
        for path in target.files() {
            backup.files.push(FileSnapshot {
                original: read_opt(&path)?,
                path: path.to_string_lossy().into_owned(),
                written: None,
            });
        }
        // What to write, decided before anything is written.
        let mut additive_writes: Vec<(String, Value)> = Vec::new();
        let mut declarative_write: Option<BTreeMap<String, String>> = None;
        match target {
            Target::Additive(app_type) => {
                let key = passthrough::base_url_key(app_type).unwrap_or_default();
                for id in settings.takeover_ids() {
                    let Some(stored) = self
                        .db
                        .get_provider_by_id(&id, app_type.as_str())
                        .ok()
                        .flatten()
                    else {
                        continue;
                    };
                    if passthrough::additive_upstream(app_type, &stored.settings_config).is_none() {
                        log::warn!("[passthrough] {app}/{id}: no base URL, not routed");
                        continue;
                    }
                    let Some(entry) = read_live_entry(app_type, &id)? else {
                        continue;
                    };
                    let url = passthrough::route_url(origin, &app, &id);
                    let ssot = passthrough::get_path(&stored.settings_config, key);
                    // A route left behind without a backup is not an original.
                    let live = match passthrough::get_path(&entry, key) {
                        Some(u) if passthrough::is_passthrough_url(&u) => ssot.clone(),
                        other => other,
                    };
                    backup
                        .providers
                        .insert(id.clone(), ProviderSnapshot { live, ssot });
                    additive_writes
                        .push((id, passthrough::with_base_url(app_type, &entry, Some(&url))));
                }
            }
            Target::Declarative(spec) => {
                let current = declarative_apps::proxy_capable(&self.db)
                    .into_iter()
                    .find(|(s, _)| s.id == spec.id)
                    .and_then(|(_, p)| p);
                if let (true, Some(provider), Some(proxy)) =
                    (settings.takeover, current, &spec.proxy)
                {
                    if passthrough::declarative_upstream(spec, &provider.values).is_some() {
                        let mut values = provider.values.clone();
                        values.insert(
                            proxy.base_url_field.clone(),
                            passthrough::route_url(origin, &app, &provider.id),
                        );
                        backup.providers.insert(
                            provider.id.clone(),
                            ProviderSnapshot {
                                live: None,
                                ssot: provider.values.get(&proxy.base_url_field).cloned(),
                            },
                        );
                        declarative_write = Some(values);
                    }
                }
            }
        }
        if backup.providers.is_empty() {
            return Ok(());
        }

        // Back up first: a crash mid-write is restored on the next start.
        let key = target.backup_key();
        self.save_passthrough_backup(&key, &backup).await?;
        let written: Result<(), String> = match target {
            Target::Additive(app_type) => additive_writes
                .into_iter()
                .try_for_each(|(id, entry)| write_live_entry(app_type, &id, entry)),
            Target::Declarative(spec) => match &declarative_write {
                Some(values) => declarative_apps::engine::apply_provider(spec, values)
                    .map(|_| ())
                    .map_err(|e| e.to_string()),
                None => Ok(()),
            },
        };
        if let Err(e) = written {
            log::error!("[passthrough] {app}: rewrite failed, restoring: {e}");
            self.restore_target_locked(target).await?;
            return Err(e);
        }
        for f in &mut backup.files {
            f.written = read_opt(std::path::Path::new(&f.path))?
                .as_deref()
                .map(sha256);
        }
        self.save_passthrough_backup(&key, &backup).await?;
        passthrough::set_active(&app, origin, backup.providers.keys().cloned());
        log::info!(
            "[passthrough] {app}: {} provider(s) routed through the proxy",
            backup.providers.len()
        );
        Ok(())
    }

    async fn restore_target(&self, target: &Target) -> Result<(), String> {
        let _guard = self.switch_locks.lock_for_app(target.app()).await;
        self.restore_target_locked(target).await
    }

    async fn restore_target_locked(&self, target: &Target) -> Result<(), String> {
        let app = target.app().to_string();
        // Stop live writers from re-applying the proxy URL first.
        passthrough::clear_active(&app);
        let key = target.backup_key();
        let Some(backup) = self.load_passthrough_backup(&key).await else {
            let _ = self.db.delete_live_backup(&key).await;
            // Best effort: never fails a stop for apps that are not routed.
            if let Err(e) = self.restore_orphaned_routes(target) {
                log::warn!("[passthrough] {app}: {e}");
            }
            return Ok(());
        };
        let mut untouched = !backup.files.is_empty();
        for f in &backup.files {
            let now = read_opt(std::path::Path::new(&f.path))?;
            if f.written.is_none() || now.as_deref().map(sha256) != f.written {
                untouched = false;
            }
        }
        if untouched {
            for f in &backup.files {
                let path = std::path::Path::new(&f.path);
                match &f.original {
                    Some(text) => crate::config::write_text_file(path, text),
                    None => crate::config::delete_file(path),
                }
                .map_err(|e| e.to_string())?;
            }
            log::info!("[passthrough] {app}: live config restored byte for byte");
        } else {
            self.restore_surgically(target, &backup)?;
            log::info!("[passthrough] {app}: edited since takeover, base URLs restored");
        }
        self.db
            .delete_live_backup(&key)
            .await
            .map_err(|e| e.to_string())
    }

    /// Without a backup (lost or never written), additive providers whose
    /// live base URL is still a passthrough route get their stored one back.
    fn restore_orphaned_routes(&self, target: &Target) -> Result<(), String> {
        let Target::Additive(app_type) = target else {
            return Ok(());
        };
        if PassthroughSettings::load(&self.db, app_type.as_str())
            .providers
            .is_empty()
        {
            return Ok(());
        }
        let key = passthrough::base_url_key(app_type).unwrap_or_default();
        let stored = self
            .db
            .get_all_providers(app_type.as_str())
            .map_err(|e| e.to_string())?;
        let mut orphaned = PassthroughBackup::default();
        for (id, provider) in stored {
            let Some(entry) = read_live_entry(app_type, &id)? else {
                continue;
            };
            if passthrough::get_path(&entry, key)
                .is_some_and(|u| passthrough::is_passthrough_url(&u))
            {
                let ssot = passthrough::get_path(&provider.settings_config, key);
                orphaned.providers.insert(
                    id,
                    ProviderSnapshot {
                        live: ssot.clone(),
                        ssot,
                    },
                );
            }
        }
        if orphaned.providers.is_empty() {
            return Ok(());
        }
        log::warn!(
            "[passthrough] {}: restoring routes left without a backup",
            target.app()
        );
        self.restore_surgically(target, &orphaned)
    }

    /// Set back only the base URLs that still point at the proxy.
    fn restore_surgically(
        &self,
        target: &Target,
        backup: &PassthroughBackup,
    ) -> Result<(), String> {
        match target {
            Target::Additive(app_type) => {
                let key = passthrough::base_url_key(app_type).unwrap_or_default();
                for (id, snap) in &backup.providers {
                    let Some(entry) = read_live_entry(app_type, id)? else {
                        continue;
                    };
                    let routed = passthrough::get_path(&entry, key)
                        .is_some_and(|url| passthrough::is_passthrough_url(&url));
                    if !routed {
                        continue;
                    }
                    // A base URL changed in CC Switch meanwhile wins over the
                    // one the live config had before the takeover.
                    let ssot_now = self
                        .db
                        .get_provider_by_id(id, app_type.as_str())
                        .ok()
                        .flatten()
                        .and_then(|p| passthrough::get_path(&p.settings_config, key))
                        .filter(|u| !passthrough::is_passthrough_url(u));
                    let value = match ssot_now {
                        Some(now) if Some(&now) != snap.ssot.as_ref() => Some(now),
                        _ => snap.live.clone(),
                    };
                    write_live_entry(
                        app_type,
                        id,
                        passthrough::with_base_url(app_type, &entry, value.as_deref()),
                    )?;
                }
                Ok(())
            }
            Target::Declarative(spec) => {
                let current = declarative_apps::proxy_capable(&self.db)
                    .into_iter()
                    .find(|(s, _)| s.id == spec.id)
                    .and_then(|(_, p)| p);
                match current {
                    Some(provider) => {
                        declarative_apps::engine::apply_provider(spec, &provider.values)
                            .map(|_| ())
                            .map_err(|e| e.to_string())
                    }
                    None => Ok(()),
                }
            }
        }
    }

    /// Route every opted-in provider through the running proxy. Failures
    /// are logged per app; they never stop the proxy.
    pub(crate) async fn apply_passthrough_takeovers(&self) {
        let origin = match self.build_proxy_urls().await {
            Ok((origin, _)) => origin,
            Err(e) => {
                log::warn!("[passthrough] no proxy address: {e}");
                return;
            }
        };
        for target in self.passthrough_targets() {
            if let Err(e) = self.apply_target(&target, &origin).await {
                log::error!("[passthrough] {}: {e}", target.app());
            }
        }
    }

    /// Restore every rewritten provider (proxy stop, crash recovery).
    pub(crate) async fn restore_passthrough_takeovers(&self) -> Result<(), String> {
        let mut errors = Vec::new();
        for target in self.passthrough_targets() {
            if let Err(e) = self.restore_target(&target).await {
                errors.push(format!("{}: {e}", target.app()));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    /// Passthrough settings of an additive or declarative app.
    pub fn get_passthrough_settings(&self, app: &str) -> Result<PassthroughSettings, String> {
        self.target_for(app)?;
        Ok(PassthroughSettings::load(&self.db, app))
    }

    /// RT-01/RT-02: set one additive provider's takeover flag and fallbacks.
    /// Fallbacks must be other providers of the same app and protocol.
    pub async fn set_passthrough_provider(
        &self,
        app: &str,
        provider_id: &str,
        entry: PassthroughEntry,
    ) -> Result<PassthroughSettings, String> {
        let target = self.target_for(app)?;
        let Target::Additive(app_type) = &target else {
            return Err(format!("{app} is not an additive app"));
        };
        let protocol_of = |id: &str| {
            self.db
                .get_provider_by_id(id, app)
                .ok()
                .flatten()
                .and_then(|p| passthrough::additive_protocol(app_type, &p.settings_config))
        };
        let own =
            protocol_of(provider_id).ok_or_else(|| format!("unknown provider {provider_id}"))?;
        let mut fallbacks = Vec::new();
        for id in entry.fallbacks {
            if id == provider_id || fallbacks.contains(&id) {
                continue;
            }
            if protocol_of(&id) != Some(own) {
                return Err(format!(
                    "fallback {id} is missing or speaks another protocol"
                ));
            }
            fallbacks.push(id);
        }
        let mut settings = PassthroughSettings::load(&self.db, app);
        let entry = PassthroughEntry {
            takeover: entry.takeover,
            fallbacks,
        };
        if entry == PassthroughEntry::default() {
            settings.providers.remove(provider_id);
        } else {
            settings.providers.insert(provider_id.to_string(), entry);
        }
        settings.save(&self.db, app).map_err(|e| e.to_string())?;
        self.sync_passthrough_target(&target, !settings.takeover_ids().is_empty())
            .await?;
        Ok(settings)
    }

    /// CA-18: route a declarative app's current provider through the proxy.
    pub async fn set_declarative_passthrough(
        &self,
        app: &str,
        enabled: bool,
    ) -> Result<PassthroughSettings, String> {
        let target = self.target_for(app)?;
        if matches!(target, Target::Additive(_)) {
            return Err(format!("{app} is not a declarative app"));
        }
        let mut settings = PassthroughSettings::load(&self.db, app);
        settings.takeover = enabled;
        settings.save(&self.db, app).map_err(|e| e.to_string())?;
        self.sync_passthrough_target(&target, enabled).await?;
        Ok(settings)
    }

    /// Whether any provider or declarative app is set to be routed (the
    /// proxy then keeps running when the last app-wide takeover ends).
    pub(crate) fn passthrough_wanted(&self) -> bool {
        self.passthrough_targets().iter().any(|t| {
            let s = PassthroughSettings::load(&self.db, t.app());
            match t {
                Target::Additive(_) => !s.takeover_ids().is_empty(),
                Target::Declarative(_) => s.takeover,
            }
        })
    }

    /// Bring one app's live config in line with its settings: start the
    /// proxy when something is now routed, else just restore.
    async fn sync_passthrough_target(&self, target: &Target, wanted: bool) -> Result<(), String> {
        if !wanted {
            return self.restore_target(target).await;
        }
        if !self.is_running().await {
            // `start` routes every opted-in provider.
            self.start().await?;
            return Ok(());
        }
        let (origin, _) = self.build_proxy_urls().await?;
        self.apply_target(target, &origin).await
    }
}
