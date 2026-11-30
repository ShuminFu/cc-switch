//! Rate-limit reset parsing (PX-01).
//!
//! On a 429/503 the upstream usually says when it will accept requests again.
//! Instead of counting a circuit-breaker failure, the forwarder parks the
//! provider until that time. Supported signals, in priority order:
//!
//! 1. `Retry-After`: delta seconds or an HTTP date.
//! 2. `anthropic-ratelimit-*-reset`: RFC 3339 timestamps.
//! 3. `x-ratelimit-reset-*` / `x-ratelimit-reset`: OpenAI-style durations
//!    (`1s`, `6m0s`, `20ms`, `1h2m3.5s`) or plain seconds.
//!
//! For (2) and (3), when a matching `*-remaining` header is `0` only that
//! bucket's reset counts; otherwise the latest reset wins.

use std::time::Duration;

use chrono::{DateTime, Utc};
use http::HeaderMap;

/// Upper bound for a park so a bogus header cannot disable a provider for days.
pub const MAX_PARK: Duration = Duration::from_secs(3600);
/// Lower bound: a `Retry-After: 0` still skips the provider for this request.
pub const MIN_PARK: Duration = Duration::from_secs(1);

/// Statuses that may carry a rate-limit reset.
pub fn is_rate_limit_status(status: u16) -> bool {
    matches!(status, 429 | 503)
}

/// How long to park a provider after a rate-limit response, if the headers
/// say. `None` means no usable reset hint (the breaker handles it as before).
pub fn parse_reset(headers: &HeaderMap, now: DateTime<Utc>) -> Option<Duration> {
    let raw = retry_after(headers, now).or_else(|| ratelimit_reset(headers, now))?;
    Some(raw.clamp(MIN_PARK, MAX_PARK))
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

fn retry_after(headers: &HeaderMap, now: DateTime<Utc>) -> Option<Duration> {
    let value = header_str(headers, "retry-after")?;
    if let Ok(secs) = value.parse::<f64>() {
        return (secs.is_finite() && secs >= 0.0).then(|| Duration::from_secs_f64(secs));
    }
    let at = DateTime::parse_from_rfc2822(value).ok()?;
    Some(until(at.with_timezone(&Utc), now))
}

fn until(at: DateTime<Utc>, now: DateTime<Utc>) -> Duration {
    (at - now).to_std().unwrap_or(Duration::ZERO)
}

fn ratelimit_reset(headers: &HeaderMap, now: DateTime<Utc>) -> Option<Duration> {
    let mut exhausted: Option<Duration> = None;
    let mut any: Option<Duration> = None;
    for (name, value) in headers {
        let name = name.as_str();
        let Ok(value) = value.to_str() else { continue };
        let (reset, remaining_name) = if let Some(bucket) = name
            .strip_prefix("anthropic-ratelimit-")
            .and_then(|rest| rest.strip_suffix("-reset"))
        {
            let reset = DateTime::parse_from_rfc3339(value.trim())
                .ok()
                .map(|at| until(at.with_timezone(&Utc), now));
            (reset, format!("anthropic-ratelimit-{bucket}-remaining"))
        } else if let Some(rest) = name.strip_prefix("x-ratelimit-reset") {
            let bucket = rest.trim_start_matches('-');
            let remaining = if bucket.is_empty() {
                "x-ratelimit-remaining".to_string()
            } else {
                format!("x-ratelimit-remaining-{bucket}")
            };
            (parse_duration(value), remaining)
        } else {
            continue;
        };
        let Some(reset) = reset else { continue };
        any = Some(any.map_or(reset, |d| d.max(reset)));
        if header_str(headers, &remaining_name) == Some("0") {
            exhausted = Some(exhausted.map_or(reset, |d| d.max(reset)));
        }
    }
    exhausted.or(any)
}

/// Parse `1h2m3.5s`, `6m0s`, `20ms`, `1.5s` or plain seconds (`30`).
fn parse_duration(value: &str) -> Option<Duration> {
    let value = value.trim();
    if let Ok(secs) = value.parse::<f64>() {
        return (secs.is_finite() && secs >= 0.0).then(|| Duration::from_secs_f64(secs));
    }
    let mut total = 0f64;
    let mut number = String::new();
    let mut chars = value.chars().peekable();
    let mut parsed_any = false;
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() || c == '.' {
            number.push(c);
            continue;
        }
        let n: f64 = number.parse().ok()?;
        number.clear();
        let factor = match c {
            'h' => 3600.0,
            'm' if chars.peek() == Some(&'s') => {
                chars.next();
                0.001
            }
            'm' => 60.0,
            's' => 1.0,
            _ => return None,
        };
        total += n * factor;
        parsed_any = true;
    }
    if !number.is_empty() || !parsed_any {
        return None;
    }
    Some(Duration::from_secs_f64(total))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(
                http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                http::HeaderValue::from_str(v).unwrap(),
            );
        }
        h
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn retry_after_seconds() {
        let d = parse_reset(&headers(&[("retry-after", "30")]), now()).unwrap();
        assert_eq!(d, Duration::from_secs(30));
    }

    #[test]
    fn retry_after_http_date() {
        let d = parse_reset(
            &headers(&[("retry-after", "Thu, 01 Jan 2026 00:01:00 GMT")]),
            now(),
        )
        .unwrap();
        assert_eq!(d, Duration::from_secs(60));
    }

    #[test]
    fn retry_after_zero_is_clamped_to_minimum_and_huge_to_maximum() {
        let d = parse_reset(&headers(&[("retry-after", "0")]), now()).unwrap();
        assert_eq!(d, MIN_PARK);
        let d = parse_reset(&headers(&[("retry-after", "999999")]), now()).unwrap();
        assert_eq!(d, MAX_PARK);
    }

    #[test]
    fn anthropic_reset_prefers_exhausted_bucket() {
        let h = headers(&[
            ("anthropic-ratelimit-requests-remaining", "0"),
            ("anthropic-ratelimit-requests-reset", "2026-01-01T00:00:20Z"),
            ("anthropic-ratelimit-tokens-remaining", "5000"),
            ("anthropic-ratelimit-tokens-reset", "2026-01-01T00:05:00Z"),
        ]);
        assert_eq!(parse_reset(&h, now()).unwrap(), Duration::from_secs(20));
    }

    #[test]
    fn openai_reset_durations() {
        let h = headers(&[
            ("x-ratelimit-remaining-requests", "0"),
            ("x-ratelimit-reset-requests", "6m0s"),
            ("x-ratelimit-reset-tokens", "20ms"),
        ]);
        assert_eq!(parse_reset(&h, now()).unwrap(), Duration::from_secs(360));
        assert_eq!(parse_duration("1h2m3.5s").unwrap().as_millis(), 3_723_500);
        assert_eq!(parse_duration("20ms").unwrap().as_millis(), 20);
        assert_eq!(parse_duration("12").unwrap().as_secs(), 12);
        assert!(parse_duration("soon").is_none());
        assert!(parse_duration("5x").is_none());
    }

    #[test]
    fn retry_after_wins_over_ratelimit_headers() {
        let h = headers(&[("retry-after", "5"), ("x-ratelimit-reset-requests", "60s")]);
        assert_eq!(parse_reset(&h, now()).unwrap(), Duration::from_secs(5));
    }

    #[test]
    fn no_hint_returns_none() {
        assert!(parse_reset(&headers(&[("content-type", "application/json")]), now()).is_none());
        assert!(parse_reset(&headers(&[("retry-after", "later")]), now()).is_none());
    }
}
