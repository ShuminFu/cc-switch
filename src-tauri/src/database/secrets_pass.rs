//! Bulk keychain migration of secrets stored in the database (FEAT-06).

use rusqlite::{params, Connection};
use serde_json::Value;

use super::{lock_conn, Database};
use crate::error::AppError;

const UNIVERSAL_PROVIDERS_KEY: &str = "universal_providers";

/// `settings` rows whose value is a JSON document with secrets in it.
const JSON_SECRET_SETTINGS: [&str; 3] = [
    UNIVERSAL_PROVIDERS_KEY,
    crate::services::usage_controls::webhook::WEBHOOK_KEY,
    // OB-08: OTLP collector token.
    crate::proxy::otel::OTEL_SETTINGS_KEY,
];

/// `settings` rows whose whole value is a secret (SR-01).
pub(crate) const SECRET_SETTING_KEYS: [&str; 2] =
    ["proxy_remote_access_token", "claude_desktop_gateway_token"];

/// Keychain account for a secret `settings` row.
pub(crate) fn setting_account(key: &str) -> String {
    format!("settings/{key}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SecretPass {
    /// Move plaintext secrets into the keychain (no-op when inactive).
    Protect,
    /// Replace references by their values (exports, disabling the feature).
    Reveal,
    /// Blank out secrets and references (export without secrets).
    Strip,
}

fn apply(value: &mut Value, pass: SecretPass, scope: &str) {
    match pass {
        SecretPass::Protect => crate::secrets::protect_json(value, scope),
        SecretPass::Reveal => crate::secrets::reveal_json(value),
        SecretPass::Strip => crate::secrets::strip_json(value),
    }
}

fn apply_meta(value: &mut Value, pass: SecretPass, scope: &str) {
    match pass {
        SecretPass::Protect => crate::secrets::protect_provider_meta(value, scope),
        SecretPass::Reveal => crate::secrets::reveal_provider_meta(value),
        SecretPass::Strip => crate::secrets::strip_provider_meta(value),
    }
}

fn apply_str(value: &str, pass: SecretPass, account: &str) -> String {
    match pass {
        SecretPass::Protect => crate::secrets::protect_str(account, value),
        SecretPass::Reveal => crate::secrets::reveal_str(value),
        SecretPass::Strip => String::new(),
    }
}

fn read_setting(conn: &Connection, key: &str) -> Result<Option<String>, AppError> {
    match conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
        r.get::<_, String>(0)
    }) {
        Ok(v) => Ok(Some(v)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(AppError::Database(e.to_string())),
    }
}

fn write_setting(conn: &Connection, key: &str, value: &str) -> Result<(), AppError> {
    conn.execute(
        "UPDATE settings SET value = ?1 WHERE key = ?2",
        params![value, key],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(())
}

impl Database {
    /// Apply `pass` to every provider config and the universal providers.
    /// Returns the number of rows changed.
    pub(crate) fn transform_secrets_on_conn(
        conn: &Connection,
        pass: SecretPass,
    ) -> Result<usize, AppError> {
        let db_err = |e: rusqlite::Error| AppError::Database(e.to_string());
        let mut changed = 0;

        let rows: Vec<(String, String, String, String)> = {
            let mut stmt = conn
                .prepare("SELECT id, app_type, settings_config, meta FROM providers")
                .map_err(db_err)?;
            let iter = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .map_err(db_err)?;
            iter.collect::<Result<_, _>>().map_err(db_err)?
        };
        for (id, app_type, raw, raw_meta) in rows {
            let scope = format!("provider/{app_type}/{id}");
            let mut row_changed = false;
            if let Ok(original) = serde_json::from_str::<Value>(&raw) {
                let mut value = original.clone();
                apply(&mut value, pass, &scope);
                if value != original {
                    conn.execute(
                        "UPDATE providers SET settings_config = ?1 WHERE id = ?2 AND app_type = ?3",
                        params![value.to_string(), id, app_type],
                    )
                    .map_err(db_err)?;
                    row_changed = true;
                }
            }
            if let Ok(original) = serde_json::from_str::<Value>(&raw_meta) {
                let mut value = original.clone();
                apply_meta(&mut value, pass, &scope);
                if value != original {
                    conn.execute(
                        "UPDATE providers SET meta = ?1 WHERE id = ?2 AND app_type = ?3",
                        params![value.to_string(), id, app_type],
                    )
                    .map_err(db_err)?;
                    row_changed = true;
                }
            }
            changed += usize::from(row_changed);
        }

        // EX-01: MCP server env / headers secrets.
        let mcp_rows: Vec<(String, String)> = {
            let mut stmt = conn
                .prepare("SELECT id, server_config FROM mcp_servers")
                .map_err(db_err)?;
            let iter = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(db_err)?;
            iter.collect::<Result<_, _>>().map_err(db_err)?
        };
        for (id, raw) in mcp_rows {
            let Ok(original) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let mut value = original.clone();
            match pass {
                SecretPass::Protect => crate::secrets::protect_mcp_spec(&mut value, &id),
                SecretPass::Reveal => crate::secrets::reveal_mcp_spec(&mut value),
                SecretPass::Strip => crate::secrets::strip_mcp_spec(&mut value),
            }
            if value != original {
                conn.execute(
                    "UPDATE mcp_servers SET server_config = ?1 WHERE id = ?2",
                    params![value.to_string(), id],
                )
                .map_err(db_err)?;
                changed += 1;
            }
        }

        for key in JSON_SECRET_SETTINGS {
            let Some(raw) = read_setting(conn, key)? else {
                continue;
            };
            let Ok(original) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let mut value = original.clone();
            apply(&mut value, pass, key);
            // OB-10: the webhook URL carries its credential in the path.
            if key == crate::services::usage_controls::webhook::WEBHOOK_KEY
                && pass != SecretPass::Reveal
            {
                crate::services::usage_controls::webhook::protect_url_in_document(
                    &mut value,
                    pass == SecretPass::Strip,
                );
            }
            if value != original {
                write_setting(conn, key, &value.to_string())?;
                changed += 1;
            }
        }

        for key in SECRET_SETTING_KEYS {
            let Some(raw) = read_setting(conn, key)? else {
                continue;
            };
            let value = apply_str(&raw, pass, &setting_account(key));
            if value != raw {
                write_setting(conn, key, &value)?;
                changed += 1;
            }
        }
        Ok(changed)
    }

    /// Resolve keychain references on `conn` (sync / backup exports).
    pub(crate) fn reveal_secrets_on_conn(conn: &Connection) -> Result<usize, AppError> {
        Self::transform_secrets_on_conn(conn, SecretPass::Reveal)
    }

    /// Move plaintext secrets on `conn` into the keychain (after merging
    /// records that arrived as plaintext).
    pub(crate) fn protect_secrets_on_conn(conn: &Connection) -> Result<usize, AppError> {
        Self::transform_secrets_on_conn(conn, SecretPass::Protect)
    }

    /// Move every plaintext secret in the database into the keychain.
    pub fn protect_all_secrets(&self) -> Result<usize, AppError> {
        if !crate::secrets::status().active() {
            return Ok(0);
        }
        let conn = lock_conn!(self.conn);
        // EX-01: zero the replaced plaintext cells instead of leaving them in
        // free space, then fold the WAL (which may still hold old frames)
        // into the main file, so no secret survives in the database files.
        let _ = conn.execute_batch("PRAGMA secure_delete = ON;");
        let result = Self::transform_secrets_on_conn(&conn, SecretPass::Protect);
        let _ = conn.execute_batch("PRAGMA secure_delete = OFF;");
        if matches!(result, Ok(n) if n > 0) {
            if let Err(e) = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())) {
                log::warn!("[secrets] WAL checkpoint after migration failed: {e}");
            }
        }
        result
    }

    /// Write every secret back into the database as plaintext (used when the
    /// user turns secure storage off, and before a downgrade).
    pub fn reveal_all_secrets(&self) -> Result<usize, AppError> {
        let conn = lock_conn!(self.conn);
        Self::transform_secrets_on_conn(&conn, SecretPass::Reveal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;
    use serde_json::json;

    fn raw_configs(db: &Database) -> String {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT settings_config FROM providers ORDER BY id")
            .unwrap();
        let rows: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let universal: String = conn
            .query_row(
                "SELECT COALESCE((SELECT value FROM settings WHERE key = 'universal_providers'), '')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        format!("{}{universal}", rows.join("\n"))
    }

    /// Fixture: a database written while secure storage was off (plaintext keys).
    fn fixture_db() -> Database {
        let db = Database::memory().unwrap();
        let mut p = Provider::with_id(
            "p1".into(),
            "Claude".into(),
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-ant-PLAINTEXT1", "ANTHROPIC_BASE_URL": "https://api"}}),
            None,
        );
        db.save_provider("claude", &p).unwrap();
        p.id = "p2".into();
        p.settings_config = json!({"auth": {"OPENAI_API_KEY": "sk-PLAINTEXT2"}, "config": ""});
        db.save_provider("codex", &p).unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('universal_providers', ?1)",
                [json!({"u1": {"id": "u1", "apiKey": "sk-PLAINTEXT3"}}).to_string()],
            )
            .unwrap();
        }
        db
    }

    #[test]
    fn migration_leaves_no_api_key_in_the_database() {
        let db = fixture_db();
        assert!(raw_configs(&db).contains("PLAINTEXT"));

        crate::secrets::install_memory_for_tests();
        assert_eq!(db.protect_all_secrets().unwrap(), 3);
        let raw = raw_configs(&db);
        assert!(!raw.contains("PLAINTEXT"), "{raw}");
        assert!(raw.contains(crate::secrets::REF_PREFIX));

        // Reads still return plaintext.
        let p = db.get_provider_by_id("p1", "claude").unwrap().unwrap();
        assert_eq!(
            p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-ant-PLAINTEXT1"
        );
        assert_eq!(
            p.settings_config["env"]["ANTHROPIC_BASE_URL"],
            "https://api"
        );

        // Idempotent.
        assert_eq!(db.protect_all_secrets().unwrap(), 0);

        // New writes are protected too.
        let mut p3 = p.clone();
        p3.id = "p3".into();
        db.save_provider("claude", &p3).unwrap();
        assert!(!raw_configs(&db).contains("PLAINTEXT"));
    }

    #[test]
    fn reveal_restores_plaintext_for_downgrade() {
        let db = fixture_db();
        crate::secrets::install_memory_for_tests();
        db.protect_all_secrets().unwrap();
        db.reveal_all_secrets().unwrap();
        let raw = raw_configs(&db);
        assert!(raw.contains("sk-ant-PLAINTEXT1") && raw.contains("sk-PLAINTEXT3"));
        assert!(!raw.contains(crate::secrets::REF_PREFIX));
    }

    #[test]
    fn headless_linux_fallback_keeps_plaintext() {
        let db = fixture_db();
        crate::secrets::install(
            Err("org.freedesktop.DBus.Error.ServiceUnknown: no Secret Service".into()),
            true,
        );
        assert_eq!(db.protect_all_secrets().unwrap(), 0);
        assert!(raw_configs(&db).contains("sk-ant-PLAINTEXT1"));
        let p = db.get_provider_by_id("p1", "claude").unwrap().unwrap();
        assert_eq!(
            p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            "sk-ant-PLAINTEXT1"
        );
        assert!(!crate::secrets::status().available);
    }

    #[test]
    fn exports_contain_plaintext_or_nothing() {
        let db = fixture_db();
        crate::secrets::install_memory_for_tests();
        db.protect_all_secrets().unwrap();
        let with = db.export_sql_string().unwrap();
        assert!(with.contains("sk-ant-PLAINTEXT1"));
        assert!(!with.contains(crate::secrets::REF_PREFIX));
        let without = db.export_sql_string_without_secrets().unwrap();
        assert!(!without.contains("PLAINTEXT"));
        assert!(!without.contains(crate::secrets::REF_PREFIX));
    }

    #[test]
    fn import_protects_plaintext() {
        let src = fixture_db();
        let dump = src.export_sql_string().unwrap();
        let db = Database::memory().unwrap();
        crate::secrets::install_memory_for_tests();
        db.import_sql_string(&dump).unwrap();
        assert!(!raw_configs(&db).contains("PLAINTEXT"));
        let p = db.get_provider_by_id("p2", "codex").unwrap().unwrap();
        assert_eq!(p.settings_config["auth"]["OPENAI_API_KEY"], "sk-PLAINTEXT2");
    }

    // ----- SR-01: fixture scan -------------------------------------------

    /// Common credential shapes. Any match in the stored data is a leak.
    fn key_patterns() -> Vec<regex::Regex> {
        [
            r"sk-[A-Za-z0-9_\-]{12,}",
            r"gh[pousr]_[A-Za-z0-9]{20,}",
            r"github_pat_[A-Za-z0-9_]{20,}",
            r"AIza[0-9A-Za-z_\-]{20,}",
            r"eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}",
            r"whsec_[A-Za-z0-9]{10,}",
            r"ccs-remote-[0-9a-f]{16,}",
            r"(?i)bearer\s+[A-Za-z0-9._\-]{12,}",
            r"PLAINTEXT",
        ]
        .iter()
        .map(|p| regex::Regex::new(p).unwrap())
        .collect()
    }

    fn scan(label: &str, text: &str) -> Vec<String> {
        key_patterns()
            .iter()
            .flat_map(|re| {
                re.find_iter(text)
                    .map(|m| format!("{label}: {}", m.as_str()))
            })
            .collect()
    }

    /// Every text value of every table.
    fn dump_all_tables(db: &Database) -> String {
        let conn = db.conn.lock().unwrap();
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let mut out = String::new();
        for t in tables {
            let mut stmt = conn.prepare(&format!("SELECT * FROM \"{t}\"")).unwrap();
            let n = stmt.column_count();
            let mut rows = stmt.query([]).unwrap();
            while let Some(row) = rows.next().unwrap() {
                for i in 0..n {
                    if let Ok(rusqlite::types::ValueRef::Text(b)) = row.get_ref(i) {
                        out.push_str(&String::from_utf8_lossy(b));
                        out.push('\n');
                    }
                }
            }
        }
        out
    }

    const CODEX_TOML: &str = r#"model_provider = "corp"
model = "gpt-5"

[model_providers.corp]
name = "Corp"
base_url = "https://llm.corp.example/v1"
env_key = "CORP_API_KEY"
# bearer token for the gateway
experimental_bearer_token = "sk-corpBearerPLAINTEXT0001"
http_headers = { Authorization = "Bearer ghp_abcdefghijklmnopqrstuvwxyz0123", "X-Team" = "core" }
"#;

    /// A database written by a version without SR-01 (every secret in
    /// plaintext), built with raw SQL so no protection runs.
    fn legacy_fixture_db() -> Database {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        let insert = |id: &str, app: &str, cfg: Value, meta: Value| {
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta) VALUES (?1, ?2, ?1, ?3, ?4)",
                params![id, app, cfg.to_string(), meta.to_string()],
            )
            .unwrap();
        };
        insert(
            "claude-1",
            "claude",
            json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-ant-api03-PLAINTEXTabcdef", "ANTHROPIC_BASE_URL": "https://api.example"}}),
            json!({"usage_script": {"enabled": true, "language": "javascript", "code": "",
                   "apiKey": "sk-usagePLAINTEXT0000001",
                   "accessToken": "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.sig",
                   "userId": "42", "baseUrl": "https://newapi.example"},
                   "apiKeyField": "ANTHROPIC_AUTH_TOKEN"}),
        );
        insert(
            "codex-1",
            "codex",
            json!({"auth": {"OPENAI_API_KEY": "sk-proj-PLAINTEXT00000000"}, "config": CODEX_TOML}),
            json!({}),
        );
        insert(
            "gemini-1",
            "gemini",
            json!({"env": {"GEMINI_API_KEY": "AIzaSyPLAINTEXT0000000000000000"}}),
            json!({}),
        );
        insert(
            "opencode-1",
            "opencode",
            json!({"options": {"apiKey": "sk-or-v1-PLAINTEXT000000",
                   "headers": {"Authorization": "Bearer sk-hdrPLAINTEXT00000000"}}}),
            json!({}),
        );
        for (k, v) in [
            (
                "universal_providers",
                json!({"u1": {"id": "u1", "apiKey": "sk-univPLAINTEXT0000000"}}).to_string(),
            ),
            (
                crate::services::usage_controls::webhook::WEBHOOK_KEY,
                json!({"enabled": true, "url": "https://hooks.example/x", "events": [],
                       "secret": "whsec_PLAINTEXT000000"})
                .to_string(),
            ),
            (
                "proxy_remote_access_token",
                "ccs-remote-0123456789abcdef0123456789abcdef".to_string(),
            ),
            (
                "claude_desktop_gateway_token",
                "sk-gatewayPLAINTEXT00000000".to_string(),
            ),
        ] {
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                params![k, v],
            )
            .unwrap();
        }
        drop(conn);
        db
    }

    #[test]
    fn fixture_scan_finds_no_plaintext_secrets_after_migration() {
        let db = legacy_fixture_db();
        // The scanner sees the fixture's secrets before the migration.
        let before = scan("db", &dump_all_tables(&db));
        assert!(before.len() >= 12, "{before:?}");

        crate::secrets::install_memory_for_tests();
        assert!(db.protect_all_secrets().unwrap() > 0);
        let leaks = scan("db", &dump_all_tables(&db));
        assert!(leaks.is_empty(), "plaintext secrets left: {leaks:?}");

        // settings.json as written by the settings store.
        let mut settings = crate::settings::AppSettings {
            sync_passphrase: Some("PLAINTEXT passphrase".into()),
            ..Default::default()
        };
        settings.webdav_sync = serde_json::from_value(json!({
            "baseUrl": "https://dav.example", "username": "me",
            "password": "sk-davPLAINTEXT00000000"
        }))
        .ok();
        settings.s3_sync = serde_json::from_value(json!({
            "bucket": "b", "region": "us-east-1", "accessKeyId": "AKIAABCDEFGHIJKLMNOP",
            "secretAccessKey": "sk-s3PLAINTEXT0000000000"
        }))
        .ok();
        assert!(settings.webdav_sync.is_some() && settings.s3_sync.is_some());
        settings.protect_secrets();
        let settings_json = serde_json::to_string_pretty(&settings).unwrap();
        let leaks = scan("settings.json", &settings_json);
        assert!(leaks.is_empty(), "{leaks:?}\n{settings_json}");

        // Everything still reads back as plaintext.
        let codex = db.get_provider_by_id("codex-1", "codex").unwrap().unwrap();
        assert_eq!(codex.settings_config["config"], CODEX_TOML);
        let claude = db
            .get_provider_by_id("claude-1", "claude")
            .unwrap()
            .unwrap();
        let meta = claude.meta.unwrap();
        assert_eq!(meta.api_key_field.as_deref(), Some("ANTHROPIC_AUTH_TOKEN"));
        let us = meta.usage_script.unwrap();
        assert_eq!(us.api_key.as_deref(), Some("sk-usagePLAINTEXT0000001"));
        assert!(us.access_token.unwrap().starts_with("eyJ"));
        assert_eq!(
            db.get_setting("proxy_remote_access_token")
                .unwrap()
                .as_deref(),
            Some("ccs-remote-0123456789abcdef0123456789abcdef")
        );
        assert!(crate::services::usage_controls::webhook::get_settings(&db).has_secret);

        // Idempotent, and exports stay portable / strippable.
        assert_eq!(db.protect_all_secrets().unwrap(), 0);
        let with = db.export_sql_string().unwrap();
        assert!(with.contains("sk-corpBearerPLAINTEXT0001"));
        assert!(with.contains("sk-usagePLAINTEXT0000001"));
        assert!(!with.contains(crate::secrets::REF_PREFIX));
        let without = db.export_sql_string_without_secrets().unwrap();
        let leaks = scan("export", &without);
        assert!(leaks.is_empty(), "{leaks:?}");
        assert!(!without.contains(crate::secrets::REF_PREFIX));

        // Turning the feature off restores plaintext (downgrade path).
        db.reveal_all_secrets().unwrap();
        assert!(!dump_all_tables(&db).contains(crate::secrets::REF_PREFIX));
    }

    // ----- EX-01: MCP server secrets ---------------------------------------

    fn insert_legacy_mcp(db: &Database) {
        let conn = db.conn.lock().unwrap();
        for (id, spec) in [
            (
                "github",
                json!({"type": "stdio", "command": "npx", "args": ["-y", "server-github"],
                       "env": {"GITHUB_PERSONAL_ACCESS_TOKEN": "ghp_MCPPLAINTEXTabcdefghijklmnop",
                               "LOG_LEVEL": "debug"}}),
            ),
            (
                "remote",
                json!({"type": "http", "url": "https://mcp.example/mcp",
                       "headers": {"Authorization": "Bearer sk-mcpHeaderPLAINTEXT000",
                                   "X-Api-Key": "mcpkey-PLAINTEXT-2", "X-Team": "core"}}),
            ),
        ] {
            conn.execute(
                "INSERT INTO mcp_servers (id, name, server_config) VALUES (?1, ?1, ?2)",
                params![id, spec.to_string()],
            )
            .unwrap();
        }
    }

    #[test]
    #[serial_test::serial]
    fn mcp_secrets_leave_the_database_file() {
        let home = tempfile::tempdir().unwrap();
        let old = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let db_path = crate::config::get_app_config_dir().join("cc-switch.db");
        let read_files = || {
            let mut bytes = std::fs::read(&db_path).unwrap();
            for ext in ["-wal", "-journal"] {
                let side = db_path.with_file_name(format!("cc-switch.db{ext}"));
                bytes.extend(std::fs::read(side).unwrap_or_default());
            }
            String::from_utf8_lossy(&bytes).to_string()
        };
        {
            let db = Database::init().unwrap();
            insert_legacy_mcp(&db);
            db.conn
                .lock()
                .unwrap()
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .unwrap();
            assert!(read_files().contains("ghp_MCPPLAINTEXT"), "fixture on disk");

            crate::secrets::install_memory_for_tests();
            assert_eq!(db.protect_all_secrets().unwrap(), 2);
            let servers = db.get_all_mcp_servers().unwrap();
            assert_eq!(
                servers["github"].server["env"]["GITHUB_PERSONAL_ACCESS_TOKEN"],
                "ghp_MCPPLAINTEXTabcdefghijklmnop"
            );
            assert_eq!(
                servers["remote"].server["headers"]["Authorization"],
                "Bearer sk-mcpHeaderPLAINTEXT000"
            );
            assert_eq!(servers["remote"].server["headers"]["X-Team"], "core");
            assert_eq!(servers["github"].server["env"]["LOG_LEVEL"], "debug");
        }
        let on_disk = read_files();
        match old {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        let leaks = scan("cc-switch.db", &on_disk);
        assert!(
            leaks.is_empty(),
            "MCP secrets left in the DB file: {leaks:?}"
        );
        assert!(on_disk.contains(crate::secrets::REF_PREFIX));
    }

    #[test]
    fn mcp_secrets_in_exports_and_new_writes() {
        crate::secrets::install_memory_for_tests();
        let db = Database::memory().unwrap();
        insert_legacy_mcp(&db);
        db.protect_all_secrets().unwrap();
        // A plaintext export (backups / sync) resolves, a stripped one blanks.
        let with = db.export_sql_string().unwrap();
        assert!(with.contains("ghp_MCPPLAINTEXTabcdefghijklmnop"));
        assert!(!with.contains(crate::secrets::REF_PREFIX));
        let without = db.export_sql_string_without_secrets().unwrap();
        assert!(scan("export", &without).is_empty());
        assert!(!without.contains(crate::secrets::REF_PREFIX));

        // Saving through the DAO protects, rotating a value forgets the old entry.
        let mut s = db.get_all_mcp_servers().unwrap()["github"].clone();
        let old_ref = {
            let raw: String = db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT server_config FROM mcp_servers WHERE id = 'github'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            crate::secrets::mcp_refs(&serde_json::from_str(&raw).unwrap())[0].clone()
        };
        s.server["env"]["GITHUB_PERSONAL_ACCESS_TOKEN"] = json!("ghp_ROTATEDPLAINTEXTabcdefghijkl");
        s.server["env"]["NEW_API_KEY"] = json!("sk-newMCPPLAINTEXT0000");
        db.save_mcp_server(&s).unwrap();
        assert!(scan("db", &dump_all_tables(&db)).is_empty());
        assert_eq!(
            db.get_all_mcp_servers().unwrap()["github"].server["env"]["NEW_API_KEY"],
            "sk-newMCPPLAINTEXT0000"
        );
        // Same account, new value: the reference is reused, not dangling.
        assert_eq!(
            crate::secrets::reveal_str(&old_ref),
            "ghp_ROTATEDPLAINTEXTabcdefghijkl"
        );
        db.delete_mcp_server("github").unwrap();
        assert!(crate::secrets::is_ref(&crate::secrets::reveal_str(
            &old_ref
        )));

        // Turning secure storage off writes plaintext back.
        db.reveal_all_secrets().unwrap();
        assert!(!dump_all_tables(&db).contains(crate::secrets::REF_PREFIX));
    }

    #[test]
    fn new_writes_of_codex_toml_and_secret_settings_are_protected() {
        crate::secrets::install_memory_for_tests();
        let db = Database::memory().unwrap();
        let p = Provider::with_id(
            "c".into(),
            "Codex".into(),
            json!({"auth": {}, "config": CODEX_TOML}),
            None,
        );
        db.save_provider("codex", &p).unwrap();
        db.set_setting(
            "claude_desktop_gateway_token",
            "sk-gatewayPLAINTEXT00000000",
        )
        .unwrap();
        let leaks = scan("db", &dump_all_tables(&db));
        assert!(leaks.is_empty(), "{leaks:?}");
        let back = db.get_provider_by_id("c", "codex").unwrap().unwrap();
        assert_eq!(back.settings_config["config"], CODEX_TOML);
        assert_eq!(
            db.get_setting("claude_desktop_gateway_token")
                .unwrap()
                .as_deref(),
            Some("sk-gatewayPLAINTEXT00000000")
        );

        // Deleting the provider drops its keychain entries, embedded ones too.
        let raw: String = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT settings_config FROM providers WHERE id = 'c'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        db.delete_provider("codex", "c").unwrap();
        let v: Value = serde_json::from_str(&raw).unwrap();
        let mut revealed = v.clone();
        crate::secrets::reveal_json(&mut revealed);
        assert_eq!(revealed, v, "references dangle after delete");
    }
}
