//! Read-only project sharing through the user's cloud sync storage (FEAT-07).
//!
//! A project is published as its secrets-stripped bundle
//! ([`profile_bundle::export_bundle`]) into a shared folder of the configured
//! WebDAV or S3 sync storage. Anyone else whose CC Switch points at the same
//! storage can list the shared projects and import one through the regular
//! [`profile_bundle::import_bundle`] (only adds missing items, MCP servers start
//! disabled, live configs are never touched, providers that need keys are
//! reported so the UI opens the key prompt).
//!
//! # Remote layout
//!
//! ```text
//! <remote_root>/v2/db-v6/<profile>/...       sync snapshot (never touched here)
//! <remote_root>/shared-projects/<name>.json  shared project bundles
//! ```
//!
//! WebDAV: `<base_url>/<remote_root segments>/shared-projects/<name>.json`.
//! S3: key `<remote_root>/shared-projects/<name>.json` in the sync bucket.
//! The folder sits beside the versioned snapshot tree, not inside a sync
//! profile, so devices that sync different profiles still see the same shared
//! projects. `<name>` is the project name reduced to letters, digits, spaces,
//! `-`, `_` and `.` (see [`sanitize_file_stem`]); publishing the same project
//! again replaces its shared copy.
//!
//! # Encryption decision
//!
//! Shared bundles are uploaded as plain JSON even when a sync passphrase is set.
//! The passphrase is personal: encrypting with it would make the bundle
//! unreadable to the teammates it is meant for. Bundles contain no secrets
//! (`export_bundle` blanks every secret-looking field and passes the remaining
//! strings through the redactor), so the protection is the storage's own access
//! control, the same as for an exported bundle file. Only bundles produced by
//! `export_bundle` are ever uploaded: the publish path takes a project id, never
//! caller-supplied JSON.

use serde::Serialize;

use crate::error::AppError;
use crate::services::profile_bundle::{self, BundleImportResult, ProfileBundle};
use crate::services::s3::{self, S3Credentials};
use crate::services::sync_protocol::MAX_MANIFEST_BYTES;
use crate::services::webdav::{self, WebDavAuth};
use crate::settings::{S3SyncSettings, WebDavSyncSettings};
use crate::store::AppState;

/// Folder (WebDAV) / key segment (S3) for shared bundles, beside `v2/`.
pub const SHARED_DIR: &str = "shared-projects";
const FILE_EXT: &str = ".json";
/// Shared bundles are small JSON documents: same cap as the sync manifest.
pub const MAX_SHARED_BUNDLE_BYTES: usize = MAX_MANIFEST_BYTES;
const MAX_STEM_CHARS: usize = 64;
const FALLBACK_STEM: &str = "project";

/// A shared project found in the sync storage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SharedProjectEntry {
    /// Remote file name (`<name>.json`), the handle for import / unpublish.
    pub file_name: String,
    /// Display name (file name without `.json`).
    pub name: String,
    pub size: Option<u64>,
    /// Unix seconds, when the storage reports it.
    pub modified_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SharedProjectPublishResult {
    pub file_name: String,
    /// `"webdav"` or `"s3"`.
    pub backend: String,
    /// Where the bundle was written, for display (no credentials).
    pub remote_path: String,
}

// ─── Names ───────────────────────────────────────────────────

/// Reduce a project name to a safe remote file stem.
///
/// Keeps Unicode letters and digits, `-`, `_`, `.` and single spaces; every
/// other run of characters becomes `_`. Leading / trailing dots and spaces are
/// trimmed (no hidden files, no `..`), the result is capped at 64 characters
/// and falls back to `project`. Characters that S3 SigV4 or WebDAV servers
/// treat specially (`/`, `\`, `+`, `%`, `&`, `?`, `#`, `:` …) never survive.
pub fn sanitize_file_stem(name: &str) -> String {
    let mut out = String::new();
    let mut last_replaced = false;
    for ch in name.chars() {
        if ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
            last_replaced = false;
        } else if ch == ' ' {
            if !out.ends_with(' ') {
                out.push(' ');
            }
            last_replaced = false;
        } else if !last_replaced {
            out.push('_');
            last_replaced = true;
        }
    }
    let trimmed: String = out
        .trim_matches(|c| c == '.' || c == ' ')
        .chars()
        .take(MAX_STEM_CHARS)
        .collect();
    let trimmed = trimmed.trim_matches(|c| c == '.' || c == ' ');
    if trimmed.is_empty() || trimmed.chars().all(|c| c == '_') {
        FALLBACK_STEM.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Remote file name for a project name.
pub fn shared_file_name(project_name: &str) -> String {
    format!("{}{FILE_EXT}", sanitize_file_stem(project_name))
}

/// Accept only names [`shared_file_name`] could have produced, so a file name
/// coming back from the UI can never address anything outside the shared folder.
fn validate_file_name(file_name: &str) -> Result<&str, AppError> {
    let stem = file_name.strip_suffix(FILE_EXT).unwrap_or_default();
    if !stem.is_empty() && sanitize_file_stem(stem) == stem {
        return Ok(stem);
    }
    Err(AppError::localized(
        "shared_projects.invalid_name",
        format!("无效的共享项目文件名: {file_name}"),
        format!("Invalid shared project file name: {file_name}"),
    ))
}

fn not_configured_error() -> AppError {
    AppError::localized(
        "shared_projects.not_configured",
        "未启用云同步（WebDAV 或 S3）。请先在「设置 → 云同步」中配置并启用，才能通过同步存储共享项目。",
        "Cloud sync (WebDAV or S3) isn't enabled. Set it up and enable it in Settings → Cloud sync to share projects through the sync storage.",
    )
}

fn not_found_error(file_name: &str) -> AppError {
    AppError::localized(
        "shared_projects.not_found",
        format!("同步存储中找不到共享项目: {file_name}"),
        format!("Shared project not found in the sync storage: {file_name}"),
    )
}

fn too_large_error(size: usize) -> AppError {
    let max_kb = MAX_SHARED_BUNDLE_BYTES / 1024;
    AppError::localized(
        "shared_projects.too_large",
        format!(
            "项目分享包过大（{} KB，上限 {max_kb} KB）",
            size.div_ceil(1024)
        ),
        format!(
            "The project bundle is too large ({} KB, limit {max_kb} KB).",
            size.div_ceil(1024)
        ),
    )
}

// ─── Storage ─────────────────────────────────────────────────

#[cfg(test)]
type MemoryFolder = std::sync::Arc<std::sync::Mutex<std::collections::BTreeMap<String, Vec<u8>>>>;

/// The shared folder in whichever sync backend is enabled.
pub enum SharedStorage {
    WebDav {
        base_url: String,
        /// `<remote_root segments>/shared-projects`
        dir_segments: Vec<String>,
        auth: WebDavAuth,
    },
    S3 {
        creds: S3Credentials,
        /// `<remote_root>/shared-projects/`
        prefix: String,
    },
    /// In-memory folder for tests: file name → bytes.
    #[cfg(test)]
    Memory(MemoryFolder),
}

/// `<remote_root>` path segments, the same split the sync layers use.
fn root_segments(remote_root: &str) -> Vec<String> {
    webdav::path_segments(remote_root)
        .map(str::to_string)
        .collect()
}

impl SharedStorage {
    /// The enabled sync backend: WebDAV when enabled, else S3 when enabled.
    pub fn from_settings() -> Result<Self, AppError> {
        Self::select(
            crate::settings::get_webdav_sync_settings(),
            crate::settings::get_s3_sync_settings(),
        )
    }

    fn select(
        webdav: Option<WebDavSyncSettings>,
        s3: Option<S3SyncSettings>,
    ) -> Result<Self, AppError> {
        if let Some(settings) = webdav.filter(|s| s.enabled) {
            settings.validate()?;
            return Ok(Self::webdav(&settings));
        }
        if let Some(settings) = s3.filter(|s| s.enabled) {
            settings.validate()?;
            return Ok(Self::s3(&settings));
        }
        Err(not_configured_error())
    }

    fn webdav(settings: &WebDavSyncSettings) -> Self {
        let mut dir_segments = root_segments(&settings.remote_root);
        dir_segments.push(SHARED_DIR.to_string());
        Self::WebDav {
            base_url: settings.base_url.clone(),
            dir_segments,
            auth: webdav::auth_from_credentials(&settings.username, &settings.password),
        }
    }

    fn s3(settings: &S3SyncSettings) -> Self {
        let mut segs = root_segments(&settings.remote_root);
        segs.push(SHARED_DIR.to_string());
        Self::S3 {
            creds: S3Credentials {
                access_key_id: settings.access_key_id.clone(),
                secret_access_key: settings.secret_access_key.clone(),
                region: settings.region.clone(),
                bucket: settings.bucket.clone(),
                endpoint: settings.endpoint.clone(),
            },
            prefix: format!("{}/", segs.join("/")),
        }
    }

    pub fn backend(&self) -> &'static str {
        match self {
            Self::WebDav { .. } => "webdav",
            Self::S3 { .. } => "s3",
            #[cfg(test)]
            Self::Memory(_) => "memory",
        }
    }

    fn file_url(&self, file_name: &str) -> Result<String, AppError> {
        match self {
            Self::WebDav {
                base_url,
                dir_segments,
                ..
            } => {
                let mut segs = dir_segments.clone();
                segs.push(file_name.to_string());
                webdav::build_remote_url(base_url, &segs)
            }
            Self::S3 { prefix, .. } => Ok(format!("{prefix}{file_name}")),
            #[cfg(test)]
            Self::Memory(_) => Ok(file_name.to_string()),
        }
    }

    /// Display path of a shared file (`/<root>/shared-projects/<file>`, or the S3 key).
    pub fn display_path(&self, file_name: &str) -> String {
        match self {
            Self::WebDav { dir_segments, .. } => {
                format!("/{}/{file_name}", dir_segments.join("/"))
            }
            Self::S3 { creds, prefix } => format!("s3://{}/{prefix}{file_name}", creds.bucket),
            #[cfg(test)]
            Self::Memory(_) => file_name.to_string(),
        }
    }

    async fn put(&self, file_name: &str, bytes: Vec<u8>) -> Result<(), AppError> {
        let target = self.file_url(file_name)?;
        match self {
            Self::WebDav {
                base_url,
                dir_segments,
                auth,
            } => {
                webdav::ensure_remote_directories(base_url, dir_segments, auth).await?;
                webdav::put_bytes(&target, auth, bytes, "application/json").await
            }
            Self::S3 { creds, .. } => {
                s3::put_object(creds, &target, bytes, "application/json").await
            }
            #[cfg(test)]
            Self::Memory(store) => {
                store.lock().unwrap().insert(target, bytes);
                Ok(())
            }
        }
    }

    async fn get(&self, file_name: &str) -> Result<Option<Vec<u8>>, AppError> {
        let target = self.file_url(file_name)?;
        let found = match self {
            Self::WebDav { auth, .. } => {
                webdav::get_bytes(&target, auth, MAX_SHARED_BUNDLE_BYTES).await?
            }
            Self::S3 { creds, .. } => {
                s3::get_object(creds, &target, MAX_SHARED_BUNDLE_BYTES).await?
            }
            #[cfg(test)]
            Self::Memory(store) => store
                .lock()
                .unwrap()
                .get(&target)
                .cloned()
                .map(|b| (b, None)),
        };
        Ok(found.map(|(bytes, _etag)| bytes))
    }

    async fn delete(&self, file_name: &str) -> Result<(), AppError> {
        let target = self.file_url(file_name)?;
        match self {
            Self::WebDav { auth, .. } => webdav::delete_remote(&target, auth).await,
            Self::S3 { creds, .. } => s3::delete_object(creds, &target).await,
            #[cfg(test)]
            Self::Memory(store) => {
                store.lock().unwrap().remove(&target);
                Ok(())
            }
        }
    }

    /// Raw `(file name, size, modified_at)` of the files directly in the shared folder.
    async fn list_raw(&self) -> Result<Vec<(String, Option<u64>, Option<i64>)>, AppError> {
        match self {
            Self::WebDav {
                base_url,
                dir_segments,
                auth,
            } => {
                let dir_url = webdav::build_remote_url(base_url, dir_segments)?;
                Ok(webdav::list_directory(&dir_url, auth)
                    .await?
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|e| !e.is_dir)
                    .map(|e| (e.name, e.size, e.modified_at))
                    .collect())
            }
            Self::S3 { creds, prefix } => Ok(s3::list_objects(creds, prefix)
                .await?
                .into_iter()
                .filter_map(|o| {
                    let name = o.key.strip_prefix(prefix.as_str())?;
                    (!name.is_empty() && !name.contains('/'))
                        .then(|| (name.to_string(), o.size, o.modified_at))
                })
                .collect()),
            #[cfg(test)]
            Self::Memory(store) => Ok(store
                .lock()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), Some(v.len() as u64), None))
                .collect()),
        }
    }
}

// ─── Operations ──────────────────────────────────────────────

/// Serialize the secrets-stripped bundle of `profile_id` for upload.
fn publishable_bundle(state: &AppState, profile_id: &str) -> Result<(String, Vec<u8>), AppError> {
    let bundle = profile_bundle::export_bundle(state, profile_id)?;
    let bytes = serde_json::to_vec_pretty(&bundle).map_err(|e| AppError::Message(e.to_string()))?;
    if bytes.len() > MAX_SHARED_BUNDLE_BYTES {
        return Err(too_large_error(bytes.len()));
    }
    Ok((shared_file_name(&bundle.name), bytes))
}

/// Publish a project (secrets stripped) into the shared folder, replacing an
/// earlier copy with the same name.
pub async fn publish(
    state: &AppState,
    storage: &SharedStorage,
    profile_id: &str,
) -> Result<SharedProjectPublishResult, AppError> {
    let (file_name, bytes) = publishable_bundle(state, profile_id)?;
    storage.put(&file_name, bytes).await?;
    Ok(SharedProjectPublishResult {
        remote_path: storage.display_path(&file_name),
        backend: storage.backend().to_string(),
        file_name,
    })
}

/// Shared projects in the folder, sorted by name. Files that are not shared
/// bundles (other extensions, names we would not have produced) are skipped.
pub async fn list(storage: &SharedStorage) -> Result<Vec<SharedProjectEntry>, AppError> {
    let mut entries: Vec<SharedProjectEntry> = storage
        .list_raw()
        .await?
        .into_iter()
        .filter_map(|(file_name, size, modified_at)| {
            let name = validate_file_name(&file_name).ok()?.to_string();
            Some(SharedProjectEntry {
                file_name,
                name,
                size,
                modified_at,
            })
        })
        .collect();
    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

/// Download a shared project and import it through [`profile_bundle::import_bundle`].
pub async fn import(
    state: &AppState,
    storage: &SharedStorage,
    file_name: &str,
) -> Result<BundleImportResult, AppError> {
    validate_file_name(file_name)?;
    let bytes = storage
        .get(file_name)
        .await?
        .ok_or_else(|| not_found_error(file_name))?;
    let bundle: ProfileBundle = serde_json::from_slice(&bytes).map_err(|e| {
        AppError::localized(
            "shared_projects.invalid_bundle",
            format!("共享项目不是有效的 CC Switch 项目分享包: {e}"),
            format!("The shared project is not a valid CC Switch project bundle: {e}"),
        )
    })?;
    profile_bundle::import_bundle(state, bundle)
}

/// Remove a shared project from the folder (a missing file counts as removed).
pub async fn unpublish(storage: &SharedStorage, file_name: &str) -> Result<(), AppError> {
    validate_file_name(file_name)?;
    storage.delete(file_name).await
}

// ─── Tests ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::AppType;
    use crate::database::{Database, Profile};
    use crate::provider::Provider;
    use crate::services::profile::ProfilePayload;
    use serde_json::json;
    use std::sync::Arc;

    fn memory_storage() -> (SharedStorage, MemoryFolder) {
        let store = Arc::default();
        (SharedStorage::Memory(Arc::clone(&store)), store)
    }

    fn state_with_project(name: &str) -> (AppState, String) {
        let state = AppState::new(Arc::new(Database::memory().expect("memory db")));
        let provider = Provider::with_id(
            "p1".to_string(),
            "Team Gateway".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_AUTH_TOKEN": "sk-ant-super-secret-value-123456",
                    "ANTHROPIC_BASE_URL": "https://gateway.example"
                }
            }),
            None,
        );
        state
            .db
            .save_provider(AppType::Claude.as_str(), &provider)
            .expect("save provider");
        let mut payload = ProfilePayload::default();
        *payload
            .providers
            .get_mut(&AppType::Claude)
            .expect("claude slot") = Some("p1".into());
        let profile = Profile {
            id: "proj-1".to_string(),
            name: name.to_string(),
            payload: serde_json::to_string(&payload).unwrap(),
            sort_order: None,
            created_at: None,
            updated_at: None,
        };
        state.db.save_profile(&profile).expect("save profile");
        (state, profile.id)
    }

    #[test]
    fn sanitize_keeps_readable_names_and_removes_path_tricks() {
        assert_eq!(sanitize_file_stem("Team A"), "Team A");
        assert_eq!(sanitize_file_stem("  Team   A  "), "Team A");
        assert_eq!(sanitize_file_stem("前端 项目"), "前端 项目");
        assert_eq!(
            sanitize_file_stem("../../etc/passwd"),
            "_.._etc_passwd",
            "one segment, no separators"
        );
        assert_eq!(sanitize_file_stem("a/b\\c:d"), "a_b_c_d");
        assert_eq!(sanitize_file_stem("x+y%20&z?#"), "x_y_20_z_");
        assert_eq!(sanitize_file_stem("..."), "project");
        assert_eq!(sanitize_file_stem("///"), "project");
        assert_eq!(sanitize_file_stem(""), "project");
        assert_eq!(sanitize_file_stem(".hidden"), "hidden");
        let long = "x".repeat(200);
        assert_eq!(sanitize_file_stem(&long).chars().count(), 64);
        assert_eq!(shared_file_name("Work"), "Work.json");
    }

    #[test]
    fn file_name_validation_rejects_anything_sanitize_would_change() {
        assert_eq!(validate_file_name("Team A.json").unwrap(), "Team A");
        assert!(validate_file_name("项目.json").is_ok());
        for bad in [
            "../x.json",
            "a/b.json",
            "x.txt",
            ".json",
            "",
            "x+y.json",
            " lead.json",
            "..json",
        ] {
            assert!(validate_file_name(bad).is_err(), "{bad} accepted");
        }
    }

    #[test]
    fn remote_layout_is_separate_from_the_snapshot_tree() {
        let webdav = SharedStorage::webdav(&WebDavSyncSettings {
            enabled: true,
            base_url: "https://dav.example/remote.php/dav/".to_string(),
            username: "u".to_string(),
            remote_root: "/team/cc-switch-sync/".to_string(),
            profile: "work".to_string(),
            ..WebDavSyncSettings::default()
        });
        assert_eq!(
            webdav.file_url("Team A.json").unwrap(),
            "https://dav.example/remote.php/dav/team/cc-switch-sync/shared-projects/Team%20A.json"
        );
        assert_eq!(
            webdav.display_path("Team A.json"),
            "/team/cc-switch-sync/shared-projects/Team A.json"
        );

        let s3 = SharedStorage::s3(&S3SyncSettings {
            enabled: true,
            bucket: "b".to_string(),
            region: "us-east-1".to_string(),
            access_key_id: "ak".to_string(),
            secret_access_key: "sk".to_string(),
            remote_root: "cc-switch-sync".to_string(),
            profile: "default".to_string(),
            ..S3SyncSettings::default()
        });
        let key = s3.file_url("Work.json").unwrap();
        assert_eq!(key, "cc-switch-sync/shared-projects/Work.json");
        assert!(!key.contains("/v2/"), "never inside the snapshot tree");
        assert_eq!(
            s3.display_path("Work.json"),
            "s3://b/cc-switch-sync/shared-projects/Work.json"
        );
    }

    #[test]
    fn backend_selection_prefers_enabled_webdav_then_s3() {
        let webdav = WebDavSyncSettings {
            enabled: true,
            base_url: "https://dav.example".to_string(),
            username: "u".to_string(),
            ..WebDavSyncSettings::default()
        };
        let s3 = S3SyncSettings {
            enabled: true,
            bucket: "b".to_string(),
            region: "r".to_string(),
            access_key_id: "a".to_string(),
            secret_access_key: "s".to_string(),
            ..S3SyncSettings::default()
        };
        let pick = |w: Option<WebDavSyncSettings>, s: Option<S3SyncSettings>| {
            SharedStorage::select(w, s).map(|st| st.backend())
        };
        assert_eq!(
            pick(Some(webdav.clone()), Some(s3.clone())).unwrap(),
            "webdav"
        );
        let disabled_webdav = WebDavSyncSettings {
            enabled: false,
            ..webdav.clone()
        };
        assert_eq!(pick(Some(disabled_webdav), Some(s3.clone())).unwrap(), "s3");

        let err = pick(None, None).unwrap_err();
        assert!(
            matches!(&err, AppError::Localized { key, .. } if *key == "shared_projects.not_configured"),
            "{err:?}"
        );
        let disabled_s3 = S3SyncSettings {
            enabled: false,
            ..s3
        };
        assert!(
            pick(None, Some(disabled_s3)).is_err(),
            "disabled backends are not used"
        );
        let invalid = WebDavSyncSettings {
            base_url: String::new(),
            ..webdav
        };
        assert!(
            pick(Some(invalid), None).is_err(),
            "enabled but invalid config errors"
        );
    }

    #[tokio::test]
    async fn publish_list_import_unpublish_round_trip() {
        let (state, profile_id) = state_with_project("Team / Backend");
        let (storage, store) = memory_storage();

        let published = publish(&state, &storage, &profile_id)
            .await
            .expect("publish");
        assert_eq!(published.file_name, "Team _ Backend.json");
        let uploaded = store.lock().unwrap()["Team _ Backend.json"].clone();
        let text = String::from_utf8(uploaded).unwrap();
        assert!(
            !text.contains("sk-ant-super-secret"),
            "secret uploaded: {text}"
        );
        assert!(text.contains("https://gateway.example"));
        assert!(
            text.contains(profile_bundle::BUNDLE_FORMAT),
            "plain JSON, not encrypted"
        );

        // A stray file and a nested-looking name are not listed
        store
            .lock()
            .unwrap()
            .insert("notes.txt".into(), b"x".to_vec());
        store
            .lock()
            .unwrap()
            .insert("../escape.json".into(), b"{}".to_vec());
        let entries = list(&storage).await.expect("list");
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(entries[0].name, "Team _ Backend");
        assert_eq!(entries[0].file_name, "Team _ Backend.json");
        assert!(entries[0].size.unwrap() > 0);

        // Import into a fresh install: provider added with blank key, key prompt data returned
        let fresh = AppState::new(Arc::new(Database::memory().unwrap()));
        let result = import(&fresh, &storage, &entries[0].file_name)
            .await
            .expect("import");
        assert_eq!(result.providers_added, 1);
        assert_eq!(result.profile_name, "Team / Backend");
        assert_eq!(result.missing_secrets.len(), 1);
        assert_eq!(result.missing_secrets[0].provider_id, "p1");
        assert!(
            result.missing_secrets[0]
                .fields
                .contains(&"/settingsConfig/env/ANTHROPIC_AUTH_TOKEN".to_string()),
            "{:?}",
            result.missing_secrets[0].fields
        );
        let imported = fresh
            .db
            .get_provider_by_id("p1", AppType::Claude.as_str())
            .unwrap()
            .expect("provider imported");
        assert_eq!(imported.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"], "");

        // Importing again keeps existing items and de-duplicates the project name
        let again = import(&fresh, &storage, "Team _ Backend.json")
            .await
            .unwrap();
        assert_eq!(again.providers_added, 0);
        assert_eq!(again.profile_name, "Team / Backend (2)");

        // Republishing replaces the same file
        publish(&state, &storage, &profile_id).await.unwrap();
        assert_eq!(list(&storage).await.unwrap().len(), 1);

        unpublish(&storage, "Team _ Backend.json")
            .await
            .expect("unpublish");
        assert!(list(&storage).await.unwrap().is_empty());
        let missing = import(&fresh, &storage, "Team _ Backend.json")
            .await
            .unwrap_err();
        assert!(
            matches!(&missing, AppError::Localized { key, .. } if *key == "shared_projects.not_found")
        );
    }

    #[tokio::test]
    async fn import_and_unpublish_reject_unsafe_names_and_bad_bundles() {
        let (storage, store) = memory_storage();
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        assert!(
            import(&state, &storage, "../v2/db-v6/default/manifest.json")
                .await
                .is_err()
        );
        assert!(unpublish(&storage, "a/b.json").await.is_err());

        store
            .lock()
            .unwrap()
            .insert("Bad.json".into(), b"{\"hello\":1}".to_vec());
        let err = import(&state, &storage, "Bad.json").await.unwrap_err();
        assert!(
            matches!(&err, AppError::Localized { key, .. } if *key == "shared_projects.invalid_bundle"),
            "{err:?}"
        );
        assert!(
            state.db.get_all_profiles().unwrap().is_empty(),
            "nothing imported"
        );
    }
}
