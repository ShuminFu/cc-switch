//! CA-21: prompts shared with declarative apps that declare a `promptFile`.
//!
//! A declarative app does not own prompts; prompts of the built-in apps list
//! it in `target_apps` (AG-14). Its file is always written in composed form
//! (AG-13 markers), so text the user wrote outside CC Switch's blocks is kept
//! and only blocks CC Switch wrote are replaced (ADR-0014).

use std::path::PathBuf;

use super::*;
use crate::services::declarative_apps::{self, engine};

/// The prompt file of declarative app `id` (`None`: no such app, or it
/// declares no prompt file).
pub(super) fn prompt_path(state: &AppState, id: &str) -> Result<Option<PathBuf>, AppError> {
    let Ok(spec) = declarative_apps::find_spec(&state.db, id) else {
        return Ok(None);
    };
    match &spec.prompt_file {
        Some(p) => engine::resolve_home_path(p).map(Some),
        None => Ok(None),
    }
}

/// Ids of the declarative apps with a prompt file.
pub(super) fn target_ids(state: &AppState) -> Vec<String> {
    declarative_apps::specs(&state.db)
        .into_iter()
        .filter(|(s, _)| s.prompt_file.is_some())
        .map(|(s, _)| s.id)
        .collect()
}

/// Enabled prompts of the built-in apps shared with `id`, in order.
fn enabled_for(state: &AppState, id: &str) -> Result<Vec<Prompt>, AppError> {
    let mut list = Vec::new();
    for owner in PROMPT_APPS {
        for p in state.db.get_prompts(owner)?.into_values() {
            if p.enabled && p.target_apps.iter().flatten().any(|t| t == id) {
                list.push(p);
            }
        }
    }
    list.sort_by_key(|p| (p.sort_index.unwrap_or(i64::MAX), p.created_at.unwrap_or(0)));
    Ok(list)
}

/// Whether a templated prompt is written to `id`.
pub(super) fn has_templated(state: &AppState, id: &str) -> Result<bool, AppError> {
    Ok(enabled_for(state, id)?.iter().any(|p| p.templated))
}

/// The content `id`'s prompt file should have (`None`: leave it alone).
pub(super) fn desired(
    state: &AppState,
    id: &str,
    path: &std::path::Path,
) -> Result<Option<String>, AppError> {
    let current = read_file(path);
    let mut blocks = Vec::new();
    for p in enabled_for(state, id)? {
        blocks.push((p.id.clone(), render_for(state, id, &p)?));
    }
    let next = prompt_compose::compose(current.as_deref().unwrap_or_default(), &blocks);
    if current.is_none() && next.is_empty() {
        return Ok(None);
    }
    Ok(Some(next))
}
