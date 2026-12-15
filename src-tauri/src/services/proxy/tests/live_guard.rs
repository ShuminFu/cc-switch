//! CCS-037: proxy restore goes through the same guarded gate as the
//! adapters: vault placeholders are refused, new files are owner-only and
//! every restore over an existing file leaves a backup.

use super::*;
use crate::secrets::provider_vault::PLACEHOLDER_PREFIX;

fn placeholder() -> String {
    format!("{PLACEHOLDER_PREFIX}claude/p/env/ANTHROPIC_AUTH_TOKEN")
}

fn backups(app: &str) -> Vec<String> {
    let dir = crate::config::get_app_config_dir()
        .join("backups")
        .join(app);
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn is_placeholder_error(err: &TakeoverError) -> bool {
    err.to_string().contains("secrets-vault placeholder")
}

#[tokio::test]
#[serial]
async fn claude_restore_refuses_a_vault_placeholder_and_keeps_the_file() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    let path = get_claude_settings_path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let live = "{\n  \"env\": {\n    \"ANTHROPIC_BASE_URL\": \"http://127.0.0.1:15721\"\n  }\n}\n";
    std::fs::write(&path, live).unwrap();
    db.save_live_backup(
        "claude",
        &json!({ "env": { "ANTHROPIC_AUTH_TOKEN": placeholder() } }).to_string(),
    )
    .await
    .unwrap();

    let err = service
        .restore_live_config_for_app_with_fallback(&AppType::Claude)
        .await
        .expect_err("placeholder restore must fail");
    assert!(is_placeholder_error(&err), "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), live);
}

#[tokio::test]
#[serial]
async fn claude_restore_creates_a_missing_file_owner_only_and_backs_up_an_existing_one() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    let path = get_claude_settings_path();
    let original = json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "sk-real" } });
    db.save_live_backup("claude", &original.to_string())
        .await
        .unwrap();

    // The user deleted settings.json during the takeover.
    assert!(!path.exists());
    service
        .restore_live_config_for_app_with_fallback(&AppType::Claude)
        .await
        .expect("restore");
    assert_eq!(read_json_file::<Value>(&path).unwrap(), original);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // A restore over an existing file keeps a copy of what it replaced.
    std::fs::write(
        &path,
        "{\"env\":{\"ANTHROPIC_BASE_URL\":\"http://127.0.0.1:1\"}}",
    )
    .unwrap();
    service
        .restore_live_config_for_app_with_fallback(&AppType::Claude)
        .await
        .expect("restore");
    assert_eq!(backups("claude").len(), 1, "{:?}", backups("claude"));
}

#[tokio::test]
#[serial]
async fn codex_restore_refuses_a_vault_placeholder_and_keeps_both_files() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    let auth_path = crate::codex_config::get_codex_auth_path();
    let config_path = crate::codex_config::get_codex_config_path();
    std::fs::create_dir_all(auth_path.parent().unwrap()).unwrap();
    let auth = "{\"OPENAI_API_KEY\":\"sk-live\"}";
    let config = "model = \"live\"\n";
    std::fs::write(&auth_path, auth).unwrap();
    std::fs::write(&config_path, config).unwrap();
    db.save_live_backup(
        "codex",
        &json!({
            "auth": { "OPENAI_API_KEY": placeholder() },
            "config": "model = \"old\"\n"
        })
        .to_string(),
    )
    .await
    .unwrap();

    let err = service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect_err("placeholder restore must fail");
    assert!(is_placeholder_error(&err), "{err}");
    assert_eq!(std::fs::read_to_string(&auth_path).unwrap(), auth);
    assert_eq!(std::fs::read_to_string(&config_path).unwrap(), config);
}

#[tokio::test]
#[serial]
async fn codex_restore_creates_missing_files_owner_only_and_backs_up_existing_ones() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    let auth_path = crate::codex_config::get_codex_auth_path();
    let config_path = crate::codex_config::get_codex_config_path();
    std::fs::create_dir_all(auth_path.parent().unwrap()).unwrap();
    let backup = json!({
        "auth": { "OPENAI_API_KEY": "sk-real" },
        "config": "model = \"restored\"\nexperimental_bearer_token = \"tok\"\n"
    });
    db.save_live_backup("codex", &backup.to_string())
        .await
        .unwrap();
    // auth.json exists (an API-key login); config.toml was deleted.
    std::fs::write(&auth_path, "{\"OPENAI_API_KEY\":\"sk-old\"}").unwrap();

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore");
    assert_eq!(
        read_json_file::<Value>(&auth_path).unwrap(),
        json!({ "OPENAI_API_KEY": "sk-real" })
    );
    #[cfg(unix)]
    for path in [&auth_path, &config_path] {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{}", path.display());
    }

    std::fs::write(&auth_path, "{\"OPENAI_API_KEY\":\"PROXY_MANAGED\"}").unwrap();
    std::fs::write(&config_path, "model = \"proxy\"\n").unwrap();
    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore");
    let names = backups("codex");
    assert!(names.iter().any(|n| n.starts_with("auth")), "{names:?}");
    assert!(names.iter().any(|n| n.starts_with("config")), "{names:?}");
}
