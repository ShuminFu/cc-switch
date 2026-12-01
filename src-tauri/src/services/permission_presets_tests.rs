use serde_json::json;
use serial_test::serial;

use super::*;
use crate::config::{get_claude_settings_path, write_json_file};
use crate::test_support::TestHome;

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

#[test]
#[serial]
fn global_claude_preset_apply_then_remove_restores_the_file() {
    let _home = TestHome::new();
    write_json_file(
        &get_claude_settings_path(),
        &json!({ "env": { "A": "1" }, "permissions": { "allow": ["Read"], "defaultMode": "default" } }),
    )
    .unwrap();
    let before = read(&get_claude_settings_path()).unwrap();

    set(&AppType::Claude, Some("read-only-review"), None).expect("apply");
    let applied: Value = serde_json::from_str(&read(&get_claude_settings_path()).unwrap()).unwrap();
    let deny = applied["permissions"]["deny"].as_array().unwrap();
    assert!(deny.iter().any(|v| v == "Edit"));
    assert_eq!(status().claude_global.as_deref(), Some("read-only-review"));

    // Switching to another preset and removing still lands on the original.
    set(&AppType::Claude, Some("ci"), None).expect("switch preset");
    set(&AppType::Claude, None, None).expect("remove");
    assert_eq!(read(&get_claude_settings_path()).unwrap(), before);
    assert_eq!(status().claude_global, None);
}

#[test]
#[serial]
fn global_codex_preset_apply_then_remove_restores_the_file() {
    let _home = TestHome::new();
    let path = crate::codex_config::get_codex_config_path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let original = "model = \"gpt-5\"\nsandbox_mode = \"danger-full-access\"\n\n[profiles.work]\nmodel = \"o3\"\n";
    std::fs::write(&path, original).unwrap();

    set(&AppType::Codex, Some("read-only-review"), None).expect("apply");
    let text = read(&path).unwrap();
    let doc: toml::Table = toml::from_str(&text).unwrap();
    assert_eq!(doc["approval_policy"].as_str(), Some("on-request"));
    assert_eq!(doc["sandbox_mode"].as_str(), Some("read-only"));

    set(&AppType::Codex, None, None).expect("remove");
    assert_eq!(read(&path).unwrap(), original);
}

#[test]
#[serial]
fn codex_preset_survives_a_live_rewrite() {
    let _home = TestHome::new();
    set(&AppType::Codex, Some("ci"), None).expect("apply");
    // A provider switch rewrites config.toml from provider data.
    crate::codex_config::write_codex_live_config_atomic(Some("model = \"x\"\n")).unwrap();
    let path = crate::codex_config::get_codex_config_path();
    let doc: toml::Table = toml::from_str(&read(&path).unwrap()).unwrap();
    assert_eq!(doc["approval_policy"].as_str(), Some("never"));
    // Readers never see the preset (no backfill into providers).
    let live = crate::codex_config::read_codex_live_settings().unwrap();
    assert_eq!(live["config"].as_str(), Some("model = \"x\"\n"));
}

#[test]
#[serial]
fn project_preset_apply_then_remove_restores_bytes() {
    let home = TestHome::new();
    let project = home.path().join("proj");
    std::fs::create_dir_all(project.join(".claude")).unwrap();
    let file = project_settings_path(&project);
    let original = "{\n  \"permissions\": {\"allow\": [\"Bash(npm test)\"]}\n}\n";
    std::fs::write(&file, original).unwrap();
    let dir = project.display().to_string();

    let diff = preview(&AppType::Claude, Some("trusted-repo"), Some(&dir)).expect("preview");
    assert_eq!(diff.files.len(), 1);
    assert!(diff.files[0]
        .after
        .as_deref()
        .unwrap()
        .contains("Bash(git push:*)"));
    assert_eq!(read(&file).unwrap(), original, "preview must not write");

    set(&AppType::Claude, Some("trusted-repo"), Some(&dir)).expect("apply");
    assert!(read(&file).unwrap().contains("\"Edit\""));
    assert_eq!(status().projects.len(), 1);
    set(&AppType::Claude, None, Some(&dir)).expect("remove");
    assert_eq!(read(&file).unwrap(), original);
    assert!(status().projects.is_empty());

    // A file that did not exist is deleted again.
    std::fs::remove_file(&file).unwrap();
    set(&AppType::Claude, Some("ci"), Some(&dir)).expect("apply");
    assert!(file.exists());
    set(&AppType::Claude, None, Some(&dir)).expect("remove");
    assert!(!file.exists());
}

#[test]
#[serial]
fn edited_project_file_keeps_user_changes_on_remove() {
    let home = TestHome::new();
    let project = home.path().join("p2");
    std::fs::create_dir_all(&project).unwrap();
    let dir = project.display().to_string();
    set(&AppType::Claude, Some("ci"), Some(&dir)).expect("apply");
    let file = project_settings_path(&project);
    let mut v: Value = serde_json::from_str(&read(&file).unwrap()).unwrap();
    v["model"] = json!("opus");
    std::fs::write(&file, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    set(&AppType::Claude, None, Some(&dir)).expect("remove");
    let after: Value = serde_json::from_str(&read(&file).unwrap()).unwrap();
    assert_eq!(after, json!({ "model": "opus" }));
}

#[test]
#[serial]
fn global_preview_lists_the_permission_changes() {
    let _home = TestHome::new();
    write_json_file(&get_claude_settings_path(), &json!({ "env": {} })).unwrap();
    let diff = preview(&AppType::Claude, Some("ci"), None).expect("preview");
    assert_eq!(
        diff.files.len(),
        1,
        "only the settings file, not the overlay state"
    );
    assert!(diff.files[0].after.as_deref().unwrap().contains("\"deny\""));
    assert!(!live_overlay::state_path().exists());
}

#[test]
fn errors_are_coded() {
    assert_eq!(
        set(&AppType::Gemini, Some("ci"), None).unwrap_err().code(),
        "permission_presets.unsupported_app"
    );
    assert_eq!(
        set(&AppType::Codex, Some("ci"), Some("/tmp"))
            .unwrap_err()
            .code(),
        "permission_presets.codex_project_unsupported"
    );
    assert_eq!(
        set(&AppType::Claude, Some("nope"), None)
            .unwrap_err()
            .code(),
        "permission_presets.unknown"
    );
}
