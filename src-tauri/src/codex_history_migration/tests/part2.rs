//! Second half of the codex_history_migration.rs tests (CCS-607).

use super::*;

#[test]
#[serial]
fn state_db_paths_include_codex_sqlite_home_env() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    let sqlite_home = dir.path().join("sqlite-home");
    let _guard = EnvVarGuard::set("CODEX_SQLITE_HOME", &sqlite_home);

    let paths = codex_state_db_paths(&codex_dir, "");

    assert_eq!(
        paths,
        vec![
            codex_dir.join(CODEX_STATE_DB_FILENAME),
            sqlite_home.join(CODEX_STATE_DB_FILENAME),
        ]
    );
}

#[test]
#[serial]
fn config_sqlite_home_takes_precedence_over_codex_sqlite_home_env() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    let env_sqlite_home = dir.path().join("env-sqlite-home");
    let config_sqlite_home = dir.path().join("config-sqlite-home");
    let _guard = EnvVarGuard::set("CODEX_SQLITE_HOME", &env_sqlite_home);
    // TOML 字面量字符串(单引号)：Windows 路径含反斜杠，basic string 会解析失败。
    let config_text = format!("sqlite_home = '{}'\n", config_sqlite_home.display());

    let paths = codex_state_db_paths(&codex_dir, &config_text);

    assert_eq!(
        paths,
        vec![
            codex_dir.join(CODEX_STATE_DB_FILENAME),
            config_sqlite_home.join(CODEX_STATE_DB_FILENAME),
        ]
    );
}

#[test]
fn collects_third_party_provider_ids_from_codex_providers() {
    let db = Database::memory().expect("memory db");
    let third_party = Provider::with_id(
        "rightcode".to_string(),
        "RightCode".to_string(),
        serde_json::json!({
            "auth": {},
            "config": "model_provider = \"aihubmix\"\n\n[model_providers.aihubmix]\nname = \"AIHubMix\"\nbase_url = \"https://example.com/v1\""
        }),
        None,
    );
    let mut official = Provider::with_id(
        "codex-official".to_string(),
        "OpenAI Official".to_string(),
        serde_json::json!({"auth": {}, "config": "model_provider = \"openai\""}),
        None,
    );
    official.category = Some("official".to_string());

    db.save_provider("codex", &third_party)
        .expect("save third-party");
    db.save_provider("codex", &official).expect("save official");

    let ids = collect_source_model_provider_ids(&db).expect("collect ids");
    assert!(ids.contains("rightcode"));
    assert!(ids.contains("aihubmix"));
    assert!(!ids.contains("openai"));
    assert!(!ids.contains("codex-official"));
}

#[test]
fn skips_unknown_provider_model_provider_id_from_existing_config() {
    let db = Database::memory().expect("memory db");
    let mut provider = Provider::with_id(
        "manual-aggregator".to_string(),
        "Manual Aggregator".to_string(),
        serde_json::json!({
            "auth": {},
            "config": "model_provider = \"my-private-relay\"\n\n[model_providers.my-private-relay]\nname = \"Manual Relay\"\nbase_url = \"http://localhost:8080/v1\""
        }),
        None,
    );
    provider.category = Some("aggregator".to_string());

    db.save_provider("codex", &provider).expect("save provider");

    let ids = collect_source_model_provider_ids(&db).expect("collect ids");
    assert!(!ids.contains("my-private-relay"));
}

#[test]
fn skips_undefined_provider_model_provider_id_from_existing_config() {
    let db = Database::memory().expect("memory db");
    let mut provider = Provider::with_id(
        "manual-aggregator".to_string(),
        "Manual Aggregator".to_string(),
        serde_json::json!({
            "auth": {},
            "config": "model_provider = \"my-private-relay\"\n"
        }),
        None,
    );
    provider.category = Some("aggregator".to_string());

    db.save_provider("codex", &provider).expect("save provider");

    let ids = collect_source_model_provider_ids(&db).expect("collect ids");
    assert!(!ids.contains("my-private-relay"));
}

#[test]
fn skips_unknown_profile_model_provider_id_from_existing_config() {
    let db = Database::memory().expect("memory db");
    let mut provider = Provider::with_id(
        "manual-aggregator".to_string(),
        "Manual Aggregator".to_string(),
        serde_json::json!({
            "auth": {},
            "config": r#"profile = "work"

[model_providers.my-private-relay]
name = "Manual Relay"
base_url = "http://localhost:8080/v1"

[profiles.work]
model_provider = "my-private-relay"
"#
        }),
        None,
    );
    provider.category = Some("aggregator".to_string());

    db.save_provider("codex", &provider).expect("save provider");

    let ids = collect_source_model_provider_ids(&db).expect("collect ids");
    assert!(!ids.contains("my-private-relay"));
}

#[test]
fn collects_known_legacy_provider_id_from_normalized_preset_config() {
    let db = Database::memory().expect("memory db");
    let mut provider = Provider::with_id(
        "generated-uuid".to_string(),
        "AIHubMix".to_string(),
        serde_json::json!({
            "auth": {},
            "config": "model_provider = \"custom\"\n\n[model_providers.custom]\nname = \"AIHubMix\"\nbase_url = \"https://aihubmix.example/v1\""
        }),
        None,
    );
    provider.category = Some("aggregator".to_string());

    db.save_provider("codex", &provider).expect("save provider");

    let ids = collect_source_model_provider_ids(&db).expect("collect ids");
    assert!(ids.contains("aihubmix"));
    assert!(!ids.contains("generated-uuid"));
}

#[test]
fn collects_legacy_ccswitch_provider_id_from_stored_config() {
    let db = Database::memory().expect("memory db");
    let mut provider = Provider::with_id(
        "generated-uuid".to_string(),
        "Legacy Stable".to_string(),
        serde_json::json!({
            "auth": {},
            "config": "model_provider = \"ccswitch\"\n\n[model_providers.ccswitch]\nname = \"AIHubMix\"\nbase_url = \"https://aihubmix.example/v1\""
        }),
        None,
    );
    provider.category = Some("aggregator".to_string());

    db.save_provider("codex", &provider).expect("save provider");

    let ids = collect_source_model_provider_ids(&db).expect("collect ids");
    assert!(ids.contains("ccswitch"));
    assert!(ids.contains("aihubmix"));
    assert!(!ids.contains("generated-uuid"));
}

#[test]
fn migrates_stored_provider_template_to_custom() {
    let db = Database::memory().expect("memory db");
    let provider = Provider::with_id(
        "legacy".to_string(),
        "Legacy Stable".to_string(),
        serde_json::json!({
            "auth": {},
            "config": r#"model_provider = "aihubmix"
model = "gpt-5.4"
profile = "work"

[model_providers.aihubmix]
name = "AIHubMix"
base_url = "https://aihubmix.example/v1"
wire_api = "responses"

[profiles.work]
model_provider = "aihubmix"
model = "gpt-5.4"
"#
        }),
        None,
    );
    db.save_provider("codex", &provider).expect("save provider");

    let (outcome, backup_dir) = migrate_provider_templates_for_test(&db);
    assert_eq!(outcome.migrated_provider_ids, vec!["legacy".to_string()]);

    let saved = db
        .get_provider_by_id("legacy", "codex")
        .expect("get provider")
        .expect("provider exists");
    let config_text = saved
        .settings_config
        .get("config")
        .and_then(Value::as_str)
        .expect("config text");
    let parsed: toml::Value = toml::from_str(config_text).expect("parse config");

    assert_eq!(
        parsed
            .get("model_provider")
            .and_then(|value| value.as_str()),
        Some("custom")
    );
    assert!(parsed
        .get("model_providers")
        .and_then(|value| value.get("aihubmix"))
        .is_none());
    assert_eq!(
        parsed
            .get("model_providers")
            .and_then(|value| value.get("custom"))
            .and_then(|value| value.get("base_url"))
            .and_then(|value| value.as_str()),
        Some("https://aihubmix.example/v1")
    );
    assert_eq!(
        parsed
            .get("profiles")
            .and_then(|value| value.get("work"))
            .and_then(|value| value.get("model_provider"))
            .and_then(|value| value.as_str()),
        Some("custom")
    );

    let backups: Vec<_> = fs::read_dir(backup_dir.path().join("providers"))
        .expect("provider backups")
        .flatten()
        .collect();
    assert_eq!(backups.len(), 1);
    let backup_text = fs::read_to_string(backups[0].path()).expect("read provider backup");
    assert!(backup_text.contains(r#""providerId": "legacy""#));
    assert!(backup_text.contains(r#"model_provider = \"aihubmix\""#));

    let (second, _second_backup_dir) = migrate_provider_templates_for_test(&db);
    assert!(second.migrated_provider_ids.is_empty());
}

#[test]
fn migrates_legacy_ccswitch_provider_template_to_custom() {
    let db = Database::memory().expect("memory db");
    let provider = Provider::with_id(
        "legacy-ccswitch".to_string(),
        "Legacy CC Switch".to_string(),
        serde_json::json!({
            "auth": {},
            "config": r#"model_provider = "ccswitch"

[model_providers.ccswitch]
name = "AIHubMix"
base_url = "https://aihubmix.example/v1"
"#
        }),
        None,
    );
    db.save_provider("codex", &provider).expect("save provider");

    let (outcome, _backup_dir) = migrate_provider_templates_for_test(&db);
    assert_eq!(
        outcome.migrated_provider_ids,
        vec!["legacy-ccswitch".to_string()]
    );

    let saved = db
        .get_provider_by_id("legacy-ccswitch", "codex")
        .expect("get provider")
        .expect("provider exists");
    let config_text = saved
        .settings_config
        .get("config")
        .and_then(Value::as_str)
        .expect("config text");
    let parsed: toml::Value = toml::from_str(config_text).expect("parse config");

    assert_eq!(
        parsed
            .get("model_provider")
            .and_then(|value| value.as_str()),
        Some("custom")
    );
    assert!(parsed
        .get("model_providers")
        .and_then(|value| value.get("ccswitch"))
        .is_none());
    assert_eq!(
        parsed
            .get("model_providers")
            .and_then(|value| value.get("custom"))
            .and_then(|value| value.get("base_url"))
            .and_then(|value| value.as_str()),
        Some("https://aihubmix.example/v1")
    );
}

#[test]
fn skips_unknown_stored_provider_template() {
    let db = Database::memory().expect("memory db");
    let provider = Provider::with_id(
        "manual".to_string(),
        "Manual Relay".to_string(),
        serde_json::json!({
            "auth": {},
            "config": r#"model_provider = "my-private-relay"

[model_providers.my-private-relay]
name = "Manual Relay"
base_url = "http://localhost:8080/v1"
"#
        }),
        None,
    );
    db.save_provider("codex", &provider).expect("save provider");

    let (outcome, _backup_dir) = migrate_provider_templates_for_test(&db);
    assert!(outcome.migrated_provider_ids.is_empty());

    let saved = db
        .get_provider_by_id("manual", "codex")
        .expect("get provider")
        .expect("provider exists");
    let config_text = saved
        .settings_config
        .get("config")
        .and_then(Value::as_str)
        .expect("config text");
    let parsed: toml::Value = toml::from_str(config_text).expect("parse config");

    assert_eq!(
        parsed
            .get("model_provider")
            .and_then(|value| value.as_str()),
        Some("my-private-relay")
    );
    assert_eq!(
        parsed
            .get("model_providers")
            .and_then(|value| value.get("my-private-relay"))
            .and_then(|value| value.get("base_url"))
            .and_then(|value| value.as_str()),
        Some("http://localhost:8080/v1")
    );
}

#[test]
fn skips_reserved_key_in_non_official_stored_provider_template() {
    let db = Database::memory().expect("memory db");
    let provider = Provider::with_id(
        "custom-openai".to_string(),
        "Custom OpenAI".to_string(),
        serde_json::json!({
            "auth": {},
            "config": r#"model_provider = "openai"

[model_providers.openai]
name = "Custom OpenAI"
base_url = "https://proxy.example/v1"
"#
        }),
        None,
    );
    db.save_provider("codex", &provider).expect("save provider");

    let (outcome, _backup_dir) = migrate_provider_templates_for_test(&db);
    assert!(outcome.migrated_provider_ids.is_empty());

    let saved = db
        .get_provider_by_id("custom-openai", "codex")
        .expect("get provider")
        .expect("provider exists");
    let config_text = saved
        .settings_config
        .get("config")
        .and_then(Value::as_str)
        .expect("config text");
    let parsed: toml::Value = toml::from_str(config_text).expect("parse config");

    assert_eq!(
        parsed
            .get("model_provider")
            .and_then(|value| value.as_str()),
        Some("openai")
    );
    assert_eq!(
        parsed
            .get("model_providers")
            .and_then(|value| value.get("openai"))
            .and_then(|value| value.get("base_url"))
            .and_then(|value| value.as_str()),
        Some("https://proxy.example/v1")
    );
}

#[test]
fn migrates_profile_model_provider_refs_to_custom_when_top_level_is_already_custom() {
    let db = Database::memory().expect("memory db");
    let provider = Provider::with_id(
        "profiled".to_string(),
        "Profiled Relay".to_string(),
        serde_json::json!({
            "auth": {},
            "config": r#"model_provider = "custom"
profile = "work"

[model_providers.custom]
name = "Current"
base_url = "https://current.example/v1"

[model_providers.aihubmix]
name = "AIHubMix"
base_url = "https://aihubmix.example/v1"

[profiles.work]
model_provider = "aihubmix"
"#
        }),
        None,
    );
    db.save_provider("codex", &provider).expect("save provider");

    let (outcome, _backup_dir) = migrate_provider_templates_for_test(&db);
    assert_eq!(outcome.migrated_provider_ids, vec!["profiled".to_string()]);

    let saved = db
        .get_provider_by_id("profiled", "codex")
        .expect("get provider")
        .expect("provider exists");
    let config_text = saved
        .settings_config
        .get("config")
        .and_then(Value::as_str)
        .expect("config text");
    let parsed: toml::Value = toml::from_str(config_text).expect("parse config");

    assert_eq!(
        parsed
            .get("profiles")
            .and_then(|value| value.get("work"))
            .and_then(|value| value.get("model_provider"))
            .and_then(|value| value.as_str()),
        Some("custom")
    );
    assert_eq!(
        parsed
            .get("model_providers")
            .and_then(|value| value.get("custom"))
            .and_then(|value| value.get("base_url"))
            .and_then(|value| value.as_str()),
        Some("https://current.example/v1")
    );
}

#[test]
fn skips_custom_category_unknown_provider_when_created_by_cc_switch() {
    let db = Database::memory().expect("memory db");
    let mut provider = Provider::with_id(
        "generated-uuid".to_string(),
        "Manual Relay".to_string(),
        serde_json::json!({
            "auth": {},
            "config": "model_provider = \"my-private-relay\"\n\n[model_providers.my-private-relay]\nname = \"Manual Relay\"\nbase_url = \"http://localhost:8080/v1\""
        }),
        None,
    );
    provider.category = Some("custom".to_string());
    provider.created_at = Some(1);

    db.save_provider("codex", &provider).expect("save provider");

    let ids = collect_source_model_provider_ids(&db).expect("collect ids");
    assert!(!ids.contains("my-private-relay"));
    assert!(!ids.contains("generated-uuid"));
}

#[test]
fn skips_custom_category_unknown_provider_model_provider_id() {
    let db = Database::memory().expect("memory db");
    let mut provider = Provider::with_id(
        "manual".to_string(),
        "Manual Relay".to_string(),
        serde_json::json!({
            "auth": {},
            "config": "model_provider = \"my-local-relay\"\n\n[model_providers.my-local-relay]\nname = \"Manual Relay\"\nbase_url = \"http://localhost:8080/v1\""
        }),
        None,
    );
    provider.category = Some("custom".to_string());

    db.save_provider("codex", &provider).expect("save provider");

    let ids = collect_source_model_provider_ids(&db).expect("collect ids");
    assert!(!ids.contains("my-local-relay"));
}

// ---- CCS-415 / CCS-520 ------------------------------------------------

fn age_file(path: &Path) {
    let old = SystemTime::now() - Duration::from_secs(3600);
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open for mtime")
        .set_modified(old)
        .expect("set mtime");
}

#[test]
fn rewrite_keeps_lines_appended_during_replace() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    let backup_root = dir.path().join("backup");
    let session_dir = codex_dir.join("sessions/2026/06/01");
    fs::create_dir_all(&session_dir).expect("create session dir");
    let path = session_dir.join("rollout.jsonl");
    fs::write(
            &path,
            concat!(
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"rightcode\"}}\n",
                "{\"type\":\"event\",\"n\":1}\n",
            ),
        )
        .expect("write session");
    age_file(&path);

    let ids = HashSet::from(["rightcode".to_string()]);
    let append_path = path.clone();
    let outcome = rewrite_codex_session_file_lines_hooked(
        &path,
        &codex_dir,
        &backup_root,
        RECENTLY_MODIFIED_GRACE,
        |line| rewrite_codex_session_meta_line(line, &ids),
        &|| {
            // A live Codex session appends while the replace is in flight.
            use std::io::Write;
            let mut f = fs::OpenOptions::new()
                .append(true)
                .open(&append_path)
                .expect("open for append");
            f.write_all(b"{\"type\":\"event\",\"n\":2}\n")
                .expect("append");
        },
    )
    .expect("rewrite");

    assert_eq!(outcome, RewriteOutcome::Rewritten);
    let lines: Vec<String> = fs::read_to_string(&path)
        .expect("read")
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(lines.len(), 3, "no line may be lost: {lines:?}");
    assert!(lines[0].contains("\"model_provider\":\"custom\""));
    assert_eq!(lines[1], "{\"type\":\"event\",\"n\":1}");
    assert_eq!(lines[2], "{\"type\":\"event\",\"n\":2}");
}

#[test]
fn invalid_utf8_session_file_is_skipped_and_reported() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    let backup_root = dir.path().join("backup");
    let session_dir = codex_dir.join("sessions/2026/06/01");
    fs::create_dir_all(&session_dir).expect("create session dir");
    let bad = session_dir.join("a-bad.jsonl");
    let bad_bytes: &[u8] =
        b"{\"type\":\"session_meta\",\"payload\":{\"model_provider\":\"rightcode\"}}\xff\xfe\n";
    fs::write(&bad, bad_bytes).expect("write bad");
    let good = session_dir.join("b-good.jsonl");
    fs::write(
            &good,
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"rightcode\"}}\n",
        )
        .expect("write good");

    let mut warnings = Vec::new();
    let stats = migrate_codex_jsonl_files_reporting(
        &codex_dir,
        &BTreeSet::from(["rightcode".to_string()]),
        &backup_root,
        Duration::ZERO,
        &mut warnings,
    )
    .expect("batch must not abort on one bad file");

    assert_eq!(stats.migrated, 1);
    assert_eq!(stats.deferred, 0);
    assert_eq!(fs::read(&bad).expect("read bad"), bad_bytes);
    assert!(fs::read_to_string(&good)
        .expect("read good")
        .contains("\"model_provider\":\"custom\""));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with("codex_session_invalid_utf8:"));
    assert!(warnings[0].contains("a-bad.jsonl"));
}

#[test]
fn restore_uses_grace_period_and_reports_skipped_files() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    let ledger_parent = dir.path().join("ledger");
    let generation = ledger_parent.join("20260612_010101");
    let backup_session_dir = generation.join("jsonl/sessions/2026/06/01");
    fs::create_dir_all(&backup_session_dir).expect("create backup dir");
    fs::write(
        backup_session_dir.join("official.jsonl"),
        "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"openai\"}}\n",
    )
    .expect("write backup");

    let session_dir = codex_dir.join("sessions/2026/06/01");
    fs::create_dir_all(&session_dir).expect("create session dir");
    let live = session_dir.join("official.jsonl");
    let live_content =
        "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"custom\"}}\n";
    fs::write(&live, live_content).expect("write live session");

    // Freshly written = possibly still appended to by Codex: left alone.
    let outcome = restore_codex_official_history_with_grace(
        &codex_dir,
        &ledger_parent,
        &dir.path().join("restore-backup"),
        "",
        RECENTLY_MODIFIED_GRACE,
    )
    .expect("restore");
    assert_eq!(outcome.restored_jsonl_files, 0);
    assert_eq!(fs::read_to_string(&live).expect("read"), live_content);
    assert!(
        outcome
            .warnings
            .iter()
            .any(|w| w.starts_with("codex_session_in_use:")),
        "{:?}",
        outcome.warnings
    );

    // Once idle past the grace period it is restored.
    age_file(&live);
    let outcome = restore_codex_official_history_with_grace(
        &codex_dir,
        &ledger_parent,
        &dir.path().join("restore-backup"),
        "",
        RECENTLY_MODIFIED_GRACE,
    )
    .expect("restore");
    assert_eq!(outcome.restored_jsonl_files, 1);
    assert!(fs::read_to_string(&live)
        .expect("read")
        .contains("\"model_provider\":\"openai\""));
}

#[cfg(target_os = "linux")]
#[test]
fn file_held_open_by_another_process_is_detected() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("rollout.jsonl");
    fs::write(&path, "x\n").expect("write");
    assert!(!file_open_by_other_process(&path));
    let mut child = std::process::Command::new("sh")
        .arg("-c")
        .arg("exec 3>>\"$1\"; read _")
        .arg("sh")
        .arg(&path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("spawn holder");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut seen = false;
    while std::time::Instant::now() < deadline {
        if file_open_by_other_process(&path) {
            seen = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(child.stdin.take());
    let _ = child.wait();
    assert!(seen, "a file held open by a child process must be detected");
}

fn seed_state_db(path: &Path, schema: &str) {
    let conn = Connection::open(path).expect("open state db");
    conn.execute_batch(schema).expect("seed state db");
}

#[test]
fn state_db_with_renamed_column_is_not_written_and_warns() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    let db_path = codex_dir.join(CODEX_STATE_DB_FILENAME);
    seed_state_db(
        &db_path,
        "CREATE TABLE threads (id TEXT PRIMARY KEY, provider_id TEXT NOT NULL);
             INSERT INTO threads (id, provider_id) VALUES ('t1', 'rightcode');",
    );
    let before = fs::read(&db_path).expect("read db");
    let backup_root = dir.path().join("backup");

    let mut warnings = Vec::new();
    let changed = migrate_codex_state_db_provider_bucket_reporting(
        &db_path,
        &codex_dir,
        &BTreeSet::from(["rightcode".to_string()]),
        &backup_root,
        &mut warnings,
    )
    .expect("migrate");

    assert_eq!(changed, 0);
    assert_eq!(fs::read(&db_path).expect("read db"), before, "no write");
    assert!(!backup_root.exists(), "nothing backed up for a refused DB");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with("codex_state_db_schema_mismatch:"));
    assert!(warnings[0].contains("model_provider"));

    // Restore also needs `id`: a DB without it is refused as well.
    let db2_dir = codex_dir.join("other");
    fs::create_dir_all(&db2_dir).expect("mkdir");
    let db2 = db2_dir.join(CODEX_STATE_DB_FILENAME);
    seed_state_db(
        &db2,
        "CREATE TABLE threads (thread_id TEXT PRIMARY KEY, model_provider TEXT NOT NULL);
             INSERT INTO threads VALUES ('t1', 'custom');",
    );
    let mut warnings = Vec::new();
    let restored = restore_codex_state_db_official_threads(
        &db2,
        &codex_dir,
        &BTreeSet::from(["t1".to_string()]),
        &backup_root,
        &mut warnings,
    )
    .expect("restore");
    assert_eq!(restored, 0);
    assert!(warnings[0].contains("missing columns id"), "{warnings:?}");
}

#[test]
fn state_db_with_unknown_version_is_skipped_with_warning() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    let db_path = codex_dir.join("state_99.sqlite");
    seed_state_db(
        &db_path,
        "CREATE TABLE threads (id TEXT PRIMARY KEY, model_provider TEXT NOT NULL);
             INSERT INTO threads (id, model_provider) VALUES ('t1', 'rightcode');",
    );

    let mut warnings = Vec::new();
    let changed = migrate_codex_state_db_provider_bucket_reporting(
        &db_path,
        &codex_dir,
        &BTreeSet::from(["rightcode".to_string()]),
        &dir.path().join("backup"),
        &mut warnings,
    )
    .expect("migrate");

    assert_eq!(changed, 0);
    assert!(warnings[0].starts_with("codex_state_db_unknown_version:99:"));
    let conn = Connection::open(&db_path).expect("open");
    let provider: String = conn
        .query_row(
            "SELECT model_provider FROM threads WHERE id = 't1'",
            [],
            |r| r.get(0),
        )
        .expect("query");
    assert_eq!(provider, "rightcode");
}
