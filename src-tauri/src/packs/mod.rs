//! Installable signed preset / usage-script packs (CCS-735).
//!
//! Lets vendors ship provider presets (and the usage scripts that go with
//! them) without an app release.
//!
//! **Format.** A pack is a ZIP archive (`.ccspack`):
//!
//! ```text
//! manifest.json            id, name, version, vendor, files{path: sha256}, usageScripts[]
//! manifest.json.minisig    minisign signature of manifest.json
//! presets/<app>.json       array of presets (same shape as src/config/*ProviderPresets.ts)
//! scripts/<name>.js        usage scripts
//! icons/<name>.svg|png     icons referenced by presets as "icons/<name>.svg"
//! ```
//!
//! **Trust.** The signature must verify against a key on the vendor
//! allowlist: the built-in keys (CC Switch's own release key) plus keys the
//! user explicitly trusted (the shared trust store, `crate::trust`, CCS-1204). Every other entry of
//! the archive must be listed in the signed manifest with its SHA-256, and
//! nothing else may be present, so an unsigned, re-signed-by-a-stranger or
//! tampered pack is rejected. Installed archives are verified again
//! whenever they are read.
//!
//! **Scripts.** Usage scripts from packs are attached with the deep-link
//! origin, so the CCS-525 guard applies: they may not reach private or
//! local addresses unless the user approves the host. Declared hosts that
//! are private/loopback literals are rejected at install.

pub mod attached;
pub mod fetch;

use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use minisign_verify::Signature;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::error::AppError;

pub const MANIFEST: &str = "manifest.json";
pub const SIGNATURE: &str = "manifest.json.minisig";
pub const FORMAT_VERSION: u32 = 1;
pub const MAX_ARCHIVE_BYTES: usize = 5 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_ICON_BYTES: usize = 256 * 1024;
const MAX_SCRIPT_BYTES: usize = 64 * 1024;
const MAX_ENTRIES: usize = 200;
/// Apps whose preset pickers accept pack presets.
pub const PRESET_APPS: &[&str] = &[
    "claude", "codex", "gemini", "opencode", "openclaw", "hermes",
];
/// Preset fields kept from a pack; everything else is dropped.
const PRESET_FIELDS: &[&str] = &[
    "name",
    "websiteUrl",
    "apiKeyUrl",
    "settingsConfig",
    "category",
    "icon",
    "iconColor",
    "endpointCandidates",
    "apiKeyField",
    "apiFormat",
];
/// Categories a pack preset may claim ("official" is reserved).
const ALLOWED_CATEGORIES: &[&str] = &["third_party", "aggregator", "cn_official", "custom"];

fn pack_error(msg: impl Into<String>) -> AppError {
    AppError::InvalidInput(msg.into())
}

// ─── Manifest ────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "PackScriptDecl"))]
#[serde(rename_all = "camelCase")]
pub struct ScriptDecl {
    pub id: String,
    pub name: String,
    pub file: String,
    /// Hosts the script talks to (shown in the review dialog).
    #[serde(default)]
    pub hosts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub vendor: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    /// Every other file of the archive with its SHA-256 (hex).
    pub files: BTreeMap<String, String>,
    #[serde(default)]
    pub usage_scripts: Vec<ScriptDecl>,
}

// ─── Vendor key allowlist ────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TrustedKey {
    pub name: String,
    /// minisign public key (key line, `.pub` file text, or its base64).
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "PackVendorKey"))]
#[serde(rename_all = "camelCase")]
pub struct VendorKey {
    pub name: String,
    pub key_id: String,
    pub builtin: bool,
    pub public_key: String,
}

pub use crate::trust::key_id;

/// Built-in vendor keys: CC Switch's own release key.
fn builtin_keys() -> Vec<VendorKey> {
    const TAURI_CONF: &str = include_str!("../../tauri.conf.json");
    let Some(encoded) = serde_json::from_str::<Value>(TAURI_CONF)
        .ok()
        .and_then(|c| {
            c.pointer("/plugins/updater/pubkey")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
    else {
        return Vec::new();
    };
    key_id(&encoded)
        .map(|id| {
            vec![VendorKey {
                name: "CC Switch".to_string(),
                key_id: id,
                builtin: true,
                public_key: encoded,
            }]
        })
        .unwrap_or_default()
}

/// The allowlist: built-in keys plus the user's trusted keys.
pub fn vendor_keys(trusted: &[TrustedKey]) -> Vec<VendorKey> {
    let mut keys = builtin_keys();
    for t in trusted {
        if let Some(id) = key_id(&t.public_key) {
            if !keys.iter().any(|k| k.key_id == id) {
                keys.push(VendorKey {
                    name: t.name.clone(),
                    key_id: id,
                    builtin: false,
                    public_key: t.public_key.clone(),
                });
            }
        }
    }
    keys
}

/// The allowlist: built-in keys plus keys trusted for packs.
pub fn configured_vendor_keys() -> Vec<VendorKey> {
    let trusted: Vec<TrustedKey> = crate::trust::list_for(crate::trust::KeyPurpose::Pack)
        .into_iter()
        .map(|k| TrustedKey {
            name: k.name,
            public_key: k.public_key,
        })
        .collect();
    vendor_keys(&trusted)
}

// ─── Verification ────────────────────────────────────────────

/// A verified pack, ready to install or to read presets from.
#[derive(Debug, Clone)]
pub struct VerifiedPack {
    pub manifest: Manifest,
    pub signer: VendorKey,
    pub sha256: String,
    pub files: HashMap<String, Vec<u8>>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn valid_entry_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('/')
        && !name
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Reject script hosts that are private / local literals (CCS-525).
fn check_script_host(host: &str) -> Result<(), AppError> {
    let bare = host.trim().trim_start_matches('[').trim_end_matches(']');
    if bare.is_empty()
        || bare.contains(['/', ':', ' ']) && bare.parse::<std::net::IpAddr>().is_err()
    {
        return Err(pack_error(format!("Invalid script host: {host}")));
    }
    if bare.eq_ignore_ascii_case("localhost") || bare.ends_with(".localhost") {
        return Err(pack_error(format!(
            "Pack scripts may not target this machine: {host}"
        )));
    }
    if let Ok(ip) = bare.parse::<std::net::IpAddr>() {
        if crate::usage_script::is_private_or_local(ip) {
            return Err(pack_error(format!(
                "Pack scripts may not target private or local addresses: {host}"
            )));
        }
    }
    Ok(())
}

/// Verify `archive` against the vendor `keys`.
pub fn verify(archive: &[u8], keys: &[VendorKey]) -> Result<VerifiedPack, AppError> {
    if archive.len() > MAX_ARCHIVE_BYTES {
        return Err(pack_error(format!(
            "Pack exceeds {} MB",
            MAX_ARCHIVE_BYTES / 1024 / 1024
        )));
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(archive))
        .map_err(|e| pack_error(format!("Not a pack archive: {e}")))?;
    if zip.len() > MAX_ENTRIES {
        return Err(pack_error("Pack has too many files"));
    }
    let mut files: HashMap<String, Vec<u8>> = HashMap::new();
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| pack_error(format!("Corrupt pack: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|e| pack_error(format!("Corrupt pack: {e}")))?
            .to_string();
        if !valid_entry_name(&name) {
            return Err(pack_error(format!("Invalid file name in pack: {name}")));
        }
        if entry.size() > MAX_FILE_BYTES {
            return Err(pack_error(format!("File too large in pack: {name}")));
        }
        let mut bytes = Vec::new();
        (&mut entry)
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| pack_error(format!("Corrupt pack: {e}")))?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(pack_error(format!("File too large in pack: {name}")));
        }
        if files.insert(name.clone(), bytes).is_some() {
            return Err(pack_error(format!("Duplicate file in pack: {name}")));
        }
    }

    let manifest_bytes = files
        .remove(MANIFEST)
        .ok_or_else(|| pack_error("Pack has no manifest.json"))?;
    let signature_text = files
        .remove(SIGNATURE)
        .ok_or_else(|| pack_error("Pack is not signed (manifest.json.minisig missing)"))?;
    let signature_text =
        String::from_utf8(signature_text).map_err(|_| pack_error("Invalid pack signature"))?;
    Signature::decode(&signature_text)
        .map_err(|e| pack_error(format!("Invalid pack signature: {e}")))?;

    let signer = keys
        .iter()
        .find(|key| {
            crate::trust::verify_signature(&key.public_key, &manifest_bytes, &signature_text)
                .is_ok()
        })
        .cloned()
        .ok_or_else(|| {
            pack_error(
                "Pack signature does not verify against a trusted vendor key (unsigned, tampered or signed by an untrusted vendor)",
            )
        })?;

    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| pack_error(format!("Invalid pack manifest: {e}")))?;
    if manifest.format_version != FORMAT_VERSION {
        return Err(pack_error(format!(
            "Unsupported pack format version {}",
            manifest.format_version
        )));
    }
    if !valid_id(&manifest.id) {
        return Err(pack_error(format!("Invalid pack id: {}", manifest.id)));
    }
    if manifest.name.trim().is_empty() || manifest.vendor.trim().is_empty() {
        return Err(pack_error("Pack name and vendor are required"));
    }

    // Exactly the signed files, each with the signed hash.
    for (name, bytes) in &files {
        match manifest.files.get(name) {
            Some(hash) if hash.eq_ignore_ascii_case(&sha256_hex(bytes)) => {}
            Some(_) => return Err(pack_error(format!("Pack file was modified: {name}"))),
            None => {
                return Err(pack_error(format!(
                    "Pack contains an unsigned file: {name}"
                )))
            }
        }
    }
    if let Some(missing) = manifest.files.keys().find(|n| !files.contains_key(*n)) {
        return Err(pack_error(format!("Pack file is missing: {missing}")));
    }

    for (name, bytes) in &files {
        if name.starts_with("icons/") && bytes.len() > MAX_ICON_BYTES {
            return Err(pack_error(format!("Icon too large: {name}")));
        }
        if let Some(app) = name
            .strip_prefix("presets/")
            .and_then(|n| n.strip_suffix(".json"))
        {
            if !PRESET_APPS.contains(&app) {
                return Err(pack_error(format!("Unsupported preset app: {app}")));
            }
            let parsed: Value = serde_json::from_slice(bytes)
                .map_err(|e| pack_error(format!("Invalid presets in {name}: {e}")))?;
            if !parsed.is_array() {
                return Err(pack_error(format!("{name} must be an array of presets")));
            }
        }
    }
    let mut script_ids = std::collections::HashSet::new();
    for script in &manifest.usage_scripts {
        if !valid_id(&script.id) || !script_ids.insert(script.id.clone()) {
            return Err(pack_error(format!(
                "Invalid usage script id: {}",
                script.id
            )));
        }
        let code = files
            .get(&script.file)
            .ok_or_else(|| pack_error(format!("Usage script file missing: {}", script.file)))?;
        if code.len() > MAX_SCRIPT_BYTES || std::str::from_utf8(code).is_err() {
            return Err(pack_error(format!("Invalid usage script: {}", script.file)));
        }
        for host in &script.hosts {
            check_script_host(host)?;
        }
    }

    Ok(VerifiedPack {
        manifest,
        signer,
        sha256: sha256_hex(archive),
        files,
    })
}

// ─── Presets ─────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PackPreset {
    pub pack_id: String,
    pub pack_name: String,
    pub app: String,
    pub index: usize,
    pub preset: Value,
}

fn icon_data_url(name: &str, bytes: &[u8]) -> Option<String> {
    let mime = match Path::new(name).extension()?.to_str()? {
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        _ => return None,
    };
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

/// Sanitised presets of a verified pack.
pub fn presets_of(pack: &VerifiedPack) -> Vec<PackPreset> {
    let mut out = Vec::new();
    for app in PRESET_APPS {
        let Some(bytes) = pack.files.get(&format!("presets/{app}.json")) else {
            continue;
        };
        let Ok(Value::Array(items)) = serde_json::from_slice::<Value>(bytes) else {
            continue;
        };
        for (index, item) in items.into_iter().enumerate() {
            let Value::Object(obj) = item else { continue };
            let mut preset: Map<String, Value> = obj
                .into_iter()
                .filter(|(k, _)| PRESET_FIELDS.contains(&k.as_str()))
                .collect();
            let Some(name) = preset
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_string)
            else {
                continue;
            };
            if name.trim().is_empty() || !preset.get("settingsConfig").is_some_and(Value::is_object)
            {
                continue;
            }
            preset.entry("websiteUrl").or_insert_with(|| {
                Value::String(pack.manifest.homepage.clone().unwrap_or_default())
            });
            let category = preset
                .get("category")
                .and_then(Value::as_str)
                .filter(|c| ALLOWED_CATEGORIES.contains(c))
                .unwrap_or("third_party")
                .to_string();
            preset.insert("category".into(), Value::String(category));
            // Icons: pack files become data URLs; built-in icon names stay.
            if let Some(icon) = preset
                .get("icon")
                .and_then(Value::as_str)
                .map(str::to_string)
            {
                if icon.starts_with("icons/") {
                    match pack.files.get(&icon).and_then(|b| icon_data_url(&icon, b)) {
                        Some(url) => {
                            preset.insert("icon".into(), Value::String(url));
                        }
                        None => {
                            preset.remove("icon");
                        }
                    }
                } else if icon.contains(':') {
                    preset.remove("icon");
                }
            }
            out.push(PackPreset {
                pack_id: pack.manifest.id.clone(),
                pack_name: pack.manifest.name.clone(),
                app: app.to_string(),
                index,
                preset: Value::Object(preset),
            });
        }
    }
    out
}

// ─── Installed packs ─────────────────────────────────────────

#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PackSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub vendor: String,
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub signer_name: String,
    pub signer_key_id: String,
    pub sha256: String,
    /// App -> preset names.
    pub presets: BTreeMap<String, Vec<String>>,
    pub usage_scripts: Vec<ScriptDecl>,
    /// Version of the same pack already installed (preview only).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub installed_version: Option<String>,
    /// Installing would replace a newer installed version (preview only,
    /// CCS-1317): the install has to be confirmed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub downgrade: Option<bool>,
}

pub fn summary(pack: &VerifiedPack) -> PackSummary {
    let mut presets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in presets_of(pack) {
        presets
            .entry(p.app.clone())
            .or_default()
            .push(p.preset["name"].as_str().unwrap_or_default().to_string());
    }
    PackSummary {
        id: pack.manifest.id.clone(),
        name: pack.manifest.name.clone(),
        version: pack.manifest.version.clone(),
        vendor: pack.manifest.vendor.clone(),
        description: pack.manifest.description.clone(),
        homepage: pack.manifest.homepage.clone(),
        signer_name: pack.signer.name.clone(),
        signer_key_id: pack.signer.key_id.clone(),
        sha256: pack.sha256.clone(),
        presets,
        usage_scripts: pack.manifest.usage_scripts.clone(),
        installed_version: None,
        downgrade: None,
    }
}

pub fn packs_dir() -> PathBuf {
    crate::config::get_app_config_dir().join("packs")
}

/// Installed packs under `dir` that (still) verify against `keys`.
pub fn installed_in(dir: &Path, keys: &[VendorKey]) -> Vec<VerifiedPack> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut packs: Vec<VerifiedPack> = read
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "ccspack"))
        .filter_map(|p| {
            let bytes = std::fs::read(&p).ok()?;
            match verify(&bytes, keys) {
                Ok(pack) => Some(pack),
                Err(e) => {
                    log::warn!("Ignoring pack {}: {e}", p.display());
                    None
                }
            }
        })
        .collect();
    packs.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    packs
}

pub fn installed() -> Vec<VerifiedPack> {
    installed_in(&packs_dir(), &configured_vendor_keys())
}

pub fn install_into(
    dir: &Path,
    archive: &[u8],
    keys: &[VendorKey],
) -> Result<PackSummary, AppError> {
    let pack = verify(archive, keys)?;
    crate::database::private_fs::create_private_dir_all(dir)?;
    let target = dir.join(format!("{}.ccspack", pack.manifest.id));
    let tmp = dir.join(format!(".{}.ccspack.tmp", pack.manifest.id));
    std::fs::write(&tmp, archive).map_err(|e| AppError::io(&tmp, e))?;
    std::fs::rename(&tmp, &target).map_err(|e| AppError::io(&target, e))?;
    Ok(summary(&pack))
}

pub fn uninstall_from(dir: &Path, id: &str) -> Result<(), AppError> {
    if !valid_id(id) {
        return Err(pack_error(format!("Invalid pack id: {id}")));
    }
    let path = dir.join(format!("{id}.ccspack"));
    std::fs::remove_file(&path).map_err(|e| AppError::io(&path, e))
}

// ─── Staging (preview → install of the same bytes) ───────────

static STAGED: Mutex<Option<HashMap<String, Vec<u8>>>> = Mutex::new(None);
const MAX_STAGED: usize = 4;

/// Verify and stage `archive`; returns its preview. Installing later uses
/// exactly these bytes (by SHA-256), never a second download.
pub fn stage(archive: Vec<u8>) -> Result<PackSummary, AppError> {
    let keys = configured_vendor_keys();
    let pack = verify(&archive, &keys)?;
    let mut preview = summary(&pack);
    preview.installed_version = installed_in(&packs_dir(), &keys)
        .into_iter()
        .find(|p| p.manifest.id == pack.manifest.id)
        .map(|p| p.manifest.version);
    preview.downgrade = preview
        .installed_version
        .as_deref()
        .map(|installed| is_downgrade(installed, &pack.manifest.version));
    let mut staged = STAGED.lock().unwrap_or_else(|e| e.into_inner());
    let map = staged.get_or_insert_with(HashMap::new);
    if map.len() >= MAX_STAGED {
        map.clear();
    }
    map.insert(pack.sha256.clone(), archive);
    Ok(preview)
}

/// Whether installing `new` over `installed` goes back to an older version
/// (semantic versions; a leading `v` is ignored). Unparseable versions are
/// not treated as a downgrade.
pub fn is_downgrade(installed: &str, new: &str) -> bool {
    let parse = |v: &str| semver::Version::parse(v.trim().trim_start_matches('v')).ok();
    matches!((parse(installed), parse(new)), (Some(old), Some(new)) if new < old)
}

/// Installs `archive` into `dir` unless it would replace a newer installed
/// version and the user has not confirmed the downgrade (CCS-1317).
pub fn install_checked(
    dir: &Path,
    archive: &[u8],
    keys: &[VendorKey],
    allow_downgrade: bool,
) -> Result<PackSummary, AppError> {
    let pack = verify(archive, keys)?;
    if !allow_downgrade {
        if let Some(installed) = installed_in(dir, keys)
            .into_iter()
            .find(|p| p.manifest.id == pack.manifest.id)
        {
            if is_downgrade(&installed.manifest.version, &pack.manifest.version) {
                return Err(AppError::localized(
                    "packs.downgrade",
                    format!(
                        "将用较旧的版本 {} 替换已安装的 {}，请先确认",
                        pack.manifest.version, installed.manifest.version
                    ),
                    format!(
                        "Installing {} would replace the newer installed version {}; confirm the downgrade first",
                        pack.manifest.version, installed.manifest.version
                    ),
                ));
            }
        }
    }
    install_into(dir, archive, keys)
}

pub fn install_staged(sha256: &str, allow_downgrade: bool) -> Result<PackSummary, AppError> {
    let archive = STAGED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(sha256).cloned())
        .ok_or_else(|| pack_error("The pack to install was not found; preview it again"))?;
    // A refused downgrade keeps the pack staged so it can be confirmed.
    let summary = install_checked(
        &packs_dir(),
        &archive,
        &configured_vendor_keys(),
        allow_downgrade,
    )?;
    if let Some(map) = STAGED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        map.remove(sha256);
    }
    Ok(summary)
}

/// Code and provenance of usage script `script_id` of installed pack
/// `pack_id`.
pub fn script_code(
    pack_id: &str,
    script_id: &str,
) -> Result<(String, crate::provider::PackScriptSource), AppError> {
    let pack = installed()
        .into_iter()
        .find(|p| p.manifest.id == pack_id)
        .ok_or_else(|| pack_error(format!("Pack not installed: {pack_id}")))?;
    attached::script_of(&pack, script_id)
}

/// Set `code` as the provider's usage script (enabled, deep-link origin so
/// the CCS-525 private-network guard applies). Credentials and template
/// fields of an existing script are kept; `source` records the pack it came
/// from (CCS-1317).
pub fn attach_usage_script(
    db: &crate::database::Database,
    app: &crate::app_config::AppType,
    provider_id: &str,
    code: String,
    source: Option<crate::provider::PackScriptSource>,
) -> Result<(), AppError> {
    let mut provider = db
        .get_provider_by_id(provider_id, app.as_str())?
        .ok_or_else(|| pack_error(format!("Provider not found: {provider_id}")))?;
    let mut meta = provider.meta.take().unwrap_or_default();
    let mut script = match meta.usage_script.take() {
        Some(existing) => {
            serde_json::to_value(existing).map_err(|e| AppError::Message(e.to_string()))?
        }
        None => serde_json::json!({ "timeout": 10 }),
    };
    script["enabled"] = Value::Bool(true);
    script["language"] = Value::String("javascript".into());
    script["code"] = Value::String(code);
    script["origin"] = Value::String(crate::usage_script::ORIGIN_DEEPLINK.into());
    if let Some(obj) = script.as_object_mut() {
        // A pack script is a fresh script: no template, no approvals.
        obj.remove("templateType");
        obj.remove("approvedPrivateHosts");
        match source {
            Some(source) => {
                obj.insert(
                    "packSource".into(),
                    serde_json::to_value(source).map_err(|e| AppError::Message(e.to_string()))?,
                );
            }
            None => {
                obj.remove("packSource");
            }
        }
    }
    meta.usage_script =
        Some(serde_json::from_value(script).map_err(|e| AppError::Message(e.to_string()))?);
    provider.meta = Some(meta);
    db.save_provider(app.as_str(), &provider)
}

#[cfg(test)]
pub(crate) mod tests;
