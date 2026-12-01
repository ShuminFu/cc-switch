//! Switch preview / dry run (CCS-716).
//!
//! The preview runs the real switch pipeline ([`ProviderService::switch_normal`])
//! against an in-memory copy of the database while a [`crate::dry_run`]
//! overlay records every file write instead of performing it. What the
//! preview shows is therefore what the switch writes, byte for byte, as long
//! as neither the database nor the files change in between.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;

use super::*;

/// How a switch would be carried out.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "SwitchPreviewWriteMode"))]
#[serde(rename_all = "camelCase")]
pub enum SwitchPreviewMode {
    /// The live files are rewritten.
    Write,
    /// The proxy owns the live files; only the routed provider changes.
    ProxyHotSwitch,
}

/// One file the switch writes.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SwitchPreviewFile {
    pub path: String,
    /// The file exists before the switch.
    pub existed: bool,
    /// The switch deletes the file.
    pub deleted: bool,
    /// The content changes.
    pub changed: bool,
    /// Unified diff (empty when unchanged or not text).
    pub diff: String,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Exact bytes the switch writes (`None` when deleted). Not sent to the
    /// UI; used by tests to compare with the real switch.
    #[serde(skip)]
    pub after_bytes: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SwitchPreview {
    pub app: String,
    pub provider_id: String,
    pub mode: SwitchPreviewMode,
    pub files: Vec<SwitchPreviewFile>,
    /// User-owned keys of the live file carried over to the new provider
    /// (CCS-410), as dotted paths.
    pub preserved_user_keys: Vec<String>,
    pub warnings: Vec<String>,
}

/// Unified diff of two texts with a few lines of context.
pub(crate) fn unified_diff(path: &str, before: &str, after: &str) -> String {
    if before == after {
        return String::new();
    }
    similar::TextDiff::from_lines(before, after)
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{path}"), &format!("b/{path}"))
        .to_string()
}

/// Before/after text and unified diff of one file with secrets masked
/// (CCS-907): values of known provider keys, secret-named fields and
/// well-known token shapes become `sk-…abcd`. Only what the webview shows is
/// masked; restores always use the stored bytes.
fn redact_file_texts(
    path: &str,
    before: Option<&str>,
    after: Option<&str>,
    diff: &str,
) -> (Option<String>, Option<String>, String) {
    let redact = |text: &str| crate::auth::redact::redact_config_text(text, &[]);
    let before = before.map(redact);
    let after = after.map(redact);
    let diff = if diff.is_empty() {
        String::new()
    } else {
        unified_diff(
            path,
            before.as_deref().unwrap_or(""),
            after.as_deref().unwrap_or(""),
        )
    };
    (before, after, diff)
}

impl SwitchPreviewFile {
    /// Masks secrets in the texts and the diff (CCS-907).
    pub fn redact_secrets(&mut self) {
        let (before, after, diff) = redact_file_texts(
            &self.path,
            self.before.as_deref(),
            self.after.as_deref(),
            &self.diff,
        );
        self.before = before;
        self.after = after;
        self.diff = diff;
    }
}

impl SwitchPreview {
    /// Masks secrets in every file of the preview (CCS-907).
    pub fn redact_secrets(&mut self) {
        for file in &mut self.files {
            file.redact_secrets();
        }
    }
}

fn key_paths(value: &Value, prefix: &str, out: &mut Vec<String>) {
    match value {
        Value::Object(map) if !map.is_empty() && prefix.is_empty() => {
            for (key, child) in map {
                key_paths(child, key, out);
            }
        }
        Value::Object(map) if !map.is_empty() && prefix == "env" => {
            for key in map.keys() {
                out.push(format!("env.{key}"));
            }
        }
        _ if !prefix.is_empty() => out.push(prefix.to_string()),
        _ => {}
    }
}

impl ProviderService {
    /// Whether switching `app_type` to `provider` only re-routes the proxy
    /// (takeover owns the live files) instead of rewriting them.
    pub(super) fn uses_hot_switch(
        state: &AppState,
        app_type: &AppType,
        provider: &Provider,
        has_live_backup: bool,
    ) -> bool {
        if matches!(app_type, AppType::OpenCode)
            && matches!(provider.category.as_deref(), Some("omo" | "omo-slim"))
        {
            return false;
        }
        if matches!(app_type, AppType::ClaudeDesktop) {
            return false;
        }
        has_live_backup
            || state
                .proxy_service
                .detect_takeover_in_live_config_for_app(app_type)
    }

    /// The preview as the webview gets it: secrets masked unless `reveal`
    /// (CCS-907).
    pub async fn preview_switch_for_display(
        state: &AppState,
        app_type: AppType,
        id: &str,
        reveal: bool,
    ) -> Result<SwitchPreview, AppError> {
        let mut preview = Self::preview_switch(state, app_type, id).await?;
        if !reveal {
            crate::auth::redact::refresh_known_secrets(&state.db);
            preview.redact_secrets();
        }
        Ok(preview)
    }

    /// What switching `app_type` to provider `id` would write, without
    /// writing anything (CCS-716).
    pub async fn preview_switch(
        state: &AppState,
        app_type: AppType,
        id: &str,
    ) -> Result<SwitchPreview, AppError> {
        let _switch_guard = state
            .proxy_service
            .lock_switch_for_app(app_type.as_str())
            .await;
        let has_live_backup = state
            .db
            .get_live_backup(app_type.as_str())
            .await
            .ok()
            .flatten()
            .is_some();

        let providers = state.db.get_all_providers(app_type.as_str())?;
        let provider = providers
            .get(id)
            .ok_or_else(|| AppError::Message(format!("供应商 {id} 不存在")))?;

        let mut preview = SwitchPreview {
            app: app_type.as_str().to_string(),
            provider_id: id.to_string(),
            mode: SwitchPreviewMode::Write,
            files: Vec::new(),
            preserved_user_keys: Vec::new(),
            warnings: Vec::new(),
        };
        if Self::uses_hot_switch(state, &app_type, provider, has_live_backup) {
            preview.mode = SwitchPreviewMode::ProxyHotSwitch;
            return Ok(preview);
        }

        let preview_state = AppState::new(Arc::new(state.db.preview_clone()?));
        let preview_providers = preview_state.db.get_all_providers(app_type.as_str())?;

        let current_id =
            crate::settings::get_effective_current_provider(&preview_state.db, &app_type)?;
        if let Some(additions) = live_user_key_additions(
            preview_state.db.as_ref(),
            &app_type,
            current_id
                .as_deref()
                .and_then(|cid| preview_providers.get(cid)),
        ) {
            key_paths(&additions, "", &mut preview.preserved_user_keys);
        }

        let (result, writes) = crate::dry_run::capture(|| {
            Self::switch_normal(&preview_state, app_type.clone(), id, &preview_providers)
        });
        preview.warnings = result?.warnings;

        // cc-switch's own bookkeeping (backups, injection records) is not
        // part of what the client app sees.
        let own_dir = crate::config::get_app_config_dir();
        for write in writes {
            if write.path.starts_with(&own_dir) {
                continue;
            }
            preview.files.push(preview_file(write.path, write.content));
        }
        Ok(preview)
    }
}

pub(crate) fn preview_file(path: PathBuf, content: Option<Vec<u8>>) -> SwitchPreviewFile {
    let before_bytes = std::fs::read(&path).ok();
    let display = path.to_string_lossy().to_string();
    let changed = before_bytes != content;
    let as_text = |bytes: &Option<Vec<u8>>| {
        bytes
            .as_ref()
            .and_then(|b| String::from_utf8(b.clone()).ok())
    };
    let before = as_text(&before_bytes);
    let after = as_text(&content);
    let diff = if changed {
        unified_diff(
            &display,
            before.as_deref().unwrap_or(""),
            after.as_deref().unwrap_or(""),
        )
    } else {
        String::new()
    };
    SwitchPreviewFile {
        path: display,
        existed: before_bytes.is_some(),
        deleted: content.is_none(),
        changed,
        diff,
        before,
        after,
        after_bytes: content,
    }
}
