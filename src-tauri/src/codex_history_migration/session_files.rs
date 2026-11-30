//! Session JSONL / state-db rewriting and backups for the Codex history migrations (split out of codex_history_migration.rs, CCS-607).

use super::*;

/// Files modified within this window are assumed to still be written by a
/// running Codex process and are left for a later migration run (CCS-116).
pub(super) const RECENTLY_MODIFIED_GRACE: Duration = Duration::from_secs(60);

/// Max re-read attempts when a session file changes while being rewritten.
pub(super) const MAX_REWRITE_ATTEMPTS: usize = 3;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct JsonlMigrationStats {
    pub(super) migrated: usize,
    pub(super) deferred: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RewriteOutcome {
    Rewritten,
    Unchanged,
    /// Skipped because the file is being written concurrently or is held open
    /// by another process (a live Codex session); retry later.
    Deferred,
    /// The file is not valid UTF-8; it is left untouched and reported (CCS-415).
    SkippedInvalidUtf8,
}

#[cfg(test)]
pub(super) fn migrate_codex_jsonl_files(
    codex_dir: &Path,
    source_provider_ids: &BTreeSet<String>,
    backup_root: &Path,
) -> Result<usize, AppError> {
    migrate_codex_jsonl_files_deferring_recent(
        codex_dir,
        source_provider_ids,
        backup_root,
        Duration::ZERO,
    )
    .map(|stats| stats.migrated)
}

#[cfg(test)]
pub(super) fn migrate_codex_jsonl_files_deferring_recent(
    codex_dir: &Path,
    source_provider_ids: &BTreeSet<String>,
    backup_root: &Path,
    recent_grace: Duration,
) -> Result<JsonlMigrationStats, AppError> {
    migrate_codex_jsonl_files_reporting(
        codex_dir,
        source_provider_ids,
        backup_root,
        recent_grace,
        &mut Vec::new(),
    )
}

/// Rewrites every session file; a failure on one file never aborts the batch
/// (CCS-415). Invalid UTF-8 files are skipped for good; other per-file errors
/// count as deferred so the migration is retried on the next start.
pub(super) fn migrate_codex_jsonl_files_reporting(
    codex_dir: &Path,
    source_provider_ids: &BTreeSet<String>,
    backup_root: &Path,
    recent_grace: Duration,
    warnings: &mut Vec<String>,
) -> Result<JsonlMigrationStats, AppError> {
    let mut files = Vec::new();
    collect_jsonl_files(&codex_dir.join("sessions"), &mut files, 0, 8);
    collect_jsonl_files(&codex_dir.join("archived_sessions"), &mut files, 0, 4);

    let source_provider_ids: HashSet<String> = source_provider_ids.iter().cloned().collect();
    let mut stats = JsonlMigrationStats::default();
    for file_path in files {
        match rewrite_codex_session_file_lines(
            &file_path,
            codex_dir,
            backup_root,
            recent_grace,
            |line| rewrite_codex_session_meta_line(line, &source_provider_ids),
        ) {
            Ok(RewriteOutcome::Rewritten) => stats.migrated += 1,
            Ok(RewriteOutcome::Unchanged) => {}
            Ok(RewriteOutcome::Deferred) => stats.deferred += 1,
            Ok(RewriteOutcome::SkippedInvalidUtf8) => warnings.push(format!(
                "codex_session_invalid_utf8:{}",
                file_path.display()
            )),
            Err(err) => {
                log::warn!(
                    "Failed to migrate Codex session file {}: {err}",
                    file_path.display()
                );
                warnings.push(format!(
                    "codex_session_failed:{}:{err}",
                    file_path.display()
                ));
                stats.deferred += 1;
            }
        }
    }
    Ok(stats)
}

pub(super) fn collect_jsonl_files(dir: &Path, files: &mut Vec<PathBuf>, depth: u8, max_depth: u8) {
    if depth > max_depth || !dir.is_dir() {
        return;
    }

    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            log::debug!(
                "Failed to read Codex session directory {}: {err}",
                dir.display()
            );
            return;
        }
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_jsonl_files(&path, files, depth + 1, max_depth);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("jsonl") {
            files.push(path);
        }
    }
}

#[cfg(test)]
pub(super) fn rewrite_codex_session_file_for_provider_bucket(
    path: &Path,
    codex_dir: &Path,
    source_provider_ids: &HashSet<String>,
    backup_root: &Path,
) -> Result<bool, AppError> {
    rewrite_codex_session_file_lines(path, codex_dir, backup_root, Duration::ZERO, |line| {
        rewrite_codex_session_meta_line(line, source_provider_ids)
    })
    .map(|outcome| outcome == RewriteOutcome::Rewritten)
}

/// Rewrite matching lines of a Codex session JSONL file.
///
/// Codex may append to the file at any time, so the rewrite is guarded:
/// - files modified within `recent_grace`, or held open by another process
///   (a live Codex session, best effort), are deferred;
/// - otherwise the file is fingerprinted (mtime + size) before reading and
///   re-checked right before the atomic replace. On a concurrent change the
///   file is re-read and the rewrite re-applied (up to
///   [`MAX_REWRITE_ATTEMPTS`]); if it never settles the file is deferred;
/// - bytes appended to the old inode between the last check and the rename are
///   carried over into the new file, so no line is lost (CCS-415);
/// - a file that is not valid UTF-8 is skipped and reported, never fatal.
pub(super) fn rewrite_codex_session_file_lines(
    path: &Path,
    codex_dir: &Path,
    backup_root: &Path,
    recent_grace: Duration,
    rewrite_line: impl Fn(&str) -> Option<String>,
) -> Result<RewriteOutcome, AppError> {
    rewrite_codex_session_file_lines_hooked(
        path,
        codex_dir,
        backup_root,
        recent_grace,
        rewrite_line,
        &|| {},
    )
}

pub(super) fn rewrite_lines(
    content: &str,
    rewrite_line: &impl Fn(&str) -> Option<String>,
) -> (String, bool) {
    let mut rewritten = String::with_capacity(content.len());
    let mut changed = false;
    for segment in content.split_inclusive('\n') {
        let (line, newline) = segment
            .strip_suffix('\n')
            .map(|line| (line, "\n"))
            .unwrap_or((segment, ""));
        if let Some(next_line) = rewrite_line(line) {
            rewritten.push_str(&next_line);
            changed = true;
        } else {
            rewritten.push_str(line);
        }
        rewritten.push_str(newline);
    }
    (rewritten, changed)
}

/// `before_replace` runs between the final fingerprint check and the rename;
/// tests use it to simulate a writer racing the replace.
pub(super) fn rewrite_codex_session_file_lines_hooked(
    path: &Path,
    codex_dir: &Path,
    backup_root: &Path,
    recent_grace: Duration,
    rewrite_line: impl Fn(&str) -> Option<String>,
    before_replace: &dyn Fn(),
) -> Result<RewriteOutcome, AppError> {
    use std::io::{Read, Seek, SeekFrom, Write};

    if !recent_grace.is_zero() && crate::shared_file::modified_within(path, recent_grace) {
        log::info!(
            "Deferring Codex session file modified within the last {}s: {}",
            recent_grace.as_secs(),
            path.display()
        );
        return Ok(RewriteOutcome::Deferred);
    }

    for _attempt in 0..MAX_REWRITE_ATTEMPTS {
        let metadata_before = fs::metadata(path).map_err(|e| AppError::io(path, e))?;
        let modified_before = metadata_before.modified().ok();
        let len_before = metadata_before.len();
        let bytes = fs::read(path).map_err(|e| AppError::io(path, e))?;
        let Ok(content) = String::from_utf8(bytes) else {
            log::warn!(
                "Skipping Codex session file that is not valid UTF-8: {}",
                path.display()
            );
            return Ok(RewriteOutcome::SkippedInvalidUtf8);
        };

        let (rewritten, changed) = rewrite_lines(&content, &rewrite_line);
        if !changed {
            return Ok(RewriteOutcome::Unchanged);
        }

        // Probed before this process opens its own handle (the Windows probe
        // cannot tell its own handles from Codex's).
        if file_open_by_other_process(path) {
            log::info!(
                "Deferring Codex session file held open by another process: {}",
                path.display()
            );
            return Ok(RewriteOutcome::Deferred);
        }

        if !codex_session_file_unchanged(path, modified_before, len_before)? {
            continue;
        }
        backup_codex_jsonl_file(path, codex_dir, backup_root)?;
        // Keep a handle on the original inode so anything appended to it after
        // the last check can be carried over into the replacement.
        let mut original = fs::File::open(path).map_err(|e| AppError::io(path, e))?;
        if !codex_session_file_unchanged(path, modified_before, len_before)? {
            continue;
        }
        before_replace();
        atomic_write(path, rewritten.as_bytes())?;

        let len_now = original
            .metadata()
            .map_err(|e| AppError::io(path, e))?
            .len();
        if len_now > len_before {
            let mut tail = Vec::new();
            original
                .seek(SeekFrom::Start(len_before))
                .and_then(|_| original.read_to_end(&mut tail))
                .map_err(|e| AppError::io(path, e))?;
            let tail = match String::from_utf8(tail) {
                Ok(text) => rewrite_lines(&text, &rewrite_line).0.into_bytes(),
                Err(err) => err.into_bytes(),
            };
            let mut target = fs::OpenOptions::new()
                .append(true)
                .open(path)
                .map_err(|e| AppError::io(path, e))?;
            target
                .write_all(&tail)
                .and_then(|_| target.sync_all())
                .map_err(|e| AppError::io(path, e))?;
            log::info!(
                "Carried {} bytes appended during the rewrite into {}",
                tail.len(),
                path.display()
            );
        }
        return Ok(RewriteOutcome::Rewritten);
    }

    log::warn!(
        "Codex session file changed during migration, deferring: {}",
        path.display()
    );
    Ok(RewriteOutcome::Deferred)
}

/// Best-effort check whether another process holds `path` open (CCS-415).
/// Replacing a file a live Codex session appends to would send its further
/// writes to an unlinked inode. Any probe failure answers `false`; the mtime
/// grace period stays the primary guard.
#[cfg(target_os = "linux")]
pub(super) fn file_open_by_other_process(path: &Path) -> bool {
    let Ok(target) = fs::canonicalize(path) else {
        return false;
    };
    let me = std::process::id();
    let Ok(procs) = fs::read_dir("/proc") else {
        return false;
    };
    for proc_entry in procs.flatten() {
        let Some(pid) = proc_entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        if pid == me {
            continue;
        }
        let Ok(fds) = fs::read_dir(proc_entry.path().join("fd")) else {
            continue;
        };
        if fds
            .flatten()
            .any(|fd| fs::read_link(fd.path()).is_ok_and(|link| link == target))
        {
            return true;
        }
    }
    false
}

#[cfg(target_os = "macos")]
pub(super) fn file_open_by_other_process(path: &Path) -> bool {
    let Ok(output) = std::process::Command::new("lsof")
        .arg("-t")
        .arg("--")
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return false;
    };
    let me = std::process::id();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.trim().parse::<u32>().ok())
        .any(|pid| pid != me)
}

#[cfg(windows)]
pub(super) fn file_open_by_other_process(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    // An exclusive open (no sharing) fails with ERROR_SHARING_VIOLATION while
    // any other handle is open.
    match fs::OpenOptions::new().read(true).share_mode(0).open(path) {
        Ok(_) => false,
        Err(err) => err.raw_os_error() == Some(32),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(super) fn file_open_by_other_process(_path: &Path) -> bool {
    false
}

pub(super) fn codex_session_file_unchanged(
    path: &Path,
    modified_before: Option<SystemTime>,
    len_before: u64,
) -> Result<bool, AppError> {
    let metadata_after = fs::metadata(path).map_err(|e| AppError::io(path, e))?;
    Ok(metadata_after.modified().ok() == modified_before && metadata_after.len() == len_before)
}

pub(super) fn rewrite_codex_session_meta_line(
    line: &str,
    source_provider_ids: &HashSet<String>,
) -> Option<String> {
    if !line.contains("\"session_meta\"") || !line.contains("\"model_provider\"") {
        return None;
    }

    let mut value: Value = serde_json::from_str(line).ok()?;
    if value.get("type").and_then(Value::as_str) != Some("session_meta") {
        return None;
    }

    let payload = value.get_mut("payload")?.as_object_mut()?;
    let current_provider = payload.get("model_provider")?.as_str()?;
    if !source_provider_ids.contains(current_provider) {
        return None;
    }

    payload.insert(
        "model_provider".to_string(),
        Value::String(CC_SWITCH_CODEX_MODEL_PROVIDER_ID.to_string()),
    );
    serde_json::to_string(&value).ok()
}

pub(super) fn migrate_codex_state_dbs(
    codex_dir: &Path,
    source_provider_ids: &BTreeSet<String>,
    backup_root: &Path,
    warnings: &mut Vec<String>,
) -> Result<usize, AppError> {
    let config_text = read_codex_config_text().unwrap_or_default();
    let mut migrated = 0;
    for db_path in codex_state_db_paths(codex_dir, &config_text) {
        migrated += migrate_codex_state_db_provider_bucket_reporting(
            &db_path,
            codex_dir,
            source_provider_ids,
            backup_root,
            warnings,
        )?;
    }
    Ok(migrated)
}

#[cfg(test)]
pub(super) fn migrate_codex_state_db_provider_bucket(
    db_path: &Path,
    codex_dir: &Path,
    source_provider_ids: &BTreeSet<String>,
    backup_root: &Path,
) -> Result<usize, AppError> {
    migrate_codex_state_db_provider_bucket_reporting(
        db_path,
        codex_dir,
        source_provider_ids,
        backup_root,
        &mut Vec::new(),
    )
}

pub(super) fn migrate_codex_state_db_provider_bucket_reporting(
    db_path: &Path,
    codex_dir: &Path,
    source_provider_ids: &BTreeSet<String>,
    backup_root: &Path,
    warnings: &mut Vec<String>,
) -> Result<usize, AppError> {
    if !db_path.exists() || source_provider_ids.is_empty() {
        return Ok(0);
    }

    let conn = open_state_db_read_only(db_path)?;
    if !state_db_write_allowed(db_path, &conn, MIGRATE_STATE_DB_COLUMNS, warnings) {
        return Ok(0);
    }

    let placeholders = placeholders(source_provider_ids.len());
    let count_sql =
        format!("SELECT COUNT(*) FROM threads WHERE model_provider IN ({placeholders})");
    let matching_rows: i64 = conn
        .query_row(
            &count_sql,
            params_from_iter(source_provider_ids.iter()),
            |row| row.get(0),
        )
        .map_err(|e| AppError::Database(format!("统计 Codex state DB 待迁移行失败: {e}")))?;
    if matching_rows == 0 {
        return Ok(0);
    }

    backup_codex_state_db(db_path, codex_dir, backup_root, &conn)?;
    drop(conn);

    let update_sql =
        format!("UPDATE threads SET model_provider = ? WHERE model_provider IN ({placeholders})");
    let mut values = Vec::with_capacity(source_provider_ids.len() + 1);
    values.push(CC_SWITCH_CODEX_MODEL_PROVIDER_ID.to_string());
    values.extend(source_provider_ids.iter().cloned());
    let mut conn = open_state_db_read_write(db_path)?;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| AppError::Database(format!("开启 Codex state DB 迁移事务失败: {e}")))?;
    if !state_db_write_allowed(db_path, &tx, MIGRATE_STATE_DB_COLUMNS, warnings) {
        return Ok(0);
    }
    let changed = tx
        .execute(&update_sql, params_from_iter(values.iter()))
        .map_err(|e| AppError::Database(format!("迁移 Codex state DB provider 失败: {e}")))?;
    tx.commit()
        .map_err(|e| AppError::Database(format!("提交 Codex state DB 迁移事务失败: {e}")))?;
    Ok(changed)
}

pub(super) fn placeholders(count: usize) -> String {
    std::iter::repeat_n("?", count)
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn backup_codex_jsonl_file(
    path: &Path,
    codex_dir: &Path,
    backup_root: &Path,
) -> Result<(), AppError> {
    let backup_path = backup_root
        .join("jsonl")
        .join(relative_backup_path(path, codex_dir));
    copy_existing_file(path, &backup_path)
}

pub(super) fn backup_codex_state_db(
    db_path: &Path,
    codex_dir: &Path,
    backup_root: &Path,
    source_conn: &Connection,
) -> Result<(), AppError> {
    let backup_path = backup_root
        .join("state")
        .join(relative_backup_path(db_path, codex_dir));
    if let Some(parent) = backup_path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }

    let mut backup_conn = Connection::open(&backup_path)
        .map_err(|e| AppError::Database(format!("创建 Codex state DB 备份失败: {e}")))?;
    let backup = Backup::new(source_conn, &mut backup_conn)
        .map_err(|e| AppError::Database(format!("初始化 Codex state DB 备份失败: {e}")))?;
    backup
        .run_to_completion(5, Duration::from_millis(25), None)
        .map_err(|e| AppError::Database(format!("写入 Codex state DB 备份失败: {e}")))?;
    Ok(())
}

pub(super) fn backup_provider_settings_config(
    provider_id: &str,
    settings_config: &Value,
    backup_root: &Path,
) -> Result<(), AppError> {
    let backup_path = backup_root
        .join("providers")
        .join(provider_settings_backup_filename(provider_id));
    if let Some(parent) = backup_path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }

    let payload = serde_json::json!({
        "providerId": provider_id,
        "settingsConfig": settings_config,
    });
    let bytes =
        serde_json::to_vec_pretty(&payload).map_err(|e| AppError::JsonSerialize { source: e })?;
    atomic_write(&backup_path, &bytes)
}

pub(super) fn provider_settings_backup_filename(provider_id: &str) -> String {
    let safe_id: String = provider_id
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let safe_id = if safe_id.is_empty() {
        "provider".to_string()
    } else {
        safe_id
    };
    // Keep the hash stable across processes while avoiding collisions after sanitization.
    let digest = Sha256::digest(provider_id.as_bytes());
    let hash = digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("{hash}-{safe_id}.settings_config.json")
}

pub(super) fn copy_existing_file(source: &Path, target: &Path) -> Result<(), AppError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    copy_file(source, target)
}

pub(super) fn relative_backup_path(path: &Path, root: &Path) -> PathBuf {
    if let Ok(relative) = path.strip_prefix(root) {
        return relative.to_path_buf();
    }

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    let hash = hasher.finish();
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    PathBuf::from("external").join(format!("{hash:016x}-{file_name}"))
}
