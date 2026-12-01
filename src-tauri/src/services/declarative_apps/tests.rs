//! PL-05 / PL-06: declarative apps, plugins and the sandboxed engine.

use std::path::Path;

use serde_json::json;
use serial_test::serial;

use super::spec::{FileFormat, McpFormat};
use super::*;

const SAMPLE_PLUGIN: &str = include_str!("../../../../docs/plugins/examples/acme-cli.json");

fn with_home<T>(test: impl FnOnce(&Path) -> T) -> T {
    let temp = tempfile::tempdir().unwrap();
    let old_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
    let old_home = std::env::var_os("HOME");
    std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());
    std::env::set_var("HOME", temp.path());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(temp.path())));
    match old_test_home {
        Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    }
    match old_home {
        Some(v) => std::env::set_var("HOME", v),
        None => std::env::remove_var("HOME"),
    }
    result.unwrap_or_else(|e| std::panic::resume_unwind(e))
}

fn builtin(id: &str) -> AppSpec {
    crate::app_adapter::declarative_app_specs()
        .into_iter()
        .find(|s| s.id == id)
        .unwrap()
}

fn sample_plugin_app() -> AppSpec {
    plugins::parse_manifest(SAMPLE_PLUGIN.as_bytes(), &Default::default())
        .unwrap()
        .app
        .unwrap()
}

fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn minimal_spec(path: &str) -> serde_json::Value {
    json!({
        "id": "x", "name": "X",
        "files": [{ "id": "f", "path": path, "format": "json" }],
        "provider": { "fields": [{ "key": "apiKey" }],
                      "writes": [{ "file": "f", "path": "key", "value": "{{apiKey}}" }] }
    })
}

fn parse(v: serde_json::Value) -> Result<AppSpec, AppError> {
    let spec: AppSpec =
        serde_json::from_value(v).map_err(|e| AppError::InvalidInput(e.to_string()))?;
    spec.validate().map(|()| spec)
}

// ---------------------------------------------------------------------------
// validation / sandbox
// ---------------------------------------------------------------------------

#[test]
fn specs_cannot_declare_paths_outside_home_or_in_protected_places() {
    assert!(parse(minimal_spec("~/.x/config.json")).is_ok());
    for bad in [
        "/etc/passwd",
        "~/../etc/passwd",
        "~/.x/../../etc/passwd",
        "~/./x.json",
        "relative.json",
        "~/.ssh/config",
        "~/.ssh",
        "~/.bashrc",
        "~/.config/fish/config.fish",
        "~/.cc-switch/cc-switch.db",
        "~/.aws/credentials",
        "~/x\\..\\y",
    ] {
        assert!(parse(minimal_spec(bad)).is_err(), "{bad} must be rejected");
    }
}

#[test]
fn specs_are_schema_checked() {
    let mut unknown_key = minimal_spec("~/.x/c.json");
    unknown_key["script"] = json!("rm -rf ~");
    assert!(parse(unknown_key).is_err(), "unknown keys are rejected");

    let mut undeclared_file = minimal_spec("~/.x/c.json");
    undeclared_file["provider"]["writes"][0]["file"] = json!("other");
    assert!(parse(undeclared_file).is_err());

    let mut undeclared_field = minimal_spec("~/.x/c.json");
    undeclared_field["provider"]["writes"][0]["value"] = json!("{{model}}");
    assert!(parse(undeclared_field).is_err());

    let mut unknown_field = minimal_spec("~/.x/c.json");
    unknown_field["provider"]["fields"][0]["key"] = json!("password");
    assert!(parse(unknown_field).is_err());

    let mut bad_path = minimal_spec("~/.x/c.json");
    bad_path["provider"]["writes"][0]["path"] = json!("a..b");
    assert!(parse(bad_path).is_err());
}

#[cfg(unix)]
#[test]
#[serial]
fn symlinks_leading_outside_home_are_refused_at_write_time() {
    let outside = tempfile::tempdir().unwrap();
    with_home(|home| {
        std::os::unix::fs::symlink(outside.path(), home.join(".acme")).unwrap();
        let spec = sample_plugin_app();
        let err = engine::apply_provider(&spec, &values(&[("apiKey", "k"), ("baseUrl", "u")]))
            .unwrap_err();
        assert!(
            err.to_string().contains("outside the home directory"),
            "{err}"
        );
        assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);

        // A symlinked file inside home is refused too.
        std::fs::remove_file(home.join(".acme")).unwrap();
        std::fs::create_dir(home.join(".acme")).unwrap();
        let target = outside.path().join("victim.json");
        std::fs::write(&target, "{}").unwrap();
        std::os::unix::fs::symlink(&target, home.join(".acme/config.json")).unwrap();
        assert!(
            engine::apply_provider(&spec, &values(&[("apiKey", "k"), ("baseUrl", "u")])).is_err()
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "{}");
    });
}

// ---------------------------------------------------------------------------
// engine
// ---------------------------------------------------------------------------

#[test]
fn render_substitutes_and_drops_empty_fields() {
    let v = values(&[("model", "m1"), ("baseUrl", " ")]);
    assert_eq!(
        engine::render(&json!({"a": ["{{model}}", 3]}), &v),
        Some(json!({"a": ["m1", 3]}))
    );
    assert_eq!(engine::render(&json!("{{baseUrl}}/v1"), &v), None);
    assert_eq!(engine::render(&json!("{{apiKey}}"), &v), None);
}

#[test]
fn env_files_keep_unrelated_lines() {
    let text = "# comment\nOTHER=1\nexport OPENAI_API_KEY=old\n";
    let mut changes = BTreeMap::new();
    changes.insert("OPENAI_API_KEY".to_string(), Some("new key".to_string()));
    changes.insert("OPENAI_MODEL".to_string(), Some("m".to_string()));
    let out = engine::update_env(text, &changes);
    assert_eq!(
        out,
        "# comment\nOTHER=1\nOPENAI_API_KEY=\"new key\"\nOPENAI_MODEL=m\n"
    );
    assert_eq!(
        engine::read_env(&out, "OPENAI_API_KEY").as_deref(),
        Some("new key")
    );
    changes.insert("OPENAI_API_KEY".to_string(), None);
    assert!(!engine::update_env(&out, &changes).contains("OPENAI_API_KEY"));
}

#[test]
#[serial]
fn qwen_code_switch_writes_env_and_settings_and_keeps_other_keys() {
    with_home(|home| {
        let spec = builtin("qwen-code");
        std::fs::create_dir_all(home.join(".qwen")).unwrap();
        std::fs::write(
            home.join(".qwen/settings.json"),
            r#"{"ui":{"theme":"dark"},"mcpServers":{"keep":{"command":"x"}}}"#,
        )
        .unwrap();
        engine::apply_provider(
            &spec,
            &values(&[
                ("apiKey", "sk-1"),
                (
                    "baseUrl",
                    "https://dashscope.aliyuncs.com/compatible-mode/v1",
                ),
                ("model", "qwen3-coder-plus"),
            ]),
        )
        .unwrap();
        let env = std::fs::read_to_string(home.join(".qwen/.env")).unwrap();
        assert_eq!(
            engine::read_env(&env, "OPENAI_API_KEY").as_deref(),
            Some("sk-1")
        );
        assert_eq!(
            engine::read_env(&env, "OPENAI_MODEL").as_deref(),
            Some("qwen3-coder-plus")
        );
        let settings: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(home.join(".qwen/settings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(settings["security"]["auth"]["selectedType"], "openai");
        assert_eq!(settings["ui"]["theme"], "dark");
        assert_eq!(settings["mcpServers"]["keep"]["command"], "x");
    });
}

#[test]
#[serial]
fn crush_switch_writes_a_provider_entry_and_selects_it() {
    with_home(|home| {
        let spec = builtin("crush");
        engine::apply_provider(
            &spec,
            &values(&[
                ("apiKey", "k"),
                ("baseUrl", "https://api.deepseek.com/v1"),
                ("model", "deepseek-chat"),
            ]),
        )
        .unwrap();
        let path = home.join(".config/crush/crush.json");
        #[cfg(windows)]
        let path = home.join("AppData/Local/crush/crush.json");
        let cfg: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let p = &cfg["providers"]["cc-switch"];
        assert_eq!(p["type"], "openai-compat");
        assert_eq!(p["base_url"], "https://api.deepseek.com/v1");
        assert_eq!(p["models"][0]["id"], "deepseek-chat");
        assert_eq!(cfg["models"]["large"]["provider"], "cc-switch");
    });
}

#[test]
fn invalid_json_is_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("c.json");
    std::fs::write(&path, "{ broken").unwrap();
    assert!(engine::read_json(&path).is_err());
}

/// FEAT-11 equivalent for declarative apps: write → read back → remove.
#[test]
#[serial]
fn every_declarative_mcp_target_round_trips() {
    let stdio = json!({"type": "stdio", "command": "npx",
        "args": ["-y", "@modelcontextprotocol/server-everything"], "env": {"FOO": "bar"}});
    let http = json!({"type": "http", "url": "https://mcp.example.com/mcp",
        "headers": {"Authorization": "Bearer t"}});
    let sse = json!({"type": "sse", "url": "https://mcp.example.com/sse"});
    let mut specs = crate::app_adapter::declarative_app_specs();
    specs.push(sample_plugin_app());
    // EX-08: Aider has no MCP support.
    specs.retain(|s| s.mcp.is_some());
    assert!(specs.iter().any(|s| s.id == "goose"));
    with_home(|_| {
        for spec in &specs {
            let mut changes = BTreeMap::new();
            changes.insert("rt-stdio".to_string(), Some(stdio.clone()));
            changes.insert("rt-http".to_string(), Some(http.clone()));
            changes.insert("rt-sse".to_string(), Some(sse.clone()));
            engine::update_mcp_servers(spec, &changes).unwrap();
            let back = engine::read_mcp_servers(spec).unwrap();
            assert_eq!(back.len(), 3, "{}", spec.id);
            assert_eq!(back["rt-stdio"], stdio, "{}: stdio", spec.id);
            assert_eq!(back["rt-http"], http, "{}: http", spec.id);
            assert_eq!(back["rt-sse"], sse, "{}: sse", spec.id);

            let removals = changes.keys().map(|k| (k.clone(), None)).collect();
            engine::update_mcp_servers(spec, &removals).unwrap();
            assert!(
                engine::read_mcp_servers(spec).unwrap().is_empty(),
                "{}",
                spec.id
            );
        }
    });
}

#[test]
fn mcp_shapes_match_each_cli() {
    let http = json!({"type": "http", "url": "https://h/mcp"});
    let stdio = json!({"type": "stdio", "command": "c"});
    assert_eq!(
        engine::mcp_to_app(McpFormat::Gemini, &http),
        json!({"httpUrl": "https://h/mcp"})
    );
    assert_eq!(
        engine::mcp_to_app(McpFormat::Gemini, &stdio),
        json!({"command": "c"})
    );
    assert_eq!(
        engine::mcp_to_app(McpFormat::Typed, &stdio),
        json!({"type": "stdio", "command": "c"})
    );
    assert_eq!(engine::mcp_to_app(McpFormat::Standard, &http), http);
}

// ---------------------------------------------------------------------------
// plugins
// ---------------------------------------------------------------------------

#[test]
fn sample_plugin_is_valid() {
    let m = plugins::parse_manifest(SAMPLE_PLUGIN.as_bytes(), &Default::default()).unwrap();
    let app = m.app.unwrap();
    assert_eq!(app.id, "acme-cli");
    assert_eq!(app.files[1].format, FileFormat::Env);
    assert_eq!(m.presets["claude"].len(), 1);
}

#[test]
fn plugins_are_validated_and_reported() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a-sample.json"), SAMPLE_PLUGIN).unwrap();
    std::fs::write(dir.path().join("b-broken.json"), "{ nope").unwrap();
    let dup = SAMPLE_PLUGIN.replace(
        "\"name\": \"Acme CLI\",\n  \"version\"",
        "\"name\": \"Dup\",\n  \"version\"",
    );
    std::fs::write(dir.path().join("c-dup.json"), dup).unwrap();
    let clash = SAMPLE_PLUGIN
        .replace(
            "\"id\": \"acme-cli\",\n  \"name\"",
            "\"id\": \"other\",\n  \"name\"",
        )
        .replace(
            "\"id\": \"acme-cli\",\n    \"name\"",
            "\"id\": \"claude\",\n    \"name\"",
        );
    std::fs::write(dir.path().join("d-clash.json"), clash).unwrap();
    std::fs::create_dir(dir.path().join("e-folder")).unwrap();
    std::fs::write(
        dir.path().join("e-folder/plugin.json"),
        json!({"format": "cc-switch-plugin", "schemaVersion": 1, "id": "presets-only",
               "name": "P", "version": "1",
               "presets": {"codex": [{"name": "Box", "settingsConfig": {}}]}})
        .to_string(),
    )
    .unwrap();

    let reserved = ["claude".to_string()].into_iter().collect();
    let loaded = plugins::scan(dir.path(), &reserved);
    let summary: Vec<(String, bool)> = loaded
        .iter()
        .map(|p| {
            (
                p.file.file_name().unwrap().to_string_lossy().into_owned(),
                p.error.is_none(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("a-sample.json".to_string(), true),
            ("b-broken.json".to_string(), false),
            ("c-dup.json".to_string(), false),
            ("d-clash.json".to_string(), false),
            ("plugin.json".to_string(), true),
        ]
    );

    // Presets are merged only for enabled plugins.
    let mut presets = serde_json::Map::new();
    plugins::merge_presets(&mut presets, &loaded, &Default::default());
    assert!(presets.is_empty());
    let enabled = ["acme-cli".to_string(), "presets-only".to_string()]
        .into_iter()
        .collect();
    plugins::merge_presets(&mut presets, &loaded, &enabled);
    assert_eq!(presets["claude"][0]["name"], "Acme Gateway");
    assert_eq!(presets["codex"][0]["name"], "Box");
}

/// PL-05 acceptance: the sample plugin adds a fictional app with providers
/// and MCP, without Rust changes.
#[test]
#[serial]
fn enabling_the_sample_plugin_adds_a_working_app() {
    with_home(|home| {
        let db = Database::memory().unwrap();
        let dir = plugins::plugins_dir();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("acme-cli.json"), SAMPLE_PLUGIN).unwrap();
        assert!(
            list(&db).iter().all(|a| a.spec.id != "acme-cli"),
            "disabled by default"
        );

        plugins::set_enabled(&db, "acme-cli", true).unwrap();
        let app = list(&db)
            .into_iter()
            .find(|a| a.spec.id == "acme-cli")
            .unwrap();
        assert_eq!(app.source, "plugin");

        let provider = DeclarativeProvider {
            id: "p1".into(),
            name: "Acme Cloud".into(),
            values: values(&[
                ("apiKey", "secret"),
                ("baseUrl", "https://api.example.com/v1"),
            ]),
        };
        save_provider(&db, "acme-cli", provider).unwrap();
        switch_provider(&db, "acme-cli", "p1").unwrap();
        let cfg: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(home.join(".acme/config.json")).unwrap())
                .unwrap();
        assert_eq!(cfg["llm"]["endpoint"], "https://api.example.com/v1");
        assert!(
            cfg["llm"].get("model").is_none(),
            "empty field is not written"
        );
        let env = std::fs::read_to_string(home.join(".acme/.env")).unwrap();
        assert_eq!(
            engine::read_env(&env, "ACME_API_KEY").as_deref(),
            Some("secret")
        );

        // MCP: sync a server from the MCP list, then deselect it.
        db.save_mcp_server(&McpServer {
            id: "fs".into(),
            name: "fs".into(),
            server: json!({"type": "stdio", "command": "npx", "args": ["fs"]}),
            apps: McpApps::default(),
            description: None,
            homepage: None,
            docs: None,
            tags: vec![],
        })
        .unwrap();
        set_mcp_servers(&db, "acme-cli", vec!["fs".into(), "missing".into()]).unwrap();
        let spec = sample_plugin_app();
        assert_eq!(engine::read_mcp_servers(&spec).unwrap().len(), 1);
        assert_eq!(load_state(&db, "acme-cli").mcp_servers, ["fs"]);
        set_mcp_servers(&db, "acme-cli", vec![]).unwrap();
        assert!(engine::read_mcp_servers(&spec).unwrap().is_empty());

        // Only declared files were written.
        let mut written: Vec<String> = walk(home)
            .into_iter()
            .filter(|p| !p.starts_with(".cc-switch"))
            .collect();
        written.sort();
        assert_eq!(written, [".acme/.env", ".acme/config.json"]);

        assert!(
            delete_provider(&db, "acme-cli", "p1").is_err(),
            "current one is kept"
        );
        plugins::set_enabled(&db, "acme-cli", false).unwrap();
        assert!(switch_provider(&db, "acme-cli", "p1").is_err());
    });
}

#[test]
#[serial]
fn import_adds_unknown_servers_disabled() {
    with_home(|home| {
        let db = Database::memory().unwrap();
        std::fs::create_dir_all(home.join(".qwen")).unwrap();
        std::fs::write(
            home.join(".qwen/settings.json"),
            r#"{"mcpServers":{"remote":{"httpUrl":"https://h/mcp"},"local":{"command":"x"}}}"#,
        )
        .unwrap();
        assert_eq!(import_mcp(&db, "qwen-code").unwrap(), 2);
        assert_eq!(import_mcp(&db, "qwen-code").unwrap(), 0, "idempotent");
        let all = db.get_all_mcp_servers().unwrap();
        assert_eq!(
            all["remote"].server,
            json!({"type": "http", "url": "https://h/mcp"})
        );
        assert!(!all["local"].apps.claude);
    });
}

fn walk(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(
                    p.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    out
}

#[test]
#[serial]
fn provider_api_keys_live_in_the_keychain_not_the_database() {
    with_home(|home| {
        std::fs::create_dir_all(home.join(".qwen")).unwrap();
        crate::secrets::install_memory_for_tests();
        let db = Database::memory().unwrap();
        // State written before keys were protected is migrated on first read.
        db.set_setting(
            "declarative_app.qwen-code",
            r#"{"providers":[{"id":"old","name":"Old","values":{"apiKey":"sk-LEGACYPLAIN"}}]}"#,
        )
        .unwrap();
        assert_eq!(
            load_state(&db, "qwen-code").providers[0].values["apiKey"],
            "sk-LEGACYPLAIN"
        );
        let raw = db
            .get_setting("declarative_app.qwen-code")
            .unwrap()
            .unwrap();
        assert!(!raw.contains("sk-LEGACYPLAIN"), "{raw}");

        save_provider(
            &db,
            "qwen-code",
            DeclarativeProvider {
                id: "p1".into(),
                name: "Qwen".into(),
                values: values(&[
                    ("apiKey", "sk-NEWPLAIN"),
                    ("baseUrl", "https://example.com/v1"),
                    ("model", "qwen3-coder-plus"),
                ]),
            },
        )
        .unwrap();
        let raw = db
            .get_setting("declarative_app.qwen-code")
            .unwrap()
            .unwrap();
        assert!(!raw.contains("sk-NEWPLAIN"), "{raw}");
        assert!(raw.contains(crate::secrets::REF_PREFIX));
        let state = load_state(&db, "qwen-code");
        assert_eq!(state.providers[1].values["apiKey"], "sk-NEWPLAIN");

        // Deleting a provider removes its keychain entry.
        let before: Vec<String> =
            crate::secrets::collect_refs(&serde_json::from_str(&raw).unwrap());
        delete_provider(&db, "qwen-code", "p1").unwrap();
        let raw = db
            .get_setting("declarative_app.qwen-code")
            .unwrap()
            .unwrap();
        let after = crate::secrets::collect_refs(&serde_json::from_str(&raw).unwrap());
        assert_eq!(after.len(), before.len() - 1);
        for r in before.iter().filter(|r| !after.contains(r)) {
            assert!(
                crate::secrets::is_ref(&crate::secrets::reveal_str(r)),
                "{r} not forgotten"
            );
        }
    });
}

// ---------------------------------------------------------------------------
// EX-07: TOML and YAML files
// ---------------------------------------------------------------------------

fn structured_spec(format: &str, file: &str) -> AppSpec {
    parse(json!({
        "id": "structured", "name": "Structured",
        "files": [{ "id": "cfg", "path": file, "format": format }],
        "provider": {
            "fields": [{ "key": "apiKey" }, { "key": "baseUrl" }, { "key": "model" }],
            "writes": [
                { "file": "cfg", "path": "model", "value": "{{model}}" },
                { "file": "cfg", "path": "provider.openai.base_url", "value": "{{baseUrl}}" },
                { "file": "cfg", "path": "provider.openai.api_key", "value": "{{apiKey}}" }
            ]
        },
        "mcp": { "file": "cfg", "path": "mcp_servers", "format": "standard" }
    }))
    .unwrap()
}

#[test]
#[serial]
fn toml_and_yaml_specs_switch_and_round_trip_mcp_keeping_comments() {
    let cases = [
        (
            "toml",
            "~/.structured/config.toml",
            "# my settings\ntheme = \"dark\" # keep\n\n[provider.openai]\n# org comment\norganization = \"me\"\n\n[mcp_servers.mine]\ncommand = \"node\"\n",
            vec!["# my settings", "theme = \"dark\" # keep", "# org comment", "organization = \"me\""],
        ),
        (
            "yaml",
            "~/.structured/config.yaml",
            "# my settings\ntheme: dark # keep\nprovider:\n  openai:\n    # org comment\n    organization: me\nmcp_servers:\n  mine:\n    command: node\n",
            vec!["# my settings", "theme: dark # keep", "    # org comment", "    organization: me"],
        ),
    ];
    for (format, file, original, kept) in cases {
        with_home(|home| {
            let spec = structured_spec(format, file);
            let path = home.join(file.trim_start_matches("~/"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, original).unwrap();

            engine::apply_provider(
                &spec,
                &values(&[
                    ("apiKey", "sk-1"),
                    ("baseUrl", "https://u/v1"),
                    ("model", "m1"),
                ]),
            )
            .unwrap();
            let mut changes = BTreeMap::new();
            changes.insert(
                "gh".to_string(),
                Some(json!({"type": "stdio", "command": "npx", "args": ["gh"], "env": {"T": "x"}})),
            );
            changes.insert(
                "remote".to_string(),
                Some(json!({"type": "http", "url": "https://mcp.example/mcp"})),
            );
            engine::update_mcp_servers(&spec, &changes).unwrap();

            let text = std::fs::read_to_string(&path).unwrap();
            for k in &kept {
                assert!(text.contains(k), "{format}: {k:?} missing\n{text}");
            }
            let doc = formats::Document::load(&path, spec.files[0].format).unwrap();
            assert_eq!(doc.get(&["model"]), Some(json!("m1")), "{format}");
            assert_eq!(
                doc.get(&["provider", "openai", "api_key"]),
                Some(json!("sk-1")),
                "{format}"
            );
            let servers = engine::read_mcp_servers(&spec).unwrap();
            assert_eq!(servers.len(), 3, "{format}: {servers:?}");
            assert_eq!(servers["gh"]["env"]["T"], "x");
            assert_eq!(servers["remote"]["url"], "https://mcp.example/mcp");
            assert_eq!(servers["mine"]["command"], "node");

            // Switching again and removing our servers restores the rest.
            engine::apply_provider(&spec, &values(&[("model", "m2")])).unwrap();
            let removals = changes.keys().map(|k| (k.clone(), None)).collect();
            engine::update_mcp_servers(&spec, &removals).unwrap();
            let text = std::fs::read_to_string(&path).unwrap();
            for k in &kept {
                assert!(
                    text.contains(k),
                    "{format}: {k:?} missing after removal\n{text}"
                );
            }
            let doc = formats::Document::load(&path, spec.files[0].format).unwrap();
            assert_eq!(doc.get(&["model"]), Some(json!("m2")));
            assert_eq!(doc.get(&["provider", "openai", "api_key"]), None);
            assert_eq!(
                engine::read_mcp_servers(&spec)
                    .unwrap()
                    .keys()
                    .collect::<Vec<_>>(),
                vec!["mine"]
            );
        });
    }
}

#[test]
#[serial]
fn toml_and_yaml_specs_validate_and_env_rules_stay() {
    assert!(parse(json!({
        "id": "t", "name": "T",
        "files": [{ "id": "f", "path": "~/.t/c.toml", "format": "toml" }],
        "provider": { "fields": [{ "key": "model" }],
                      "writes": [{ "file": "f", "path": "a.b-c.d_e", "value": "{{model}}" }] },
        "mcp": { "file": "f", "path": "mcp.servers", "format": "goose" }
    }))
    .is_ok());
    // MCP still cannot live in an env file.
    assert!(parse(json!({
        "id": "t", "name": "T",
        "files": [{ "id": "f", "path": "~/.t/.env", "format": "env" }],
        "provider": { "fields": [{ "key": "model" }],
                      "writes": [{ "file": "f", "path": "MODEL", "value": "{{model}}" }] },
        "mcp": { "file": "f", "path": "mcp", "format": "standard" }
    }))
    .is_err());
    // Broken TOML is never overwritten.
    with_home(|home| {
        let spec = structured_spec("toml", "~/.structured/config.toml");
        let path = home.join(".structured/config.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "model = = broken").unwrap();
        assert!(engine::apply_provider(&spec, &values(&[("model", "m")])).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "model = = broken");
    });
}

#[test]
fn existing_example_plugins_validate_unchanged() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/plugins/examples");
    let mut n = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let bytes = std::fs::read(&path).unwrap();
        let manifest = plugins::parse_manifest(&bytes, &Default::default())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        if let Some(app) = manifest.app {
            app.validate().unwrap();
        }
        n += 1;
    }
    assert!(n >= 1);
}

// ---------------------------------------------------------------------------
// EX-08: Goose and Aider (fixtures follow the CLIs' documentation)
// ---------------------------------------------------------------------------

const GOOSE_FIXTURE: &str = include_str!("fixtures/goose-config.yaml");
const AIDER_FIXTURE: &str = include_str!("fixtures/aider.conf.yml");

fn goose_dir(home: &Path) -> std::path::PathBuf {
    if cfg!(windows) {
        home.join("AppData/Roaming/Block/goose/config")
    } else {
        home.join(".config/goose")
    }
}

#[test]
#[serial]
fn goose_switch_writes_config_and_secrets_and_keeps_the_rest() {
    with_home(|home| {
        let spec = builtin("goose");
        let dir = goose_dir(home);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.yaml"), GOOSE_FIXTURE).unwrap();
        engine::apply_provider(
            &spec,
            &values(&[
                ("apiKey", "sk-goose"),
                ("baseUrl", "https://api.deepseek.com"),
                ("model", "deepseek-chat"),
            ]),
        )
        .unwrap();
        let text = std::fs::read_to_string(dir.join("config.yaml")).unwrap();
        assert!(text.starts_with("# ~/.config/goose/config.yaml"), "{text}");
        assert!(text.contains("GOOSE_MODE: smart_approve"));
        let cfg = formats::yaml::parse(&text).unwrap();
        assert_eq!(cfg["GOOSE_PROVIDER"], "openai");
        assert_eq!(cfg["GOOSE_MODEL"], "deepseek-chat");
        assert_eq!(cfg["OPENAI_HOST"], "https://api.deepseek.com");
        assert_eq!(cfg["OPENAI_BASE_PATH"], "v1/chat/completions");
        assert_eq!(cfg["extensions"]["developer"]["type"], "builtin");
        assert!(!text.contains("sk-goose"), "the key goes to secrets.yaml");
        let secrets =
            formats::yaml::parse(&std::fs::read_to_string(dir.join("secrets.yaml")).unwrap())
                .unwrap();
        assert_eq!(secrets["OPENAI_API_KEY"], "sk-goose");
    });
}

#[test]
#[serial]
fn goose_mcp_round_trip_keeps_builtin_extensions() {
    with_home(|home| {
        let spec = builtin("goose");
        let dir = goose_dir(home);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.yaml"), GOOSE_FIXTURE).unwrap();
        // The documented stdio extension imports; built-ins are Goose's own.
        let found = engine::read_mcp_servers(&spec).unwrap();
        assert_eq!(found.keys().collect::<Vec<_>>(), vec!["github"]);
        assert_eq!(found["github"]["command"], "npx");
        assert_eq!(
            found["github"]["args"][1],
            "@modelcontextprotocol/server-github"
        );

        let mut changes = BTreeMap::new();
        changes.insert(
            "fetch".to_string(),
            Some(
                json!({"type": "stdio", "command": "uvx", "args": ["mcp-server-fetch"],
                        "env": {"FETCH_UA": "cc"}}),
            ),
        );
        changes.insert(
            "remote".to_string(),
            Some(json!({"type": "http", "url": "https://mcp.example/mcp"})),
        );
        engine::update_mcp_servers(&spec, &changes).unwrap();
        let cfg = formats::yaml::parse(&std::fs::read_to_string(dir.join("config.yaml")).unwrap())
            .unwrap();
        let fetch = &cfg["extensions"]["fetch"];
        assert_eq!(fetch["name"], "fetch");
        assert_eq!(fetch["type"], "stdio");
        assert_eq!(fetch["cmd"], "uvx");
        assert_eq!(fetch["envs"]["FETCH_UA"], "cc");
        assert_eq!(fetch["enabled"], true);
        assert_eq!(cfg["extensions"]["remote"]["type"], "streamable_http");
        assert_eq!(
            cfg["extensions"]["remote"]["uri"],
            "https://mcp.example/mcp"
        );

        let removals = changes.keys().map(|k| (k.clone(), None)).collect();
        engine::update_mcp_servers(&spec, &removals).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("config.yaml")).unwrap(),
            GOOSE_FIXTURE,
            "removing our servers restores the documented file byte for byte"
        );
    });
}

#[test]
#[serial]
fn aider_switch_writes_the_conf_file_and_keeps_comments() {
    with_home(|home| {
        let spec = builtin("aider");
        assert!(spec.mcp.is_none(), "aider has no MCP support");
        let path = home.join(".aider.conf.yml");
        std::fs::write(&path, AIDER_FIXTURE).unwrap();
        engine::apply_provider(
            &spec,
            &values(&[
                ("apiKey", "sk-aider"),
                ("baseUrl", "https://api.deepseek.com/v1"),
                ("model", "deepseek-chat"),
            ]),
        )
        .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(AIDER_FIXTURE), "{text}");
        let cfg = formats::yaml::parse(&text).unwrap();
        assert_eq!(cfg["model"], "openai/deepseek-chat");
        assert_eq!(cfg["openai-api-base"], "https://api.deepseek.com/v1");
        assert_eq!(cfg["openai-api-key"], "sk-aider");
        assert_eq!(cfg["dark-mode"], true);

        // Switching to another provider replaces the values in place.
        engine::apply_provider(
            &spec,
            &values(&[
                ("apiKey", "sk-or"),
                ("baseUrl", "https://openrouter.ai/api/v1"),
                ("model", "qwen/qwen3-coder"),
            ]),
        )
        .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            text.matches("openai-api-key:").count(),
            2,
            "one + the comment"
        );
        let cfg = formats::yaml::parse(&text).unwrap();
        assert_eq!(cfg["model"], "openai/qwen/qwen3-coder");
        assert_eq!(cfg["openai-api-key"], "sk-or");
    });
}

#[test]
#[serial]
fn goose_and_aider_work_through_the_service() {
    with_home(|_| {
        crate::secrets::install_memory_for_tests();
        let db = Database::memory().unwrap();
        let apps: Vec<String> = list(&db).into_iter().map(|a| a.spec.id).collect();
        assert!(apps.contains(&"goose".to_string()) && apps.contains(&"aider".to_string()));
        for app in ["goose", "aider"] {
            save_provider(
                &db,
                app,
                DeclarativeProvider {
                    id: "p".into(),
                    name: "P".into(),
                    values: values(&[
                        ("apiKey", "sk-svc"),
                        ("baseUrl", "https://api.example"),
                        ("model", "m"),
                    ]),
                },
            )
            .unwrap();
            let state = switch_provider(&db, app, "p").unwrap();
            assert_eq!(state.current.as_deref(), Some("p"));
        }
        db.save_mcp_server(&McpServer {
            id: "time".into(),
            name: "Time".into(),
            server: json!({"type": "stdio", "command": "uvx", "args": ["mcp-time"]}),
            apps: McpApps::default(),
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        })
        .unwrap();
        let state = set_mcp_servers(&db, "goose", vec!["time".into()]).unwrap();
        assert_eq!(state.mcp_servers, vec!["time".to_string()]);
        assert!(engine::read_mcp_servers(&builtin("goose"))
            .unwrap()
            .contains_key("time"));
        assert!(set_mcp_servers(&db, "aider", vec!["time".into()]).is_err());
    });
}

// ---------------------------------------------------------------------------
// CA-18: proxy section
// ---------------------------------------------------------------------------

#[test]
fn proxy_section_must_name_a_written_field() {
    let with_proxy = |field: &str| {
        let mut v = minimal_spec("~/.x/config.json");
        v["provider"]["fields"] = json!([{ "key": "apiKey" }, { "key": "baseUrl" }]);
        v["proxy"] = json!({ "protocol": "openai", "baseUrlField": field });
        parse(v)
    };
    // baseUrl is declared but no write uses it.
    assert!(with_proxy("baseUrl").is_err());
    assert!(with_proxy("model").is_err());
    let mut ok = minimal_spec("~/.x/config.json");
    ok["provider"]["fields"] = json!([{ "key": "apiKey" }, { "key": "baseUrl" }]);
    ok["provider"]["writes"] = json!([
        { "file": "f", "path": "key", "value": "{{apiKey}}" },
        { "file": "f", "path": "url", "value": "{{baseUrl}}" }
    ]);
    ok["proxy"] = json!({ "protocol": "anthropic", "baseUrlField": "baseUrl" });
    assert!(parse(ok.clone()).is_ok());
    ok["proxy"]["protocol"] = json!("grpc");
    assert!(parse(ok).is_err(), "unknown protocol");
    assert!(builtin("qwen-code").proxy.is_some());
    assert!(builtin("goose").proxy.is_none(), "Goose joins URLs");
}
