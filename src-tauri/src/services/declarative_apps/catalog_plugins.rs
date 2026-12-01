//! Catalog-distributed, signed plugins (CA-19, ADR-0022).
//!
//! The signed catalog (ADR-0003) carries a plugin index. Installing an entry
//! downloads the plugin document and `<url>.sig`, verifies the signature
//! with the release key (`catalog::verify`) and checks that the document is
//! the indexed plugin (same id and version) before anything is written. The
//! document lands in `<data>/plugins/<id>/plugin.json` with its signature in
//! `plugin.json.sig`, so later scans can re-verify it; a tampered file then
//! shows up as invalid and cannot be enabled. Removal only deletes folders
//! that hold a signature file, i.e. plugins CC Switch installed.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::plugins::{self, PluginManifest};
use crate::error::AppError;
use crate::services::catalog::{self, CatalogPlugin};

/// Upper bound of a downloaded plugin document (same as a local plugin).
const MAX_PLUGIN_BYTES: usize = 256 * 1024;

/// One catalog entry with what is installed locally.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogPluginInfo {
    #[serde(flatten)]
    pub entry: CatalogPlugin,
    /// Version installed from the catalog (`None`: not installed).
    pub installed_version: Option<String>,
}

fn plugin_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(id).join("plugin.json")
}

fn signature_error(e: AppError) -> AppError {
    AppError::localized(
        "plugin.signature_invalid",
        format!("插件签名校验失败: {e}"),
        format!("Plugin signature verification failed: {e}"),
    )
}

/// The catalog's plugins with their installed versions.
pub fn list(
    entries: &[CatalogPlugin],
    installed: &[plugins::LoadedPlugin],
) -> Vec<CatalogPluginInfo> {
    entries
        .iter()
        .map(|entry| CatalogPluginInfo {
            installed_version: installed
                .iter()
                .filter(|p| p.signed)
                .filter_map(|p| p.manifest.as_ref())
                .find(|m| m.id == entry.id)
                .map(|m| m.version.clone()),
            entry: entry.clone(),
        })
        .collect()
}

/// Verify a downloaded plugin and store it with its signature in `dir`.
/// Nothing is written when the signature, the document or the index entry
/// do not match.
pub fn install_verified(
    dir: &Path,
    entry: &CatalogPlugin,
    data: &[u8],
    signature_b64: &str,
    pubkey_b64: &str,
    reserved: &HashSet<String>,
) -> Result<PluginManifest, AppError> {
    if data.len() > MAX_PLUGIN_BYTES {
        return Err(AppError::InvalidInput("plugin: file is too large".into()));
    }
    catalog::verify(data, signature_b64, pubkey_b64).map_err(signature_error)?;
    let manifest = plugins::parse_manifest(data, reserved)?;
    if manifest.id != entry.id || manifest.version != entry.version {
        return Err(AppError::localized(
            "plugin.catalog_mismatch",
            format!(
                "下载的插件 {} {} 与目录条目 {} {} 不一致",
                manifest.id, manifest.version, entry.id, entry.version
            ),
            format!(
                "The downloaded plugin {} {} does not match the catalog entry {} {}",
                manifest.id, manifest.version, entry.id, entry.version
            ),
        ));
    }
    let file = plugin_file(dir, &entry.id);
    let taken = plugins::scan_with_key(dir, reserved, pubkey_b64)
        .into_iter()
        .any(|p| {
            p.file != file
                && (p.manifest.as_ref().is_some_and(|m| m.id == entry.id)
                    || p.file.file_stem().is_some_and(|s| s == entry.id.as_str()))
        });
    let local_here = file.exists() && !plugins::signature_path(&file).exists();
    if taken || local_here {
        return Err(AppError::localized(
            "plugin.local_conflict",
            format!("已有同 ID 的本地插件 {}，请先移除", entry.id),
            format!(
                "A local plugin with the id {} exists; remove it first",
                entry.id
            ),
        ));
    }
    let parent = file.parent().unwrap_or(dir);
    std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    crate::config::apply_staged(
        || {
            crate::config::atomic_write(&file, data)?;
            crate::config::atomic_write(
                &plugins::signature_path(&file),
                signature_b64.trim().as_bytes(),
            )
        },
        |_| {},
    )?;
    Ok(manifest)
}

/// Remove a plugin installed from the catalog (a folder with a signature
/// file). Local plugins are the user's files and are left alone.
pub fn remove(dir: &Path, id: &str) -> Result<(), AppError> {
    if !super::spec::valid_id(id) {
        return Err(AppError::InvalidInput(format!(
            "plugin id '{id}' is not valid"
        )));
    }
    let file = plugin_file(dir, id);
    let folder = dir.join(id);
    let is_folder = std::fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir());
    if !is_folder || !plugins::signature_path(&file).exists() {
        return Err(AppError::InvalidInput(format!(
            "plugin '{id}' was not installed from the catalog"
        )));
    }
    std::fs::remove_dir_all(&folder).map_err(|e| AppError::io(&folder, e))
}

/// Download, verify and install a catalog plugin.
pub async fn install(id: &str, reserved: HashSet<String>) -> Result<PluginManifest, AppError> {
    let entry = catalog::current()
        .plugins
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| AppError::InvalidInput(format!("plugin '{id}' is not in the catalog")))?;
    let data = catalog::fetch(&entry.url).await?;
    let sig = catalog::fetch(&format!("{}{}", entry.url, plugins::SIGNATURE_SUFFIX)).await?;
    let sig = String::from_utf8(sig)
        .map_err(|e| AppError::InvalidInput(format!("plugin signature: {e}")))?;
    let dir = plugins::plugins_dir();
    tauri::async_runtime::spawn_blocking(move || {
        install_verified(
            &dir,
            &entry,
            &data,
            &sig,
            catalog::RELEASE_PUBKEY,
            &reserved,
        )
    })
    .await
    .map_err(|e| AppError::Message(e.to_string()))?
}
