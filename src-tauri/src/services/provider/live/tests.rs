
use super::*;
use serde_json::json;

#[test]
fn additive_registry_matches_is_additive_mode() {
    for app in AppType::all() {
        assert_eq!(
            crate::services::app_registry::get(&app)
                .additive()
                .is_some(),
            app.is_additive_mode(),
            "{app:?}"
        );
    }
}

#[test]
fn kimi_for_coding_effective_settings_backfill_256k_context() {
    let db = Database::memory().expect("create memory db");
    let provider = Provider::with_id(
        "kimi-for-coding".to_string(),
        "Kimi For Coding".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.kimi.com/coding/",
                "ANTHROPIC_MODEL": "kimi-for-coding",
                "CLAUDE_CODE_AUTO_COMPACT_WINDOW": "262144"
            }
        }),
        None,
    );

    let effective = build_effective_settings_with_common_config(&db, &AppType::Claude, &provider)
        .expect("build effective settings");
    assert_eq!(
        effective["env"]["CLAUDE_CODE_MAX_CONTEXT_TOKENS"],
        json!("262144")
    );
    assert_eq!(
        effective["env"]["CLAUDE_CODE_AUTO_COMPACT_WINDOW"],
        json!("262144")
    );
}

#[test]
fn kimi_for_coding_context_defaults_preserve_user_overrides() {
    let db = Database::memory().expect("create memory db");
    let provider = Provider::with_id(
        "kimi-for-coding".to_string(),
        "Kimi For Coding".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.kimi.com/coding",
                "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "300000",
                "CLAUDE_CODE_AUTO_COMPACT_WINDOW": "250000"
            }
        }),
        None,
    );

    let effective = build_effective_settings_with_common_config(&db, &AppType::Claude, &provider)
        .expect("build effective settings");
    assert_eq!(
        effective["env"]["CLAUDE_CODE_MAX_CONTEXT_TOKENS"],
        json!("300000")
    );
    assert_eq!(
        effective["env"]["CLAUDE_CODE_AUTO_COMPACT_WINDOW"],
        json!("250000")
    );
}

#[test]
fn kimi_for_coding_backfill_strips_only_injected_context_default() {
    let db = Database::memory().expect("create memory db");
    let provider = Provider::with_id(
        "kimi-for-coding".to_string(),
        "Kimi For Coding".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.kimi.com/coding/",
                "CLAUDE_CODE_AUTO_COMPACT_WINDOW": "262144"
            }
        }),
        None,
    );

    let live = build_effective_settings_with_common_config(&db, &AppType::Claude, &provider)
        .expect("build effective settings");
    let backfilled = strip_common_config_from_live_settings(&db, &AppType::Claude, &provider, live);
    assert!(backfilled["env"]
        .get("CLAUDE_CODE_MAX_CONTEXT_TOKENS")
        .is_none());
    assert_eq!(
        backfilled["env"]["CLAUDE_CODE_AUTO_COMPACT_WINDOW"],
        json!("262144")
    );
}

#[test]
fn codex_oauth_effective_settings_backfill_gpt_context_defaults() {
    let db = Database::memory().expect("create memory db");
    let mut provider = Provider::with_id(
        "codex-oauth".to_string(),
        "Codex".to_string(),
        json!({
            "env": {
                "ANTHROPIC_MODEL": "gpt-5.6"
            }
        }),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        provider_type: Some("codex_oauth".to_string()),
        ..Default::default()
    });

    let effective = build_effective_settings_with_common_config(&db, &AppType::Claude, &provider)
        .expect("build effective settings");
    assert_eq!(
        effective["env"]["CLAUDE_CODE_MAX_CONTEXT_TOKENS"],
        json!("372000")
    );
    assert_eq!(
        effective["env"]["CLAUDE_CODE_AUTO_COMPACT_WINDOW"],
        json!("372000")
    );
}

#[test]
fn codex_oauth_context_defaults_preserve_user_overrides() {
    let db = Database::memory().expect("create memory db");
    let mut provider = Provider::with_id(
        "codex-oauth".to_string(),
        "Codex".to_string(),
        json!({
            "env": {
                "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "500000",
                "CLAUDE_CODE_AUTO_COMPACT_WINDOW": "350000"
            }
        }),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        provider_type: Some("codex_oauth".to_string()),
        ..Default::default()
    });

    let effective = build_effective_settings_with_common_config(&db, &AppType::Claude, &provider)
        .expect("build effective settings");
    assert_eq!(
        effective["env"]["CLAUDE_CODE_MAX_CONTEXT_TOKENS"],
        json!("500000")
    );
    assert_eq!(
        effective["env"]["CLAUDE_CODE_AUTO_COMPACT_WINDOW"],
        json!("350000")
    );
}

#[test]
fn codex_oauth_context_defaults_ignore_legacy_common_config_values() {
    let db = Database::memory().expect("create memory db");
    db.set_config_snippet(
        AppType::Claude.as_str(),
        Some(
            json!({
                "env": {
                    "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "262144",
                    "CLAUDE_CODE_AUTO_COMPACT_WINDOW": "262144"
                }
            })
            .to_string(),
        ),
    )
    .expect("save legacy common config");
    let mut provider = Provider::with_id(
        "codex-oauth".to_string(),
        "Codex".to_string(),
        json!({ "env": { "ANTHROPIC_MODEL": "gpt-5.6" } }),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        provider_type: Some("codex_oauth".to_string()),
        common_config_enabled: Some(true),
        ..Default::default()
    });

    let effective = build_effective_settings_with_common_config(&db, &AppType::Claude, &provider)
        .expect("build effective settings");
    assert_eq!(
        effective["env"]["CLAUDE_CODE_MAX_CONTEXT_TOKENS"],
        json!("372000")
    );
    assert_eq!(
        effective["env"]["CLAUDE_CODE_AUTO_COMPACT_WINDOW"],
        json!("372000")
    );
}

#[test]
fn codex_oauth_context_defaults_skip_non_gpt56_models() {
    let db = Database::memory().expect("create memory db");
    db.set_config_snippet(
        AppType::Claude.as_str(),
        Some(
            json!({
                "env": {
                    "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "262144",
                    "CLAUDE_CODE_AUTO_COMPACT_WINDOW": "262144"
                }
            })
            .to_string(),
        ),
    )
    .expect("save legacy common config");
    let mut provider = Provider::with_id(
        "codex-oauth".to_string(),
        "Codex".to_string(),
        json!({
            "env": {
                "ANTHROPIC_MODEL": "gpt-5.5",
                "CLAUDE_CODE_AUTO_COMPACT_WINDOW": "300000"
            }
        }),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        provider_type: Some("codex_oauth".to_string()),
        common_config_enabled: Some(true),
        ..Default::default()
    });

    let effective = build_effective_settings_with_common_config(&db, &AppType::Claude, &provider)
        .expect("build effective settings");
    // 旧模型不注入 372K 默认值，遗留共享片段带进来的值也要剥掉
    assert!(effective["env"]
        .get("CLAUDE_CODE_MAX_CONTEXT_TOKENS")
        .is_none());
    // 用户显式写在供应商配置里的值仍然生效
    assert_eq!(
        effective["env"]["CLAUDE_CODE_AUTO_COMPACT_WINDOW"],
        json!("300000")
    );
}

/// 往返不动点：注入产物只活在 live，切走回灌后存储配置必须与注入前一致，
/// 否则程序默认值固化成"用户显式值"，之后调默认值永远压不动。
#[test]
fn codex_oauth_backfill_strips_injected_context_defaults() {
    let db = Database::memory().expect("create memory db");
    let mut provider = Provider::with_id(
        "codex-oauth".to_string(),
        "Codex".to_string(),
        json!({ "env": { "ANTHROPIC_MODEL": "gpt-5.6" } }),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        provider_type: Some("codex_oauth".to_string()),
        ..Default::default()
    });

    // 模拟写 live：注入了两个上下文默认值
    let live = build_effective_settings_with_common_config(&db, &AppType::Claude, &provider)
        .expect("build effective settings");
    assert_eq!(
        live["env"]["CLAUDE_CODE_MAX_CONTEXT_TOKENS"],
        json!("372000")
    );

    // 模拟切走回灌：注入产物被剥掉，其余字段原样保留
    let backfilled = strip_common_config_from_live_settings(&db, &AppType::Claude, &provider, live);
    assert!(backfilled["env"]
        .get("CLAUDE_CODE_MAX_CONTEXT_TOKENS")
        .is_none());
    assert!(backfilled["env"]
        .get("CLAUDE_CODE_AUTO_COMPACT_WINDOW")
        .is_none());
    assert_eq!(backfilled["env"]["ANTHROPIC_MODEL"], json!("gpt-5.6"));
}

#[test]
fn codex_oauth_backfill_keeps_user_context_values() {
    let db = Database::memory().expect("create memory db");
    let mut provider = Provider::with_id(
        "codex-oauth".to_string(),
        "Codex".to_string(),
        json!({
            "env": {
                "ANTHROPIC_MODEL": "gpt-5.6",
                "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "500000"
            }
        }),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        provider_type: Some("codex_oauth".to_string()),
        ..Default::default()
    });

    // live 里：MAX 是用户显式值；ACW 被用户手改成了非默认数字
    let live = json!({
        "env": {
            "ANTHROPIC_MODEL": "gpt-5.6",
            "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "500000",
            "CLAUDE_CODE_AUTO_COMPACT_WINDOW": "300000"
        }
    });
    let backfilled = strip_common_config_from_live_settings(&db, &AppType::Claude, &provider, live);
    assert_eq!(
        backfilled["env"]["CLAUDE_CODE_MAX_CONTEXT_TOKENS"],
        json!("500000")
    );
    assert_eq!(
        backfilled["env"]["CLAUDE_CODE_AUTO_COMPACT_WINDOW"],
        json!("300000")
    );
}

/// C5 回归锁：前端表单的合并/剥离必须走 toml_edit 文档模型。
/// smol-toml 的 parse→merge→stringify 整文档重序列化会丢注释、
/// 按字母序重排键、并为 dotted 表生成多余的空父表头。
#[test]
fn update_toml_common_config_snippet_preserves_comments_and_key_order() {
    // 刻意非字母序的键序 + 注释，模拟用户手写格式
    let config = r#"# my precious comment
model = "gpt-5.5"
model_provider = "aprov"
disable_response_storage = true

[model_providers.aprov]
# provider comment
name = "A Prov"
base_url = "https://a.example/v1"
"#;
    let snippet = "[tui]\nnotifications = true\n";

    let merged = update_toml_common_config_snippet(config, snippet, true).unwrap();
    assert!(merged.contains("# my precious comment"));
    assert!(merged.contains("# provider comment"));
    let model_pos = merged.find("model = ").unwrap();
    let provider_pos = merged.find("model_provider = ").unwrap();
    let disable_pos = merged.find("disable_response_storage").unwrap();
    assert!(
        model_pos < provider_pos && provider_pos < disable_pos,
        "merge must not reorder user keys, got: {merged}"
    );
    assert!(merged.contains("[tui]"));
    assert!(merged.contains("notifications = true"));
    assert!(
        !merged.contains("[model_providers]\n"),
        "merge must not synthesize an empty parent table header, got: {merged}"
    );

    let removed = update_toml_common_config_snippet(&merged, snippet, false).unwrap();
    assert!(!removed.contains("[tui]"), "snippet keys must be stripped");
    assert!(removed.contains("# my precious comment"));
    assert!(removed.contains("disable_response_storage = true"));
}

/// 合并时标量=片段覆盖供应商值（与 Claude 侧 deepMerge 一致）；
/// 剥离按值匹配：用户改过的值不删（与 strip 路径的
/// toml_value_is_subset 语义一致）。
#[test]
fn update_toml_common_config_snippet_scalar_override_and_value_matched_removal() {
    let snippet = "[tui]\nnotifications = true\n";

    let merged =
        update_toml_common_config_snippet("[tui]\nnotifications = false\n", snippet, true).unwrap();
    assert!(
        merged.contains("notifications = true"),
        "snippet scalar should override provider value, got: {merged}"
    );

    let removed =
        update_toml_common_config_snippet("[tui]\nnotifications = false\n", snippet, false)
            .unwrap();
    assert!(
        removed.contains("notifications = false"),
        "user-modified value must survive removal, got: {removed}"
    );
}

#[test]
fn claude_common_config_apply_and_remove_roundtrip_for_non_overlapping_fields() {
    let settings = json!({
        "env": {
            "ANTHROPIC_API_KEY": "sk-test"
        }
    });
    let snippet = r#"{
  "includeCoAuthoredBy": false,
  "env": {
    "CLAUDE_CODE_USE_BEDROCK": "1"
  }
}"#;

    let applied = apply_common_config_to_settings(&AppType::Claude, &settings, snippet).unwrap();
    assert_eq!(applied["includeCoAuthoredBy"], json!(false));
    assert_eq!(applied["env"]["CLAUDE_CODE_USE_BEDROCK"], json!("1"));

    let stripped = remove_common_config_from_settings(&AppType::Claude, &applied, snippet).unwrap();
    assert_eq!(stripped, settings);
}

#[test]
fn codex_common_config_apply_and_remove_roundtrip_for_non_overlapping_fields() {
    let settings = json!({
        "auth": {
            "OPENAI_API_KEY": "sk-test"
        },
        "config": "model_provider = \"openai\"\n[general]\nmodel = \"gpt-5\"\n"
    });
    let snippet = "[shared]\nreasoning = \"medium\"\n";

    let applied = apply_common_config_to_settings(&AppType::Codex, &settings, snippet).unwrap();
    let applied_config = applied["config"].as_str().unwrap_or_default();
    assert!(applied_config.contains("[shared]"));
    assert!(applied_config.contains("reasoning = \"medium\""));

    let stripped = remove_common_config_from_settings(&AppType::Codex, &applied, snippet).unwrap();
    assert_eq!(stripped, settings);
}

#[test]
fn explicit_common_config_flag_overrides_legacy_subset_detection() {
    let mut provider = Provider::with_id(
        "claude-test".to_string(),
        "Claude Test".to_string(),
        json!({
            "includeCoAuthoredBy": false
        }),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        common_config_enabled: Some(false),
        ..Default::default()
    });

    assert!(
        !provider_uses_common_config(
            &AppType::Claude,
            &provider,
            Some(r#"{ "includeCoAuthoredBy": false }"#),
        ),
        "explicit false should win over legacy subset detection"
    );
}

#[test]
fn claude_common_config_array_subset_detection_and_strip_preserve_extra_items() {
    let settings = json!({
        "allowedTools": ["tool1", "tool2"]
    });
    let snippet = r#"{
  "allowedTools": ["tool1"]
}"#;

    assert!(
        settings_contain_common_config(&AppType::Claude, &settings, snippet),
        "array subset should be detected for legacy providers"
    );

    let stripped =
        remove_common_config_from_settings(&AppType::Claude, &settings, snippet).unwrap();
    assert_eq!(
        stripped,
        json!({
            "allowedTools": ["tool2"]
        })
    );
}

#[test]
fn codex_common_config_array_subset_detection_and_strip_preserve_extra_items() {
    let settings = json!({
        "auth": {},
        "config": "allowed_tools = [\"tool1\", \"tool2\"]\n"
    });
    let snippet = "allowed_tools = [\"tool1\"]\n";

    assert!(
        settings_contain_common_config(&AppType::Codex, &settings, snippet),
        "TOML array subset should be detected for legacy providers"
    );

    let stripped = remove_common_config_from_settings(&AppType::Codex, &settings, snippet).unwrap();
    assert_eq!(stripped["auth"], json!({}));
    let stripped_config = stripped["config"].as_str().unwrap_or_default();
    let parsed = stripped_config
        .parse::<DocumentMut>()
        .expect("stripped codex config should remain valid TOML");
    let allowed_tools = parsed["allowed_tools"]
        .as_array()
        .expect("allowed_tools should remain an array");
    let values: Vec<&str> = allowed_tools
        .iter()
        .map(|value| value.as_str().expect("tool id should be string"))
        .collect();
    assert_eq!(values, vec!["tool2"]);
}

#[test]
fn codex_switch_backfill_preserves_stored_model_catalog_when_live_lacks_it() {
    // Reproduces the data-loss bug: switching away from a Codex provider
    // backfills the outgoing provider from Live, but Live's config.toml had
    // already lost its `model_catalog_json` projection (proxy cycle /
    // Codex.app rewrite), so `read_live_settings` reconstructs no catalog.
    // The stored mapping must survive the backfill.
    let mut provider = Provider::with_id(
        "deepseek".to_string(),
        "DeepSeek".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "sk-deepseek" },
            "config": "model_provider = \"custom\"\nmodel = \"deepseek-v4-pro\"\n",
            "modelCatalog": {
                "models": [
                    { "model": "deepseek-v4-pro", "contextWindow": 1_000_000 }
                ]
            }
        }),
        None,
    );
    provider.category = Some("cn_official".to_string());

    // Live snapshot as captured during switch: no `modelCatalog` field.
    let live_settings = json!({
        "auth": { "OPENAI_API_KEY": "sk-deepseek" },
        "config": "model_provider = \"custom\"\nmodel = \"deepseek-v4-pro\"\n"
    });

    let result =
        restore_live_settings_for_provider_backfill(&AppType::Codex, &provider, live_settings);

    assert_eq!(
        result.get("modelCatalog"),
        provider.settings_config.get("modelCatalog"),
        "switch-away backfill must keep the DB-stored modelCatalog when Live has none"
    );
}

#[test]
fn codex_switch_backfill_keeps_live_catalog_when_db_has_none() {
    // When the DB provider has no stored catalog, a catalog reconstructed
    // from Live (if any) should be left intact — the DB-preference overlay
    // must not wipe it.
    let mut provider = Provider::with_id(
        "deepseek".to_string(),
        "DeepSeek".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "sk-deepseek" },
            "config": "model_provider = \"custom\"\nmodel = \"deepseek-v4-pro\"\n"
        }),
        None,
    );
    provider.category = Some("cn_official".to_string());

    let live_settings = json!({
        "auth": { "OPENAI_API_KEY": "sk-deepseek" },
        "config": "model_provider = \"custom\"\nmodel = \"deepseek-v4-pro\"\n",
        "modelCatalog": { "models": [ { "model": "deepseek-v4-pro" } ] }
    });

    let result = restore_live_settings_for_provider_backfill(
        &AppType::Codex,
        &provider,
        live_settings.clone(),
    );

    assert_eq!(
        result.get("modelCatalog"),
        live_settings.get("modelCatalog"),
        "backfill must keep the Live-reconstructed catalog when the DB has none"
    );
}

#[test]
fn codex_switch_backfill_strips_synced_mcp_servers() {
    // Live 里的 [mcp_servers] 是 MCP 同步的投影（SSOT 在 DB 表），
    // 回填进供应商存储配置会让已删除的服务器随快照复活。
    let provider = Provider::with_id(
        "prov".to_string(),
        "Prov".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "sk-test" },
            "config": "model = \"gpt-5.5\"\n"
        }),
        None,
    );

    let live_settings = json!({
        "auth": { "OPENAI_API_KEY": "sk-test" },
        "config": "model = \"gpt-5.5\"\n\n[mcp_servers.echo]\ntype = \"stdio\"\ncommand = \"echo\"\n"
    });

    let result =
        restore_live_settings_for_provider_backfill(&AppType::Codex, &provider, live_settings);

    let config_text = result
        .get("config")
        .and_then(|v| v.as_str())
        .expect("config text");
    assert!(
            !config_text.contains("mcp_servers"),
            "backfill must strip synced [mcp_servers] from the stored provider config, got: {config_text}"
        );
    assert!(
        config_text.contains("model = \"gpt-5.5\""),
        "non-MCP content must survive the strip"
    );
}

#[test]
fn grok_switch_backfill_strips_synced_mcp_servers() {
    let provider = Provider::with_id(
        "grok".to_string(),
        "Grok".to_string(),
        json!({
            "config": "[models]\ndefault = \"grok-4.5\"\n\n[model.\"grok-4.5\"]\nmodel = \"grok-4.5\"\nbase_url = \"https://example.com/v1\"\nname = \"Example\"\napi_key = \"secret\"\napi_backend = \"responses\"\ncontext_window = 500000\n"
        }),
        None,
    );
    let live_settings = json!({
        "config": "[models]\ndefault = \"grok-4.5\"\n\n[model.\"grok-4.5\"]\nmodel = \"grok-4.5\"\nbase_url = \"https://example.com/v1\"\nname = \"Example\"\napi_key = \"secret\"\napi_backend = \"responses\"\ncontext_window = 500000\n\n[mcp_servers.echo]\ncommand = \"echo\"\n"
    });

    let result =
        restore_live_settings_for_provider_backfill(&AppType::GrokBuild, &provider, live_settings);
    let config_text = result
        .get("config")
        .and_then(Value::as_str)
        .expect("config text");

    assert!(!config_text.contains("mcp_servers"));
    assert!(config_text.contains("model = \"grok-4.5\""));
}
