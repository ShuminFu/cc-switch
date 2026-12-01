//! EX-07: TOML and YAML documents keep comments and unknown keys.

use serde_json::json;

use super::yaml;
use super::*;

const TOML: &str = r#"# Global settings
model = "old-model" # the model in use
approval = "on-request"

[profiles.work]
# keep me
model = "work-model"

[mcp_servers.mine]
command = "node"
args = ["mine.js"]
"#;

fn toml_doc(text: &str) -> Document {
    Document::Toml(text.parse().unwrap())
}

#[test]
fn toml_round_trip_keeps_comments_and_unknown_keys() {
    let mut doc = toml_doc(TOML);
    doc.set(&["model"], Some(json!("new-model"))).unwrap();
    doc.set(
        &["provider", "base_url"],
        Some(json!("https://api.example/v1")),
    )
    .unwrap();
    doc.set(
        &["mcp_servers", "github"],
        Some(json!({"command": "npx", "args": ["-y", "gh"], "env": {"TOKEN": "t"}})),
    )
    .unwrap();
    let text = doc.render().unwrap();
    for kept in [
        "# Global settings",
        "# the model in use",
        "# keep me",
        "approval = \"on-request\"",
        "model = \"work-model\"",
        "[mcp_servers.mine]",
    ] {
        assert!(text.contains(kept), "{kept} missing:\n{text}");
    }
    assert!(
        text.contains("model = \"new-model\" # the model in use"),
        "{text}"
    );
    let parsed: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(
        parsed["provider"]["base_url"].as_str(),
        Some("https://api.example/v1")
    );
    assert_eq!(
        parsed["mcp_servers"]["github"]["env"]["TOKEN"].as_str(),
        Some("t")
    );

    // Reading back through the document, and removing again.
    let mut doc = toml_doc(&text);
    assert_eq!(
        doc.get(&["mcp_servers", "github", "command"]),
        Some(json!("npx"))
    );
    doc.set(&["mcp_servers", "github"], None).unwrap();
    doc.set(&["provider", "base_url"], None).unwrap();
    doc.set(&["no", "such", "key"], None).unwrap();
    let text = doc.render().unwrap();
    assert!(!text.contains("github"));
    assert!(text.contains("[mcp_servers.mine]") && text.contains("# keep me"));
}

#[test]
fn toml_writes_into_inline_tables() {
    let mut doc = toml_doc("servers = { a = { command = \"x\" } } # inline\n");
    doc.set(&["servers", "b"], Some(json!({"command": "y", "args": []})))
        .unwrap();
    let text = doc.render().unwrap();
    assert!(text.contains("# inline"), "{text}");
    let parsed: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(parsed["servers"]["a"]["command"].as_str(), Some("x"));
    assert_eq!(parsed["servers"]["b"]["command"].as_str(), Some("y"));
}

const YAML: &str = "# Goose config
GOOSE_PROVIDER: anthropic # provider
GOOSE_MODEL: claude-sonnet
unknown_key:
  nested: [1, 2, 3]   # flow list
  'quoted key': yes

extensions:
  # built in
  developer:
    bundled: true
    enabled: true
    name: developer
    type: builtin
    timeout: 300
  mine:
    name: mine
    type: stdio
    cmd: node
    args:
    - mine.js
    enabled: true

# trailing comment
";

#[test]
fn yaml_round_trip_keeps_comments_and_unknown_keys() {
    let mut text = YAML.to_string();
    text = yaml::set(&text, &["GOOSE_PROVIDER"], Some(&json!("openai"))).unwrap();
    text = yaml::set(&text, &["OPENAI_HOST"], Some(&json!("https://api.example"))).unwrap();
    text = yaml::set(
        &text,
        &["extensions", "github"],
        Some(&json!({"name": "github", "type": "stdio", "cmd": "npx",
                     "args": ["-y", "gh"], "envs": {"GITHUB_TOKEN": "t"}})),
    )
    .unwrap();
    for kept in [
        "# Goose config",
        "GOOSE_PROVIDER: openai # provider",
        "GOOSE_MODEL: claude-sonnet",
        "  nested: [1, 2, 3]   # flow list",
        "  'quoted key': yes",
        "  # built in",
        "    type: builtin",
        "    - mine.js",
        "# trailing comment",
    ] {
        assert!(text.contains(kept), "{kept:?} missing:\n{text}");
    }
    let parsed = yaml::parse(&text).unwrap();
    assert_eq!(parsed["OPENAI_HOST"], "https://api.example");
    assert_eq!(parsed["extensions"]["github"]["envs"]["GITHUB_TOKEN"], "t");
    assert_eq!(parsed["extensions"]["mine"]["args"][0], "mine.js");
    assert_eq!(parsed["unknown_key"]["quoted key"], "yes");

    // Replace, then remove: the other entries and comments stay.
    text = yaml::set(&text, &["extensions", "github", "cmd"], Some(&json!("uvx"))).unwrap();
    assert_eq!(
        yaml::parse(&text).unwrap()["extensions"]["github"]["cmd"],
        "uvx"
    );
    text = yaml::set(&text, &["extensions", "github"], None).unwrap();
    text = yaml::set(&text, &["OPENAI_HOST"], None).unwrap();
    assert!(!text.contains("github") && !text.contains("OPENAI_HOST"));
    assert!(text.contains("  # built in") && text.contains("# trailing comment"));
    assert_eq!(
        yaml::parse(&text).unwrap(),
        yaml::parse(&YAML.replace("anthropic # provider", "openai # provider")).unwrap()
    );
}

#[test]
fn yaml_handles_empty_files_flow_values_and_new_parents() {
    let text = yaml::set("", &["a", "b", "c"], Some(&json!("x"))).unwrap();
    assert_eq!(yaml::parse(&text).unwrap(), json!({"a": {"b": {"c": "x"}}}));

    // A flow mapping parent is rewritten as a whole.
    let text = yaml::set(
        "servers: {one: {cmd: a}}  # flow\nother: 1\n",
        &["servers", "two"],
        Some(&json!({"cmd": "b"})),
    )
    .unwrap();
    let parsed = yaml::parse(&text).unwrap();
    assert_eq!(parsed["servers"]["one"]["cmd"], "a");
    assert_eq!(parsed["servers"]["two"]["cmd"], "b");
    assert_eq!(parsed["other"], 1);

    // Strings that need quoting survive.
    let text = yaml::set("k: v\n", &["key"], Some(&json!("a: b # not a comment"))).unwrap();
    assert_eq!(yaml::parse(&text).unwrap()["key"], "a: b # not a comment");

    // Broken YAML is refused, not overwritten.
    assert!(yaml::set("a: [1, 2\n", &["b"], Some(&json!(1))).is_err());
}

#[test]
fn documents_load_and_save_by_format() {
    let dir = tempfile::tempdir().unwrap();
    let t = dir.path().join("c.toml");
    std::fs::write(&t, "# c\nx = 1\n").unwrap();
    let mut doc = Document::load(&t, FileFormat::Toml).unwrap();
    doc.set(&["y"], Some(json!(true))).unwrap();
    doc.save(&t).unwrap();
    assert_eq!(
        std::fs::read_to_string(&t).unwrap(),
        "# c\nx = 1\ny = true\n"
    );

    let y = dir.path().join("c.yaml");
    std::fs::write(&y, "# c\nx: 1\n").unwrap();
    let mut doc = Document::load(&y, FileFormat::Yaml).unwrap();
    doc.set(&["y"], Some(json!(true))).unwrap();
    doc.save(&y).unwrap();
    assert_eq!(std::fs::read_to_string(&y).unwrap(), "# c\nx: 1\ny: true\n");

    std::fs::write(&t, "not = = toml").unwrap();
    assert!(Document::load(&t, FileFormat::Toml).is_err());
    std::fs::write(&y, "- a list\n- not a mapping\n").unwrap();
    assert!(Document::load(&y, FileFormat::Yaml).is_err());
    let missing = dir.path().join("missing.yaml");
    assert!(Document::load(&missing, FileFormat::Yaml)
        .unwrap()
        .to_json()
        .is_empty());
}
