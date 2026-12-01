//! CCS-716: the switch preview equals what the switch writes.
//!
//! Property test over randomly generated providers, common-config snippets,
//! user-owned live keys and MCP servers: for every case, the bytes the
//! preview reports for each file are the bytes on disk after the real
//! switch, and no other file the switch may touch changes.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{json, Value};

use cc_switch_lib::{
    get_claude_mcp_path, get_claude_settings_path, get_codex_auth_path, get_codex_config_path,
    AppType, McpApps, McpServer, Provider, ProviderMeta, ProviderService,
};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

/// Small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[(self.next() % items.len() as u64) as usize]
    }
    fn word(&mut self) -> String {
        format!("w{}", self.next() % 10_000)
    }
}

fn claude_provider(rng: &mut Rng, id: &str) -> Provider {
    let mut env = serde_json::Map::new();
    env.insert(
        "ANTHROPIC_BASE_URL".into(),
        json!(format!("https://{}.example.com", rng.word())),
    );
    env.insert(
        rng.pick(&["ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY"])
            .into(),
        json!(format!("sk-{}", rng.word())),
    );
    if rng.chance(50) {
        env.insert("ANTHROPIC_MODEL".into(), json!(rng.word()));
    }
    let mut settings = json!({ "env": Value::Object(env) });
    if rng.chance(40) {
        settings["includeCoAuthoredBy"] = json!(rng.chance(50));
    }
    let mut provider = Provider::with_id(id.into(), id.to_uppercase(), settings, None);
    if rng.chance(50) {
        provider.meta = Some(ProviderMeta {
            common_config_enabled: Some(true),
            ..Default::default()
        });
    }
    provider
}

fn codex_provider(rng: &mut Rng, id: &str) -> Provider {
    let name = rng.word();
    let config = format!(
        "model_provider = \"{name}\"\nmodel = \"{}\"\n\n[model_providers.{name}]\nname = \"{name}\"\nbase_url = \"https://{}.example.com/v1\"\nwire_api = \"responses\"\n",
        rng.word(),
        rng.word()
    );
    let mut provider = Provider::with_id(
        id.into(),
        id.to_uppercase(),
        json!({ "auth": { "OPENAI_API_KEY": format!("sk-{}", rng.word()) }, "config": config }),
        None,
    );
    provider.category = Some("custom".into());
    if rng.chance(50) {
        provider.meta = Some(ProviderMeta {
            common_config_enabled: Some(true),
            ..Default::default()
        });
    }
    provider
}

fn files_of(app: &AppType) -> Vec<PathBuf> {
    match app {
        AppType::Codex => vec![get_codex_auth_path(), get_codex_config_path()],
        _ => vec![get_claude_settings_path(), get_claude_mcp_path()],
    }
}

fn snapshot(paths: &[PathBuf]) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    paths
        .iter()
        .map(|p| (p.clone(), std::fs::read(p).ok()))
        .collect()
}

fn run_case(seed: u64, app: AppType) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    reset_test_fs();
    let state = create_test_state().expect("state");

    let (a, b) = match app {
        AppType::Codex => (codex_provider(&mut rng, "a"), codex_provider(&mut rng, "b")),
        _ => (
            claude_provider(&mut rng, "a"),
            claude_provider(&mut rng, "b"),
        ),
    };
    state.db.save_provider(app.as_str(), &a).expect("save a");
    state.db.save_provider(app.as_str(), &b).expect("save b");

    if rng.chance(60) {
        let snippet = match app {
            AppType::Codex => format!(
                "approval_policy = \"{}\"\n",
                rng.pick(&["never", "on-request"])
            ),
            _ => format!(
                "{{\"permissions\": {{\"allow\": [\"{}\"]}}, \"includeCoAuthoredBy\": {}}}",
                rng.word(),
                rng.chance(50)
            ),
        };
        state
            .db
            .set_config_snippet(app.as_str(), Some(snippet))
            .expect("snippet");
    }
    if rng.chance(60) {
        let mut apps = McpApps::default();
        match app {
            AppType::Codex => apps.codex = true,
            _ => apps.claude = true,
        }
        let server = McpServer {
            id: format!("mcp-{}", rng.word()),
            name: "fake".into(),
            server: json!({ "type": "stdio", "command": "fake-mcp", "args": [rng.word()] }),
            apps,
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        };
        state.db.save_mcp_server(&server).expect("mcp");
    }

    ProviderService::switch(&state, app.clone(), "a").expect("switch to a");

    // The user (or the CLI) edits the live file between switches.
    if rng.chance(70) {
        match app {
            AppType::Codex => {
                let path = get_codex_config_path();
                let mut text = std::fs::read_to_string(&path).unwrap_or_default();
                text.push_str(&format!(
                    "\n[projects.\"/tmp/{}\"]\ntrust_level = \"trusted\"\n",
                    rng.word()
                ));
                std::fs::write(&path, text).expect("edit codex config");
            }
            _ => {
                let path = get_claude_settings_path();
                let mut live: Value =
                    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
                live["hooks"] = json!({ "Stop": [{ "command": rng.word() }] });
                if rng.chance(50) {
                    live["env"]["ANTHROPIC_MODEL"] = json!(rng.word());
                }
                std::fs::write(&path, serde_json::to_string_pretty(&live).unwrap())
                    .expect("edit claude settings");
            }
        }
    }

    let watched = files_of(&app);
    let before = snapshot(&watched);
    let preview =
        futures::executor::block_on(ProviderService::preview_switch(&state, app.clone(), "b"))
            .expect("preview");
    assert_eq!(
        snapshot(&watched),
        before,
        "seed {seed}: preview wrote to disk"
    );

    ProviderService::switch(&state, app.clone(), "b").expect("switch to b");

    let mut previewed = BTreeMap::new();
    for file in &preview.files {
        let path = PathBuf::from(&file.path);
        let on_disk = std::fs::read(&path).ok();
        assert_eq!(
            on_disk, file.after_bytes,
            "seed {seed}: preview of {} differs from the switch",
            file.path
        );
        previewed.insert(path, ());
    }
    for path in &watched {
        if !previewed.contains_key(path) {
            assert_eq!(
                std::fs::read(path).ok(),
                before[path],
                "seed {seed}: {} changed but was not previewed",
                path.display()
            );
        }
    }
}

#[test]
fn preview_equals_written_bytes_claude() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    ensure_test_home();
    for seed in 1..=40 {
        run_case(seed, AppType::Claude);
    }
}

#[test]
fn preview_equals_written_bytes_codex() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    ensure_test_home();
    for seed in 1..=40 {
        run_case(seed, AppType::Codex);
    }
}

#[test]
fn preview_lists_preserved_user_keys() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    ensure_test_home();
    reset_test_fs();
    let state = create_test_state().expect("state");
    let mut rng = Rng(7);
    let a = claude_provider(&mut rng, "a");
    let b = claude_provider(&mut rng, "b");
    state.db.save_provider("claude", &a).unwrap();
    state.db.save_provider("claude", &b).unwrap();
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    let path = get_claude_settings_path();
    let mut live: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    live["enabledPlugins"] = json!({ "x@y": true });
    std::fs::write(&path, serde_json::to_string_pretty(&live).unwrap()).unwrap();

    let preview = futures::executor::block_on(ProviderService::preview_switch(
        &state,
        AppType::Claude,
        "b",
    ))
    .unwrap();
    assert!(
        preview
            .preserved_user_keys
            .contains(&"enabledPlugins".to_string()),
        "{:?}",
        preview.preserved_user_keys
    );
    let settings = preview
        .files
        .iter()
        .find(|f| std::path::Path::new(&f.path) == path)
        .expect("settings.json previewed");
    assert!(settings.changed && settings.diff.contains("ANTHROPIC_BASE_URL"));
}

/// CCS-907: the preview the webview gets holds no planted key unless the
/// user reveals secrets.
#[test]
fn preview_masks_planted_keys_unless_revealed() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    ensure_test_home();
    reset_test_fs();
    let state = create_test_state().expect("state");
    let provider = |id: &str, key: &str| {
        Provider::with_id(
            id.into(),
            id.into(),
            json!({ "env": {
                "ANTHROPIC_BASE_URL": format!("https://{id}.example.com"),
                "ANTHROPIC_AUTH_TOKEN": key,
            }}),
            None,
        )
    };
    let old_key = "planted-old-key-abcdef123456";
    let new_key = "planted-new-key-uvwxyz987654";
    state
        .db
        .save_provider("claude", &provider("a", old_key))
        .unwrap();
    state
        .db
        .save_provider("claude", &provider("b", new_key))
        .unwrap();
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();

    let masked = futures::executor::block_on(ProviderService::preview_switch_for_display(
        &state,
        AppType::Claude,
        "b",
        false,
    ))
    .unwrap();
    let text = serde_json::to_string(&masked).unwrap();
    assert!(!text.contains(old_key) && !text.contains(new_key), "{text}");
    let file = &masked.files[0];
    assert!(
        file.diff.contains("pla…3456") || file.diff.contains("pla…7654"),
        "{}",
        file.diff
    );
    assert!(file.diff.contains("https://b.example.com"));

    let revealed = futures::executor::block_on(ProviderService::preview_switch_for_display(
        &state,
        AppType::Claude,
        "b",
        true,
    ))
    .unwrap();
    let text = serde_json::to_string(&revealed).unwrap();
    assert!(text.contains(new_key));
}
