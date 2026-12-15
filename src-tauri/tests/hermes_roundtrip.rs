mod support;

use cc_switch_lib::{hermes_config, update_settings, AppSettings};
use serde_json::json;

/// 读取并回写 Hermes provider 时，Hermes v12+ 新增或未来才会出现的字段
/// （例如 `rate_limit_delay`、`key_env`）必须透传，不能因为 UI 不感知就静默丢弃。
/// 否则用户在 Hermes Web UI 配置的高级字段会在 CC Switch 编辑后消失。
fn with_temp_hermes_dir<F: FnOnce(&std::path::Path)>(f: F) {
    let guard = support::lock_test_mutex();
    let home = support::ensure_test_home();
    support::reset_test_fs();

    let hermes_dir = home.join(".hermes-roundtrip");
    let _ = std::fs::remove_dir_all(&hermes_dir);
    std::fs::create_dir_all(&hermes_dir).expect("create temp hermes dir");

    update_settings(AppSettings {
        hermes_config_dir: Some(hermes_dir.to_string_lossy().into_owned()),
        ..AppSettings::default()
    })
    .expect("set hermes_config_dir override");

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&hermes_dir)));

    // Always restore settings and drop fixture dir, even on test failure.
    let _ = update_settings(AppSettings::default());
    let _ = std::fs::remove_dir_all(&hermes_dir);
    drop(guard);

    if let Err(err) = result {
        std::panic::resume_unwind(err);
    }
}

#[test]
fn set_provider_preserves_unknown_and_future_fields() {
    with_temp_hermes_dir(|dir| {
        let yaml = r#"custom_providers:
  - name: myhost
    base_url: https://api.example.com/v1
    api_key: sk-old
    api_mode: chat_completions
    rate_limit_delay: 0.5
    key_env: MY_API_KEY
    foo_bar: keep-me-around
    models:
      gpt-4:
        context_length: 8192
"#;
        let config_path = dir.join("config.yaml");
        std::fs::write(&config_path, yaml).expect("seed config.yaml");

        // Simulate the UI sending back only the fields it knows about.
        let patch = serde_json::json!({
            "name": "myhost",
            "base_url": "https://api.example.com/v1",
            "api_key": "sk-new",
            "api_mode": "chat_completions",
            "models": [
                { "id": "gpt-4", "context_length": 8192 }
            ]
        });

        hermes_config::set_provider("myhost", patch).expect("set_provider");

        let written = std::fs::read_to_string(&config_path).expect("read written config");

        assert!(
            written.contains("rate_limit_delay"),
            "rate_limit_delay stripped:\n{written}"
        );
        assert!(
            written.contains("key_env"),
            "key_env key stripped:\n{written}"
        );
        assert!(
            written.contains("MY_API_KEY"),
            "key_env value stripped:\n{written}"
        );
        assert!(
            written.contains("foo_bar"),
            "unknown forward-compat field stripped:\n{written}"
        );
        assert!(
            written.contains("sk-new"),
            "api_key was not updated to sk-new:\n{written}"
        );
        assert!(
            !written.contains("sk-old"),
            "old api_key still present:\n{written}"
        );
    });
}

#[test]
fn get_providers_surfaces_rate_limit_delay_and_key_env() {
    with_temp_hermes_dir(|dir| {
        let yaml = r#"custom_providers:
  - name: myhost
    base_url: https://api.example.com/v1
    api_key: sk-xxx
    api_mode: chat_completions
    rate_limit_delay: 2.5
    key_env: FOO_KEY
    models:
      m1: {}
"#;
        std::fs::write(dir.join("config.yaml"), yaml).expect("seed config.yaml");

        let providers = hermes_config::get_providers().expect("get_providers");
        let entry = providers.get("myhost").expect("myhost missing");

        assert_eq!(
            entry.get("rate_limit_delay").and_then(|v| v.as_f64()),
            Some(2.5),
            "rate_limit_delay not surfaced to DAO payload"
        );
        assert_eq!(
            entry.get("key_env").and_then(|v| v.as_str()),
            Some("FOO_KEY"),
            "key_env not surfaced to DAO payload"
        );
    });
}

/// Golden fixture for the YAML that CC Switch writes into a Hermes config.yaml.
///
/// The expected files were produced with serde_yaml 0.9.34, before the move to
/// serde_norway (CCS-296). A YAML crate change must keep them byte-for-byte:
/// quoting and block style decide how other YAML readers (Hermes is Python)
/// type values such as `null`, `1e3` or `~`. The second half pins what CC
/// Switch reads back from the file it wrote.
#[test]
fn hermes_yaml_matches_golden_fixtures() {
    with_temp_hermes_dir(|dir| {
        let config_path = dir.join("config.yaml");
        std::fs::write(
            &config_path,
            include_str!("fixtures/hermes/config.input.yaml"),
        )
        .expect("seed config.yaml");

        // Strings that look like booleans, nulls, numbers or dates, plus keys
        // and values that need quoting, escaping or block style.
        let tricky = json!({
            "name": "tricky",
            "base_url": "http://127.0.0.1:8080/v1?x=1#frag",
            "api_key": "yes",
            "api_mode": "null",
            "models": [
                { "id": "1e3", "context_length": 8192 },
                { "id": "true" },
                { "id": "中文-模型", "max_tokens": 4096 },
                { "id": "model: with colon" },
                { "id": "#hash" }
            ],
            "rate_limit_delay": 0.5,
            "extra_headers": { "X-Title": "CC Switch", "X-Empty": "", "X-Space": " padded " },
            "notes": "line one\nline two\n",
            "flags": [
                "on", "off", "~", "-dash", "'single'", "\"double\"", "@at", "`tick`",
                "*star", "&amp", "!bang", "%pct", "|pipe", ">gt", "[x]", "{y}",
                "0o17", "0x1F", ".inf", "2026-12-15", "+1", "1_000", "tab\there", "😀"
            ],
            "enabled": true,
            "weight": -3,
            "big": 18_446_744_073_709_551_615_u64
        });
        hermes_config::set_provider("tricky", tricky).expect("add tricky provider");
        hermes_config::set_provider(
            "openrouter",
            json!({
                "base_url": "https://openrouter.ai/api/v1",
                "api_key": "sk-or-v1-1111",
                "models": [{ "id": "anthropic/claude-opus-4-8", "context_length": 200000 }]
            }),
        )
        .expect("update openrouter");
        hermes_config::remove_provider("legacy").expect("remove legacy provider");
        hermes_config::apply_switch_defaults("tricky", &json!({ "models": [{ "id": "1e3" }] }))
            .expect("switch to tricky");

        let written = std::fs::read_to_string(&config_path).expect("read written config");
        assert_eq!(
            written,
            include_str!("fixtures/hermes/config.expected.yaml"),
            "config.yaml no longer matches the golden fixture"
        );

        let providers = hermes_config::get_providers().expect("get_providers");
        let model = hermes_config::get_model_config().expect("get_model_config");
        let read_back = serde_json::to_string_pretty(&json!({
            "providers": providers,
            "model": model,
        }))
        .expect("serialize read-back");
        assert_eq!(
            format!("{read_back}\n"),
            include_str!("fixtures/hermes/read_back.expected.json"),
            "values read back from config.yaml changed"
        );
    });
}
