//! Model routing rules and aliases (CCS-702).
//!
//! Per app, an ordered rule table: the first enabled rule whose conditions
//! all hold decides the request's candidate providers, outbound model,
//! upstream API format and strategy. Conditions: request model (glob
//! `*`/`?`, or `/regex/`, case-insensitive), request features (images,
//! tools, estimated context size) and a local time window. Aliases rewrite
//! the client's model name before rules and provider model mapping run.
//!
//! Example: `*-large` → provider A; `*-small` → cheap B with model `model-b`;
//! `has_images` → vision-capable C.

use super::strategy::Strategy;
use crate::proxy::kinds::ApiFormat;
use chrono::{Datelike, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::Value;

fn yes() -> bool {
    true
}

/// A daily time window in local time; `start > end` wraps past midnight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TimeWindow {
    /// `HH:MM`, inclusive.
    pub start: String,
    /// `HH:MM`, exclusive.
    pub end: String,
    /// ISO weekdays (1 = Monday … 7 = Sunday); empty means every day.
    #[serde(default)]
    pub days: Vec<u8>,
}

impl TimeWindow {
    fn parse(value: &str) -> Option<NaiveTime> {
        NaiveTime::parse_from_str(value.trim(), "%H:%M").ok()
    }

    pub fn contains(&self, now: &chrono::NaiveDateTime) -> bool {
        let (Some(start), Some(end)) = (Self::parse(&self.start), Self::parse(&self.end)) else {
            return false;
        };
        let weekday = now.weekday().number_from_monday() as u8;
        let time =
            NaiveTime::from_hms_opt(now.hour(), now.minute(), now.second()).unwrap_or_default();
        let in_time = if start <= end {
            time >= start && time < end
        } else {
            time >= start || time < end
        };
        // For a window past midnight the early-morning part belongs to the
        // previous day's entry.
        let day = if start > end && time < end {
            if weekday == 1 {
                7
            } else {
                weekday - 1
            }
        } else {
            weekday
        };
        in_time && (self.days.is_empty() || self.days.contains(&day))
    }
}

/// Conditions of a rule; all set conditions must hold.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RuleMatch {
    /// Glob (`*-large`, `model-?`) or `/regex/` on the request model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub has_images: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub has_tools: Option<bool>,
    /// Estimated prompt size (≈ characters / 4), inclusive bounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub min_context_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub max_context_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub time_window: Option<TimeWindow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RoutingRule {
    #[serde(default)]
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub when: RuleMatch,
    /// Providers to use, in order (empty: the usual candidates).
    #[serde(default)]
    pub providers: Vec<String>,
    /// Outbound model (replaces the result of provider model mapping).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub model: Option<String>,
    /// Upstream API format for Claude-app providers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub api_format: Option<ApiFormat>,
    /// Strategy among this rule's providers (default: the app's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub strategy: Option<Strategy>,
    /// Queue priority of matching requests at limited providers (CCS-1314;
    /// default normal).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub priority: Option<crate::proxy::routing::limits::RequestPriority>,
}

/// `alias` (client model name) → `model`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ModelAlias {
    pub alias: String,
    pub model: String,
}

/// What a request looks like to the rules.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestFeatures {
    pub model: String,
    #[serde(default)]
    pub has_images: bool,
    #[serde(default)]
    pub has_tools: bool,
    #[serde(default)]
    pub context_tokens: u64,
}

const IMAGE_TYPES: &[&str] = &["image", "image_url", "input_image"];

/// Tokens counted for one inline binary payload (base64 image or document),
/// whatever its byte size: the per-image cost of the most expensive family
/// in `token_estimate` (CCS-1005).
const BINARY_PAYLOAD_TOKENS: u64 = 1600;

/// A `data:` URL with base64 content (OpenAI `image_url.url`, `file_data`).
fn is_base64_data_url(s: &str) -> bool {
    // The media type is short: look for the marker in the head only.
    let head = &s.as_bytes()[..s.len().min(256)];
    s.starts_with("data:") && head.windows(8).any(|w| w == b";base64,")
}

/// Whether `key` of `map` holds inline binary data rather than text:
/// Anthropic `source.data` (with `media_type`), Gemini `inlineData.data`
/// (with `mimeType`).
fn is_binary_field(map: &serde_json::Map<String, Value>, key: &str) -> bool {
    key == "data"
        && (map.contains_key("media_type")
            || map.contains_key("mimeType")
            || map.contains_key("mime_type")
            || map.get("type").and_then(Value::as_str) == Some("base64"))
}

/// Walks a request body once: images anywhere in its content, tools, and
/// the size of its text (≈ tokens = chars / 4). No copy of the body.
/// Base64 image and document data counts as a fixed cost, not by its size
/// (CCS-1005).
pub fn features_of(model: &str, body: &Value) -> RequestFeatures {
    const BINARY_PAYLOAD_CHARS: u64 = BINARY_PAYLOAD_TOKENS * 4;
    #[cfg(test)]
    BODY_WALKS.with(|n| n.set(n.get() + 1));
    fn walk(value: &Value, chars: &mut u64, images: &mut bool) {
        match value {
            Value::String(s) if is_base64_data_url(s) => *chars += BINARY_PAYLOAD_CHARS,
            Value::String(s) => *chars += s.len() as u64,
            Value::Array(items) => items.iter().for_each(|v| walk(v, chars, images)),
            Value::Object(map) => {
                if let Some(Value::String(t)) = map.get("type") {
                    if IMAGE_TYPES.contains(&t.as_str()) {
                        *images = true;
                    }
                }
                if map.contains_key("inlineData") || map.contains_key("inline_data") {
                    *images = true;
                }
                for (key, v) in map {
                    if v.is_string() && is_binary_field(map, key) {
                        *chars += BINARY_PAYLOAD_CHARS;
                    } else {
                        walk(v, chars, images);
                    }
                }
            }
            _ => {}
        }
    }
    let mut chars = 0u64;
    let mut has_images = false;
    walk(body, &mut chars, &mut has_images);
    let has_tools = ["tools", "functions"].iter().any(|k| {
        body.get(*k)
            .and_then(Value::as_array)
            .is_some_and(|t| !t.is_empty())
    });
    RequestFeatures {
        model: model.to_string(),
        has_images,
        has_tools,
        context_tokens: chars / 4,
    }
}

/// Completion tokens assumed when a request sets no output limit.
pub const DEFAULT_OUTPUT_TOKENS: u64 = 1024;
/// Most completion tokens counted for an estimate, whatever the limit.
pub const MAX_ESTIMATED_OUTPUT_TOKENS: u64 = 8192;

/// Completion tokens a request may produce, for cost estimates: its output
/// limit (`max_tokens`, `max_output_tokens`, `max_completion_tokens`,
/// Gemini `generationConfig.maxOutputTokens`) capped at
/// [`MAX_ESTIMATED_OUTPUT_TOKENS`], else [`DEFAULT_OUTPUT_TOKENS`].
pub fn output_token_estimate(body: &Value) -> u64 {
    ["max_tokens", "max_output_tokens", "max_completion_tokens"]
        .iter()
        .find_map(|k| body.get(*k).and_then(Value::as_u64))
        .or_else(|| {
            body.get("generationConfig")
                .and_then(|g| g.get("maxOutputTokens"))
                .and_then(Value::as_u64)
        })
        .map_or(DEFAULT_OUTPUT_TOKENS, |n| {
            n.min(MAX_ESTIMATED_OUTPUT_TOKENS)
        })
}

#[cfg(test)]
thread_local! {
    /// Full walks of a request body on this thread (CCS-1107 tests).
    pub(crate) static BODY_WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Compiles a model pattern: `/regex/` or a glob; case-insensitive.
pub fn compile_pattern(pattern: &str) -> Result<regex::Regex, String> {
    let pattern = pattern.trim();
    let source = if pattern.len() >= 2 && pattern.starts_with('/') && pattern.ends_with('/') {
        pattern[1..pattern.len() - 1].to_string()
    } else {
        let mut re = String::from("^");
        for c in pattern.chars() {
            match c {
                '*' => re.push_str(".*"),
                '?' => re.push('.'),
                c => re.push_str(&regex::escape(&c.to_string())),
            }
        }
        re.push('$');
        re
    };
    regex::RegexBuilder::new(&source)
        .case_insensitive(true)
        .size_limit(1 << 20)
        .build()
        .map_err(|e| format!("invalid model pattern {pattern:?}: {e}"))
}

/// The model patterns of a routing policy, compiled once into the routing
/// snapshot (CCS-1108: no global regex cache and lock on the request path).
#[derive(Debug, Default, Clone)]
pub struct RulePatterns {
    compiled: std::collections::HashMap<String, Option<regex::Regex>>,
}

impl RulePatterns {
    /// Compiles every model pattern of `rules` (invalid ones never match).
    pub fn compile<'a>(rules: impl IntoIterator<Item = &'a RoutingRule>) -> Self {
        let compiled = rules
            .into_iter()
            .filter_map(|rule| rule.when.model.as_ref())
            .map(|pattern| (pattern.clone(), compile_pattern(pattern).ok()))
            .collect();
        Self { compiled }
    }

    /// Whether `model` matches `pattern`; a pattern compiled elsewhere is
    /// compiled on the spot (previews, tests).
    fn matches(&self, pattern: &str, model: &str) -> bool {
        match self.compiled.get(pattern) {
            Some(re) => re.as_ref().is_some_and(|re| re.is_match(model)),
            None => compile_pattern(pattern).is_ok_and(|re| re.is_match(model)),
        }
    }
}

impl RuleMatch {
    pub fn matches(&self, features: &RequestFeatures, now: &chrono::NaiveDateTime) -> bool {
        self.matches_with(features, now, &RulePatterns::default())
    }

    /// [`Self::matches`] with precompiled model patterns.
    pub fn matches_with(
        &self,
        features: &RequestFeatures,
        now: &chrono::NaiveDateTime,
        patterns: &RulePatterns,
    ) -> bool {
        if let Some(pattern) = &self.model {
            if !patterns.matches(pattern, &features.model) {
                return false;
            }
        }
        if self.has_images.is_some_and(|v| v != features.has_images)
            || self.has_tools.is_some_and(|v| v != features.has_tools)
            || self
                .min_context_tokens
                .is_some_and(|min| features.context_tokens < min)
            || self
                .max_context_tokens
                .is_some_and(|max| features.context_tokens > max)
        {
            return false;
        }
        self.time_window.as_ref().is_none_or(|w| w.contains(now))
    }

    /// Human form of the conditions, for explanations.
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(m) = &self.model {
            parts.push(format!("model {m}"));
        }
        if let Some(v) = self.has_images {
            parts.push(if v { "images" } else { "no images" }.to_string());
        }
        if let Some(v) = self.has_tools {
            parts.push(if v { "tools" } else { "no tools" }.to_string());
        }
        if let Some(v) = self.min_context_tokens {
            parts.push(format!("context ≥ {v}"));
        }
        if let Some(v) = self.max_context_tokens {
            parts.push(format!("context ≤ {v}"));
        }
        if let Some(w) = &self.time_window {
            parts.push(format!("{}–{}", w.start, w.end));
        }
        if parts.is_empty() {
            "always".to_string()
        } else {
            parts.join(", ")
        }
    }
}

/// The alias of `model`, if one is configured (case-insensitive).
pub fn resolve_alias<'a>(aliases: &'a [ModelAlias], model: &str) -> Option<&'a ModelAlias> {
    aliases
        .iter()
        .find(|a| !a.alias.trim().is_empty() && a.alias.trim().eq_ignore_ascii_case(model.trim()))
}

/// The first enabled rule matching `features` (index, rule).
#[cfg(test)]
pub fn first_match<'a>(
    rules: &'a [RoutingRule],
    features: &RequestFeatures,
    now: &chrono::NaiveDateTime,
) -> Option<(usize, &'a RoutingRule)> {
    first_match_with(rules, features, now, &RulePatterns::default())
}

/// [`first_match`] with the snapshot's precompiled patterns.
pub fn first_match_with<'a>(
    rules: &'a [RoutingRule],
    features: &RequestFeatures,
    now: &chrono::NaiveDateTime,
    patterns: &RulePatterns,
) -> Option<(usize, &'a RoutingRule)> {
    rules
        .iter()
        .enumerate()
        .find(|(_, rule)| rule.enabled && rule.when.matches_with(features, now, patterns))
}

/// Label used in explanations: `rule 3 'large'`.
pub fn rule_label(index: usize, rule: &RoutingRule) -> String {
    let name = if rule.name.trim().is_empty() {
        rule.when.describe()
    } else {
        rule.name.trim().to_string()
    };
    format!("rule {} '{name}'", index + 1)
}

/// Checks every rule's pattern and window before the policy is saved.
pub fn validate(rules: &[RoutingRule], aliases: &[ModelAlias]) -> Result<(), String> {
    for (i, rule) in rules.iter().enumerate() {
        if let Some(pattern) = &rule.when.model {
            compile_pattern(pattern).map_err(|e| format!("rule {}: {e}", i + 1))?;
        }
        if let Some(w) = &rule.when.time_window {
            if TimeWindow::parse(&w.start).is_none() || TimeWindow::parse(&w.end).is_none() {
                return Err(format!("rule {}: time window must be HH:MM", i + 1));
            }
            if w.days.iter().any(|d| !(1..=7).contains(d)) {
                return Err(format!("rule {}: days are 1 (Monday) … 7", i + 1));
            }
        }
        if rule.model.as_deref().is_some_and(|m| m.trim().is_empty()) {
            return Err(format!("rule {}: empty outbound model", i + 1));
        }
    }
    for alias in aliases {
        if alias.alias.trim().is_empty() || alias.model.trim().is_empty() {
            return Err("aliases need a name and a model".to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(h: u32, m: u32, weekday_offset: u32) -> chrono::NaiveDateTime {
        // 2026-06-01 is a Monday.
        chrono::NaiveDate::from_ymd_opt(2026, 6, 1 + weekday_offset)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }

    fn rule(name: &str, when: RuleMatch) -> RoutingRule {
        RoutingRule {
            name: name.into(),
            enabled: true,
            when,
            providers: vec![],
            model: None,
            api_format: None,
            strategy: None,
            priority: None,
        }
    }

    fn features(model: &str) -> RequestFeatures {
        RequestFeatures {
            model: model.into(),
            ..Default::default()
        }
    }

    /// CCS-1005 AC: a 1 MB base64 image and 100 words estimate under 5k
    /// tokens in every request format, and a long-context rule does not
    /// match the request.
    #[test]
    fn base64_payloads_count_as_a_fixed_cost() {
        let image = "A".repeat(1024 * 1024);
        let words = "word ".repeat(100);
        let bodies = [
            // Anthropic
            json!({"messages": [{"role": "user", "content": [
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": image}},
                {"type": "document", "source": {"type": "base64", "media_type": "application/pdf", "data": image}},
                {"type": "text", "text": words}
            ]}]}),
            // OpenAI Chat
            json!({"messages": [{"role": "user", "content": [
                {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{image}")}},
                {"type": "file", "file": {"file_data": format!("data:application/pdf;base64,{image}")}},
                {"type": "text", "text": words}
            ]}]}),
            // OpenAI Responses
            json!({"input": [{"role": "user", "content": [
                {"type": "input_image", "image_url": format!("data:image/jpeg;base64,{image}")},
                {"type": "input_text", "text": words}
            ]}]}),
            // Gemini
            json!({"contents": [{"role": "user", "parts": [
                {"inlineData": {"mimeType": "image/png", "data": image}},
                {"text": words}
            ]}]}),
        ];
        let long_context = rule(
            "long",
            RuleMatch {
                min_context_tokens: Some(100_000),
                ..Default::default()
            },
        );
        for body in &bodies {
            let f = features_of("m", body);
            assert!(f.has_images, "{f:?}");
            assert!(
                f.context_tokens < 5_000,
                "{} tokens for {}",
                f.context_tokens,
                &body.to_string()[..60]
            );
            assert!(f.context_tokens >= 100, "text still counts");
            assert!(!long_context.when.matches(&f, &at(12, 0, 0)));
            assert!(crate::proxy::routing::limits::estimate_request_tokens(body) < 5_000);
        }
        // Text that merely looks like a data field is still text.
        let plain = json!({"messages": [{"role": "user", "content": "data: x".repeat(1000)}]});
        assert!(features_of("m", &plain).context_tokens >= 1_000);
    }

    #[test]
    fn globs_and_regexes_match_case_insensitively() {
        let re = compile_pattern("*large*").unwrap();
        assert!(re.is_match("Model-LARGE-4"));
        assert!(!re.is_match("model-small"));
        let re = compile_pattern("model-?").unwrap();
        assert!(re.is_match("model-a"));
        assert!(!re.is_match("model-ab"));
        let re = compile_pattern("/^model-(a|b)$/").unwrap();
        assert!(re.is_match("model-b"));
        assert!(!re.is_match("model-c"));
        assert!(compile_pattern("/(/").is_err());
        // Dots are literal in globs.
        assert!(!compile_pattern("a.b").unwrap().is_match("axb"));
    }

    #[test]
    fn first_enabled_matching_rule_wins() {
        let now = at(12, 0, 0);
        let mut rules = vec![
            rule(
                "disabled",
                RuleMatch {
                    model: Some("*".into()),
                    ..Default::default()
                },
            ),
            rule(
                "images",
                RuleMatch {
                    has_images: Some(true),
                    ..Default::default()
                },
            ),
            rule(
                "large",
                RuleMatch {
                    model: Some("*large*".into()),
                    ..Default::default()
                },
            ),
            rule("fallback", RuleMatch::default()),
        ];
        rules[0].enabled = false;
        let (i, _) = first_match(&rules, &features("x-large-1"), &now).unwrap();
        assert_eq!(i, 2);
        let mut with_image = features("x-large-1");
        with_image.has_images = true;
        assert_eq!(first_match(&rules, &with_image, &now).unwrap().0, 1);
        assert_eq!(first_match(&rules, &features("other"), &now).unwrap().0, 3);
        assert_eq!(rule_label(2, &rules[2]), "rule 3 'large'");
        assert_eq!(
            rule_label(1, &rule("", rules[1].when.clone())),
            "rule 2 'images'"
        );
    }

    #[test]
    fn context_size_and_tools_conditions() {
        let now = at(12, 0, 0);
        let long = rule(
            "long",
            RuleMatch {
                min_context_tokens: Some(1000),
                has_tools: Some(true),
                ..Default::default()
            },
        );
        let body = json!({
            "model": "m",
            "tools": [{"name": "t"}],
            "messages": [{"role": "user", "content": "x".repeat(8000)}]
        });
        let f = features_of("m", &body);
        assert!(f.has_tools);
        assert!(f.context_tokens >= 2000);
        assert!(long.when.matches(&f, &now));
        let short = features_of("m", &json!({"messages": [{"content": "hi"}]}));
        assert!(!long.when.matches(&short, &now));
    }

    #[test]
    fn image_detection_covers_every_protocol() {
        for body in [
            json!({"messages": [{"content": [{"type": "image", "source": {}}]}]}),
            json!({"messages": [{"content": [{"type": "image_url", "image_url": {}}]}]}),
            json!({"input": [{"content": [{"type": "input_image"}]}]}),
            json!({"contents": [{"parts": [{"inlineData": {"mimeType": "image/png"}}]}]}),
        ] {
            assert!(features_of("m", &body).has_images, "{body}");
        }
        assert!(!features_of("m", &json!({"messages": [{"content": "text"}]})).has_images);
    }

    #[test]
    fn time_windows_wrap_midnight_and_respect_days() {
        let w = TimeWindow {
            start: "22:00".into(),
            end: "06:00".into(),
            days: vec![1],
        };
        assert!(w.contains(&at(23, 0, 0)), "Monday 23:00");
        assert!(
            w.contains(&at(5, 0, 1)),
            "Tuesday 05:00 belongs to Monday night"
        );
        assert!(!w.contains(&at(12, 0, 0)));
        assert!(
            !w.contains(&at(23, 0, 1)),
            "Tuesday night is not in the window"
        );
        let office = TimeWindow {
            start: "09:00".into(),
            end: "17:00".into(),
            days: vec![],
        };
        assert!(office.contains(&at(9, 0, 3)));
        assert!(!office.contains(&at(17, 0, 3)));
    }

    #[test]
    fn aliases_and_validation() {
        let aliases = vec![ModelAlias {
            alias: "fast".into(),
            model: "model-b".into(),
        }];
        assert_eq!(resolve_alias(&aliases, "FAST").unwrap().model, "model-b");
        assert!(resolve_alias(&aliases, "slow").is_none());
        let mut bad = rule(
            "x",
            RuleMatch {
                model: Some("/[/".into()),
                ..Default::default()
            },
        );
        assert!(validate(std::slice::from_ref(&bad), &[]).is_err());
        bad.when.model = None;
        bad.when.time_window = Some(TimeWindow {
            start: "25:00".into(),
            end: "01:00".into(),
            days: vec![],
        });
        assert!(validate(&[bad], &[]).is_err());
        assert!(validate(&[], &aliases).is_ok());
    }
}
