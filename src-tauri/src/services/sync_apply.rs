//! Applying a downloaded sync snapshot (CCS-1203).
//!
//! Every way of applying a snapshot (structured bundle, per-entity merge,
//! legacy `db.sql`) goes through one [`ApplyTransaction`]: it owns the
//! backup of the skill files, the database import and the post-apply hook,
//! so there is exactly one rollback path.

use crate::database::sync_bundle::SyncBundle;
use crate::database::sync_merge::{self, MergeBase};
use crate::database::Database;
use crate::error::AppError;

use super::sync_protocol::{
    backup_current_skills, localized, restore_skills_from_backup, restore_skills_zip, REMOTE_BUNDLE,
};
use super::webdav_sync::archive::SkillsBackup;

/// Post-apply hook: runs once, after the import succeeded.
type PostApply<'a> = Box<dyn FnOnce(&Database) + 'a>;

/// One application of a remote snapshot to the local data.
///
/// The skill files are replaced first (after a backup); the database import
/// runs in [`ApplyTransaction::commit`]. When anything after the backup
/// fails, the skill files are restored from it; when the import succeeds,
/// the post-apply hook runs.
pub(crate) struct ApplyTransaction<'a> {
    db: &'a Database,
    skills_backup: Option<SkillsBackup>,
    post_apply: Option<PostApply<'a>>,
}

impl<'a> ApplyTransaction<'a> {
    pub(crate) fn begin(db: &'a Database) -> Self {
        Self {
            db,
            skills_backup: None,
            post_apply: None,
        }
    }

    /// Runs `hook` after a successful commit (e.g. remembering the merge
    /// base and the manifest this device now has, CCS-1018).
    pub(crate) fn on_applied(mut self, hook: impl FnOnce(&Database) + 'a) -> Self {
        self.post_apply = Some(Box::new(hook));
        self
    }

    /// Replaces the local skill files with `skills_zip`, keeping a backup
    /// for the rollback.
    pub(crate) fn replace_skills(&mut self, skills_zip: &[u8]) -> Result<(), AppError> {
        if self.skills_backup.is_none() {
            self.skills_backup = Some(backup_current_skills()?);
        }
        if let Err(err) = restore_skills_zip(skills_zip) {
            return Err(self.rollback(err));
        }
        Ok(())
    }

    /// Runs the database import; rolls the skill files back when it fails.
    pub(crate) fn commit<T>(
        mut self,
        import: impl FnOnce(&Database) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        match import(self.db) {
            Ok(value) => {
                if let Some(hook) = self.post_apply.take() {
                    hook(self.db);
                }
                Ok(value)
            }
            Err(err) => Err(self.rollback(err)),
        }
    }

    /// The single rollback path: restores the skill files (when replaced)
    /// and returns the error to report.
    fn rollback(&mut self, err: AppError) -> AppError {
        let Some(backup) = self.skills_backup.take() else {
            return err;
        };
        match restore_skills_from_backup(&backup) {
            Ok(()) => err,
            Err(rollback_err) => localized(
                "sync.db_import_and_rollback_failed",
                format!("导入数据库失败: {err}; 同时回滚 Skills 失败: {rollback_err}"),
                format!(
                    "Database import failed: {err}; skills rollback also failed: {rollback_err}"
                ),
            ),
        }
    }
}

pub(crate) fn parse_bundle(bundle_json: &[u8]) -> Result<SyncBundle, AppError> {
    serde_json::from_slice(bundle_json).map_err(|e| AppError::Json {
        path: REMOTE_BUNDLE.to_string(),
        source: e,
    })
}

/// Apply a structured bundle (CCS-303): no SQL from the remote is executed.
pub(crate) fn apply_bundle_snapshot(
    tx: ApplyTransaction<'_>,
    bundle_json: &[u8],
    skills_zip: &[u8],
) -> Result<(), AppError> {
    let bundle = parse_bundle(bundle_json)?;
    let mut tx = tx;
    tx.replace_skills(skills_zip)?;
    tx.commit(|db| db.import_sync_bundle(&bundle))
}

fn touches_skills(tables: &std::collections::BTreeSet<String>) -> bool {
    tables.contains("skills") || tables.contains("skill_repos")
}

/// Per-entity merge of a downloaded bundle into the local data (CCS-724).
/// Returns the new merge base (the remote's rows). With `strict`, any
/// same-row conflict aborts before anything is changed.
pub(crate) fn apply_bundle_snapshot_merging(
    tx: ApplyTransaction<'_>,
    bundle_json: &[u8],
    skills_zip: &[u8],
    base: Option<&MergeBase>,
    resolve_keys: bool,
    strict: bool,
) -> Result<MergeBase, AppError> {
    let db = tx.db;
    let remote = parse_bundle(bundle_json)?;
    if remote.format != crate::database::sync_bundle::BUNDLE_FORMAT
        || remote.version != crate::database::sync_bundle::BUNDLE_VERSION
    {
        // The import reports the incompatibility.
        db.import_sync_bundle(&remote)?;
        return Ok(MergeBase::new());
    }
    let local = db.export_sync_bundle_opts(resolve_keys)?;
    let pks = db.sync_primary_keys(&[&local, &remote])?;
    // An automatic merge needs a common base (this device synced with the
    // remote before) and local edits to keep; otherwise the user decides
    // (download, or overwrite the remote).
    if strict && base.is_none() {
        return Err(AppError::Message(
            "no merge base for this remote".to_string(),
        ));
    }
    let empty = MergeBase::new();
    let outcome = sync_merge::merge(base.unwrap_or(&empty), &local, &remote, &pks);
    // With no local changes since the base the merge is a fast-forward to
    // the remote (device-local columns and settings stay, CCS-905), so an
    // upload after a mere provider switch does not stop at a conflict.
    if strict && !outcome.conflicts.is_empty() {
        return Err(localized(
            "sync.merge_conflict",
            format!(
                "两台设备修改了相同的条目（{} 处冲突），需要手动选择保留哪一方",
                outcome.conflicts.len()
            ),
            format!(
                "Both devices changed the same entries ({} conflict(s)); choose which side to keep",
                outcome.conflicts.len()
            ),
        ));
    }
    if !outcome.conflicts.is_empty() {
        log::warn!(
            "[sync] {} same-row conflict(s) resolved in favour of the remote: {:?}",
            outcome.conflicts.len(),
            outcome.conflicts
        );
    }
    // Skill files travel as one archive: keep the local ones when only this
    // device changed skills.
    let keep_local_skills =
        touches_skills(&outcome.local_changed) && !touches_skills(&outcome.remote_changed);
    let mut tx = tx;
    if !keep_local_skills {
        tx.replace_skills(skills_zip)?;
    }
    tx.commit(|db| db.import_sync_bundle(&outcome.bundle))?;
    Ok(sync_merge::base_of(&remote, &pks))
}

/// Apply a legacy `db.sql` snapshot written by older clients.
pub(crate) fn apply_snapshot(
    tx: ApplyTransaction<'_>,
    db_sql: &[u8],
    skills_zip: &[u8],
) -> Result<(), AppError> {
    let sql_str = std::str::from_utf8(db_sql).map_err(|e| {
        localized(
            "sync.sql_not_utf8",
            format!("SQL 非 UTF-8: {e}"),
            format!("SQL is not valid UTF-8: {e}"),
        )
    })?;
    let mut tx = tx;
    tx.replace_skills(skills_zip)?;
    tx.commit(|db| db.import_sql_string_for_sync(sql_str))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn zip_with(name: &str, body: &str) -> Vec<u8> {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buf);
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(body.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        buf.into_inner()
    }

    fn skills_dir() -> std::path::PathBuf {
        crate::services::skill::SkillService::get_ssot_dir().expect("ssot dir")
    }

    /// A failed import restores the skill files from the backup and skips
    /// the post-apply hook; a successful one runs it once.
    #[test]
    #[serial_test::serial]
    fn failed_import_rolls_back_skills_and_skips_the_hook() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let db = Database::memory().expect("db");
        let ssot = skills_dir();
        std::fs::create_dir_all(ssot.join("local-skill")).unwrap();
        std::fs::write(ssot.join("local-skill/SKILL.md"), "mine").unwrap();
        let zip = zip_with("remote-skill/SKILL.md", "theirs");

        let ran = Cell::new(0);
        let mut tx = ApplyTransaction::begin(&db).on_applied(|_| ran.set(ran.get() + 1));
        tx.replace_skills(&zip).unwrap();
        assert!(ssot.join("remote-skill/SKILL.md").exists());
        let err = tx
            .commit(|_| -> Result<(), AppError> { Err(AppError::Message("boom".into())) })
            .unwrap_err();
        assert!(err.to_string().contains("boom"), "{err}");
        assert_eq!(ran.get(), 0);
        assert_eq!(
            std::fs::read_to_string(ssot.join("local-skill/SKILL.md")).unwrap(),
            "mine"
        );
        assert!(!ssot.join("remote-skill").exists());

        let mut tx = ApplyTransaction::begin(&db).on_applied(|_| ran.set(ran.get() + 1));
        tx.replace_skills(&zip).unwrap();
        tx.commit(|_| Ok(())).unwrap();
        assert_eq!(ran.get(), 1);
        assert!(ssot.join("remote-skill/SKILL.md").exists());
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }
}
