use super::*;
use crate::services::session_usage::{get_sync_state, update_sync_state};
use tempfile::tempdir;

fn write_jsonl(path: &Path, values: &[serde_json::Value]) {
    let contents = values
        .iter()
        .map(serde_json::Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(path, contents).unwrap();
}

fn session_meta(thread_id: &str, session_id: &str) -> serde_json::Value {
    serde_json::json!({
        "timestamp": "2026-07-10T03:00:00Z",
        "type": "session_meta",
        "payload": {
            "id": thread_id,
            "session_id": session_id,
            "source": if thread_id == session_id {
                serde_json::Value::String("cli".to_string())
            } else {
                serde_json::json!({ "subagent": {} })
            }
        }
    })
}

fn turn_context() -> serde_json::Value {
    serde_json::json!({
        "timestamp": "2026-07-10T03:00:01Z",
        "type": "turn_context",
        "payload": { "model": "gpt-5.6-sol" }
    })
}

fn token_count(input: u64, cached: u64, output: u64) -> serde_json::Value {
    serde_json::json!({
        "timestamp": "2026-07-10T03:00:02Z",
        "type": "event_msg",
        "payload": {
            "type": "token_count",
            "info": { "total_token_usage": {
                "input_tokens": input,
                "cached_input_tokens": cached,
                "output_tokens": output
            }}
        }
    })
}

#[test]
fn test_delta_first_event() {
    let prev = None;
    let current = CumulativeTokens {
        input: 17934,
        cached_input: 9600,
        output: 454,
    };
    let delta = compute_delta(&prev, &current);
    assert_eq!(delta.input, 17934);
    assert_eq!(delta.cached_input, 9600);
    assert_eq!(delta.output, 454);
    assert!(!delta.is_zero());
}

#[test]
fn test_delta_subsequent_event() {
    let prev = Some(CumulativeTokens {
        input: 17934,
        cached_input: 9600,
        output: 454,
    });
    let current = CumulativeTokens {
        input: 36722,
        cached_input: 27904,
        output: 804,
    };
    let delta = compute_delta(&prev, &current);
    assert_eq!(delta.input, 36722 - 17934);
    assert_eq!(delta.cached_input, 27904 - 9600);
    assert_eq!(delta.output, 804 - 454);
}

#[test]
fn test_delta_zero_at_task_boundary() {
    let prev = Some(CumulativeTokens {
        input: 58346,
        cached_input: 46976,
        output: 1045,
    });
    // task 边界：相同的累计值
    let current = CumulativeTokens {
        input: 58346,
        cached_input: 46976,
        output: 1045,
    };
    let delta = compute_delta(&prev, &current);
    assert!(delta.is_zero());
}

#[test]
fn test_delta_saturating_sub() {
    // 异常情况：当前值小于前值（不应发生，但需防护）
    let prev = Some(CumulativeTokens {
        input: 100,
        cached_input: 50,
        output: 30,
    });
    let current = CumulativeTokens {
        input: 80,
        cached_input: 40,
        output: 20,
    };
    let delta = compute_delta(&prev, &current);
    assert_eq!(delta.input, 0);
    assert_eq!(delta.cached_input, 0);
    assert_eq!(delta.output, 0);
    assert!(delta.is_zero());
}

#[test]
fn test_parse_cumulative_tokens_valid() {
    let json: serde_json::Value = serde_json::json!({
        "input_tokens": 17934,
        "cached_input_tokens": 9600,
        "output_tokens": 454,
        "reasoning_output_tokens": 233,
        "total_tokens": 18388
    });
    let tokens = parse_cumulative_tokens(&json).unwrap();
    assert_eq!(tokens.input, 17934);
    assert_eq!(tokens.cached_input, 9600);
    assert_eq!(tokens.output, 454);
}

#[test]
fn test_parse_cumulative_tokens_null() {
    let json = serde_json::Value::Null;
    assert!(parse_cumulative_tokens(&json).is_none());
}

#[test]
fn test_parse_cumulative_tokens_alt_field_names() {
    // 某些版本可能使用 cache_read_input_tokens 而非 cached_input_tokens
    let json: serde_json::Value = serde_json::json!({
        "input_tokens": 1000,
        "cache_read_input_tokens": 500,
        "output_tokens": 200
    });
    let tokens = parse_cumulative_tokens(&json).unwrap();
    assert_eq!(tokens.cached_input, 500);
}

#[test]
fn test_collect_codex_session_files_nonexistent() {
    let files = collect_codex_session_files(Path::new("/nonexistent/path"));
    assert!(files.is_empty());
}

#[test]
fn test_subagent_identity_prefers_unique_thread_id() {
    let identity =
        parse_codex_session_identity(session_meta("child", "parent").get("payload").unwrap())
            .unwrap();

    assert_eq!(identity.thread_id, "child");
    assert!(identity.carries_history_snapshot);
}

/// FIX-26: a file synced while a token_count line is half written imports that
/// event once the line is complete, and every event exactly once.
#[test]
fn fix26_file_written_in_two_halves_imports_every_event_once() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let file = temp.path().join("rollout-split.jsonl");
    let lines = [
        session_meta("split", "split").to_string(),
        turn_context().to_string(),
        token_count(100, 50, 10).to_string(),
        token_count(300, 120, 40).to_string(),
    ];
    let full = lines.join("\n") + "\n";
    // cut in the middle of the last token_count line
    let cut = full.len() - lines[3].len() / 2;
    fs::write(&file, &full[..cut]).unwrap();
    assert_eq!(sync_single_codex_file(&db, &file)?, (1, 0));

    fs::write(&file, &full).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert_eq!(
        sync_single_codex_file(&db, &file)?,
        (1, 0),
        "second half imported"
    );

    let conn = lock_conn!(db.conn);
    let (rows, input, output): (i64, i64, i64) = conn.query_row(
        "SELECT COUNT(*), SUM(input_tokens), SUM(output_tokens) FROM proxy_request_logs",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!((rows, input, output), (2, 300, 40), "each delta once");
    Ok(())
}

fn bump_mtime(path: &Path, secs: u64) {
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(secs);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(later)
        .unwrap();
}

fn stored_row(db: &Database, path: &Path) -> CodexSyncRow {
    let conn = db.conn.lock().expect("conn");
    conn.query_row(
        "SELECT last_modified, last_line_offset, last_byte_offset, parse_state
             FROM session_log_sync WHERE file_path = ?1",
        [path.to_string_lossy()],
        codex_sync_row,
    )
    .unwrap()
}

fn usage_rows(db: &Database) -> Vec<(String, i64, i64, i64)> {
    let conn = db.conn.lock().expect("conn");
    let mut stmt = conn
        .prepare(
            "SELECT request_id, input_tokens, cache_read_tokens, output_tokens
                 FROM proxy_request_logs ORDER BY request_id",
        )
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// FIX-26: the second import seeks to the stored byte offset and continues
/// from the stored cumulative totals. The already-read prefix is blanked
/// (same length) before the second import: re-parsing it would lose the
/// thread id, model and token baseline, so the exact rows prove the resume.
#[test]
fn fix26_codex_resumes_at_byte_offset_with_stored_parse_state() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let file = temp.path().join("rollout-resume.jsonl");
    let first = [
        session_meta("resume", "resume").to_string(),
        turn_context().to_string(),
        token_count(100, 50, 10).to_string(),
    ]
    .join("\n")
        + "\n";
    fs::write(&file, &first).unwrap();
    assert_eq!(sync_single_codex_file(&db, &file)?, (1, 0));

    let row = stored_row(&db, &file);
    assert_eq!(row.last_byte_offset, Some(first.len() as i64));
    assert_eq!(row.last_line_offset, 3);
    let state: FileParseState = serde_json::from_str(row.parse_state.as_deref().unwrap()).unwrap();
    assert_eq!(state.thread_id.as_deref(), Some("resume"));
    assert_eq!(state.current_model, "gpt-5.6-sol");
    assert_eq!(state.event_index, 1);
    assert_eq!(
        state.prev_total,
        Some(CumulativeTokens {
            input: 100,
            cached_input: 50,
            output: 10
        })
    );

    let blanked: String = first
        .chars()
        .map(|c| if c == '\n' { '\n' } else { ' ' })
        .collect();
    let appended = token_count(250, 120, 40).to_string() + "\n";
    fs::write(&file, blanked + &appended).unwrap();
    bump_mtime(&file, 5);
    assert_eq!(sync_single_codex_file(&db, &file)?, (1, 0));

    assert_eq!(
        usage_rows(&db),
        vec![
            ("codex_session:thread-v1:resume:1".to_string(), 100, 50, 10),
            ("codex_session:thread-v1:resume:2".to_string(), 150, 70, 30),
        ]
    );
    let row = stored_row(&db, &file);
    assert_eq!(
        row.last_byte_offset,
        Some((first.len() + appended.len()) as i64)
    );
    assert_eq!(row.last_line_offset, 4);
    Ok(())
}

/// FIX-26: a file shorter than the stored offset was truncated or rotated;
/// it is read again from the start with a fresh parse state.
#[test]
fn fix26_codex_truncated_file_restarts_from_the_start() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let file = temp.path().join("rollout-rotated.jsonl");
    write_jsonl(
        &file,
        &[
            session_meta("old", "old"),
            turn_context(),
            token_count(100, 50, 10),
            token_count(300, 120, 40),
            token_count(500, 200, 60),
        ],
    );
    assert_eq!(sync_single_codex_file(&db, &file)?, (3, 0));

    write_jsonl(&file, &[session_meta("new", "new"), token_count(70, 0, 7)]);
    bump_mtime(&file, 5);
    assert_eq!(sync_single_codex_file(&db, &file)?, (1, 0));

    let rows = usage_rows(&db);
    assert!(
        rows.contains(&("codex_session:thread-v1:new:1".to_string(), 70, 0, 7)),
        "rotated file imported from a zero baseline: {rows:?}"
    );
    let state: FileParseState =
        serde_json::from_str(stored_row(&db, &file).parse_state.as_deref().unwrap()).unwrap();
    assert_eq!(state.thread_id.as_deref(), Some("new"));
    assert_eq!(state.event_index, 1);
    Ok(())
}

/// FIX-26: a subagent log whose replay boundary is written after the first
/// import still treats only the post-boundary usage as new.
#[test]
fn fix26_codex_replay_boundary_found_in_appended_part() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let file = temp.path().join("child-late.jsonl");
    let first = [
        session_meta("child", "parent").to_string(),
        turn_context().to_string(),
    ]
    .join("\n")
        + "\n";
    fs::write(&file, &first).unwrap();
    assert_eq!(sync_single_codex_file(&db, &file)?, (0, 0));
    let state: FileParseState =
        serde_json::from_str(stored_row(&db, &file).parse_state.as_deref().unwrap()).unwrap();
    assert!(state.carries_history_snapshot);
    assert_eq!(state.history_replay_boundary, None);

    let rest = [
        token_count(1_000, 900, 100).to_string(),
        serde_json::json!({
            "timestamp": "2026-07-10T03:00:03Z",
            "type": "event_msg",
            "payload": { "type": "thread_settings_applied" }
        })
        .to_string(),
        token_count(1_300, 1_050, 150).to_string(),
    ]
    .join("\n")
        + "\n";
    fs::write(&file, first.clone() + &rest).unwrap();
    bump_mtime(&file, 5);
    assert_eq!(sync_single_codex_file(&db, &file)?, (1, 1));
    assert_eq!(
        usage_rows(&db),
        vec![("codex_session:thread-v1:child:2".to_string(), 300, 150, 50)]
    );
    Ok(())
}

#[test]
fn test_subagent_replay_only_establishes_token_baseline() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let child = temp.path().join("child.jsonl");
    write_jsonl(
        &child,
        &[
            session_meta("child", "parent"),
            turn_context(),
            token_count(1_000, 900, 100),
            token_count(1_200, 1_000, 120),
            serde_json::json!({
                "timestamp": "2026-07-10T03:00:03Z",
                "type": "event_msg",
                "payload": { "type": "thread_settings_applied" }
            }),
            token_count(1_300, 1_050, 150),
        ],
    );

    assert_eq!(sync_single_codex_file(&db, &child)?, (1, 2));

    let conn = lock_conn!(db.conn);
    let usage: (i64, i64, i64) = conn.query_row(
        "SELECT input_tokens, cache_read_tokens, output_tokens
             FROM proxy_request_logs
             WHERE request_id = 'codex_session:thread-v1:child:3'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(usage, (100, 50, 30));

    Ok(())
}

#[test]
fn test_subagents_under_same_parent_use_distinct_request_ids() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let child_a = temp.path().join("child-a.jsonl");
    let child_b = temp.path().join("child-b.jsonl");
    write_jsonl(
        &child_a,
        &[
            session_meta("child-a", "parent"),
            turn_context(),
            token_count(100, 50, 10),
        ],
    );
    write_jsonl(
        &child_b,
        &[
            session_meta("child-b", "parent"),
            turn_context(),
            token_count(200, 100, 20),
        ],
    );

    assert_eq!(sync_single_codex_file(&db, &child_a)?, (1, 0));
    assert_eq!(sync_single_codex_file(&db, &child_b)?, (1, 0));

    let conn = lock_conn!(db.conn);
    let request_ids = conn
        .prepare(
            "SELECT request_id FROM proxy_request_logs
                 WHERE data_source = 'codex_session' ORDER BY request_id",
        )?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        request_ids,
        vec![
            "codex_session:thread-v1:child-a:1",
            "codex_session:thread-v1:child-b:1"
        ]
    );

    Ok(())
}

#[test]
fn test_archived_log_inherits_cursor_and_only_imports_appended_usage() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let sessions = temp.path().join("sessions");
    let archived = temp.path().join("archived_sessions");
    fs::create_dir_all(&sessions).unwrap();
    fs::create_dir_all(&archived).unwrap();
    let source = sessions.join("rollout-parent.jsonl");
    let archived_file = archived.join("rollout-parent.jsonl");
    write_jsonl(
        &archived_file,
        &[
            session_meta("parent", "parent"),
            turn_context(),
            token_count(100, 50, 10),
            token_count(200, 100, 20),
        ],
    );

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens,
                    total_cost_micros, latency_ms, status_code, session_id,
                    created_at, data_source
                ) VALUES ('codex_session:parent:2', '_codex_session', 'codex',
                          'gpt-5.6-sol', 'gpt-5.6-sol', 999, 99, 0, 0, 0,
                          200, 'parent', 1, 'codex_session')",
            [],
        )?;
    }
    let source_path = source.to_string_lossy().to_string();
    update_sync_state(&db, &source_path, 1, 3)?;

    assert_eq!(sync_single_codex_file(&db, &archived_file)?, (1, 0));
    assert_eq!(sync_single_codex_file(&db, &archived_file)?, (0, 0));

    let conn = lock_conn!(db.conn);
    let old_row_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM proxy_request_logs
             WHERE request_id = 'codex_session:parent:2'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(old_row_count, 1);
    let usage: (i64, i64, i64) = conn.query_row(
        "SELECT input_tokens, cache_read_tokens, output_tokens
             FROM proxy_request_logs
             WHERE request_id = 'codex_session:thread-v1:parent:2'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(usage, (100, 50, 10));
    drop(conn);
    assert_eq!(get_sync_state(&db, &archived_file.to_string_lossy())?.1, 4);

    Ok(())
}

#[test]
fn test_insert_codex_session_skips_matching_proxy_log() -> Result<(), AppError> {
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_micros, latency_ms, status_code, created_at, data_source
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            rusqlite::params![
                "codex-proxy",
                "openai",
                "codex",
                "gpt-5.4",
                "gpt-5.4",
                10,
                2,
                1,
                7,
                "0.01",
                100,
                200,
                1000,
                "proxy"
            ],
        )?;
    }

    let delta = DeltaTokens {
        input: 10,
        cached_input: 1,
        output: 2,
    };
    let guard = db.conn.lock().expect("conn");
    let inserted = insert_codex_session_entry(
        &guard,
        "codex-session-dup",
        &delta,
        "gpt-5.4",
        Some("session-1"),
        Some("1970-01-01T00:16:45Z"),
    )?;
    assert!(!inserted);
    drop(guard);

    let conn = lock_conn!(db.conn);
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
        row.get(0)
    })?;
    assert_eq!(count, 1);

    Ok(())
}

// ── 模型名归一化测试 ──

#[test]
fn test_normalize_codex_model_lowercase() {
    assert_eq!(normalize_codex_model("GLM-4.6"), "glm-4.6");
    assert_eq!(normalize_codex_model("DeepSeek-Chat"), "deepseek-chat");
    assert_eq!(normalize_codex_model("GPT-5.4"), "gpt-5.4");
}

#[test]
fn test_normalize_codex_model_strip_prefix() {
    assert_eq!(normalize_codex_model("openai/gpt-5.4"), "gpt-5.4");
    assert_eq!(
        normalize_codex_model("azure/gpt-5.2-codex"),
        "gpt-5.2-codex"
    );
    assert_eq!(normalize_codex_model("OPENAI/GPT-5.4"), "gpt-5.4");
}

#[test]
fn test_normalize_codex_model_strip_iso_date() {
    assert_eq!(normalize_codex_model("gpt-5.4-2026-03-05"), "gpt-5.4");
    assert_eq!(
        normalize_codex_model("gpt-5.4-pro-2026-03-05"),
        "gpt-5.4-pro"
    );
}

#[test]
fn test_normalize_codex_model_strip_compact_date() {
    assert_eq!(normalize_codex_model("gpt-5.4-20260305"), "gpt-5.4");
    assert_eq!(
        normalize_codex_model("claude-opus-4-6-20260206"),
        "claude-opus-4-6"
    );
}

#[test]
fn test_normalize_codex_model_no_change() {
    assert_eq!(normalize_codex_model("gpt-5.4"), "gpt-5.4");
    assert_eq!(normalize_codex_model("gpt-5.2-codex"), "gpt-5.2-codex");
    assert_eq!(normalize_codex_model("o3"), "o3");
    assert_eq!(normalize_codex_model("deepseek-chat"), "deepseek-chat");
}

#[test]
fn test_normalize_codex_model_combined() {
    // prefix + uppercase + ISO date
    assert_eq!(
        normalize_codex_model("openai/GPT-5.4-2026-03-05"),
        "gpt-5.4"
    );
    // prefix + compact date
    assert_eq!(normalize_codex_model("openai/gpt-5.4-20260305"), "gpt-5.4");
}

#[test]
fn test_cached_clamped_to_input() {
    // cached > input 的异常场景应被 min() 钳制
    let prev = Some(CumulativeTokens {
        input: 100,
        cached_input: 0,
        output: 50,
    });
    let current = CumulativeTokens {
        input: 110,       // delta = 10
        cached_input: 80, // delta = 80（异常：大于 input delta）
        output: 60,
    };
    let delta = compute_delta(&prev, &current);
    // 钳制前：cached_input = 80, input = 10
    assert_eq!(delta.cached_input, 80);
    assert_eq!(delta.input, 10);
    // 实际钳制在调用侧：delta.cached_input.min(delta.input)
    let clamped = delta.cached_input.min(delta.input);
    assert_eq!(clamped, 10);
}
