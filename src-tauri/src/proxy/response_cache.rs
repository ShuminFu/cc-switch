//! Response cache for identical non-streaming requests (PX-09).
//!
//! Opt-in per app and **disabled by default**. A successful (`200`), non-SSE
//! response is cached under a hash of (provider, model, canonical body) for
//! `ttlSeconds` in a size-capped LRU. Requests with tools or a temperature
//! above 0 are never cached unless `force` is on; streaming requests and side
//! requests (replay / shadow) are never cached. Hits are answered without an
//! upstream call, logged with the `cache_hit` tag and cost 0.

use crate::database::Database;
use crate::error::AppError;
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Responses larger than this are not cached.
const MAX_ENTRY_BYTES: usize = 1024 * 1024;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResponseCacheSettings {
    pub enabled: bool,
    pub ttl_seconds: u32,
    pub max_entries: u32,
    /// Also cache requests with tools or temperature > 0.
    pub force: bool,
}

impl Default for ResponseCacheSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            ttl_seconds: 300,
            max_entries: 256,
            force: false,
        }
    }
}

pub fn settings_key(app_type: &str) -> String {
    format!("proxy_response_cache.{app_type}")
}

pub fn load_settings(db: &Database, app_type: &str) -> ResponseCacheSettings {
    crate::services::usage_controls::load_json(db, &settings_key(app_type))
}

pub fn save_settings(
    db: &Database,
    app_type: &str,
    settings: &ResponseCacheSettings,
) -> Result<ResponseCacheSettings, AppError> {
    let s = ResponseCacheSettings {
        enabled: settings.enabled,
        ttl_seconds: settings.ttl_seconds.clamp(1, 86_400),
        max_entries: settings.max_entries.clamp(1, 10_000),
        force: settings.force,
    };
    crate::services::usage_controls::save_json(db, &settings_key(app_type), &s)?;
    Ok(s)
}

/// Whether a request body may be cached under `settings`.
pub fn is_cacheable(settings: &ResponseCacheSettings, body: &Value, is_stream: bool) -> bool {
    if !settings.enabled || is_stream {
        return false;
    }
    if settings.force {
        return true;
    }
    let has_tools = body
        .get("tools")
        .is_some_and(|t| !t.is_null() && t.as_array().is_none_or(|a| !a.is_empty()));
    let warm = body
        .get("temperature")
        .and_then(Value::as_f64)
        .is_some_and(|t| t > 0.0);
    !has_tools && !warm
}

/// Cache key of a request (provider is added per lookup).
#[derive(Debug, Clone)]
pub struct CacheKey {
    pub app_type: String,
    pub model: String,
    body_hash: String,
    pub ttl: Duration,
    pub max_entries: usize,
}

impl CacheKey {
    pub fn new(
        app_type: &str,
        model: &str,
        body: &Value,
        settings: &ResponseCacheSettings,
    ) -> Self {
        Self {
            app_type: app_type.to_string(),
            model: model.to_string(),
            body_hash: {
                use sha2::Digest;
                let digest = sha2::Sha256::digest(
                    crate::proxy::json_canonical::canonical_json_string(body).as_bytes(),
                );
                digest.iter().map(|b| format!("{b:02x}")).collect()
            },
            ttl: Duration::from_secs(settings.ttl_seconds.max(1) as u64),
            max_entries: settings.max_entries.max(1) as usize,
        }
    }

    fn for_provider(&self, provider_id: &str) -> String {
        format!(
            "{}\u{1f}{provider_id}\u{1f}{}\u{1f}{}",
            self.app_type, self.model, self.body_hash
        )
    }
}

#[derive(Clone)]
pub struct CachedResponse {
    pub content_type: Option<http::HeaderValue>,
    pub body: Bytes,
}

struct Entry {
    value: CachedResponse,
    expires: Instant,
    last_used: u64,
}

/// Size-capped LRU with per-entry TTL.
#[derive(Default)]
pub struct ResponseCache {
    inner: Mutex<(HashMap<String, Entry>, u64)>,
}

impl ResponseCache {
    pub fn get(&self, key: &CacheKey, provider_id: &str) -> Option<CachedResponse> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let (map, clock) = &mut *guard;
        let k = key.for_provider(provider_id);
        let now = Instant::now();
        match map.get_mut(&k) {
            Some(entry) if entry.expires > now => {
                *clock += 1;
                entry.last_used = *clock;
                Some(entry.value.clone())
            }
            Some(_) => {
                map.remove(&k);
                None
            }
            None => None,
        }
    }

    pub fn put(&self, key: &CacheKey, provider_id: &str, value: CachedResponse) {
        if value.body.len() > MAX_ENTRY_BYTES {
            return;
        }
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let (map, clock) = &mut *guard;
        let now = Instant::now();
        map.retain(|_, e| e.expires > now);
        *clock += 1;
        map.insert(
            key.for_provider(provider_id),
            Entry {
                value,
                expires: now + key.ttl,
                last_used: *clock,
            },
        );
        while map.len() > key.max_entries {
            let Some(oldest) = map
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            map.remove(&oldest);
        }
    }

    pub fn clear(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .0
            .clear();
    }
}

/// The cache key of a request, or `None` when it must not be cached.
pub fn prepare(
    db: &Database,
    app_type: &str,
    model: &str,
    body: &Value,
    is_stream: bool,
    is_side_request: bool,
) -> Option<CacheKey> {
    if is_side_request {
        return None;
    }
    let settings = load_settings(db, app_type);
    is_cacheable(&settings, body, is_stream)
        .then(|| CacheKey::new(app_type, model, body, &settings))
}

/// Token usage reported in a cached response body (client format), without
/// the message id so the hit never replaces the original row (OB-05).
pub fn cached_usage(app_type: &str, body: &[u8]) -> crate::proxy::usage::parser::TokenUsage {
    use crate::proxy::usage::parser::TokenUsage;
    let Ok(v) = serde_json::from_slice::<Value>(body) else {
        return TokenUsage::default();
    };
    let usage = match app_type {
        "codex" | "grokbuild" => TokenUsage::from_codex_response_auto(&v)
            .or_else(|| TokenUsage::from_openai_response(&v)),
        "gemini" => TokenUsage::from_gemini_response(&v),
        _ => TokenUsage::from_claude_response(&v).or_else(|| TokenUsage::from_openai_response(&v)),
    };
    let mut usage = usage.unwrap_or_default();
    usage.message_id = None;
    usage
}

/// Build the client response for a cache hit.
pub fn hit_response(hit: CachedResponse) -> axum::response::Response {
    let mut builder = axum::response::Response::builder()
        .status(http::StatusCode::OK)
        .header("x-cc-switch-cache", "hit");
    builder = builder.header(
        http::header::CONTENT_TYPE,
        hit.content_type
            .unwrap_or_else(|| http::HeaderValue::from_static("application/json")),
    );
    builder
        .body(axum::body::Body::from(hit.body))
        .unwrap_or_else(|_| axum::response::Response::new(axum::body::Body::empty()))
}

/// Store a successful non-streaming response and hand it back unchanged.
pub async fn store_response(
    cache: &ResponseCache,
    key: Option<CacheKey>,
    provider_id: &str,
    response: axum::response::Response,
) -> axum::response::Response {
    let Some(key) = key else {
        return response;
    };
    if response.status() != http::StatusCode::OK {
        return response;
    }
    let content_type = response.headers().get(http::header::CONTENT_TYPE).cloned();
    if content_type
        .as_ref()
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("event-stream"))
    {
        return response;
    }
    let (parts, body) = response.into_parts();
    let exact = http_body::Body::size_hint(&body).exact();
    if exact.is_none_or(|n| n as usize > MAX_ENTRY_BYTES) {
        return axum::response::Response::from_parts(parts, body);
    }
    match axum::body::to_bytes(body, MAX_ENTRY_BYTES).await {
        Ok(bytes) => {
            cache.put(
                &key,
                provider_id,
                CachedResponse {
                    content_type,
                    body: bytes.clone(),
                },
            );
            axum::response::Response::from_parts(parts, axum::body::Body::from(bytes))
        }
        Err(e) => {
            log::debug!("[PX-09] could not buffer response for the cache: {e}");
            axum::response::Response::from_parts(parts, axum::body::Body::empty())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn on() -> ResponseCacheSettings {
        ResponseCacheSettings {
            enabled: true,
            ..Default::default()
        }
    }

    #[test]
    fn disabled_by_default_and_skips_tools_and_warm_temperature() {
        let body = json!({"model": "m", "messages": []});
        assert!(!is_cacheable(
            &ResponseCacheSettings::default(),
            &body,
            false
        ));
        assert!(is_cacheable(&on(), &body, false));
        assert!(!is_cacheable(&on(), &body, true), "never streaming");
        let tools = json!({"model": "m", "tools": [{"name": "t"}]});
        assert!(!is_cacheable(&on(), &tools, false));
        let warm = json!({"model": "m", "temperature": 0.7});
        assert!(!is_cacheable(&on(), &warm, false));
        assert!(is_cacheable(&on(), &json!({"temperature": 0}), false));
        let forced = ResponseCacheSettings {
            force: true,
            ..on()
        };
        assert!(is_cacheable(&forced, &tools, false));
    }

    #[test]
    fn lru_evicts_least_recently_used_and_expires() {
        let cache = ResponseCache::default();
        let settings = ResponseCacheSettings {
            max_entries: 2,
            ..on()
        };
        let key = |n: u32| CacheKey::new("claude", "m", &json!({"n": n}), &settings);
        let val = |s: &'static str| CachedResponse {
            content_type: None,
            body: Bytes::from_static(s.as_bytes()),
        };
        cache.put(&key(1), "p", val("one"));
        cache.put(&key(2), "p", val("two"));
        assert!(cache.get(&key(1), "p").is_some()); // 1 is now most recent
        cache.put(&key(3), "p", val("three"));
        assert!(cache.get(&key(2), "p").is_none(), "LRU entry evicted");
        assert!(cache.get(&key(1), "p").is_some());
        assert!(cache.get(&key(1), "other").is_none(), "keyed by provider");

        let mut short = key(9);
        short.ttl = Duration::from_millis(1);
        cache.put(&short, "p", val("x"));
        std::thread::sleep(Duration::from_millis(5));
        assert!(cache.get(&short, "p").is_none());
    }
}
