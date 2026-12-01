//! Usage scripts attached from packs keep their provenance (CCS-1317):
//! `pack_id@version`, the script id and the hash of the attached code. When
//! a newer (or otherwise different) version of the pack is installed, the
//! attached scripts it still ships can be updated in place. Scripts edited
//! since they were attached are reported, not overwritten.

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::provider::PackScriptSource;

use super::{pack_error, VerifiedPack};

/// An attached script whose pack has a different installed version.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct OutdatedPackScript {
    pub app: String,
    pub provider_id: String,
    pub provider_name: String,
    pub pack_id: String,
    pub script_id: String,
    /// Version the script was attached from.
    pub attached_version: String,
    /// Version installed now.
    pub installed_version: String,
    /// The script was edited after it was attached; an update skips it.
    pub modified: bool,
}

/// Outcome of "update attached scripts".
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PackScriptUpdateReport {
    pub updated: usize,
    /// Edited since they were attached (left alone).
    pub skipped_modified: usize,
}

pub(crate) fn code_sha256(code: &str) -> String {
    format!("{:x}", Sha256::digest(code.as_bytes()))
}

/// Code and provenance of usage script `script_id` of `pack`.
pub fn script_of(
    pack: &VerifiedPack,
    script_id: &str,
) -> Result<(String, PackScriptSource), AppError> {
    let decl = pack
        .manifest
        .usage_scripts
        .iter()
        .find(|s| s.id == script_id)
        .ok_or_else(|| {
            pack_error(format!(
                "No usage script {script_id} in {}",
                pack.manifest.id
            ))
        })?;
    let bytes = pack
        .files
        .get(&decl.file)
        .ok_or_else(|| pack_error("Usage script file missing"))?;
    let code =
        String::from_utf8(bytes.clone()).map_err(|_| pack_error("Usage script is not UTF-8"))?;
    let source = PackScriptSource {
        pack_id: pack.manifest.id.clone(),
        version: pack.manifest.version.clone(),
        script_id: script_id.to_string(),
        code_sha256: code_sha256(&code),
    };
    Ok((code, source))
}

/// Attached scripts whose pack is installed in a different version that
/// still ships the script.
pub fn outdated(
    db: &Database,
    installed: &[VerifiedPack],
) -> Result<Vec<OutdatedPackScript>, AppError> {
    let mut out = Vec::new();
    for app in AppType::all() {
        for provider in db.get_all_providers(app.as_str())?.into_values() {
            let Some(script) = provider.meta.as_ref().and_then(|m| m.usage_script.as_ref()) else {
                continue;
            };
            let Some(source) = script.pack_source.as_ref() else {
                continue;
            };
            let Some(pack) = installed.iter().find(|p| p.manifest.id == source.pack_id) else {
                continue;
            };
            if pack.manifest.version == source.version
                || !pack
                    .manifest
                    .usage_scripts
                    .iter()
                    .any(|s| s.id == source.script_id)
            {
                continue;
            }
            out.push(OutdatedPackScript {
                app: app.as_str().to_string(),
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                pack_id: source.pack_id.clone(),
                script_id: source.script_id.clone(),
                attached_version: source.version.clone(),
                installed_version: pack.manifest.version.clone(),
                modified: code_sha256(&script.code) != source.code_sha256,
            });
        }
    }
    Ok(out)
}

/// Replaces the code of every unmodified outdated script (of `pack_id`, or
/// of every pack) with the installed version's code.
pub fn update(
    db: &Database,
    installed: &[VerifiedPack],
    pack_id: Option<&str>,
) -> Result<PackScriptUpdateReport, AppError> {
    let mut report = PackScriptUpdateReport::default();
    for entry in outdated(db, installed)? {
        if pack_id.is_some_and(|id| id != entry.pack_id) {
            continue;
        }
        if entry.modified {
            report.skipped_modified += 1;
            continue;
        }
        let Some(pack) = installed.iter().find(|p| p.manifest.id == entry.pack_id) else {
            continue;
        };
        let (code, source) = script_of(pack, &entry.script_id)?;
        let app: AppType = entry.app.parse()?;
        super::attach_usage_script(db, &app, &entry.provider_id, code, Some(source))?;
        report.updated += 1;
    }
    Ok(report)
}
