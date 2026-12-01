//! Bulk provider actions (UX-05): delete to trash (undoable as one action),
//! failover queue membership, tags and export.

use serde::Serialize;

use super::*;

/// A provider a bulk action could not process.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct BulkFailure {
    pub id: String,
    pub error: String,
}

/// Result of [`ProviderService::delete_many`].
#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct BulkDeleteResult {
    pub deleted: Vec<String>,
    /// Trash entries created for this batch; restore them all to undo.
    pub trash_ids: Vec<String>,
    pub failed: Vec<BulkFailure>,
}

/// Normalise user tags: trimmed, non-empty, at most 32 chars, de-duplicated
/// case-insensitively (first spelling wins), order kept.
pub fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let t: String = tag.trim().chars().take(32).collect();
        if t.is_empty() || out.iter().any(|o| o.eq_ignore_ascii_case(&t)) {
            continue;
        }
        out.push(t);
    }
    out
}

impl ProviderService {
    /// Delete several providers. Each one is snapshotted to the trash; the
    /// returned trash ids let the UI undo the whole batch at once. A provider
    /// that cannot be deleted (e.g. the current one) is reported in `failed`
    /// and does not stop the others.
    pub fn delete_many(
        state: &AppState,
        app_type: AppType,
        ids: &[String],
    ) -> Result<BulkDeleteResult, AppError> {
        let mut result = BulkDeleteResult::default();
        for id in ids {
            let snapshot = state.db.get_provider_by_id(id, app_type.as_str())?;
            let Some(provider) = snapshot else {
                result.failed.push(BulkFailure {
                    id: id.clone(),
                    error: "not_found".to_string(),
                });
                continue;
            };
            match Self::delete_inner(state, app_type.clone(), id) {
                Ok(()) => {
                    if let Some(trash_id) =
                        crate::services::trash::trash_provider(&app_type, &provider)
                    {
                        result.trash_ids.push(trash_id);
                    }
                    result.deleted.push(id.clone());
                }
                Err(e) => result.failed.push(BulkFailure {
                    id: id.clone(),
                    error: e.to_string(),
                }),
            }
        }
        Ok(result)
    }

    /// Add or remove several providers from the failover queue.
    pub fn set_failover_membership(
        state: &AppState,
        app_type: AppType,
        ids: &[String],
        in_queue: bool,
    ) -> Result<Vec<BulkFailure>, AppError> {
        let mut failed = Vec::new();
        for id in ids {
            let res = if in_queue {
                state.db.add_to_failover_queue(app_type.as_str(), id)
            } else {
                state.db.remove_from_failover_queue(app_type.as_str(), id)
            };
            if let Err(e) = res {
                failed.push(BulkFailure {
                    id: id.clone(),
                    error: e.to_string(),
                });
            }
        }
        Ok(failed)
    }

    /// Add and/or remove tags (stored in `meta.tags`) on several providers.
    /// Tags never reach live configs, so no live write happens.
    pub fn update_tags(
        state: &AppState,
        app_type: AppType,
        ids: &[String],
        add: &[String],
        remove: &[String],
    ) -> Result<Vec<BulkFailure>, AppError> {
        let add = normalize_tags(add);
        let mut failed = Vec::new();
        for id in ids {
            let Some(mut provider) = state.db.get_provider_by_id(id, app_type.as_str())? else {
                failed.push(BulkFailure {
                    id: id.clone(),
                    error: "not_found".to_string(),
                });
                continue;
            };
            let meta = provider.meta.get_or_insert_with(Default::default);
            let mut tags = meta.tags.clone().unwrap_or_default();
            tags.retain(|t| !remove.iter().any(|r| r.trim().eq_ignore_ascii_case(t)));
            tags.extend(add.iter().cloned());
            let tags = normalize_tags(&tags);
            meta.tags = (!tags.is_empty()).then_some(tags);
            if let Err(e) = state.db.save_provider(app_type.as_str(), &provider) {
                failed.push(BulkFailure {
                    id: id.clone(),
                    error: e.to_string(),
                });
            }
        }
        Ok(failed)
    }

    /// Serialise the selected providers as a portable JSON document.
    pub fn export_many(
        state: &AppState,
        app_type: AppType,
        ids: &[String],
    ) -> Result<serde_json::Value, AppError> {
        let all = state.db.get_all_providers(app_type.as_str())?;
        let providers: Vec<&Provider> = ids.iter().filter_map(|id| all.get(id)).collect();
        Ok(serde_json::json!({
            "format": "cc-switch-providers",
            "version": 1,
            "app": app_type.as_str(),
            "exportedAt": chrono::Utc::now().to_rfc3339(),
            "providers": providers,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use serde_json::json;
    use serial_test::serial;
    use std::sync::Arc;

    struct Home {
        _dir: tempfile::TempDir,
        old: Option<std::ffi::OsString>,
    }
    impl Home {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let old = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self { _dir: dir, old }
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            match self.old.take() {
                Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn provider(id: &str) -> Provider {
        Provider::with_id(
            id.to_string(),
            format!("P {id}"),
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk", "ANTHROPIC_BASE_URL": "https://x"}}),
            None,
        )
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn tags_are_normalised() {
        assert_eq!(
            normalize_tags(&ids(&[" work ", "Work", "", "cheap"])),
            ids(&["work", "cheap"])
        );
    }

    /// RT-07: an export carries the CA bundle's path, never its contents.
    #[test]
    #[serial]
    fn export_never_includes_ca_bundle_contents() {
        let home = Home::new();
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        let ca = home._dir.path().join("corp-ca.pem");
        std::fs::write(
            &ca,
            "-----BEGIN CERTIFICATE-----\nMIIBsecret\n-----END CERTIFICATE-----\n",
        )
        .unwrap();
        let mut p = provider("a");
        p.meta = Some(crate::provider::ProviderMeta {
            ca_bundle: Some(ca.to_string_lossy().to_string()),
            ..Default::default()
        });
        ProviderService::add(&state, AppType::Claude, p, false).unwrap();
        let text = ProviderService::export_many(&state, AppType::Claude, &ids(&["a"]))
            .unwrap()
            .to_string();
        assert!(!text.contains("BEGIN CERTIFICATE"));
        assert!(!text.contains("MIIBsecret"));
        assert!(text.contains("corp-ca.pem"));
    }

    #[test]
    #[serial]
    fn bulk_delete_is_undoable_as_one_batch() {
        let _home = Home::new();
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        for id in ["cur", "a", "b"] {
            ProviderService::add(&state, AppType::Claude, provider(id), false).unwrap();
        }
        ProviderService::switch(&state, AppType::Claude, "cur").unwrap();

        let result =
            ProviderService::delete_many(&state, AppType::Claude, &ids(&["a", "b", "cur", "x"]))
                .unwrap();
        assert_eq!(result.deleted, ids(&["a", "b"]));
        assert_eq!(result.trash_ids.len(), 2);
        // The current provider and an unknown id are reported, not fatal.
        assert_eq!(result.failed.len(), 2);
        assert!(state
            .db
            .get_provider_by_id("a", "claude")
            .unwrap()
            .is_none());

        let failures = crate::services::trash::restore_many(&state, &result.trash_ids);
        assert!(failures.is_empty(), "{failures:?}");
        assert!(state
            .db
            .get_provider_by_id("a", "claude")
            .unwrap()
            .is_some());
        assert!(state
            .db
            .get_provider_by_id("b", "claude")
            .unwrap()
            .is_some());
        assert!(crate::services::trash::list()
            .iter()
            .all(|i| !result.trash_ids.contains(&i.id)));
    }

    #[test]
    #[serial]
    fn bulk_failover_tags_and_export() {
        let _home = Home::new();
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        for id in ["a", "b"] {
            ProviderService::add(&state, AppType::Claude, provider(id), false).unwrap();
        }
        let failed = ProviderService::set_failover_membership(
            &state,
            AppType::Claude,
            &ids(&["a", "b"]),
            true,
        )
        .unwrap();
        assert!(failed.is_empty());
        assert_eq!(state.db.get_failover_queue("claude").unwrap().len(), 2);
        ProviderService::set_failover_membership(&state, AppType::Claude, &ids(&["a"]), false)
            .unwrap();
        assert_eq!(state.db.get_failover_queue("claude").unwrap().len(), 1);

        ProviderService::update_tags(
            &state,
            AppType::Claude,
            &ids(&["a", "b"]),
            &ids(&["Work", "cheap"]),
            &[],
        )
        .unwrap();
        ProviderService::update_tags(&state, AppType::Claude, &ids(&["b"]), &[], &ids(&["work"]))
            .unwrap();
        let a = state.db.get_provider_by_id("a", "claude").unwrap().unwrap();
        let b = state.db.get_provider_by_id("b", "claude").unwrap().unwrap();
        assert_eq!(a.meta.unwrap().tags, Some(ids(&["Work", "cheap"])));
        assert_eq!(b.meta.unwrap().tags, Some(ids(&["cheap"])));

        let doc = ProviderService::export_many(&state, AppType::Claude, &ids(&["b"])).unwrap();
        assert_eq!(doc["format"], "cc-switch-providers");
        assert_eq!(doc["providers"].as_array().unwrap().len(), 1);
        assert_eq!(doc["providers"][0]["id"], "b");
    }
}
