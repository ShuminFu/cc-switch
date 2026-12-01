//! EX-02: project `.mcp.json` / `.gemini/settings.json`.

use serde_json::json;

use super::*;
use crate::app_config::{McpApps, McpServer};

fn server(id: &str, spec: Value) -> McpServer {
    McpServer {
        id: id.into(),
        name: id.into(),
        server: spec,
        apps: McpApps::default(),
        description: None,
        homepage: None,
        docs: None,
        tags: Vec::new(),
    }
}

fn setup() -> (tempfile::TempDir, Database) {
    crate::secrets::install_memory_for_tests();
    let db = Database::memory().unwrap();
    db.save_mcp_server(&server(
        "github",
        json!({"type": "stdio", "command": "npx", "args": ["-y", "@modelcontextprotocol/server-github"],
               "env": {"GITHUB_PERSONAL_ACCESS_TOKEN": "ghp_PROJECTSECRETabcdefghijklmnop", "LOG_LEVEL": "info"}}),
    ))
    .unwrap();
    db.save_mcp_server(&server(
        "linear",
        json!({"type": "http", "url": "https://mcp.linear.example/mcp",
               "headers": {"Authorization": "Bearer lin_api_PROJECTSECRET123456", "X-Team": "core"}}),
    ))
    .unwrap();
    db.save_mcp_server(&server(
        "argkey",
        json!({"command": "tool", "args": ["--api-key=sk-ARGSECRET0123456789", "--verbose"]}),
    ))
    .unwrap();
    (tempfile::tempdir().unwrap(), db)
}

fn dir(t: &tempfile::TempDir) -> String {
    t.path().to_string_lossy().to_string()
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn round_trip_keeps_user_servers_and_writes_no_secret() {
    let (project, db) = setup();
    let mcp_json = project.path().join(".mcp.json");
    std::fs::write(
        &mcp_json,
        r#"{"mcpServers": {"mine": {"command": "node", "args": ["tools/mcp.js"]}}, "other": 1}"#,
    )
    .unwrap();

    let ids = vec![
        "github".to_string(),
        "linear".to_string(),
        "argkey".to_string(),
    ];
    let state = set_servers(&db, &dir(&project), ProjectMcpApp::Claude, &ids).unwrap();
    let doc = read(&mcp_json);
    assert_eq!(doc["other"], 1);
    assert_eq!(doc["mcpServers"]["mine"]["command"], "node");
    let gh = &doc["mcpServers"]["github"];
    assert_eq!(gh["command"], "npx");
    assert_eq!(
        gh["env"]["GITHUB_PERSONAL_ACCESS_TOKEN"],
        "${GITHUB_PERSONAL_ACCESS_TOKEN}"
    );
    assert_eq!(gh["env"]["LOG_LEVEL"], "info");
    let lin = &doc["mcpServers"]["linear"];
    assert_eq!(lin["type"], "http");
    assert_eq!(
        lin["headers"]["Authorization"],
        "Bearer ${LINEAR_AUTHORIZATION}"
    );
    assert_eq!(lin["headers"]["X-Team"], "core");
    assert_eq!(
        doc["mcpServers"]["argkey"]["args"][0],
        "--api-key=${ARGKEY_SECRET_1}"
    );
    assert_eq!(
        state.required_env,
        vec![
            "ARGKEY_SECRET_1",
            "GITHUB_PERSONAL_ACCESS_TOKEN",
            "LINEAR_AUTHORIZATION"
        ]
    );
    assert!(state.claude.iter().any(|e| e.id == "mine" && !e.managed));
    assert!(state.claude.iter().any(|e| e.id == "github" && e.managed));

    // No secret value (or keychain reference) anywhere in the repository.
    let text = std::fs::read_to_string(&mcp_json).unwrap();
    for leak in ["PROJECTSECRET", "ARGSECRET", crate::secrets::REF_PREFIX] {
        assert!(!text.contains(leak), "{leak} leaked:\n{text}");
    }

    // Deselecting removes only CC Switch's entries.
    let state = set_servers(
        &db,
        &dir(&project),
        ProjectMcpApp::Claude,
        &["github".into()],
    )
    .unwrap();
    let doc = read(&mcp_json);
    let mut ids: Vec<&String> = doc["mcpServers"].as_object().unwrap().keys().collect();
    ids.sort();
    assert_eq!(ids, vec!["github", "mine"]);
    assert_eq!(state.required_env, vec!["GITHUB_PERSONAL_ACCESS_TOKEN"]);
    set_servers(&db, &dir(&project), ProjectMcpApp::Claude, &[]).unwrap();
    let doc = read(&mcp_json);
    assert_eq!(doc["mcpServers"].as_object().unwrap().len(), 1);
    assert_eq!(doc["mcpServers"]["mine"]["args"][0], "tools/mcp.js");
    assert!(status(&db, &dir(&project)).unwrap().required_env.is_empty());
}

#[test]
fn gemini_project_settings_use_gemini_shape_and_keep_other_settings() {
    let (project, db) = setup();
    let path = project.path().join(".gemini/settings.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, r#"{"theme": "GitHub", "mcpServers": {}}"#).unwrap();
    set_servers(
        &db,
        &dir(&project),
        ProjectMcpApp::Gemini,
        &["linear".into(), "github".into()],
    )
    .unwrap();
    let doc = read(&path);
    assert_eq!(doc["theme"], "GitHub");
    assert_eq!(
        doc["mcpServers"]["linear"]["httpUrl"],
        "https://mcp.linear.example/mcp"
    );
    assert_eq!(
        doc["mcpServers"]["linear"]["headers"]["Authorization"],
        "Bearer ${LINEAR_AUTHORIZATION}"
    );
    assert!(!std::fs::read_to_string(&path)
        .unwrap()
        .contains("PROJECTSECRET"));
    // The user-level files are not touched.
    assert!(!project.path().join(".mcp.json").exists());
}

#[test]
fn hand_written_entries_are_never_overwritten() {
    let (project, db) = setup();
    let mcp_json = project.path().join(".mcp.json");
    let original = r#"{"mcpServers": {"github": {"command": "my-own-github"}}}"#;
    std::fs::write(&mcp_json, original).unwrap();
    let err = set_servers(
        &db,
        &dir(&project),
        ProjectMcpApp::Claude,
        &["github".into()],
    )
    .unwrap_err();
    assert_eq!(err.code(), "mcp.project_conflict");
    assert_eq!(std::fs::read_to_string(&mcp_json).unwrap(), original);
    // Broken JSON is refused, not overwritten.
    std::fs::write(&mcp_json, "{ nope").unwrap();
    assert!(set_servers(
        &db,
        &dir(&project),
        ProjectMcpApp::Claude,
        &["linear".into()]
    )
    .is_err());
    assert_eq!(std::fs::read_to_string(&mcp_json).unwrap(), "{ nope");
    // Not a folder.
    assert!(status(&db, "relative/path").is_err());
}

#[test]
fn externalize_keeps_existing_references_and_plain_values() {
    let mut spec = json!({"command": "x", "env": {"API_TOKEN": "${API_TOKEN}", "MODE": "fast",
                          "UNLABELLED": "sk-looksLIKEaKEY0000000"}});
    let vars = externalize_secrets("s", &mut spec);
    assert_eq!(spec["env"]["API_TOKEN"], "${API_TOKEN}");
    assert_eq!(spec["env"]["MODE"], "fast");
    assert_eq!(spec["env"]["UNLABELLED"], "${UNLABELLED}");
    assert_eq!(vars, vec!["UNLABELLED"]);
}
