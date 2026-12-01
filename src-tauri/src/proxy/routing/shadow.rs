//! Shadow and A/B routing (CCS-712).
//!
//! - **Shadow**: a sampled share of requests is mirrored to a candidate
//!   provider in a background task, once the client's own response headers
//!   arrived. The mirrored answer is never returned to the client and the
//!   client never waits for it; its latency, cost, error and a similarity
//!   score against the real answer are recorded per candidate. A streaming
//!   request is mirrored as a stream too (CCS-1311): both answers' text and
//!   usage are gathered from their SSE events.
//! - **Live split**: a share of live traffic is routed to a candidate first
//!   (the usual order stays behind it as failover).
//!
//! Both are configured per app in the routing policy (`shadow`, `split`).
//! The comparison report is aggregated from the stored samples
//! (`shadow_samples`, CCS-1310), so it survives a restart; [`store`] keeps
//! the mirror slots and an in-memory copy of the report.

use crate::proxy::usage::parser::TokenUsage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// A share of an app's traffic for one candidate provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TrafficShare {
    pub provider_id: String,
    /// 0–100.
    pub percent: f64,
}

/// Rejects percentages outside 0–100 and shares that add up to more.
pub fn validate_shares(shares: &[TrafficShare], what: &str) -> Result<(), String> {
    let mut total = 0.0;
    let mut seen = HashSet::new();
    for share in shares {
        if !share.percent.is_finite() || !(0.0..=100.0).contains(&share.percent) {
            return Err(format!("{what}: percent must be between 0 and 100"));
        }
        if share.provider_id.trim().is_empty() || !seen.insert(share.provider_id.as_str()) {
            return Err(format!("{what}: each provider may appear once"));
        }
        total += share.percent;
    }
    if total > 100.0 + 1e-9 {
        return Err(format!("{what}: shares add up to more than 100%"));
    }
    Ok(())
}

/// A uniform roll in [0, 100).
pub fn roll() -> f64 {
    let bits = uuid::Uuid::new_v4().as_u128() as u64;
    (bits % 1_000_000) as f64 / 10_000.0
}

/// The share `roll` lands in (shares are laid end to end from 0).
pub fn pick(shares: &[TrafficShare], roll: f64) -> Option<&TrafficShare> {
    let mut upper = 0.0;
    for share in shares {
        upper += share.percent;
        if roll < upper {
            return Some(share);
        }
    }
    None
}

/// One mirrored request.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ShadowSample {
    pub at: i64,
    pub primary_provider_id: String,
    pub primary_latency_ms: u64,
    pub shadow_latency_ms: u64,
    pub status: Option<u16>,
    pub error: Option<String>,
    pub primary_cost_usd: Option<f64>,
    pub shadow_cost_usd: Option<f64>,
    /// 0–1 word-overlap similarity of the two answers.
    pub similarity: Option<f64>,
    /// Whether the client streamed (the mirror then streamed too, CCS-1311).
    #[serde(default)]
    pub streaming: bool,
}

/// Comparison report of one candidate.
#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "ShadowCandidateReport"))]
#[serde(rename_all = "camelCase")]
pub struct CandidateReport {
    pub provider_id: String,
    pub samples: u64,
    pub errors: u64,
    /// Mirrors not sent (candidate at its limits, too many in flight).
    pub skipped: u64,
    pub avg_primary_latency_ms: Option<f64>,
    pub avg_shadow_latency_ms: Option<f64>,
    pub primary_cost_usd: f64,
    pub shadow_cost_usd: f64,
    /// Samples where both costs are known.
    pub costed_samples: u64,
    pub avg_similarity: Option<f64>,
    /// Most recent first.
    pub recent: Vec<ShadowSample>,
}

/// Recent samples listed per candidate.
pub const RECENT: usize = 20;
/// Mirrors in flight per app, at most; more are skipped.
pub const MAX_IN_FLIGHT: usize = 4;

#[derive(Default)]
struct Acc {
    samples: u64,
    errors: u64,
    skipped: u64,
    primary_latency_sum: u64,
    shadow_latency_sum: u64,
    latency_samples: u64,
    primary_cost: f64,
    shadow_cost: f64,
    costed: u64,
    similarity_sum: f64,
    similarity_samples: u64,
    recent: VecDeque<ShadowSample>,
}

/// In-memory comparison results, by (app, candidate).
#[derive(Default)]
pub struct ShadowStore {
    acc: Mutex<HashMap<(String, String), Acc>>,
    in_flight: Mutex<HashMap<String, usize>>,
    completed: AtomicUsize,
}

/// A mirror slot of one app; released on drop.
pub struct InFlight<'a> {
    store: &'a ShadowStore,
    app: String,
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        let mut map = self
            .store
            .in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(n) = map.get_mut(&self.app) {
            *n = n.saturating_sub(1);
        }
    }
}

impl ShadowStore {
    fn acc(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), Acc>> {
        self.acc.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes a mirror slot for `app`, unless [`MAX_IN_FLIGHT`] are running.
    pub fn begin(&self, app: &str) -> Option<InFlight<'_>> {
        let mut map = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        let n = map.entry(app.to_string()).or_default();
        if *n >= MAX_IN_FLIGHT {
            return None;
        }
        *n += 1;
        Some(InFlight {
            store: self,
            app: app.to_string(),
        })
    }

    pub fn record_skip(&self, app: &str, candidate: &str) {
        self.acc()
            .entry((app.to_string(), candidate.to_string()))
            .or_default()
            .skipped += 1;
    }

    pub fn record(&self, app: &str, candidate: &str, sample: ShadowSample) {
        {
            let mut map = self.acc();
            let acc = map
                .entry((app.to_string(), candidate.to_string()))
                .or_default();
            acc.samples += 1;
            if sample.error.is_some() {
                acc.errors += 1;
            } else {
                acc.primary_latency_sum += sample.primary_latency_ms;
                acc.shadow_latency_sum += sample.shadow_latency_ms;
                acc.latency_samples += 1;
            }
            if let (Some(p), Some(s)) = (sample.primary_cost_usd, sample.shadow_cost_usd) {
                acc.primary_cost += p;
                acc.shadow_cost += s;
                acc.costed += 1;
            }
            if let Some(sim) = sample.similarity {
                acc.similarity_sum += sim;
                acc.similarity_samples += 1;
            }
            if acc.recent.len() == RECENT {
                acc.recent.pop_back();
            }
            acc.recent.push_front(sample);
        }
        self.completed.fetch_add(1, Ordering::Release);
    }

    /// Mirrors finished since start (tests).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn completed(&self) -> usize {
        self.completed.load(Ordering::Acquire)
    }

    /// The in-memory report since start (metrics; the UI reads the stored
    /// samples).
    pub fn report(&self, app: &str) -> Vec<CandidateReport> {
        let map = self.acc();
        let mut out: Vec<CandidateReport> = map
            .iter()
            .filter(|((a, _), _)| a == app)
            .map(|((_, candidate), acc)| {
                let avg = |sum: u64| {
                    (acc.latency_samples > 0).then(|| sum as f64 / acc.latency_samples as f64)
                };
                CandidateReport {
                    provider_id: candidate.clone(),
                    samples: acc.samples,
                    errors: acc.errors,
                    skipped: acc.skipped,
                    avg_primary_latency_ms: avg(acc.primary_latency_sum),
                    avg_shadow_latency_ms: avg(acc.shadow_latency_sum),
                    primary_cost_usd: acc.primary_cost,
                    shadow_cost_usd: acc.shadow_cost,
                    costed_samples: acc.costed,
                    avg_similarity: (acc.similarity_samples > 0)
                        .then(|| acc.similarity_sum / acc.similarity_samples as f64),
                    recent: acc.recent.iter().cloned().collect(),
                }
            })
            .collect();
        out.sort_by(|a, b| a.provider_id.cmp(&b.provider_id));
        out
    }

    pub fn clear(&self, app: &str) {
        self.acc().retain(|(a, _), _| a != app);
    }

    /// Drops the report of a deleted candidate (CCS-1003).
    pub fn forget(&self, app: &str, candidate: &str) {
        self.acc().retain(|(a, c), _| a != app || c != candidate);
    }
}

/// The process-wide store.
pub fn store() -> &'static ShadowStore {
    static STORE: std::sync::OnceLock<ShadowStore> = std::sync::OnceLock::new();
    STORE.get_or_init(ShadowStore::default)
}

/// The answer text of a response body in any upstream format (Anthropic
/// `content[].text`, OpenAI `choices[].message.content`, Responses
/// `output[].content[].text`, Gemini `candidates[].content.parts[].text`).
pub fn response_text(body: &Value) -> String {
    fn walk(value: &Value, out: &mut String, depth: usize) {
        if depth > 12 {
            return;
        }
        match value {
            Value::Object(map) => {
                for (key, v) in map {
                    match (key.as_str(), v) {
                        ("text" | "content" | "output_text", Value::String(s)) => {
                            out.push_str(s);
                            out.push(' ');
                        }
                        ("usage" | "usageMetadata" | "id" | "model", _) => {}
                        _ => walk(v, out, depth + 1),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|v| walk(v, out, depth + 1)),
            _ => {}
        }
    }
    let mut out = String::new();
    walk(body, &mut out, 0);
    out
}

/// Word-overlap (Jaccard) similarity of two answers, 0–1; `None` when both
/// carry no text (tool calls only, empty bodies).
pub fn similarity(a: &str, b: &str) -> Option<f64> {
    fn words(text: &str) -> HashSet<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    }
    let (a, b) = (words(a), words(b));
    if a.is_empty() && b.is_empty() {
        return None;
    }
    let shared = a.intersection(&b).count() as f64;
    let union = a.union(&b).count() as f64;
    Some(shared / union)
}

/// The `data:` payloads of an SSE body that parse as JSON.
pub fn sse_events(body: &[u8]) -> Vec<Value> {
    String::from_utf8_lossy(body)
        .lines()
        .filter_map(|line| crate::proxy::sse::strip_sse_field(line, "data"))
        .map(str::trim)
        .filter(|data| !data.is_empty() && *data != "[DONE]")
        .filter_map(|data| serde_json::from_str::<Value>(data).ok())
        .collect()
}

/// The answer text of stream events: the text deltas joined as sent
/// (Anthropic `delta.text`, OpenAI `choices[].delta.content`, Responses
/// `response.output_text.delta`, Gemini `candidates[].content.parts[].text`);
/// streams without deltas fall back to the text of every event.
pub fn stream_text(events: &[Value]) -> String {
    let mut out = String::new();
    for event in events {
        if let Some(text) = event.pointer("/delta/text").and_then(Value::as_str) {
            out.push_str(text);
        } else if event.get("type").and_then(Value::as_str) == Some("response.output_text.delta") {
            out.push_str(event.get("delta").and_then(Value::as_str).unwrap_or(""));
        } else if let Some(choices) = event.get("choices").and_then(Value::as_array) {
            for choice in choices {
                if let Some(text) = choice.pointer("/delta/content").and_then(Value::as_str) {
                    out.push_str(text);
                }
            }
        } else if let Some(candidates) = event.get("candidates").and_then(Value::as_array) {
            for part in candidates
                .iter()
                .filter_map(|c| c.pointer("/content/parts").and_then(Value::as_array))
                .flatten()
            {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    out.push_str(text);
                }
            }
        }
    }
    if out.trim().is_empty() {
        return events.iter().map(response_text).collect();
    }
    out
}

/// Whether `body` looks like an SSE stream rather than one JSON document.
pub fn looks_like_sse(body: &[u8]) -> bool {
    let head = &body[..body.len().min(512)];
    let text = String::from_utf8_lossy(head);
    let text = text.trim_start();
    text.starts_with("event:") || text.starts_with("data:") || text.starts_with(':')
}

/// The answer of a response body: its text and token usage, from one JSON
/// document or from the events of an SSE stream in any upstream format
/// (CCS-1311). `None` when the body is neither.
pub fn answer_of(body: &[u8]) -> Option<(String, Option<TokenUsage>)> {
    if looks_like_sse(body) {
        let events = sse_events(body);
        if events.is_empty() {
            return None;
        }
        let text = stream_text(&events);
        let usage = TokenUsage::from_claude_stream_events(&events)
            .or_else(|| TokenUsage::from_codex_stream_events_auto(&events))
            .or_else(|| TokenUsage::from_gemini_stream_chunks(&events));
        return Some((text, usage));
    }
    let json = serde_json::from_slice::<Value>(body).ok()?;
    Some((response_text(&json), usage_of(&json)))
}

/// Token usage of a response body in any upstream format.
pub fn usage_of(body: &Value) -> Option<TokenUsage> {
    TokenUsage::from_claude_response(body)
        .or_else(|| TokenUsage::from_codex_response_auto(body))
        .or_else(|| TokenUsage::from_openai_response(body))
        .or_else(|| TokenUsage::from_gemini_response(body))
}

/// USD cost of a response from the pricing snapshot: the usage writer's
/// calculator with cache tiers and Decimal prices (CCS-1213), so a mirror's
/// reported cost equals what billing logs for the same usage.
pub fn cost_of(
    prices: &crate::proxy::usage::calculator::PricingTable,
    app_type: &str,
    model: &str,
    usage: &TokenUsage,
    multiplier: rust_decimal::Decimal,
) -> Option<f64> {
    use rust_decimal::prelude::ToPrimitive;
    prices
        .cost(app_type, model, usage, multiplier)?
        .total_cost
        .to_f64()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn share(id: &str, percent: f64) -> TrafficShare {
        TrafficShare {
            provider_id: id.into(),
            percent,
        }
    }

    #[test]
    fn shares_are_validated_and_picked_end_to_end() {
        assert!(validate_shares(&[share("a", 30.0), share("b", 70.0)], "shadow").is_ok());
        assert!(validate_shares(&[share("a", 60.0), share("b", 50.0)], "shadow").is_err());
        assert!(validate_shares(&[share("a", -1.0)], "shadow").is_err());
        assert!(validate_shares(&[share("a", 1.0), share("a", 1.0)], "shadow").is_err());
        let shares = [share("a", 10.0), share("b", 20.0)];
        assert_eq!(pick(&shares, 5.0).unwrap().provider_id, "a");
        assert_eq!(pick(&shares, 29.9).unwrap().provider_id, "b");
        assert!(pick(&shares, 30.0).is_none());
        assert!(pick(&[share("a", 0.0)], 0.0).is_none());
        let r = roll();
        assert!((0.0..100.0).contains(&r));
    }

    #[test]
    fn similarity_compares_answer_text_across_formats() {
        let anthropic = json!({
            "id": "m1", "model": "x",
            "content": [{"type": "text", "text": "The answer is 42."}],
            "usage": {"input_tokens": 3, "output_tokens": 5}
        });
        let openai = json!({
            "id": "c1",
            "choices": [{"message": {"role": "assistant", "content": "the answer is 42"}}]
        });
        let other = json!({"candidates": [{"content": {"parts": [{"text": "no idea"}]}}]});
        let a = response_text(&anthropic);
        assert_eq!(similarity(&a, &response_text(&openai)), Some(1.0));
        assert_eq!(similarity(&a, &response_text(&other)), Some(0.0));
        assert_eq!(similarity("", ""), None);
        assert_eq!(usage_of(&anthropic).unwrap().output_tokens, 5);
    }

    /// CCS-1311: the text and usage of a streamed answer are gathered from
    /// its events, in each upstream format.
    #[test]
    fn streamed_answers_are_collected_from_their_events() {
        let anthropic = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"model\":\"x\",\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"the answer \"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"is 42\"}}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{},\"usage\":{\"output_tokens\":5}}\n\n",
        );
        let (text, usage) = answer_of(anthropic.as_bytes()).unwrap();
        assert_eq!(text, "the answer is 42");
        let usage = usage.unwrap();
        assert_eq!((usage.input_tokens, usage.output_tokens), (10, 5));

        let openai = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"the ans\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"wer\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\" is 42\"}}],\"usage\":{\"prompt_tokens\":7,\"completion_tokens\":3}}\n\n",
            "data: [DONE]\n\n",
        );
        let (text, usage) = answer_of(openai.as_bytes()).unwrap();
        assert_eq!(similarity(&text, "the answer is 42"), Some(1.0));
        assert_eq!(usage.unwrap().input_tokens, 7);

        let json = br#"{"content":[{"type":"text","text":"hi"}],"usage":{"input_tokens":1,"output_tokens":2}}"#;
        let (text, usage) = answer_of(json).unwrap();
        assert_eq!(text.trim(), "hi");
        assert_eq!(usage.unwrap().output_tokens, 2);
        assert!(answer_of(b"not json").is_none());
    }

    #[test]
    fn report_aggregates_per_candidate() {
        let store = ShadowStore::default();
        let sample = |latency: u64, error: Option<&str>, sim: Option<f64>| ShadowSample {
            at: 0,
            primary_provider_id: "p".into(),
            primary_latency_ms: 100,
            shadow_latency_ms: latency,
            status: Some(if error.is_some() { 500 } else { 200 }),
            error: error.map(str::to_string),
            primary_cost_usd: Some(0.01),
            shadow_cost_usd: Some(0.02),
            similarity: sim,
            streaming: false,
        };
        store.record("claude", "b", sample(200, None, Some(0.5)));
        store.record("claude", "b", sample(400, None, Some(1.0)));
        store.record("claude", "b", sample(0, Some("HTTP 500"), None));
        store.record_skip("claude", "b");
        store.record("codex", "c", sample(1, None, None));
        let report = store.report("claude");
        assert_eq!(report.len(), 1);
        let b = &report[0];
        assert_eq!((b.samples, b.errors, b.skipped), (3, 1, 1));
        assert_eq!(b.avg_shadow_latency_ms, Some(300.0));
        assert_eq!(b.avg_primary_latency_ms, Some(100.0));
        assert_eq!(b.avg_similarity, Some(0.75));
        assert_eq!(b.costed_samples, 3);
        assert!((b.shadow_cost_usd - 0.06).abs() < 1e-9);
        assert_eq!(b.recent[0].error.as_deref(), Some("HTTP 500"));
        store.clear("claude");
        assert!(store.report("claude").is_empty());
        assert_eq!(store.report("codex").len(), 1);
    }

    #[test]
    fn in_flight_mirrors_are_capped() {
        let store = ShadowStore::default();
        let slots: Vec<_> = (0..MAX_IN_FLIGHT)
            .map(|_| store.begin("claude").unwrap())
            .collect();
        assert!(store.begin("claude").is_none());
        assert!(store.begin("codex").is_some());
        drop(slots);
        assert!(store.begin("claude").is_some());
    }
}
