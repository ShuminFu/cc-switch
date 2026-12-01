//! Skills of declarative apps (CA-21).
//!
//! A spec may declare `skillsDir` (home-relative, checked like declared
//! files). The skills selected for the app are synced from the SSOT into it
//! (symlink or copy, like built-in apps). Following ADR-0014, CC Switch only
//! touches entries it wrote: a folder that already exists and is not CC
//! Switch's is never replaced, and on deselection only a symlink into the
//! SSOT or an unchanged copy is removed.

use std::path::{Path, PathBuf};

use super::{engine, find_spec, load_state, save_state, DeclarativeAppState};
use crate::database::Database;
use crate::error::AppError;
use crate::services::skill::SkillService;

fn skills_dir(db: &Database, app_id: &str) -> Result<PathBuf, AppError> {
    let spec = find_spec(db, app_id)?;
    let dir = spec.skills_dir.as_deref().ok_or_else(|| {
        AppError::InvalidInput(format!("app '{app_id}' does not declare a skills folder"))
    })?;
    engine::resolve_home_path(dir)
}

fn same_tree(a: &Path, b: &Path) -> bool {
    let read = |p: &Path| std::fs::read(p.join("SKILL.md")).ok();
    read(a).is_some() && read(a) == read(b)
}

/// Whether `dest` is CC Switch's copy or link of SSOT skill `directory`.
fn is_ours(dest: &Path, ssot: &Path, directory: &str) -> bool {
    SkillService::is_symlink_to_ssot(dest, ssot)
        || (!SkillService::is_symlink(dest) && same_tree(dest, &ssot.join(directory)))
}

fn sync_error(e: anyhow::Error) -> AppError {
    AppError::Message(format!("{e:#}"))
}

/// Sync exactly `directories` (installed skills) into the app's skills folder.
pub fn set_skills(
    db: &Database,
    app_id: &str,
    directories: Vec<String>,
) -> Result<DeclarativeAppState, AppError> {
    let dir = skills_dir(db, app_id)?;
    let installed = db.get_all_installed_skills()?;
    let known: Vec<&str> = installed.values().map(|s| s.directory.as_str()).collect();
    let mut wanted: Vec<String> = Vec::new();
    for d in directories {
        if known.contains(&d.as_str()) && !wanted.contains(&d) {
            wanted.push(d);
        }
    }
    let ssot = SkillService::get_ssot_dir().map_err(sync_error)?;
    let mut state = load_state(db, app_id);

    for d in &wanted {
        let dest = dir.join(d);
        let exists = dest.exists() || SkillService::is_symlink(&dest);
        if exists && !state.skills.contains(d) && !is_ours(&dest, &ssot, d) {
            return Err(AppError::InvalidInput(format!(
                "{} already exists and was not written by CC Switch",
                dest.display()
            )));
        }
        SkillService::sync_into_dir(d, &dir).map_err(sync_error)?;
    }
    for d in state.skills.iter().filter(|d| !wanted.contains(d)) {
        let dest = dir.join(d);
        if is_ours(&dest, &ssot, d) {
            SkillService::remove_path(&dest).map_err(sync_error)?;
        } else if dest.exists() {
            log::info!(
                "[skills] {} was changed outside CC Switch; left in place",
                dest.display()
            );
        }
    }
    state.skills = wanted;
    save_state(db, app_id, &state)?;
    Ok(state)
}
