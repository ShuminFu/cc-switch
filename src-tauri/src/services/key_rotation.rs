//! Provider key rotation helper (TS-07).
//!
//! Lists the distinct API keys in use (masked, grouped by a hash of the
//! value), and replaces one of them across every provider that references
//! it: JSON secret fields with that value, plus occurrences inside config
//! text such as Codex `config.toml` (`experimental_bearer_token`). Updates go
//! through `ProviderService::update`, which rewrites live configs of current
//! providers and stores the new key in the keychain. Keychain entries that
//! still hold the old key afterwards are deleted. A dry run only lists the
//! affected providers.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::ProviderService;
use crate::store::AppState;

/// Keys shorter than this are not substituted inside free text.
const MIN_TEXT_MATCH_LEN: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct KeyUsageProvider {
    pub app: String,
    pub id: String,
    pub name: String,
    /// JSON paths (or `config` for text) that hold the key.
    pub fields: Vec<String>,
    pub is_current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct KeyUsage {
    pub key_hash: String,
    pub masked: String,
    pub providers: Vec<KeyUsageProvider>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct KeyRotationResult {
    pub dry_run: bool,
    pub affected: Vec<KeyUsageProvider>,
    pub updated: u32,
    pub keychain_entries_removed: u32,
    pub errors: Vec<String>,
}

fn hash_key(key: &str) -> String {
    super::sync_protocol::sha256_hex(key.trim().as_bytes())[..16].to_string()
}

fn mask(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 8 {
        return "••••".into();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}••••{tail}")
}

/// Secret values in a provider config: `(json path, value)`.
fn secret_values(v: &Value, path: &mut Vec<String>, out: &mut Vec<(String, String)>) {
    match v {
        Value::Object(map) => {
            for (k, val) in map {
                path.push(k.clone());
                match val {
                    Value::String(s)
                        if crate::secrets::is_secret_key(k) && !s.trim().is_empty() =>
                    {
                        if !crate::secrets::is_ref(s) && s != "PROXY_MANAGED" {
                            out.push((path.join("."), s.clone()));
                        }
                    }
                    _ => secret_values(val, path, out),
                }
                path.pop();
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                path.push(i.to_string());
                secret_values(item, path, out);
                path.pop();
            }
        }
        _ => {}
    }
}

/// Replace `old` by `new` everywhere in `v`; returns the touched paths.
fn replace_key(
    v: &mut Value,
    old: &str,
    new: &str,
    path: &mut Vec<String>,
    touched: &mut Vec<String>,
) {
    match v {
        Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                path.push(k.clone());
                replace_key(val, old, new, path, touched);
                path.pop();
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter_mut().enumerate() {
                path.push(i.to_string());
                replace_key(item, old, new, path, touched);
                path.pop();
            }
        }
        Value::String(s) => {
            if s.trim() == old {
                *s = new.to_string();
                touched.push(path.join("."));
            } else if old.len() >= MIN_TEXT_MATCH_LEN && s.contains(old) {
                *s = s.replace(old, new);
                touched.push(path.join("."));
            }
        }
        _ => {}
    }
}

fn current_ids(state: &AppState, app: &AppType) -> Option<String> {
    state.db.get_current_provider(app.as_str()).ok().flatten()
}

/// Every distinct key in use, most used first.
pub fn list_key_usages(state: &AppState) -> Result<Vec<KeyUsage>, AppError> {
    let mut groups: BTreeMap<String, KeyUsage> = BTreeMap::new();
    for app in AppType::all() {
        let current = current_ids(state, &app);
        for (id, p) in state.db.get_all_providers(app.as_str())? {
            let mut found = Vec::new();
            secret_values(&p.settings_config, &mut Vec::new(), &mut found);
            let mut per_key: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
            for (path, value) in found {
                let e = per_key
                    .entry(hash_key(&value))
                    .or_insert_with(|| (value.clone(), Vec::new()));
                e.1.push(path);
            }
            for (h, (value, fields)) in per_key {
                let g = groups.entry(h.clone()).or_insert_with(|| KeyUsage {
                    key_hash: h,
                    masked: mask(&value),
                    providers: Vec::new(),
                });
                g.providers.push(KeyUsageProvider {
                    app: app.as_str().to_string(),
                    id: id.clone(),
                    name: p.name.clone(),
                    fields,
                    is_current: current.as_deref() == Some(id.as_str()),
                });
            }
        }
    }
    let mut out: Vec<KeyUsage> = groups.into_values().collect();
    out.sort_by_key(|u| std::cmp::Reverse(u.providers.len()));
    Ok(out)
}

/// Raw (unrevealed) keychain references in a provider row.
fn raw_refs(state: &AppState, app: &str, id: &str) -> Vec<String> {
    let conn = match state.db.conn.lock() {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let raw: Option<String> = conn
        .query_row(
            "SELECT settings_config FROM providers WHERE id = ?1 AND app_type = ?2",
            rusqlite::params![id, app],
            |r| r.get(0),
        )
        .ok();
    let mut refs = Vec::new();
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) if crate::secrets::is_ref(s) => out.push(s.clone()),
            Value::Object(m) => m.values().for_each(|v| walk(v, out)),
            Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    if let Some(v) = raw.and_then(|r| serde_json::from_str::<Value>(&r).ok()) {
        walk(&v, &mut refs);
    }
    refs
}

/// Replace the key with hash `key_hash` by `new_key` (or only list the
/// affected providers when `dry_run`).
pub fn rotate_key(
    state: &AppState,
    key_hash: &str,
    new_key: &str,
    dry_run: bool,
) -> Result<KeyRotationResult, AppError> {
    let new_key = new_key.trim();
    if !dry_run && new_key.is_empty() {
        return Err(AppError::localized(
            "key_rotation.new_key_required",
            "请输入新的 API 密钥",
            "Enter the new API key.",
        ));
    }
    let usage = list_key_usages(state)?
        .into_iter()
        .find(|u| u.key_hash == key_hash)
        .ok_or_else(|| {
            AppError::localized(
                "key_rotation.key_not_found",
                "没有供应商在使用该密钥",
                "No provider uses this key.",
            )
        })?;
    let mut result = KeyRotationResult {
        dry_run,
        affected: usage.providers.clone(),
        ..Default::default()
    };
    if dry_run {
        return Ok(result);
    }
    if hash_key(new_key) == key_hash {
        return Err(AppError::localized(
            "key_rotation.same_key",
            "新密钥与旧密钥相同",
            "The new key is the same as the old one.",
        ));
    }

    // The old value, read back from the first affected provider.
    let mut old_key = None;
    for p in &usage.providers {
        if let Some(provider) = state.db.get_provider_by_id(&p.id, &p.app)? {
            let mut found = Vec::new();
            secret_values(&provider.settings_config, &mut Vec::new(), &mut found);
            old_key = found
                .into_iter()
                .map(|(_, v)| v)
                .find(|v| hash_key(v) == key_hash);
            if old_key.is_some() {
                break;
            }
        }
    }
    let Some(old_key) = old_key else {
        return Err(AppError::localized(
            "key_rotation.key_not_found",
            "没有供应商在使用该密钥",
            "No provider uses this key.",
        ));
    };

    let mut old_refs = Vec::new();
    for p in &usage.providers {
        old_refs.extend(raw_refs(state, &p.app, &p.id));
        let app: AppType = p.app.parse()?;
        let Some(mut provider) = state.db.get_provider_by_id(&p.id, &p.app)? else {
            continue;
        };
        let mut touched = Vec::new();
        replace_key(
            &mut provider.settings_config,
            old_key.trim(),
            new_key,
            &mut Vec::new(),
            &mut touched,
        );
        if touched.is_empty() {
            continue;
        }
        match ProviderService::update(state, app, None, provider) {
            Ok(_) => result.updated += 1,
            Err(e) => result.errors.push(format!("{}/{}: {e}", p.app, p.id)),
        }
    }

    // Drop keychain entries that still hold the old key.
    old_refs.sort();
    old_refs.dedup();
    for r in old_refs {
        if crate::secrets::reveal_str(&r).trim() == old_key.trim() {
            crate::secrets::forget(&r);
            result.keychain_entries_removed += 1;
        }
    }

    crate::services::activity::record(
        &state.db,
        crate::services::activity::ActivityKind::KeyRotated,
        None,
        serde_json::json!({
            "providers": result.updated,
            "keyMasked": usage.masked,
            "errors": result.errors.len(),
        }),
    );
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use crate::provider::Provider;
    use serde_json::json;
    use serial_test::serial;
    use std::sync::Arc;

    fn provider(id: &str, cfg: Value) -> Provider {
        Provider::with_id(id.into(), id.into(), cfg, None)
    }

    #[test]
    #[serial]
    fn dry_run_lists_and_rotation_replaces_everywhere() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        crate::secrets::install_memory_for_tests();
        let state = AppState::new(Arc::new(Database::memory().unwrap()));
        let old = "sk-old-key-1234567890";
        state
            .db
            .save_provider(
                "claude",
                &provider(
                    "a",
                    json!({"env": {"ANTHROPIC_AUTH_TOKEN": old, "ANTHROPIC_BASE_URL": "https://x"}}),
                ),
            )
            .unwrap();
        state
            .db
            .save_provider(
                "codex",
                &provider(
                    "b",
                    json!({"auth": {"OPENAI_API_KEY": old}, "config": format!("model = \"m\"\nexperimental_bearer_token = \"{old}\"\n")}),
                ),
            )
            .unwrap();
        state
            .db
            .save_provider(
                "claude",
                &provider(
                    "c",
                    json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-other-key-000000"}}),
                ),
            )
            .unwrap();

        let usages = list_key_usages(&state).unwrap();
        let usage = &usages[0];
        assert_eq!(usage.providers.len(), 2);
        assert_eq!(usage.masked, "sk-o••••7890");
        let json = serde_json::to_string(&usages).unwrap();
        assert!(!json.contains(old), "usages never carry the key");

        let old_refs = raw_refs(&state, "claude", "a");
        assert_eq!(old_refs.len(), 1, "stored as a keychain reference");

        let dry = rotate_key(&state, &usage.key_hash, "", true).unwrap();
        assert_eq!(dry.affected.len(), 2);
        assert_eq!(dry.updated, 0);
        assert_eq!(
            state
                .db
                .get_provider_by_id("a", "claude")
                .unwrap()
                .unwrap()
                .settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            old
        );

        let res = rotate_key(&state, &usage.key_hash, "sk-new-key-0987654321", false).unwrap();
        assert_eq!(res.updated, 2, "{:?}", res.errors);
        let a = state.db.get_provider_by_id("a", "claude").unwrap().unwrap();
        assert_eq!(
            a.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-new-key-0987654321"
        );
        let b = state.db.get_provider_by_id("b", "codex").unwrap().unwrap();
        assert_eq!(
            b.settings_config["auth"]["OPENAI_API_KEY"],
            "sk-new-key-0987654321"
        );
        assert!(b.settings_config["config"]
            .as_str()
            .unwrap()
            .contains("sk-new-key-0987654321"));
        let c = state.db.get_provider_by_id("c", "claude").unwrap().unwrap();
        assert_eq!(
            c.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-other-key-000000"
        );
        // The old key is gone from the keychain.
        for r in old_refs {
            assert_ne!(crate::secrets::reveal_str(&r), old);
        }
        assert!(list_key_usages(&state)
            .unwrap()
            .iter()
            .all(|u| u.key_hash != usage.key_hash));
    }
}
