
use super::*;
use crate::codex_state_db::CODEX_STATE_DB_FILENAME;
use crate::provider::Provider;
use serial_test::serial;
use std::ffi::OsString;
use tempfile::tempdir;

struct EnvVarGuard {
    key: &'static str,
    previous: Option<OsString>,
}

impl EnvVarGuard {
    fn set(key: &'static str, value: &Path) -> Self {
        let previous = std::env::var_os(key);
        std::env::set_var(key, value);
        Self { key, previous }
    }
}

impl Drop for EnvVarGuard {
    fn drop(&mut self) {
        if let Some(previous) = &self.previous {
            std::env::set_var(self.key, previous);
        } else {
            std::env::remove_var(self.key);
        }
    }
}

fn source_ids(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[test]
fn detects_custom_routed_codex_config_for_unify_gate() {
    // 注入产物（官方 + 统一开关）
    assert!(codex_config_text_routes_custom(
        r#"model_provider = "custom"

[model_providers.custom]
name = "OpenAI"
requires_openai_auth = true
supports_websockets = true
wire_api = "responses"
"#
    ));
    // 第三方供应商的常规 custom 路由（带 base_url）同样算已统一
    assert!(codex_config_text_routes_custom(
        r#"model_provider = "custom"

[model_providers.custom]
name = "AIHubMix"
base_url = "https://aihubmix.example/v1"
"#
    ));
    // 注入被拒的形态：显式 openai 路由 / 无 model_provider（接管期间、空配置）
    assert!(!codex_config_text_routes_custom(
        "model_provider = \"openai\"\n"
    ));
    assert!(!codex_config_text_routes_custom(
        "base_url = \"http://127.0.0.1:15721/codex\"\n"
    ));
    assert!(!codex_config_text_routes_custom(""));
    assert!(!codex_config_text_routes_custom("not toml ["));
}

fn migrate_provider_templates_for_test(
    db: &Database,
) -> (
    CodexProviderTemplateBucketMigrationOutcome,
    tempfile::TempDir,
) {
    let backup_dir = tempdir().expect("backup dir");
    let outcome = migrate_codex_provider_templates_to_custom(db, backup_dir.path())
        .expect("migrate template");
    (outcome, backup_dir)
}

#[test]
fn simulates_local_codex_provider_bucket_migration_end_to_end() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    let backup_root = dir.path().join("backup");
    fs::create_dir_all(&codex_dir).expect("create codex dir");

    let db = Database::memory().expect("memory db");
    let providers = [
        Provider::with_id(
            "rightcode".to_string(),
            "RightCode".to_string(),
            serde_json::json!({
                "auth": {},
                "config": r#"model_provider = "aihubmix"

[model_providers.aihubmix]
name = "AIHubMix"
base_url = "https://aihubmix.example/v1"
"#
            }),
            None,
        ),
        Provider::with_id(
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
        ),
        Provider::with_id(
            "normalized-aihubmix".to_string(),
            "Already Normalized".to_string(),
            serde_json::json!({
                "auth": {},
                "config": r#"model_provider = "custom"

[model_providers.custom]
name = "AIHubMix"
base_url = "https://aihubmix.example/v1"
"#
            }),
            None,
        ),
        Provider::with_id(
            "manual-relay".to_string(),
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
        ),
        Provider::with_id(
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
        ),
    ];
    for provider in providers {
        db.save_provider("codex", &provider).expect("save provider");
    }

    let mut official = Provider::with_id(
        "codex-official".to_string(),
        "OpenAI Official".to_string(),
        serde_json::json!({"auth": {}, "config": "model_provider = \"openai\""}),
        None,
    );
    official.category = Some("official".to_string());
    db.save_provider("codex", &official).expect("save official");

    let source_provider_ids = collect_source_model_provider_ids(&db).expect("collect ids");
    assert_eq!(
        source_provider_ids,
        source_ids(&["aihubmix", "ccswitch", "rightcode"])
    );

    let session_dir = codex_dir.join("sessions/2026/05/28");
    fs::create_dir_all(&session_dir).expect("create session dir");
    let session_path = session_dir.join("local-sim.jsonl");
    fs::write(
            &session_path,
            concat!(
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"rightcode\"}}\n",
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s2\",\"model_provider\":\"aihubmix\"}}\n",
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s3\",\"model_provider\":\"ccswitch\"}}\n",
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s4\",\"model_provider\":\"my-private-relay\"}}\n",
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s5\",\"model_provider\":\"openai\"}}\n",
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s6\",\"model_provider\":\"custom\"}}\n",
            ),
        )
        .expect("write session");

    let migrated_jsonl = migrate_codex_jsonl_files(&codex_dir, &source_provider_ids, &backup_root)
        .expect("migrate jsonl");
    assert_eq!(migrated_jsonl, 1);
    let session_text = fs::read_to_string(&session_path).expect("read session");
    assert_eq!(
        session_text
            .matches("\"model_provider\":\"custom\"")
            .count(),
        4
    );
    assert!(session_text.contains("\"model_provider\":\"my-private-relay\""));
    assert!(session_text.contains("\"model_provider\":\"openai\""));
    assert!(backup_root
        .join("jsonl/sessions/2026/05/28/local-sim.jsonl")
        .exists());

    let state_db_path = codex_dir.join(CODEX_STATE_DB_FILENAME);
    let conn = Connection::open(&state_db_path).expect("open state db");
    conn.execute_batch(
        "CREATE TABLE threads (
                id TEXT PRIMARY KEY,
                model_provider TEXT NOT NULL
            );
            INSERT INTO threads (id, model_provider) VALUES
                ('rightcode-thread', 'rightcode'),
                ('aihubmix-thread', 'aihubmix'),
                ('ccswitch-thread', 'ccswitch'),
                ('manual-thread', 'my-private-relay'),
                ('openai-thread', 'openai'),
                ('custom-thread', 'custom');",
    )
    .expect("seed state db");
    drop(conn);

    let migrated_state_rows = migrate_codex_state_db_provider_bucket(
        &state_db_path,
        &codex_dir,
        &source_provider_ids,
        &backup_root,
    )
    .expect("migrate state db");
    assert_eq!(migrated_state_rows, 3);

    let conn = Connection::open(&state_db_path).expect("reopen state db");
    let count_provider = |provider_id: &str| -> i64 {
        conn.query_row(
            "SELECT COUNT(*) FROM threads WHERE model_provider = ?1",
            [provider_id],
            |row| row.get(0),
        )
        .expect("count provider")
    };
    assert_eq!(count_provider("custom"), 4);
    assert_eq!(count_provider("my-private-relay"), 1);
    assert_eq!(count_provider("openai"), 1);
    assert!(backup_root
        .join("state")
        .join(CODEX_STATE_DB_FILENAME)
        .exists());
    drop(conn);

    let template_outcome = migrate_codex_provider_templates_to_custom(&db, &backup_root)
        .expect("migrate provider templates");
    assert!(!template_outcome
        .migrated_provider_ids
        .iter()
        .any(|id| id == "normalized-aihubmix"));
    assert_eq!(
        source_ids(
            &template_outcome
                .migrated_provider_ids
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
        ),
        source_ids(&["legacy-ccswitch", "rightcode"])
    );

    let config_provider_id = |provider_id: &str| -> String {
        db.get_provider_by_id(provider_id, "codex")
            .expect("get provider")
            .expect("provider exists")
            .settings_config
            .get("config")
            .and_then(Value::as_str)
            .expect("config text")
            .to_string()
    };

    let rightcode_config: toml::Value =
        toml::from_str(&config_provider_id("rightcode")).expect("parse rightcode config");
    assert_eq!(
        rightcode_config
            .get("model_provider")
            .and_then(|value| value.as_str()),
        Some("custom")
    );
    assert!(rightcode_config
        .get("model_providers")
        .and_then(|value| value.get("aihubmix"))
        .is_none());

    let ccswitch_config: toml::Value =
        toml::from_str(&config_provider_id("legacy-ccswitch")).expect("parse ccswitch config");
    assert_eq!(
        ccswitch_config
            .get("model_provider")
            .and_then(|value| value.as_str()),
        Some("custom")
    );
    assert!(ccswitch_config
        .get("model_providers")
        .and_then(|value| value.get("ccswitch"))
        .is_none());

    let manual_config: toml::Value =
        toml::from_str(&config_provider_id("manual-relay")).expect("parse manual config");
    assert_eq!(
        manual_config
            .get("model_provider")
            .and_then(|value| value.as_str()),
        Some("my-private-relay")
    );

    let openai_config: toml::Value =
        toml::from_str(&config_provider_id("custom-openai")).expect("parse openai config");
    assert_eq!(
        openai_config
            .get("model_provider")
            .and_then(|value| value.as_str()),
        Some("openai")
    );

    let normalized_config: toml::Value = toml::from_str(&config_provider_id("normalized-aihubmix"))
        .expect("parse normalized config");
    assert_eq!(
        normalized_config
            .get("model_provider")
            .and_then(|value| value.as_str()),
        Some("custom")
    );
}

#[test]
fn simulates_official_history_unify_migration_end_to_end() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    let backup_root = dir.path().join("backup");
    fs::create_dir_all(&codex_dir).expect("create codex dir");

    let source_provider_ids = source_ids(&[OFFICIAL_OPENAI_CODEX_MODEL_PROVIDER_ID]);

    let session_dir = codex_dir.join("sessions/2026/06/12");
    fs::create_dir_all(&session_dir).expect("create session dir");
    let session_path = session_dir.join("official-sim.jsonl");
    fs::write(
            &session_path,
            concat!(
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"openai\"}}\n",
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s2\",\"model_provider\":\"custom\"}}\n",
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s3\",\"model_provider\":\"my-private-relay\"}}\n",
                "{\"type\":\"response_item\",\"payload\":{\"text\":\"openai\"}}\n",
            ),
        )
        .expect("write session");

    let migrated_jsonl = migrate_codex_jsonl_files(&codex_dir, &source_provider_ids, &backup_root)
        .expect("migrate jsonl");
    assert_eq!(migrated_jsonl, 1);
    let session_text = fs::read_to_string(&session_path).expect("read session");
    assert_eq!(
        session_text
            .matches("\"model_provider\":\"custom\"")
            .count(),
        2
    );
    assert!(!session_text.contains("\"model_provider\":\"openai\""));
    assert!(session_text.contains("\"model_provider\":\"my-private-relay\""));
    assert!(session_text.contains("{\"type\":\"response_item\",\"payload\":{\"text\":\"openai\"}}"));
    assert!(backup_root
        .join("jsonl/sessions/2026/06/12/official-sim.jsonl")
        .exists());

    // 第二次执行应当无事可做（幂等）
    let rerun = migrate_codex_jsonl_files(&codex_dir, &source_provider_ids, &backup_root)
        .expect("rerun migrate jsonl");
    assert_eq!(rerun, 0);

    let state_db_path = codex_dir.join(CODEX_STATE_DB_FILENAME);
    let conn = Connection::open(&state_db_path).expect("open state db");
    conn.execute_batch(
        "CREATE TABLE threads (
                id TEXT PRIMARY KEY,
                model_provider TEXT NOT NULL
            );
            INSERT INTO threads (id, model_provider) VALUES
                ('openai-thread', 'openai'),
                ('custom-thread', 'custom'),
                ('manual-thread', 'my-private-relay');",
    )
    .expect("seed state db");
    drop(conn);

    let migrated_state_rows = migrate_codex_state_db_provider_bucket(
        &state_db_path,
        &codex_dir,
        &source_provider_ids,
        &backup_root,
    )
    .expect("migrate state db");
    assert_eq!(migrated_state_rows, 1);

    let conn = Connection::open(&state_db_path).expect("reopen state db");
    let count_provider = |provider_id: &str| -> i64 {
        conn.query_row(
            "SELECT COUNT(*) FROM threads WHERE model_provider = ?1",
            [provider_id],
            |row| row.get(0),
        )
        .expect("count provider")
    };
    assert_eq!(count_provider("custom"), 2);
    assert_eq!(count_provider("openai"), 0);
    assert_eq!(count_provider("my-private-relay"), 1);
}

#[test]
fn restores_only_ledgered_official_sessions_from_backups() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    let ledger_parent = dir.path().join("ledger");
    let restore_backup_root = dir.path().join("restore-backup");

    // 备份账本：一个代际，jsonl 备份里 s1 是 openai；state 备份里 t1 是 openai
    let generation = ledger_parent.join("20260612_010101");
    let backup_session_dir = generation.join("jsonl/sessions/2026/06/01");
    fs::create_dir_all(&backup_session_dir).expect("create backup session dir");
    fs::write(
        backup_session_dir.join("official.jsonl"),
        "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"openai\"}}\n",
    )
    .expect("write backup session");
    let backup_state_dir = generation.join("state");
    fs::create_dir_all(&backup_state_dir).expect("create backup state dir");
    let backup_db =
        Connection::open(backup_state_dir.join(CODEX_STATE_DB_FILENAME)).expect("open backup db");
    backup_db
        .execute_batch(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, model_provider TEXT NOT NULL);
                INSERT INTO threads (id, model_provider) VALUES ('t1', 'openai');",
        )
        .expect("seed backup db");
    drop(backup_db);

    // 当前数据：s1（账本内，custom）应还原；s2（开启期间新会话，不在账本）
    // 与 s3（手工 relay）必须原样保留
    let session_dir = codex_dir.join("sessions/2026/06/01");
    fs::create_dir_all(&session_dir).expect("create session dir");
    let official_path = session_dir.join("official.jsonl");
    fs::write(
        &official_path,
        "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"custom\"}}\n",
    )
    .expect("write official session");
    let on_period_dir = codex_dir.join("sessions/2026/06/12");
    fs::create_dir_all(&on_period_dir).expect("create on-period dir");
    let on_period_path = on_period_dir.join("on-period.jsonl");
    fs::write(
            &on_period_path,
            concat!(
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s2\",\"model_provider\":\"custom\"}}\n",
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s3\",\"model_provider\":\"my-private-relay\"}}\n",
            ),
        )
        .expect("write on-period session");

    let state_db_path = codex_dir.join(CODEX_STATE_DB_FILENAME);
    let conn = Connection::open(&state_db_path).expect("open state db");
    conn.execute_batch(
        "CREATE TABLE threads (id TEXT PRIMARY KEY, model_provider TEXT NOT NULL);
            INSERT INTO threads (id, model_provider) VALUES
                ('t1', 'custom'),
                ('t2', 'custom'),
                ('t3', 'openai');",
    )
    .expect("seed state db");
    drop(conn);

    // 代际 meta 指向当前 Codex 目录：精确匹配分支生效（而非无 meta 的宽容分支）
    fs::write(
        generation.join("meta.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "codexConfigDir": canonical_dir_string(&codex_dir)
        }))
        .expect("serialize meta"),
    )
    .expect("write meta");

    let outcome =
        restore_codex_official_history_inner(&codex_dir, &ledger_parent, &restore_backup_root, "")
            .expect("restore");
    assert_eq!(outcome.restored_jsonl_files, 1);
    assert_eq!(outcome.restored_state_rows, 1);
    assert!(outcome.skipped_reason.is_none());

    let official_text = fs::read_to_string(&official_path).expect("read official");
    assert!(official_text.contains("\"model_provider\":\"openai\""));
    let on_period_text = fs::read_to_string(&on_period_path).expect("read on-period");
    assert!(on_period_text.contains("\"id\":\"s2\",\"model_provider\":\"custom\""));
    assert!(on_period_text.contains("\"model_provider\":\"my-private-relay\""));

    let conn = Connection::open(&state_db_path).expect("reopen state db");
    let provider_of = |thread_id: &str| -> String {
        conn.query_row(
            "SELECT model_provider FROM threads WHERE id = ?1",
            [thread_id],
            |row| row.get(0),
        )
        .expect("thread provider")
    };
    assert_eq!(provider_of("t1"), "openai");
    assert_eq!(provider_of("t2"), "custom");
    assert_eq!(provider_of("t3"), "openai");
    drop(conn);

    // 还原前的现场已备份到独立目录
    assert!(restore_backup_root
        .join("jsonl/sessions/2026/06/01/official.jsonl")
        .exists());
    assert!(restore_backup_root
        .join("state")
        .join(CODEX_STATE_DB_FILENAME)
        .exists());

    // 幂等：第二次还原无事可做
    let rerun = restore_codex_official_history_inner(
        &codex_dir,
        &ledger_parent,
        &dir.path().join("restore-backup-2"),
        "",
    )
    .expect("rerun restore");
    assert_eq!(rerun.restored_jsonl_files, 0);
    assert_eq!(rerun.restored_state_rows, 0);
    assert_eq!(rerun.skipped_reason.as_deref(), Some("nothing_to_restore"));
}

#[test]
fn restore_ignores_backup_generations_from_other_codex_dirs() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    let ledger_parent = dir.path().join("ledger");

    // 账本代际属于另一个 Codex 目录
    let generation = ledger_parent.join("20260612_010101");
    let backup_session_dir = generation.join("jsonl/sessions/2026/06/01");
    fs::create_dir_all(&backup_session_dir).expect("create backup session dir");
    fs::write(
        backup_session_dir.join("official.jsonl"),
        "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"openai\"}}\n",
    )
    .expect("write backup session");
    fs::write(
        generation.join("meta.json"),
        "{\n  \"codexConfigDir\": \"/some/other/codex-dir\"\n}",
    )
    .expect("write meta");

    let session_dir = codex_dir.join("sessions/2026/06/01");
    fs::create_dir_all(&session_dir).expect("create session dir");
    let session_path = session_dir.join("official.jsonl");
    fs::write(
        &session_path,
        "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"custom\"}}\n",
    )
    .expect("write session");

    let outcome = restore_codex_official_history_inner(
        &codex_dir,
        &ledger_parent,
        &dir.path().join("restore-backup"),
        "",
    )
    .expect("restore");
    assert_eq!(outcome.skipped_reason.as_deref(), Some("no_backup_ledger"));
    let text = fs::read_to_string(&session_path).expect("read session");
    assert!(text.contains("\"model_provider\":\"custom\""));
}

#[test]
fn backup_probe_only_counts_generations_for_current_dir() {
    let dir = tempdir().expect("tempdir");
    let ledger_parent = dir.path().join("ledger");
    let codex_dir_key = "/current/codex-dir";

    // 空父目录 / 父目录不存在：无备份
    assert!(!has_official_history_unify_backup_for_dir(
        &ledger_parent,
        codex_dir_key
    ));

    // 只有其他目录的代际：不算有备份
    let other = ledger_parent.join("20260612_010101");
    fs::create_dir_all(&other).expect("create generation");
    fs::write(
        other.join("meta.json"),
        "{\n  \"codexConfigDir\": \"/some/other/codex-dir\"\n}",
    )
    .expect("write meta");
    assert!(!has_official_history_unify_backup_for_dir(
        &ledger_parent,
        codex_dir_key
    ));

    // 无 meta 的早期代际：宽容接受（与 restore 的账本口径一致）
    fs::create_dir_all(ledger_parent.join("20260612_020202")).expect("create legacy gen");
    assert!(has_official_history_unify_backup_for_dir(
        &ledger_parent,
        codex_dir_key
    ));

    // 精确匹配当前目录的代际
    fs::remove_dir_all(ledger_parent.join("20260612_020202")).expect("remove legacy gen");
    let matched = ledger_parent.join("20260612_030303");
    fs::create_dir_all(&matched).expect("create matched gen");
    fs::write(
        matched.join("meta.json"),
        format!("{{\n  \"codexConfigDir\": \"{codex_dir_key}\"\n}}"),
    )
    .expect("write matched meta");
    assert!(has_official_history_unify_backup_for_dir(
        &ledger_parent,
        codex_dir_key
    ));
}

#[test]
fn restore_skips_when_no_backup_ledger_exists() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    let session_dir = codex_dir.join("sessions/2026/06/01");
    fs::create_dir_all(&session_dir).expect("create session dir");
    fs::write(
        session_dir.join("session.jsonl"),
        "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"custom\"}}\n",
    )
    .expect("write session");

    let outcome = restore_codex_official_history_inner(
        &codex_dir,
        &dir.path().join("missing-ledger"),
        &dir.path().join("restore-backup"),
        "",
    )
    .expect("restore");
    assert_eq!(outcome.skipped_reason.as_deref(), Some("no_backup_ledger"));
    assert_eq!(outcome.restored_jsonl_files, 0);
    assert_eq!(outcome.restored_state_rows, 0);

    let text = fs::read_to_string(session_dir.join("session.jsonl")).expect("read session");
    assert!(text.contains("\"model_provider\":\"custom\""));
}

#[test]
fn rewrites_only_codex_session_meta_provider_ids() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    let backup_root = dir.path().join("backup");
    let session_dir = codex_dir.join("sessions/2026/05/20");
    fs::create_dir_all(&session_dir).expect("create session dir");
    let path = session_dir.join("rollout-test.jsonl");
    fs::write(
            &path,
            concat!(
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"rightcode\"}}\n",
                "{\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"hi\"}}\n"
            ),
        )
        .expect("write session");

    let changed = rewrite_codex_session_file_for_provider_bucket(
        &path,
        &codex_dir,
        &HashSet::from(["rightcode".to_string()]),
        &backup_root,
    )
    .expect("rewrite");

    assert!(changed);
    let next = fs::read_to_string(&path).expect("read rewritten");
    assert!(next.contains("\"model_provider\":\"custom\""));
    assert!(backup_root
        .join("jsonl/sessions/2026/05/20/rollout-test.jsonl")
        .exists());
}

#[test]
fn does_not_rewrite_unknown_jsonl_history_without_trusted_source_id() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    let session_dir = codex_dir.join("sessions/2026/05/20");
    fs::create_dir_all(&session_dir).expect("create session dir");
    let path = session_dir.join("rollout-rightcode.jsonl");
    fs::write(
            &path,
            concat!(
                "{\"type\":\"session_meta\",\"payload\":{\"id\":\"s1\",\"model_provider\":\"rightcode\"}}\n",
                "{\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"hi\"}}\n"
            ),
        )
        .expect("write session");

    let backup_root = dir.path().join("backup");
    let changed = migrate_codex_jsonl_files(
        &codex_dir,
        &source_ids(&["some-trusted-provider"]),
        &backup_root,
    )
    .expect("migrate jsonl");

    assert_eq!(changed, 0);
    let next = fs::read_to_string(&path).expect("read session");
    assert!(next.contains("\"model_provider\":\"rightcode\""));
    assert!(!backup_root.exists());
}

#[test]
fn does_not_update_unknown_state_db_history_without_trusted_source_id() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    let db_path = codex_dir.join(CODEX_STATE_DB_FILENAME);
    let conn = Connection::open(&db_path).expect("open db");
    conn.execute_batch(
        "CREATE TABLE threads (
                id TEXT PRIMARY KEY,
                model_provider TEXT NOT NULL
            );
            INSERT INTO threads (id, model_provider) VALUES
                ('a', 'aihubmix'),
                ('b', 'openai'),
                ('c', 'custom');",
    )
    .expect("seed db");
    drop(conn);

    let backup_root = dir.path().join("backup");
    let changed = migrate_codex_state_db_provider_bucket(
        &db_path,
        &codex_dir,
        &source_ids(&["rightcode"]),
        &backup_root,
    )
    .expect("migrate state db");

    assert_eq!(changed, 0);
    let conn = Connection::open(&db_path).expect("reopen db");
    let aihubmix_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM threads WHERE model_provider = 'aihubmix'",
            [],
            |row| row.get(0),
        )
        .expect("count aihubmix");
    assert_eq!(aihubmix_count, 1);
    assert!(!backup_root.exists());
}

#[test]
fn updates_codex_state_db_thread_provider_ids() {
    let dir = tempdir().expect("tempdir");
    let codex_dir = dir.path().join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    let db_path = codex_dir.join(CODEX_STATE_DB_FILENAME);
    let conn = Connection::open(&db_path).expect("open db");
    conn.execute_batch(
        "CREATE TABLE threads (
                id TEXT PRIMARY KEY,
                model_provider TEXT NOT NULL
            );
            INSERT INTO threads (id, model_provider) VALUES
                ('a', 'rightcode'),
                ('b', 'openai'),
                ('c', 'aihubmix');",
    )
    .expect("seed db");
    drop(conn);

    let backup_root = dir.path().join("backup");
    let changed = migrate_codex_state_db_provider_bucket(
        &db_path,
        &codex_dir,
        &source_ids(&["rightcode", "aihubmix"]),
        &backup_root,
    )
    .expect("migrate state db");

    assert_eq!(changed, 2);
    let conn = Connection::open(&db_path).expect("reopen db");
    let custom_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM threads WHERE model_provider = 'custom'",
            [],
            |row| row.get(0),
        )
        .expect("count custom");
    let openai_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM threads WHERE model_provider = 'openai'",
            [],
            |row| row.get(0),
        )
        .expect("count openai");
    assert_eq!(custom_count, 2);
    assert_eq!(openai_count, 1);

    let backup_path = backup_root.join("state").join(CODEX_STATE_DB_FILENAME);
    let backup_conn = Connection::open(&backup_path).expect("open backup db");
    let backed_up_source_count: i64 = backup_conn
        .query_row(
            "SELECT COUNT(*) FROM threads WHERE model_provider IN ('rightcode', 'aihubmix')",
            [],
            |row| row.get(0),
        )
        .expect("count backed up source providers");
    assert_eq!(backed_up_source_count, 2);
}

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
