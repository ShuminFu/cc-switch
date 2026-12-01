use super::*;
use serde_json::json;

#[test]
fn opencode_protocol_and_defaults_follow_the_sdk_package() {
    let anthropic = json!({"npm": "@ai-sdk/anthropic", "options": {"apiKey": "k"}});
    let up = additive_upstream(&AppType::OpenCode, &anthropic).unwrap();
    assert_eq!(up.protocol, Protocol::Anthropic);
    assert_eq!(up.base_url, "https://api.anthropic.com/v1");
    assert_eq!(up.api_key.as_deref(), Some("k"));

    let google =
        json!({"npm": "@ai-sdk/google", "options": {"baseURL": "https://g.example/v1beta/"}});
    let up = additive_upstream(&AppType::OpenCode, &google).unwrap();
    assert_eq!(up.protocol, Protocol::Gemini);
    assert_eq!(up.base_url, "https://g.example/v1beta");
    assert_eq!(up.api_key, None);

    // openai-compatible has no default endpoint.
    let compat = json!({"npm": "@ai-sdk/openai-compatible", "options": {}});
    assert!(additive_upstream(&AppType::OpenCode, &compat).is_none());
}

#[test]
fn openclaw_and_hermes_protocols() {
    let claw = json!({"api": "anthropic-messages", "baseUrl": "https://a", "apiKey": "x"});
    assert_eq!(
        additive_upstream(&AppType::OpenClaw, &claw)
            .unwrap()
            .protocol,
        Protocol::Anthropic
    );
    let claw = json!({"api": "google-generative-ai", "baseUrl": "https://g"});
    assert_eq!(
        additive_protocol(&AppType::OpenClaw, &claw),
        Some(Protocol::Gemini)
    );
    let hermes =
        json!({"base_url": "https://h/v1", "api_key": "k", "api_mode": "chat_completions"});
    let up = additive_upstream(&AppType::Hermes, &hermes).unwrap();
    assert_eq!(up.protocol, Protocol::Openai);
    assert_eq!(up.base_url, "https://h/v1");
    assert!(additive_upstream(&AppType::Claude, &hermes).is_none());
}

#[test]
fn a_passthrough_url_is_never_an_upstream() {
    let looped =
        json!({"baseUrl": "http://127.0.0.1:15721/openclaw/p1", "api": "openai-completions"});
    assert!(additive_upstream(&AppType::OpenClaw, &looped).is_none());
    assert!(is_passthrough_url("http://127.0.0.1:1/x/qwen-code/p"));
    assert!(!is_passthrough_url("https://api.example.com/opencode/x"));
}

#[test]
fn route_urls_encode_the_provider_id() {
    assert_eq!(
        route_url("http://127.0.0.1:9/", "opencode", "my provider/1"),
        "http://127.0.0.1:9/opencode/my%20provider%2F1"
    );
    assert_eq!(
        route_url("http://127.0.0.1:9", "qwen-code", "p1"),
        "http://127.0.0.1:9/x/qwen-code/p1"
    );
}

#[test]
fn synthetic_provider_keeps_identity_and_full_url() {
    let mut original = Provider::with_id("p1".into(), "P1".into(), json!({}), None);
    original.meta = Some(ProviderMeta {
        cost_multiplier: Some("2".into()),
        api_format: Some("openai_chat".into()),
        ..Default::default()
    });
    let up = Upstream {
        protocol: Protocol::Anthropic,
        base_url: "https://api.example.com/v1".into(),
        api_key: None,
    };
    let p = synthetic_provider(&original, &up, "/messages", Some("sk"));
    assert_eq!(p.id, "p1");
    assert_eq!(
        p.settings_config["env"]["ANTHROPIC_BASE_URL"],
        "https://api.example.com/v1/messages"
    );
    assert_eq!(p.settings_config["env"]["ANTHROPIC_API_KEY"], "sk");
    let meta = p.meta.unwrap();
    assert_eq!(meta.is_full_url, Some(true));
    assert_eq!(meta.cost_multiplier.as_deref(), Some("2"));
    // A bridge format would transform the request: never carried over.
    assert_eq!(meta.api_format, None);
}

#[test]
fn settings_roundtrip_and_paths() {
    let mut s = PassthroughSettings::default();
    s.providers.insert(
        "a".into(),
        PassthroughEntry {
            takeover: true,
            fallbacks: vec!["b".into()],
        },
    );
    s.providers.insert("b".into(), PassthroughEntry::default());
    assert_eq!(s.takeover_ids(), vec!["a".to_string()]);
    assert_eq!(s.fallbacks_of("a"), ["b".to_string()]);
    assert!(s.fallbacks_of("zzz").is_empty());

    let mut v = json!({"npm": "x"});
    set_path(&mut v, &["options", "baseURL"], Some("http://h"));
    assert_eq!(
        get_path(&v, &["options", "baseURL"]).as_deref(),
        Some("http://h")
    );
    set_path(&mut v, &["options", "baseURL"], None);
    assert_eq!(v, json!({"npm": "x", "options": {}}));
    assert_eq!(intern("qwen-code"), intern(&String::from("qwen-code")));
}

#[test]
fn active_registry_tracks_rewritten_providers() {
    set_active("hermes", "http://127.0.0.1:5", ["h1".to_string()]);
    assert_eq!(
        active_url_for_provider("hermes", "h1").as_deref(),
        Some("http://127.0.0.1:5/hermes/h1")
    );
    assert_eq!(active_url_for_provider("hermes", "h2"), None);
    clear_active("hermes");
    assert_eq!(active_url_for_provider("hermes", "h1"), None);
}
