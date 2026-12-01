//! Pure evaluation of a quota adapter over a parsed response (FEAT-15).
//!
//! Nothing here does IO. Every loop is bounded by the response or the adapter
//! (no recursion the data controls), so a response is evaluated in linear time.

use super::schema::{
    Condition, ErrorEnvelope, NumberSpec, RequestSpec, ResetFormat, ResetSpec, TextKind,
    TextTemplate, TierRule, TierSpec, Utilization,
};
use crate::services::subscription::QuotaTier;
use serde_json::Value;

/// `a.b[0].c` relative to `item`, or to `root` with a `$.` prefix.
pub(super) fn lookup<'a>(root: &'a Value, item: &'a Value, path: &str) -> Option<&'a Value> {
    let (mut cur, path) = match path.strip_prefix("$.") {
        Some(rest) => (root, rest),
        None => (item, path),
    };
    for token in path.split(['.', '[', ']']).filter(|t| !t.is_empty()) {
        cur = match token.parse::<usize>() {
            Ok(i) if cur.is_array() => cur.get(i)?,
            _ => cur.get(token)?,
        };
    }
    Some(cur)
}

/// Number or numeric string.
pub(super) fn lenient_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

pub(super) fn millis_to_iso8601(ms: i64) -> Option<String> {
    let secs = ms / 1000;
    let nsecs = ((ms % 1000) * 1_000_000) as u32;
    chrono::DateTime::from_timestamp(secs, nsecs).map(|dt| dt.to_rfc3339())
}

/// String as-is; integer seconds (< 1e12) or milliseconds; ≤ 0 is none.
fn auto_reset(value: &Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        return Some(s.to_string());
    }
    let n = value.as_i64()?;
    if n <= 0 {
        return None;
    }
    let ms = if n < 1_000_000_000_000 { n * 1000 } else { n };
    millis_to_iso8601(ms)
}

fn condition_holds(c: &Condition, root: &Value, item: &Value) -> bool {
    let v = lookup(root, item, &c.path);
    if let Some(expected) = &c.equals {
        return v == Some(expected);
    }
    if let Some(expected) = &c.not_equals {
        return v != Some(expected);
    }
    if let Some(expected) = &c.equals_ignore_case {
        return v
            .and_then(Value::as_str)
            .is_some_and(|s| s.eq_ignore_ascii_case(expected));
    }
    if let Some(expected) = c.exists {
        return v.is_some() == expected;
    }
    if let Some(threshold) = c.greater_than {
        return v.and_then(lenient_f64).is_some_and(|n| n > threshold);
    }
    false
}

fn all_hold(cs: &[Condition], root: &Value, item: &Value) -> bool {
    cs.iter().all(|c| condition_holds(c, root, item))
}

fn number(spec: &NumberSpec, root: &Value, item: &Value) -> Option<f64> {
    let read = |v: &Value| {
        if spec.strict {
            v.as_f64()
        } else {
            lenient_f64(v)
        }
    };
    let n = spec
        .path
        .paths()
        .iter()
        .find_map(|p| lookup(root, item, p).and_then(read))
        .or(spec.default)?;
    Some(match spec.scale {
        Some(scale) => n * scale,
        None => n,
    })
}

fn utilization(u: &Utilization, root: &Value, item: &Value) -> Option<f64> {
    let num = |s: &Option<NumberSpec>| s.as_ref().and_then(|s| number(s, root, item));
    if u.percent.is_some() {
        return num(&u.percent);
    }
    if u.remaining_percent.is_some() {
        return num(&u.remaining_percent).map(|r| 100.0 - r);
    }
    let limit = num(&u.limit)?;
    let used = if u.used.is_some() {
        num(&u.used)?
    } else {
        (limit - num(&u.remaining)?).max(0.0)
    };
    Some(if limit > 0.0 {
        (used / limit) * 100.0
    } else {
        0.0
    })
}

fn reset(spec: &ResetSpec, root: &Value, item: &Value) -> Option<String> {
    let read = |v: &Value| -> Option<String> {
        let add_ms = spec.add_seconds.unwrap_or(0).checked_mul(1000)?;
        match spec.format {
            ResetFormat::Auto => auto_reset(v),
            ResetFormat::Text => v.as_str().map(str::to_string),
            ResetFormat::EpochMillis => millis_to_iso8601(v.as_i64()?.checked_add(add_ms)?),
            ResetFormat::EpochSeconds => {
                millis_to_iso8601(v.as_i64()?.checked_mul(1000)?.checked_add(add_ms)?)
            }
        }
    };
    let paths = spec.path.paths();
    if spec.first_present {
        paths
            .iter()
            .find_map(|p| lookup(root, item, p))
            .and_then(read)
    } else {
        paths
            .iter()
            .find_map(|p| lookup(root, item, p).and_then(read))
    }
}

fn tier_name(spec: &TierSpec, slot: Option<&str>, root: &Value, item: &Value) -> Option<String> {
    if let Some(slot) = slot {
        return Some(slot.to_string());
    }
    if let Some(t) = &spec.tier {
        return Some(t.clone());
    }
    let lookup_spec = spec.tier_from.as_ref()?;
    let label = lookup_spec
        .path
        .paths()
        .iter()
        .find_map(|p| lookup(root, item, p).and_then(Value::as_str))
        .unwrap_or("");
    let key = if lookup_spec.ignore_case {
        label.to_lowercase()
    } else {
        label.to_string()
    };
    lookup_spec.table.get(&key).cloned()
}

fn emit(spec: &TierSpec, slot: Option<&str>, root: &Value, item: &Value, out: &mut Vec<QuotaTier>) {
    if !all_hold(&spec.when, root, item) {
        return;
    }
    let Some(name) = tier_name(spec, slot, root, item) else {
        return;
    };
    let Some(utilization) = utilization(&spec.utilization, root, item) else {
        return;
    };
    let num = |s: &Option<NumberSpec>| s.as_ref().and_then(|s| number(s, root, item));
    out.push(QuotaTier {
        name,
        utilization,
        resets_at: spec.resets_at.as_ref().and_then(|r| reset(r, root, item)),
        used_value_usd: num(&spec.used_value_usd),
        max_value_usd: num(&spec.max_value_usd),
    });
}

fn candidates<'a>(rule: &TierRule, body: &'a Value, scope: &'a Value) -> Vec<&'a Value> {
    let base: Vec<&Value> = match &rule.each {
        Some(each) => each
            .paths()
            .iter()
            .find_map(|p| lookup(body, scope, p).and_then(Value::as_array))
            .map(|a| a.iter().collect())
            .unwrap_or_default(),
        None => vec![scope],
    };
    let mut out = Vec::new();
    for item in base {
        let item = match &rule.at {
            Some(at) => match lookup(body, item, at) {
                Some(v) => v,
                None => continue,
            },
            None => item,
        };
        if all_hold(&rule.filter, body, item) {
            out.push(item);
            if rule.first {
                break;
            }
        }
    }
    out
}

fn apply_rule(rule: &TierRule, body: &Value, scope: &Value, out: &mut Vec<QuotaTier>) {
    let items = candidates(rule, body, scope);
    let Some(slots) = &rule.slots else {
        for item in items {
            for spec in &rule.emit {
                emit(spec, None, body, item, out);
            }
        }
        return;
    };

    let mut filled: Vec<Option<&Value>> = vec![None; slots.assign.len()];
    let mut rest: Vec<&Value> = Vec::new();
    for item in items {
        match slots
            .assign
            .iter()
            .position(|s| all_hold(&s.when, body, item))
        {
            Some(i) if filled[i].is_none() => filled[i] = Some(item),
            _ => rest.push(item),
        }
    }
    if let Some(order) = &slots.fallback_order {
        rest.sort_by_key(|item| {
            let key = lookup(body, item, order).and_then(Value::as_i64);
            (key.is_some(), key.unwrap_or(i64::MIN))
        });
    }
    let mut rest = rest.into_iter();
    for slot in filled.iter_mut().filter(|s| s.is_none()) {
        *slot = rest.next();
    }
    for (slot, item) in slots.assign.iter().zip(filled) {
        if let Some(item) = item {
            emit(&rule.emit[0], Some(&slot.tier), body, item, out);
        }
    }
}

/// Replace each `{name}` in one pass (a substituted value is never re-read);
/// `None` when a placeholder has no value.
pub(super) fn substitute(
    template: &str,
    mut value: impl FnMut(&str) -> Option<String>,
) -> Option<String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let close = open + rest[open..].find('}')?;
        out.push_str(&rest[..open]);
        out.push_str(&value(&rest[open + 1..close])?);
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn render(t: &TextTemplate, body: &Value, scope: &Value) -> Option<String> {
    substitute(&t.template, |name| {
        let var = t.vars.get(name)?;
        let found = lookup(body, scope, &var.path).and_then(|v| match var.kind {
            TextKind::String => v.as_str().map(|s| {
                if var.trim {
                    s.trim().to_string()
                } else {
                    s.to_string()
                }
            }),
            TextKind::Integer => v.as_i64().map(|n| n.to_string()),
            TextKind::Number => lenient_f64(v).map(|n| n.to_string()),
        });
        match found.filter(|s| !(var.non_empty && s.is_empty())) {
            Some(v) => Some(v),
            None => match var.default.as_ref()? {
                Value::String(s) => Some(s.clone()),
                other => Some(other.to_string()),
            },
        }
    })
}

/// Error object in a JSON body: `(code, message)`, both possibly empty but
/// not both.
pub(super) fn envelope_error(env: &ErrorEnvelope, body: &Value) -> Option<(String, String)> {
    let err = env.paths.iter().find_map(|p| lookup(body, body, p))?;
    let text = |p: &str| {
        lookup(body, err, p)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let (code, msg) = (text(&env.code), text(&env.message));
    if code.is_empty() && msg.is_empty() {
        None
    } else {
        Some((code, msg))
    }
}

pub(super) fn is_auth_code(env: &ErrorEnvelope, code: &str) -> bool {
    let c = code.to_lowercase();
    env.auth_code_keywords
        .iter()
        .any(|k| c.contains(k.as_str()))
}

/// Tiers and plan label from a successful response, or the business error.
pub(super) fn parse_body(
    req: &RequestSpec,
    body: &Value,
) -> Result<(Vec<QuotaTier>, Option<String>), String> {
    for rule in &req.error_when {
        if all_hold(&rule.when, body, body) {
            return Err(render(&rule.message, body, body).unwrap_or_default());
        }
    }
    let scope = match &req.root {
        Some(root) => match lookup(body, body, &root.path) {
            Some(v) => v,
            None if root.required => {
                return Err(format!("Missing '{}' field in response", root.path))
            }
            None => body,
        },
        None => body,
    };
    let mut tiers = Vec::new();
    for rule in &req.tiers {
        apply_rule(rule, body, scope, &mut tiers);
    }
    let plan = req.plan.as_ref().and_then(|p| render(p, body, scope));
    Ok((tiers, plan))
}

/// Fill `{name}` placeholders of a request template (validated beforehand).
pub(super) fn fill(template: &str, vars: &[(&str, &str)]) -> String {
    substitute(template, |name| {
        vars.iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.to_string())
    })
    .unwrap_or_default()
}
