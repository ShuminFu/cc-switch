//! Rate-limit-aware cooldowns (CCS-704) and upstream quota state (CCS-714).
//!
//! A 429 is not a provider fault: the provider is healthy but asked us to
//! come back later. Instead of counting it toward the circuit breaker, the
//! reset time the upstream announced (`retry-after`,
//! `anthropic-ratelimit-*-reset`, `x-ratelimit-reset-*`) puts the provider
//! in a timed cooldown; the router skips it until then.
//!
//! Upstream quota signals use the same registry with
//! [`CooldownKind::QuotaExhausted`]: a successful response whose
//! `*-remaining` header reached 0, or a coding-plan / subscription tier at
//! 100 %. Those providers are *demoted* (tried last) until the reset rather
//! than skipped.

use crate::proxy::kinds::BreakerKey;
use http::HeaderMap;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Cooldown after a 429 that names no reset time.
pub const DEFAULT_RATE_LIMIT_COOLDOWN: Duration = Duration::from_secs(30);
/// Longest cooldown a header can impose.
pub const MAX_COOLDOWN: Duration = Duration::from_secs(24 * 60 * 60);

/// Why a provider is cooling down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum CooldownKind {
    /// Upstream answered 429: skipped until the reset.
    RateLimited,
    /// A quota window is used up: demoted until the reset (CCS-714).
    QuotaExhausted,
}

#[derive(Debug, Clone)]
struct Entry {
    until: Instant,
    until_epoch_ms: i64,
    kind: CooldownKind,
    /// What set it, e.g. `retry-after: 30` or `subscription five_hour 100%`.
    source: String,
}

/// A provider's active cooldown, as shown in the UI and the request log.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CooldownView {
    pub provider_id: String,
    pub kind: CooldownKind,
    pub remaining_secs: u64,
    pub until_epoch_ms: i64,
    pub source: String,
}

#[derive(Default)]
pub struct CooldownRegistry {
    entries: Mutex<HashMap<BreakerKey, Entry>>,
}

fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl CooldownRegistry {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<BreakerKey, Entry>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Puts `key` in a cooldown of `duration` (clamped to [`MAX_COOLDOWN`]).
    /// A longer existing cooldown of the same or a stronger kind is kept.
    pub fn set(&self, key: BreakerKey, duration: Duration, kind: CooldownKind, source: String) {
        let duration = duration.min(MAX_COOLDOWN);
        let until = Instant::now() + duration;
        let mut entries = self.lock();
        if let Some(existing) = entries.get(&key) {
            let stronger_or_equal =
                existing.kind == kind || existing.kind == CooldownKind::RateLimited;
            if stronger_or_equal && existing.until >= until {
                return;
            }
        }
        log::info!(
            "[Cooldown] {key} {kind:?} for {}s ({source})",
            duration.as_secs()
        );
        entries.insert(
            key,
            Entry {
                until,
                until_epoch_ms: now_epoch_ms() + duration.as_millis() as i64,
                kind,
                source,
            },
        );
    }

    /// The active cooldown of `key`, if any (expired entries are dropped).
    pub fn get(&self, key: &BreakerKey) -> Option<CooldownView> {
        let mut entries = self.lock();
        let entry = entries.get(key)?;
        let now = Instant::now();
        if entry.until <= now {
            entries.remove(key);
            return None;
        }
        Some(CooldownView {
            provider_id: key.provider.clone(),
            kind: entry.kind,
            remaining_secs: (entry.until - now).as_secs_f64().ceil() as u64,
            until_epoch_ms: entry.until_epoch_ms,
            source: entry.source.clone(),
        })
    }

    /// Instant the cooldown of `key` ends.
    pub fn until(&self, key: &BreakerKey) -> Option<Instant> {
        self.lock()
            .get(key)
            .map(|e| e.until)
            .filter(|until| *until > Instant::now())
    }

    pub fn clear(&self, key: &BreakerKey) {
        self.lock().remove(key);
    }

    /// Active cooldowns of `app`.
    pub fn list(&self, app: &str) -> Vec<CooldownView> {
        let keys: Vec<BreakerKey> = self
            .lock()
            .keys()
            .filter(|k| k.app == app)
            .cloned()
            .collect();
        let mut out: Vec<CooldownView> = keys.iter().filter_map(|k| self.get(k)).collect();
        out.sort_by(|a, b| a.provider_id.cmp(&b.provider_id));
        out
    }

    /// Drops `app`'s cooldown of a deleted provider (CCS-1003).
    pub fn forget(&self, app: &str, provider_id: &str) {
        self.lock().remove(&BreakerKey::new(app, provider_id));
    }
}

// ---------------------------------------------------------------------------
// Header parsing
// ---------------------------------------------------------------------------

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// Seconds from a header as a [`Duration`], clamped to [`MAX_COOLDOWN`]
/// (CCS-901). NaN and negative values are rejected; `inf` or an overflowing
/// value such as `1e400` clamps instead of panicking in
/// `Duration::from_secs_f64`.
fn secs_to_duration(secs: f64) -> Option<Duration> {
    if secs.is_nan() || secs < 0.0 {
        return None;
    }
    if secs >= MAX_COOLDOWN.as_secs_f64() {
        return Some(MAX_COOLDOWN);
    }
    Duration::try_from_secs_f64(secs).ok()
}

/// `retry-after`: delta seconds or an HTTP date.
fn parse_retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    if let Ok(secs) = value.parse::<f64>() {
        return secs_to_duration(secs);
    }
    let date = chrono::DateTime::parse_from_rfc2822(value).ok()?;
    until_epoch_ms(date.timestamp_millis(), now)
}

fn until_epoch_ms(target_ms: i64, now: SystemTime) -> Option<Duration> {
    let now_ms = now.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64;
    let ms = target_ms.saturating_sub(now_ms).max(0) as u64;
    Some(Duration::from_millis(ms).min(MAX_COOLDOWN))
}

/// Go-style duration (`1s`, `6m0s`, `20ms`, `1h2m3.5s`) as OpenAI sends in
/// `x-ratelimit-reset-*`.
pub fn parse_go_duration(value: &str) -> Option<Duration> {
    let mut total = 0f64;
    let mut num = String::new();
    let mut chars = value.chars().peekable();
    let mut matched = false;
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
            continue;
        }
        let mut unit = c.to_string();
        if c == 'm' && chars.peek() == Some(&'s') {
            unit.push(chars.next()?);
        }
        let n: f64 = num.parse().ok()?;
        num.clear();
        // A huge component makes `total` infinite, which `secs_to_duration`
        // clamps (CCS-901).
        total += match unit.as_str() {
            "h" => n * 3600.0,
            "m" => n * 60.0,
            "s" => n,
            "ms" => n / 1000.0,
            _ => return None,
        };
        matched = true;
    }
    if !num.is_empty() {
        // Bare number: seconds.
        total += num.parse::<f64>().ok()?;
        matched = true;
    }
    if !matched {
        return None;
    }
    secs_to_duration(total.max(0.0))
}

/// `x-ratelimit-reset` / `*-reset` values: RFC 3339 time, Go duration,
/// epoch seconds/milliseconds, or seconds from now.
fn parse_reset_value(value: &str, now: SystemTime) -> Option<Duration> {
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(value) {
        return until_epoch_ms(t.timestamp_millis(), now);
    }
    if let Ok(n) = value.parse::<f64>() {
        if n.is_nan() {
            return None;
        }
        let n = n.max(0.0);
        // `as i64` saturates, so infinity becomes a far-future epoch that
        // `until_epoch_ms` clamps.
        return if n > 1e12 {
            until_epoch_ms(n as i64, now)
        } else if n > 1e9 {
            until_epoch_ms((n * 1000.0) as i64, now)
        } else {
            secs_to_duration(n)
        };
    }
    parse_go_duration(value)
}

/// (reset header, matching remaining header) pairs of the known families.
const RESET_HEADERS: &[(&str, &str)] = &[
    (
        "anthropic-ratelimit-requests-reset",
        "anthropic-ratelimit-requests-remaining",
    ),
    (
        "anthropic-ratelimit-tokens-reset",
        "anthropic-ratelimit-tokens-remaining",
    ),
    (
        "anthropic-ratelimit-input-tokens-reset",
        "anthropic-ratelimit-input-tokens-remaining",
    ),
    (
        "anthropic-ratelimit-output-tokens-reset",
        "anthropic-ratelimit-output-tokens-remaining",
    ),
    (
        "x-ratelimit-reset-requests",
        "x-ratelimit-remaining-requests",
    ),
    ("x-ratelimit-reset-tokens", "x-ratelimit-remaining-tokens"),
    ("x-ratelimit-reset", "x-ratelimit-remaining"),
];

fn is_zero(value: Option<&str>) -> bool {
    value
        .and_then(|v| v.parse::<f64>().ok())
        .is_some_and(|n| n <= 0.0)
}

/// How long a 429 response asks us to wait, and which header said so.
/// `retry-after(-ms)` wins; otherwise the latest reset of an exhausted
/// window, otherwise the latest announced reset, otherwise
/// [`DEFAULT_RATE_LIMIT_COOLDOWN`].
pub fn rate_limit_cooldown(headers: &HeaderMap, now: SystemTime) -> (Duration, String) {
    if let Some(ms) = header(headers, "retry-after-ms").and_then(|v| v.parse::<f64>().ok()) {
        if let Some(d) = secs_to_duration((ms / 1000.0).max(0.0)) {
            return (d, format!("retry-after-ms: {ms}"));
        }
    }
    if let Some(v) = header(headers, "retry-after") {
        if let Some(d) = parse_retry_after(v, now) {
            return (d, format!("retry-after: {v}"));
        }
    }
    let mut exhausted: Option<(Duration, String)> = None;
    let mut any: Option<(Duration, String)> = None;
    for (reset, remaining) in RESET_HEADERS {
        let Some(value) = header(headers, reset) else {
            continue;
        };
        let Some(d) = parse_reset_value(value, now) else {
            continue;
        };
        let candidate = (d, format!("{reset}: {value}"));
        if is_zero(header(headers, remaining)) && exhausted.as_ref().is_none_or(|e| e.0 < d) {
            exhausted = Some(candidate.clone());
        }
        if any.as_ref().is_none_or(|e| e.0 < d) {
            any = Some(candidate);
        }
    }
    exhausted.or(any).unwrap_or((
        DEFAULT_RATE_LIMIT_COOLDOWN,
        "429 without reset header".to_string(),
    ))
}

/// CCS-714: on a successful response, a window whose `*-remaining` reached 0
/// and announced its reset — the provider is out of quota until then.
pub fn exhausted_window(headers: &HeaderMap, now: SystemTime) -> Option<(Duration, String)> {
    let mut best: Option<(Duration, String)> = None;
    for (reset, remaining) in RESET_HEADERS {
        if !is_zero(header(headers, remaining)) {
            continue;
        }
        let Some(value) = header(headers, reset) else {
            continue;
        };
        let Some(d) = parse_reset_value(value, now).filter(|d| !d.is_zero()) else {
            continue;
        };
        if best.as_ref().is_none_or(|b| b.0 < d) {
            best = Some((d, format!("{remaining}: 0, {reset}: {value}")));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(
                http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                v.parse().unwrap(),
            );
        }
        h
    }

    fn at(epoch_secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(epoch_secs)
    }

    #[test]
    fn retry_after_seconds_and_http_date() {
        let (d, source) = rate_limit_cooldown(&headers(&[("retry-after", "30")]), at(0));
        assert_eq!(d, Duration::from_secs(30));
        assert_eq!(source, "retry-after: 30");
        // 2015-10-21T07:28:00Z = 1445412480
        let (d, _) = rate_limit_cooldown(
            &headers(&[("retry-after", "Wed, 21 Oct 2015 07:28:00 GMT")]),
            at(1_445_412_480 - 90),
        );
        assert_eq!(d, Duration::from_secs(90));
        let (d, _) = rate_limit_cooldown(&headers(&[("retry-after-ms", "1500")]), at(0));
        assert_eq!(d, Duration::from_millis(1500));
    }

    #[test]
    fn anthropic_reset_of_the_exhausted_window_wins() {
        let h = headers(&[
            ("anthropic-ratelimit-requests-remaining", "10"),
            ("anthropic-ratelimit-requests-reset", "2024-01-01T00:10:00Z"),
            ("anthropic-ratelimit-tokens-remaining", "0"),
            ("anthropic-ratelimit-tokens-reset", "2024-01-01T00:01:00Z"),
        ]);
        // 2024-01-01T00:00:00Z = 1704067200
        let (d, source) = rate_limit_cooldown(&h, at(1_704_067_200));
        assert_eq!(d, Duration::from_secs(60));
        assert!(source.starts_with("anthropic-ratelimit-tokens-reset"));
    }

    #[test]
    fn openai_go_durations() {
        assert_eq!(parse_go_duration("6m0s"), Some(Duration::from_secs(360)));
        assert_eq!(parse_go_duration("20ms"), Some(Duration::from_millis(20)));
        assert_eq!(
            parse_go_duration("1h2m3.5s"),
            Some(Duration::from_secs_f64(3723.5))
        );
        assert_eq!(parse_go_duration("abc"), None);
        let h = headers(&[
            ("x-ratelimit-remaining-requests", "0"),
            ("x-ratelimit-reset-requests", "12s"),
        ]);
        assert_eq!(rate_limit_cooldown(&h, at(0)).0, Duration::from_secs(12));
    }

    #[test]
    fn non_finite_and_huge_values_clamp_instead_of_panicking() {
        for v in ["inf", "+inf", "infinity", "1e400"] {
            let (d, _) = rate_limit_cooldown(&headers(&[("retry-after", v)]), at(0));
            assert_eq!(d, MAX_COOLDOWN, "retry-after: {v}");
        }
        let (d, _) = rate_limit_cooldown(&headers(&[("retry-after-ms", "inf")]), at(0));
        assert_eq!(d, MAX_COOLDOWN);
        // NaN is ignored and falls through to the default.
        let (d, _) = rate_limit_cooldown(&headers(&[("retry-after", "NaN")]), at(0));
        assert_eq!(d, DEFAULT_RATE_LIMIT_COOLDOWN);
        assert_eq!(
            parse_go_duration("99999999999999999999h"),
            Some(MAX_COOLDOWN)
        );
        let out = headers(&[
            ("x-ratelimit-remaining-tokens", "0"),
            ("x-ratelimit-reset-tokens", "1e400"),
        ]);
        assert_eq!(exhausted_window(&out, at(0)).unwrap().0, MAX_COOLDOWN);
        let out = headers(&[
            ("x-ratelimit-remaining", "0"),
            ("x-ratelimit-reset", "99999999999999999999h"),
        ]);
        assert_eq!(exhausted_window(&out, at(0)).unwrap().0, MAX_COOLDOWN);
    }

    /// Deterministic xorshift64* so the property test is reproducible.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
            items[(self.next() % items.len() as u64) as usize]
        }
    }

    /// CCS-901 property: no header value, however hostile, panics the
    /// parsers, and every duration they produce is within `MAX_COOLDOWN`.
    #[test]
    fn random_header_values_never_panic() {
        const PIECES: &[&str] = &[
            "0",
            "1",
            "9",
            ".",
            "-",
            "+",
            "e",
            "E",
            "400",
            "inf",
            "nan",
            "h",
            "m",
            "s",
            "ms",
            "us",
            " ",
            "T",
            ":",
            "Z",
            "99999999999999999999",
            "1e308",
            "-0",
            "Wed, 21 Oct",
            "2024-01-01T00:00:00Z",
            "\u{00e9}",
        ];
        const NAMES: &[&str] = &[
            "retry-after",
            "retry-after-ms",
            "x-ratelimit-reset-tokens",
            "anthropic-ratelimit-tokens-reset",
        ];
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..20_000 {
            let len = 1 + rng.next() % 6;
            let value: String = (0..len).map(|_| rng.pick(PIECES)).collect();
            assert!(parse_go_duration(&value).is_none_or(|d| d <= MAX_COOLDOWN));
            let Ok(hv) = http::HeaderValue::from_str(&value) else {
                continue;
            };
            let mut h = HeaderMap::new();
            h.insert(rng.pick(NAMES), hv.clone());
            h.insert("x-ratelimit-remaining", "0".parse().unwrap());
            h.insert("x-ratelimit-reset", hv);
            let (d, _) = rate_limit_cooldown(&h, at(1_704_067_200));
            assert!(d <= MAX_COOLDOWN, "{value}");
            if let Some((d, _)) = exhausted_window(&h, at(1_704_067_200)) {
                assert!(d <= MAX_COOLDOWN, "{value}");
            }
        }
    }

    #[test]
    fn missing_headers_use_the_default() {
        let (d, _) = rate_limit_cooldown(&HeaderMap::new(), at(0));
        assert_eq!(d, DEFAULT_RATE_LIMIT_COOLDOWN);
    }

    #[test]
    fn exhausted_window_needs_remaining_zero() {
        let ok = headers(&[
            ("x-ratelimit-remaining-tokens", "5"),
            ("x-ratelimit-reset-tokens", "1m"),
        ]);
        assert!(exhausted_window(&ok, at(0)).is_none());
        let out = headers(&[
            ("x-ratelimit-remaining-tokens", "0"),
            ("x-ratelimit-reset-tokens", "1m"),
        ]);
        assert_eq!(
            exhausted_window(&out, at(0)).unwrap().0,
            Duration::from_secs(60)
        );
    }

    #[test]
    fn registry_expires_and_keeps_the_longer_cooldown() {
        let reg = CooldownRegistry::default();
        let key = BreakerKey::new("claude", "a");
        reg.set(
            key.clone(),
            Duration::from_secs(30),
            CooldownKind::RateLimited,
            "x".into(),
        );
        reg.set(
            key.clone(),
            Duration::from_secs(5),
            CooldownKind::RateLimited,
            "y".into(),
        );
        let view = reg.get(&key).unwrap();
        assert_eq!(view.source, "x");
        assert!(view.remaining_secs >= 29 && view.remaining_secs <= 30);
        reg.set(
            key.clone(),
            Duration::from_millis(0),
            CooldownKind::RateLimited,
            "z".into(),
        );
        assert_eq!(reg.list("claude").len(), 1);
        reg.clear(&key);
        assert!(reg.get(&key).is_none());
    }

    /// Property tests of the header parsers (CCS-1403). `PROPTEST_CASES`
    /// raises the case count, as in `crate::property_tests`.
    mod props {
        use super::*;
        use proptest::prelude::*;

        const NOW: u64 = 1_704_067_200;

        fn config() -> ProptestConfig {
            ProptestConfig {
                cases: std::env::var("PROPTEST_CASES")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(256),
                ..ProptestConfig::default()
            }
        }

        /// How a reset `secs` from now is written.
        #[derive(Debug, Clone, Copy)]
        enum Encoding {
            Seconds,
            GoDuration,
            EpochSeconds,
            EpochMillis,
            Rfc3339,
            Past,
        }

        fn encode(secs: u64, encoding: Encoding) -> String {
            match encoding {
                Encoding::Seconds => secs.to_string(),
                Encoding::GoDuration => {
                    format!("{}h{}m{}s", secs / 3600, secs % 3600 / 60, secs % 60)
                }
                Encoding::EpochSeconds => (NOW + secs).to_string(),
                Encoding::EpochMillis => ((NOW + secs) * 1000).to_string(),
                Encoding::Rfc3339 => chrono::DateTime::from_timestamp((NOW + secs) as i64, 0)
                    .unwrap()
                    .to_rfc3339(),
                // Still an epoch (> 1e9), but `secs` in the past.
                Encoding::Past => (NOW - secs).to_string(),
            }
        }

        /// The duration a parser must read from `encode(secs, encoding)`.
        fn expected(secs: u64, encoding: Encoding) -> Duration {
            match encoding {
                Encoding::Past => Duration::ZERO,
                _ => Duration::from_secs(secs).min(MAX_COOLDOWN),
            }
        }

        fn encoding() -> impl Strategy<Value = Encoding> {
            prop_oneof![
                Just(Encoding::Seconds),
                Just(Encoding::GoDuration),
                Just(Encoding::EpochSeconds),
                Just(Encoding::EpochMillis),
                Just(Encoding::Rfc3339),
                Just(Encoding::Past),
            ]
        }

        /// One rate-limit family's headers: the reset (seconds, encoding)
        /// and the remaining count (`None`: header absent).
        type Family = Option<(u64, Encoding, Option<u32>)>;

        fn families() -> impl Strategy<Value = Vec<Family>> {
            prop::collection::vec(
                prop::option::of((
                    0u64..200_000,
                    encoding(),
                    prop::option::of(prop_oneof![Just(0u32), 1u32..1_000]),
                )),
                RESET_HEADERS.len(),
            )
        }

        fn to_headers(families: &[Family]) -> HeaderMap {
            let mut h = HeaderMap::new();
            for ((reset, remaining), family) in RESET_HEADERS.iter().zip(families) {
                if let Some((secs, encoding, left)) = family {
                    h.insert(*reset, encode(*secs, *encoding).parse().unwrap());
                    if let Some(left) = left {
                        h.insert(*remaining, left.to_string().parse().unwrap());
                    }
                }
            }
            h
        }

        fn longest(items: impl Iterator<Item = Duration>) -> Option<Duration> {
            items.max()
        }

        proptest! {
            #![proptest_config(config())]

            /// Without retry headers the cooldown is the longest reset of
            /// an exhausted window, else the longest reset, else the
            /// default; `exhausted_window` is the longest non-zero reset of
            /// an exhausted window.
            #[test]
            fn reset_headers_follow_the_model(families in families()) {
                let h = to_headers(&families);
                let all: Vec<(Duration, bool)> = families
                    .iter()
                    .flatten()
                    .map(|(secs, enc, left)| (expected(*secs, *enc), *left == Some(0)))
                    .collect();
                let exhausted = longest(all.iter().filter(|(_, x)| *x).map(|(d, _)| *d));
                let any = longest(all.iter().map(|(d, _)| *d));
                let (d, source) = rate_limit_cooldown(&h, at(NOW));
                prop_assert_eq!(d, exhausted.or(any).unwrap_or(DEFAULT_RATE_LIMIT_COOLDOWN));
                if all.is_empty() {
                    prop_assert_eq!(source, "429 without reset header");
                } else {
                    prop_assert!(source.contains("reset"), "{}", source);
                }
                let window = exhausted_window(&h, at(NOW)).map(|(d, _)| d);
                let nonzero = longest(
                    all.iter().filter(|(d, x)| *x && !d.is_zero()).map(|(d, _)| *d),
                );
                prop_assert_eq!(window, nonzero);
            }

            /// `retry-after-ms` wins over `retry-after`, which wins over
            /// every reset header.
            #[test]
            fn retry_after_wins(
                families in families(),
                secs in 0u64..200_000,
                ms in prop::option::of(0u64..100_000_000),
            ) {
                let mut h = to_headers(&families);
                h.insert("retry-after", secs.to_string().parse().unwrap());
                if let Some(ms) = ms {
                    h.insert("retry-after-ms", ms.to_string().parse().unwrap());
                }
                let (d, source) = rate_limit_cooldown(&h, at(NOW));
                match ms {
                    Some(ms) => {
                        let want = Duration::from_millis(ms).min(MAX_COOLDOWN);
                        prop_assert!(d.abs_diff(want) < Duration::from_micros(1), "{:?} {:?}", d, want);
                        prop_assert_eq!(source, format!("retry-after-ms: {ms}"));
                    }
                    None => {
                        prop_assert_eq!(d, Duration::from_secs(secs).min(MAX_COOLDOWN));
                        prop_assert_eq!(source, format!("retry-after: {secs}"));
                    }
                }
            }

            /// Header names are case-insensitive and values are trimmed.
            #[test]
            fn names_and_padding_do_not_matter(secs in 1u64..86_400, pad in "[ \t]{0,3}") {
                let value = format!("{pad}{secs}s{pad}");
                let mut h = HeaderMap::new();
                h.insert(
                    http::HeaderName::from_bytes(b"X-RateLimit-Reset-Tokens").unwrap(),
                    value.parse().unwrap(),
                );
                h.insert(
                    http::HeaderName::from_bytes(b"X-RATELIMIT-REMAINING-TOKENS").unwrap(),
                    "0".parse().unwrap(),
                );
                let want = Duration::from_secs(secs);
                prop_assert_eq!(rate_limit_cooldown(&h, at(NOW)).0, want);
                prop_assert_eq!(exhausted_window(&h, at(NOW)).map(|w| w.0), Some(want));
            }

            /// Arbitrary values never panic and stay within `MAX_COOLDOWN`,
            /// and an exhausted window read on success is the cooldown a
            /// 429 with the same headers would set.
            #[test]
            fn arbitrary_values_are_bounded_and_consistent(
                values in prop::collection::vec(
                    (0..RESET_HEADERS.len(), any::<bool>(), "\\PC{0,24}"),
                    0..6,
                ),
            ) {
                let mut h = HeaderMap::new();
                for (i, exhausted, value) in &values {
                    let Ok(v) = http::HeaderValue::from_str(value) else { continue };
                    let (reset, remaining) = RESET_HEADERS[*i];
                    h.insert(reset, v);
                    h.insert(remaining, if *exhausted { "0" } else { "7" }.parse().unwrap());
                }
                let (d, _) = rate_limit_cooldown(&h, at(NOW));
                prop_assert!(d <= MAX_COOLDOWN);
                if let Some((w, source)) = exhausted_window(&h, at(NOW)) {
                    prop_assert!(!w.is_zero() && w <= MAX_COOLDOWN);
                    prop_assert_eq!(w, d, "{}", source);
                }
            }
        }
    }
}
