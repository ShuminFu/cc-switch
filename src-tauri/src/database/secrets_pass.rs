//! Bulk keychain migration of secrets stored in the database (FEAT-06).

use rusqlite::{params, Connection};
use serde_json::Value;

use super::{lock_conn, Database};
use crate::error::AppError;

const UNIVERSAL_PROVIDERS_KEY: &str = "universal_providers";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SecretPass {
    /// Move plaintext secrets into the keychain (no-op when inactive).
    Protect,
    /// Replace references by their values (exports, disabling the feature).
    Reveal,
    /// Blank out secrets and references (export without secrets).
    Strip,
}

fn strip_json(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                match v {
                    Value::String(s)
                        if crate::secrets::is_secret_key(k) || crate::secrets::is_ref(s) =>
                    {
                        s.clear()
                    }
                    _ => strip_json(v),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strip_json),
        _ => {}
    }
}

fn apply(value: &mut Value, pass: SecretPass, scope: &str) {
    match pass {
        SecretPass::Protect => crate::secrets::protect_json(value, scope),
        SecretPass::Reveal => crate::secrets::reveal_json(value),
        SecretPass::Strip => strip_json(value),
    }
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

        let rows: Vec<(String, String, String)> = {
            let mut stmt = conn
                .prepare("SELECT id, app_type, settings_config FROM providers")
                .map_err(db_err)?;
            let iter = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(db_err)?;
            iter.collect::<Result<_, _>>().map_err(db_err)?
        };
        for (id, app_type, raw) in rows {
            let Ok(original) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let mut value = original.clone();
            apply(&mut value, pass, &format!("provider/{app_type}/{id}"));
            if value != original {
                conn.execute(
                    "UPDATE providers SET settings_config = ?1 WHERE id = ?2 AND app_type = ?3",
                    params![value.to_string(), id, app_type],
                )
                .map_err(db_err)?;
                changed += 1;
            }
        }

        let universal: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                [UNIVERSAL_PROVIDERS_KEY],
                |r| r.get(0),
            )
            .ok();
        if let Some(raw) = universal {
            if let Ok(original) = serde_json::from_str::<Value>(&raw) {
                let mut value = original.clone();
                apply(&mut value, pass, UNIVERSAL_PROVIDERS_KEY);
                if value != original {
                    conn.execute(
                        "UPDATE settings SET value = ?1 WHERE key = ?2",
                        params![value.to_string(), UNIVERSAL_PROVIDERS_KEY],
                    )
                    .map_err(db_err)?;
                    changed += 1;
                }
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
        Self::transform_secrets_on_conn(&conn, SecretPass::Protect)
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
}
