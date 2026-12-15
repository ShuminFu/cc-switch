//! Secret redaction shared by the history, audit and share-bundle features.
//!
//! Secrets are found by field name ([`is_secret_key`]) and,
//! inside embedded config text (Codex `config` TOML), by common token shapes
//! ([`crate::session_manager::index::redact_secrets`]). Two strategies:
//!
//! * [`mask`] replaces a secret with `<redacted:xxxxxxxx>` (a short SHA-256
//!   prefix), so a diff still shows *that* a key changed without revealing it;
//! * [`strip`] blanks it, for bundles that leave the machine.
//!
//! [`fill_masked`] restores masked positions from another value (the current
//! provider), which is how a history rollback keeps today's key.

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::secrets::provider_vault;

pub const MASK_PREFIX: &str = "<redacted:";

/// Field names whose string value is free-form config text that can embed
/// credentials (Codex stores its whole `config.toml` in `config`).
const EMBEDDED_TEXT_FIELDS: &[&str] = &["config"];

/// Field names whose string values are secrets: the vault's list plus the
/// names MCP server specs use for credentials (`GITHUB_TOKEN`,
/// `Authorization` headers, `*_PASSWORD`). camelCase names are split first,
/// so `accessToken` counts as `access_token`.
pub fn is_secret_key(name: &str) -> bool {
    let n = provider_vault::normalize_field_name(name);
    provider_vault::is_secret_field(name)
        || n.ends_with("_token")
        || n.ends_with("_password")
        || n == "authorization"
        || n == "proxy_authorization"
        || n == "cookie"
}

/// [`is_secret_key`] plus typed paths whose name alone is too generic: the
/// `key` of a key-pool entry (`meta.apiKeyPool[*].key`).
fn is_secret_in(parent: Option<&str>, key: &str) -> bool {
    is_secret_key(key) || (key == "key" && parent == Some("apiKeyPool"))
}

/// Query parameters that carry credentials in URLs (`?key=`, `?token=`).
const SECRET_QUERY_PARAMS: &[&str] = &[
    "token",
    "key",
    "secret",
    "sig",
    "signature",
    "auth",
    "access_token",
    "api_key",
    "apikey",
    "password",
];

fn is_secret_query_param(name: &str) -> bool {
    let n = provider_vault::normalize_field_name(name);
    SECRET_QUERY_PARAMS.contains(&n.as_str()) || is_secret_key(name)
}

/// A command-line flag that takes a secret as its value (`--api-key`,
/// `-token`, `--client-secret`, `--db-password`).
fn is_secret_flag(flag: &str) -> bool {
    let name = flag
        .strip_prefix("--")
        .or_else(|| flag.strip_prefix('-'))
        .unwrap_or("");
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && ["key", "token", "secret", "password"]
            .iter()
            .any(|s| name.to_ascii_lowercase().ends_with(s))
}

fn short_hash(secret: &str) -> String {
    let digest = Sha256::digest(secret.as_bytes());
    digest[..4].iter().map(|b| format!("{b:02x}")).collect()
}

pub fn mask_secret(secret: &str) -> String {
    format!("{MASK_PREFIX}{}>", short_hash(secret))
}

pub fn is_masked(value: &str) -> bool {
    value.starts_with(MASK_PREFIX) && value.ends_with('>')
}

/// A string with a mask marker anywhere in it (`--api-key=<redacted:…>`,
/// `https://h/?token=<redacted:…>`).
fn contains_mask(value: &str) -> bool {
    value.contains(MASK_PREFIX)
}

/// Legacy literal used by history snapshots of embedded config text before
/// markers were embedded there; treated as an unknown marker on restore.
const LEGACY_REDACTED: &str = "[REDACTED]";

/// State of one redaction pass: the replacement, how many secrets were
/// replaced, the JSON pointer being visited and the pointers of strings that
/// hold a blank secret part (a stripped `?key=`, `--token=` or flag value).
struct Ctx<'a> {
    replace: &'a dyn Fn(&str) -> String,
    count: usize,
    pointer: String,
    blank: Vec<String>,
    /// When set, blank parts are replaced with this instead of kept blank.
    blank_fill: Option<&'a str>,
}

impl<'a> Ctx<'a> {
    fn new(replace: &'a dyn Fn(&str) -> String) -> Self {
        Self {
            replace,
            count: 0,
            pointer: String::new(),
            blank: Vec::new(),
            blank_fill: None,
        }
    }

    /// Replace one secret part of a larger string; masked and vault
    /// placeholder values are kept, empty ones are recorded as blank.
    fn part(&mut self, part: &str) -> String {
        if part.is_empty() {
            if self.blank.last() != Some(&self.pointer) {
                self.blank.push(self.pointer.clone());
            }
            return self.blank_fill.unwrap_or_default().to_string();
        }
        if is_masked(part) || provider_vault::placeholder_ref(part).is_some() {
            return part.to_string();
        }
        self.count += 1;
        (self.replace)(part)
    }

    fn enter(&mut self, segment: &str) -> usize {
        let len = self.pointer.len();
        self.pointer.push('/');
        self.pointer
            .push_str(&segment.replace('~', "~0").replace('/', "~1"));
        len
    }

    fn leave(&mut self, len: usize) {
        self.pointer.truncate(len);
    }
}

/// Redact the password of `scheme://user:pass@host` and the values of
/// credential query parameters. Returns `None` when `s` is not a URL or
/// nothing changed.
fn redact_url(s: &str, ctx: &mut Ctx) -> Option<String> {
    let scheme_end = s.find("://")?;
    if scheme_end == 0
        || s.chars().any(char::is_whitespace)
        || !s[..scheme_end]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return None;
    }
    let rest_start = scheme_end + 3;
    let rest = &s[rest_start..];
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..auth_end];
    let mut out = String::with_capacity(s.len());
    out.push_str(&s[..rest_start]);
    match authority.rfind('@') {
        Some(at) => {
            let userinfo = &authority[..at];
            match userinfo.split_once(':') {
                Some((user, pass)) => {
                    out.push_str(user);
                    out.push(':');
                    out.push_str(&ctx.part(pass));
                }
                None => out.push_str(userinfo),
            }
            out.push_str(&authority[at..]);
        }
        None => out.push_str(authority),
    }
    let tail = &rest[auth_end..];
    let (before_frag, frag) = match tail.find('#') {
        Some(i) => (&tail[..i], &tail[i..]),
        None => (tail, ""),
    };
    match before_frag.split_once('?') {
        Some((path, query)) => {
            out.push_str(path);
            out.push('?');
            let params: Vec<String> = query
                .split('&')
                .map(|pair| match pair.split_once('=') {
                    Some((name, value)) if is_secret_query_param(name) => {
                        format!("{name}={}", ctx.part(value))
                    }
                    _ => pair.to_string(),
                })
                .collect();
            out.push_str(&params.join("&"));
        }
        None => out.push_str(before_frag),
    }
    out.push_str(frag);
    (out != s).then_some(out)
}

/// Redact the secret values inside config text (Codex `config` TOML), value
/// only, so masked text keeps refillable markers.
fn redact_text(s: &str, ctx: &mut Ctx) -> Option<String> {
    let ranges = crate::session_manager::index::secret_value_ranges(s);
    if ranges.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    for r in ranges {
        out.push_str(&s[at..r.start]);
        out.push_str(&ctx.part(&s[r.clone()]));
        at = r.end;
    }
    out.push_str(&s[at..]);
    (out != s).then_some(out)
}

/// Redact one argument that does not follow a secret flag: `--flag=VALUE`,
/// `NAME=VALUE` with a secret `NAME`, credentials in URLs and known token
/// shapes. Returns `None` when nothing changed.
fn redact_arg(s: &str, ctx: &mut Ctx) -> Option<String> {
    if let Some((name, value)) = s.split_once('=') {
        if is_secret_flag(name) || (!name.starts_with('-') && is_secret_key(name)) {
            return Some(format!("{name}={}", ctx.part(value)));
        }
    }
    if let Some(cleaned) = redact_url(s, ctx) {
        return Some(cleaned);
    }
    if !contains_mask(s) && crate::session_manager::index::redact_secrets(s) != *s {
        return Some(ctx.part(s));
    }
    None
}

/// Redact secrets inside one command-line argument list (MCP `args`):
/// the value after a secret flag plus everything [`redact_arg`] finds.
fn redact_args(items: &mut [Value], ctx: &mut Ctx) {
    let mut value_is_secret = false;
    for (i, item) in items.iter_mut().enumerate() {
        let Value::String(s) = item else {
            value_is_secret = false;
            continue;
        };
        let len = ctx.enter(&i.to_string());
        if std::mem::take(&mut value_is_secret) && !s.starts_with('-') {
            *s = ctx.part(s);
        } else if is_secret_flag(s) {
            value_is_secret = true;
        } else if let Some(cleaned) = redact_arg(s, ctx) {
            *s = cleaned;
        }
        ctx.leave(len);
    }
}

fn walk(value: &mut Value, parent: Option<&str>, ctx: &mut Ctx) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                let len = ctx.enter(key);
                match child {
                    Value::String(s) if is_secret_in(parent, key) => *s = ctx.part(s),
                    Value::String(s) if EMBEDDED_TEXT_FIELDS.contains(&key.as_str()) => {
                        if let Some(cleaned) = redact_text(s, ctx) {
                            *s = cleaned;
                        }
                    }
                    Value::String(s) => {
                        if let Some(cleaned) = redact_url(s, ctx) {
                            *s = cleaned;
                        }
                    }
                    Value::Array(items) if key == "args" => redact_args(items, ctx),
                    _ => walk(child, Some(key), ctx),
                }
                ctx.leave(len);
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter_mut().enumerate() {
                let len = ctx.enter(&i.to_string());
                walk(v, parent, ctx);
                ctx.leave(len);
            }
        }
        _ => {}
    }
}

/// Replace every secret with a short, non-reversible marker. Returns the
/// masked value and the number of secrets found.
pub fn mask(value: &Value) -> (Value, usize) {
    let mut out = value.clone();
    let mut ctx = Ctx::new(&mask_secret);
    walk(&mut out, None, &mut ctx);
    (out, ctx.count)
}

/// Blank every secret (vault placeholders are blanked too: they mean nothing
/// on another device). Returns the stripped value and the number of secrets.
pub fn strip(value: &Value) -> (Value, usize) {
    let mut out = value.clone();
    let mut count = 0;
    strip_placeholders(&mut out, &mut count);
    let mut ctx = Ctx::new(&|_| String::new());
    walk(&mut out, None, &mut ctx);
    (out, count + ctx.count)
}

fn strip_placeholders(value: &mut Value, count: &mut usize) {
    match value {
        Value::String(s) if provider_vault::placeholder_ref(s).is_some() => {
            s.clear();
            *count += 1;
        }
        Value::Object(map) => map.values_mut().for_each(|v| strip_placeholders(v, count)),
        Value::Array(items) => items.iter_mut().for_each(|v| strip_placeholders(v, count)),
        _ => {}
    }
}

/// JSON pointers of blank secrets (what a recipient must fill in): blank
/// secret fields and strings with a blank secret part (`["--api-key", ""]`,
/// `https://relay/v1?key=`, `token = ""` in config text).
pub fn missing_secret_pointers(value: &Value) -> Vec<String> {
    let mut probe = value.clone();
    let mut ctx = Ctx::new(&|s| s.to_string());
    walk(&mut probe, None, &mut ctx);
    ctx.blank
}

/// How a string at `pointer` is redacted, from its position.
#[derive(Clone, Copy, PartialEq)]
enum StrKind {
    /// A whole secret field.
    Field,
    /// One MCP argument.
    Arg,
    /// Embedded config text.
    Text,
    /// Any other string (URLs).
    Url,
}

fn kind_at(root: &Value, pointer: &str) -> StrKind {
    let Some((parent_ptr, last)) = pointer.rsplit_once('/') else {
        return StrKind::Url;
    };
    let last = last.replace("~1", "/").replace("~0", "~");
    let (grand_ptr, parent_seg) = parent_ptr.rsplit_once('/').unwrap_or(("", ""));
    let parent_seg = parent_seg.replace("~1", "/").replace("~0", "~");
    if let Some(Value::Array(args)) = root.pointer(parent_ptr).filter(|_| parent_seg == "args") {
        // The value after a secret flag is a secret as a whole.
        let after_flag = last
            .parse::<usize>()
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| args.get(i))
            .and_then(Value::as_str)
            .is_some_and(is_secret_flag);
        return if after_flag {
            StrKind::Field
        } else {
            StrKind::Arg
        };
    }
    if EMBEDDED_TEXT_FIELDS.contains(&last.as_str()) {
        return StrKind::Text;
    }
    // The secret-ness of a field depends on its parent's name (key pools).
    let parent_name = if root.pointer(parent_ptr).is_some_and(Value::is_array) {
        grand_ptr
            .rsplit_once('/')
            .map(|(_, s)| s.replace("~1", "/").replace("~0", "~"))
    } else {
        Some(parent_seg)
    };
    if is_secret_in(parent_name.as_deref(), &last) {
        StrKind::Field
    } else {
        StrKind::Url
    }
}

/// Run one redaction of `s` as a string of `kind` with a recording
/// replacement, and return each secret part with the text before it.
fn secret_parts(s: &str, kind: StrKind) -> Vec<(String, String)> {
    const OPEN: char = '\u{1}';
    const CLOSE: char = '\u{2}';
    if s.contains(OPEN) || s.contains(CLOSE) {
        return Vec::new();
    }
    let wrap = |p: &str| format!("{OPEN}{p}{CLOSE}");
    let mut ctx = Ctx::new(&wrap);
    let tagged = redact_str(s, kind, &mut ctx).unwrap_or_default();
    let mut parts = Vec::new();
    let mut prefix = String::new();
    let mut rest = tagged.as_str();
    while let Some(open) = rest.find(OPEN) {
        prefix.push_str(&rest[..open]);
        let after = &rest[open + OPEN.len_utf8()..];
        let Some(close) = after.find(CLOSE) else {
            break;
        };
        let part = &after[..close];
        parts.push((prefix.clone(), part.to_string()));
        prefix.push_str(part);
        rest = &after[close + CLOSE.len_utf8()..];
    }
    parts
}

/// Where a secret part sits: the text before it on its line, after the last
/// URL delimiter (`key=` for `?key=`, `user:` for a userinfo password,
/// `--token=` for a flag, `api_token = "` for a TOML assignment).
fn part_context(prefix: &str) -> &str {
    let line = prefix.rsplit('\n').next().unwrap_or("");
    let start = line.rfind(['?', '&', '/']).map_or(0, |i| i + 1);
    line[start..].trim_start()
}

/// Markers (and, in config text, legacy `[REDACTED]`) in `s`, as byte ranges.
fn marker_ranges(s: &str, legacy: bool) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < s.len() {
        let next_mask = s[at..].find(MASK_PREFIX).map(|i| at + i);
        let next_legacy = legacy
            .then(|| s[at..].find(LEGACY_REDACTED).map(|i| at + i))
            .flatten();
        let (start, end) = match (next_mask, next_legacy) {
            (Some(m), l) if l.is_none_or(|l| m <= l) => match s[m..].find('>') {
                Some(e) => (m, m + e + 1),
                None => break,
            },
            (_, Some(l)) => (l, l + LEGACY_REDACTED.len()),
            _ => break,
        };
        out.push(start..end);
        at = end;
    }
    out
}

/// Refill the markers embedded in `s` (a URL, argument or config text) from
/// the secret parts of `src`: the part with the same secret (same marker)
/// first, then the part at the same place (same query parameter, userinfo,
/// flag or assignment). The rest of `s` is kept. Returns false when a marker
/// had no counterpart and was blanked.
fn refill_embedded(s: &mut String, src: Option<&str>, kind: StrKind) -> bool {
    let mut parts: Vec<Option<(String, String)>> = src
        .map(|v| secret_parts(v, kind))
        .unwrap_or_default()
        .into_iter()
        .map(|(prefix, part)| Some((part_context(&prefix).to_string(), part)))
        .collect();
    let mut complete = true;
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    for r in marker_ranges(s, kind == StrKind::Text) {
        let marker = &s[r.clone()];
        let context = part_context(&s[..r.start]);
        let by_hash = parts
            .iter()
            .position(|p| p.as_ref().is_some_and(|(_, v)| mask_secret(v) == marker));
        let by_place = || {
            parts
                .iter()
                .position(|p| p.as_ref().is_some_and(|(c, _)| c == context))
        };
        out.push_str(&s[at..r.start]);
        match by_hash.or_else(by_place).and_then(|i| parts[i].take()) {
            Some((_, value)) => out.push_str(&value),
            None => complete = false,
        }
        at = r.end;
    }
    out.push_str(&s[at..]);
    *s = out;
    complete
}

/// Replace masked markers in `target` with the value at the same position of
/// `source`. A whole masked value takes the source value; a marker embedded
/// in a URL, argument or config text takes only the matching secret part
/// (see [`refill_embedded`]), so the snapshot's host, path and flags stay.
/// Markers without a counterpart become empty. Returns the pointers that
/// could not be filled.
pub fn fill_masked(target: &mut Value, source: Option<&Value>) -> Vec<String> {
    fn go(
        target: &mut Value,
        root: &Value,
        source: Option<&Value>,
        pointer: &str,
        missing: &mut Vec<String>,
    ) {
        match target {
            Value::String(s) if is_masked(s) => match source.and_then(|src| src.pointer(pointer)) {
                Some(Value::String(v)) if !v.is_empty() => *s = v.clone(),
                _ => {
                    s.clear();
                    missing.push(pointer.to_string());
                }
            },
            Value::String(s) => {
                let kind = kind_at(root, pointer);
                let legacy = kind == StrKind::Text && s.contains(LEGACY_REDACTED);
                if !contains_mask(s) && !legacy {
                    return;
                }
                let src = source
                    .and_then(|src| src.pointer(pointer))
                    .and_then(Value::as_str);
                if !refill_embedded(s, src, kind) {
                    missing.push(pointer.to_string());
                }
            }
            Value::Object(map) => {
                for (k, v) in map.iter_mut() {
                    let child = format!("{pointer}/{}", k.replace('~', "~0").replace('/', "~1"));
                    go(v, root, source, &child, missing);
                }
            }
            Value::Array(items) => {
                for (i, v) in items.iter_mut().enumerate() {
                    go(v, root, source, &format!("{pointer}/{i}"), missing);
                }
            }
            _ => {}
        }
    }
    let root = target.clone();
    let mut missing = Vec::new();
    go(target, &root, source, "", &mut missing);
    missing
}

/// Fill the blank secret at `pointer` (one of [`missing_secret_pointers`]):
/// with `typed` (a whole secret field takes it as is; a string with blank
/// secret parts gets it in each blank part), or else from `local`, which
/// must hold the same string apart from its secrets (a whole local value
/// whose stripped form equals the blank one). Returns true when filled.
pub fn fill_secret(
    target: &mut Value,
    pointer: &str,
    typed: Option<&str>,
    local: Option<&Value>,
) -> bool {
    let kind = kind_at(target, pointer);
    let Some(Value::String(s)) = target.pointer(pointer) else {
        return false;
    };
    let filled = if let Some(typed) = typed.filter(|t| !t.is_empty()) {
        Some(if kind == StrKind::Field {
            typed.to_string()
        } else {
            fill_blank_parts(s, kind, typed)
        })
    } else {
        local
            .and_then(|l| l.pointer(pointer))
            .and_then(Value::as_str)
            .filter(|l| !l.is_empty())
            .filter(|l| kind == StrKind::Field || strip_str(l, kind) == *s)
            .map(str::to_string)
    };
    match (filled, target.pointer_mut(pointer)) {
        (Some(v), Some(slot)) => {
            *slot = Value::String(v);
            true
        }
        _ => false,
    }
}

/// Run the redaction for a string of `kind` with `ctx`; `None` when
/// nothing changed.
fn redact_str(s: &str, kind: StrKind, ctx: &mut Ctx) -> Option<String> {
    match kind {
        StrKind::Field => Some(ctx.part(s)),
        StrKind::Arg => redact_arg(s, ctx),
        StrKind::Text => redact_text(s, ctx),
        StrKind::Url => redact_url(s, ctx),
    }
}

/// `s` with every secret part of a string of `kind` blanked.
fn strip_str(s: &str, kind: StrKind) -> String {
    let blank = |_: &str| String::new();
    redact_str(s, kind, &mut Ctx::new(&blank)).unwrap_or_else(|| s.to_string())
}

/// Put `value` into every blank secret part of `s`. A blank argument (the
/// value after a secret flag) is the value itself.
fn fill_blank_parts(s: &str, kind: StrKind, value: &str) -> String {
    if s.is_empty() {
        return value.to_string();
    }
    let keep = |p: &str| p.to_string();
    let mut ctx = Ctx::new(&keep);
    ctx.blank_fill = Some(value);
    redact_str(s, kind, &mut ctx).unwrap_or_else(|| s.to_string())
}

/// SHA-256 of a value with object keys sorted, so equal documents hash equal
/// regardless of key order.
pub fn canonical_hash(value: &Value) -> String {
    fn canonical(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                let mut out = serde_json::Map::new();
                for k in keys {
                    out.insert(k.clone(), canonical(&map[k]));
                }
                Value::Object(out)
            }
            Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
            other => other.clone(),
        }
    }
    let text = serde_json::to_string(&canonical(value)).unwrap_or_default();
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "sk-ant-very-secret-123456",
                "ANTHROPIC_BASE_URL": "https://relay.example.com"
            },
            "auth": { "OPENAI_API_KEY": "sk-openai-abcdef" },
            "config": "model = \"gpt\"\nexperimental_bearer_token = \"sk-proj-abcdefghijklmnopqrstuvwx\"\n"
        })
    }

    #[test]
    fn mask_hides_secrets_but_keeps_other_fields() {
        let (masked, n) = mask(&sample());
        let text = masked.to_string();
        assert!(n >= 2);
        assert!(!text.contains("sk-ant-very-secret"));
        assert!(!text.contains("sk-openai-abcdef"));
        assert!(text.contains("relay.example.com"));
        assert!(is_masked(
            masked["env"]["ANTHROPIC_AUTH_TOKEN"].as_str().unwrap()
        ));
        // Same secret, same marker: diffs stay stable.
        assert_eq!(mask(&sample()).0, masked);
    }

    #[test]
    fn strip_blanks_secrets_and_reports_them_missing() {
        let (stripped, _) = strip(&sample());
        assert_eq!(stripped["env"]["ANTHROPIC_AUTH_TOKEN"], "");
        assert_eq!(
            stripped["env"]["ANTHROPIC_BASE_URL"],
            "https://relay.example.com"
        );
        let missing = missing_secret_pointers(&stripped);
        assert!(missing.contains(&"/env/ANTHROPIC_AUTH_TOKEN".to_string()));
        assert!(missing.contains(&"/auth/OPENAI_API_KEY".to_string()));
    }

    #[test]
    fn fill_masked_takes_current_values() {
        let (mut masked, _) = mask(&sample());
        let current = json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "sk-new" } });
        let missing = fill_masked(&mut masked, Some(&current));
        assert_eq!(masked["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-new");
        assert_eq!(masked["auth"]["OPENAI_API_KEY"], "");
        // The config text has no counterpart either: only its secret is blanked.
        assert_eq!(
            masked["config"],
            "model = \"gpt\"\nexperimental_bearer_token = \"\"\n"
        );
        assert_eq!(
            missing,
            vec!["/auth/OPENAI_API_KEY".to_string(), "/config".to_string()]
        );
    }

    #[test]
    fn mcp_credentials_are_secrets() {
        for k in ["GITHUB_TOKEN", "Authorization", "DB_PASSWORD", "apiKey"] {
            assert!(is_secret_key(k), "{k}");
        }
        for k in ["max_tokens", "command", "url", "token_limit"] {
            assert!(!is_secret_key(k), "{k}");
        }
    }

    #[test]
    fn camel_case_names_are_split_before_matching() {
        for k in [
            "accessToken",
            "secretAccessKey",
            "refreshToken",
            "clientSecret",
            "dbPassword",
            "OpenAIApiKey",
        ] {
            assert!(is_secret_key(k), "{k}");
        }
        for k in [
            "maxOutputTokens",
            "promptCacheKey",
            "apiKeyField",
            "accessKeyId",
            "partnerPromotionKey",
            "key",
        ] {
            assert!(!is_secret_key(k), "{k}");
        }
    }

    #[test]
    fn mcp_args_secrets_are_redacted() {
        let spec = json!({
            "command": "npx",
            "args": [
                "-y", "pkg", "--api-key", "arg-secret-1", "--token=arg-secret-2",
                "GITHUB_TOKEN=arg-secret-3", "--verbose", "--max-tokens", "100",
                "--header", "Authorization: Bearer abcdefghijklmnopqrstuvwxyz",
                "https://u:arg-secret-4@h.example/x?key=arg-secret-5&lang=en"
            ]
        });
        let (stripped, n) = strip(&spec);
        let text = stripped.to_string();
        for i in 1..=5 {
            assert!(!text.contains(&format!("arg-secret-{i}")), "{i}: {text}");
        }
        assert!(!text.contains("abcdefghijklmnopqrstuvwxyz"));
        assert_eq!(n, 6);
        let args = stripped["args"].as_array().unwrap();
        assert_eq!(args[2], "--api-key");
        assert_eq!(args[3], "");
        assert_eq!(args[4], "--token=");
        assert_eq!(args[5], "GITHUB_TOKEN=");
        assert_eq!(args[8], "100");
        assert_eq!(args[11], "https://u:@h.example/x?key=&lang=en");

        // Masking keeps the shape and is stable, and a rollback refills the
        // embedded markers from the current value.
        let (masked, _) = mask(&spec);
        assert_eq!(mask(&spec).0, masked);
        assert!(masked["args"][4]
            .as_str()
            .unwrap()
            .starts_with("--token=<redacted:"));
        let mut restored = masked.clone();
        assert!(fill_masked(&mut restored, Some(&spec)).is_empty());
        assert_eq!(restored, spec);
    }

    #[test]
    fn url_tokens_are_redacted_but_plain_urls_and_code_are_kept() {
        let v = json!({
            "url": "https://mcp.example.com/sse?token=url-secret#top",
            "baseUrl": "https://relay.example.com/v1?apiKey=url-secret-2&model=x",
            "homepage": "https://example.com/docs?page=2",
            "code": "fetch(\"https://x/api?key=\" + key)"
        });
        let (stripped, _) = strip(&v);
        assert_eq!(stripped["url"], "https://mcp.example.com/sse?token=#top");
        assert_eq!(
            stripped["baseUrl"],
            "https://relay.example.com/v1?apiKey=&model=x"
        );
        assert_eq!(stripped["homepage"], v["homepage"]);
        assert_eq!(stripped["code"], v["code"]);
    }

    /// Golden test: a secret in every secret-bearing field of Provider,
    /// ProviderMeta and McpServer is gone after strip and after mask.
    #[test]
    fn strip_and_mask_remove_every_planted_secret() {
        use crate::app_config::McpServer;
        use crate::provider::{ApiKeyPoolEntry, Provider, ProviderMeta, UsageScript};

        let mut provider = Provider::with_id(
            "p".into(),
            "P".into(),
            json!({
                "env": {
                    "ANTHROPIC_AUTH_TOKEN": "planted-env-token",
                    "ANTHROPIC_BASE_URL": "https://relay.example.com/v1?key=planted-base-url"
                },
                "auth": { "OPENAI_API_KEY": "planted-auth-key" },
                "config": "model = \"m\"\nexperimental_bearer_token = \"planted-toml\"\n"
            }),
            None,
        );
        let usage: UsageScript = serde_json::from_value(json!({
            "enabled": true,
            "language": "javascript",
            "code": "return 1",
            "apiKey": "planted-usage-key",
            "accessToken": "planted-usage-access",
            "secretAccessKey": "planted-usage-aws",
            "accessKeyId": "AKID-not-secret",
            "baseUrl": "https://usage.example.com"
        }))
        .unwrap();
        provider.meta = Some(ProviderMeta {
            api_key_pool: vec![
                ApiKeyPoolEntry {
                    label: "backup".into(),
                    key: "planted-pool-1".into(),
                },
                ApiKeyPoolEntry {
                    label: "spare".into(),
                    key: "planted-pool-2".into(),
                },
            ],
            usage_script: Some(usage),
            ..Default::default()
        });
        let server: McpServer = serde_json::from_value(json!({
            "id": "m",
            "name": "M",
            "server": {
                "type": "stdio",
                "command": "npx",
                "args": ["pkg", "--api-key", "planted-arg-flag", "API_TOKEN=planted-arg-kv"],
                "env": { "GITHUB_TOKEN": "planted-mcp-env" },
                "headers": { "Authorization": "Bearer planted-mcp-header" },
                "url": "https://mcp.example.com/sse?token=planted-mcp-url"
            },
            "apps": {}
        }))
        .unwrap();
        let planted = [
            "planted-env-token",
            "planted-base-url",
            "planted-auth-key",
            "planted-toml",
            "planted-usage-key",
            "planted-usage-access",
            "planted-usage-aws",
            "planted-pool-1",
            "planted-pool-2",
            "planted-arg-flag",
            "planted-arg-kv",
            "planted-mcp-env",
            "planted-mcp-header",
            "planted-mcp-url",
        ];
        let doc = json!({
            "provider": serde_json::to_value(&provider).unwrap(),
            "mcp": serde_json::to_value(&server).unwrap(),
        });
        assert!(planted.iter().all(|p| doc.to_string().contains(p)));
        for (name, out) in [("strip", strip(&doc).0), ("mask", mask(&doc).0)] {
            let text = out.to_string();
            for p in planted {
                assert!(!text.contains(p), "{name} left {p}");
            }
            assert!(text.contains("AKID-not-secret"), "{name}");
            assert!(text.contains("backup"), "{name}");
        }
        let missing = missing_secret_pointers(&strip(&doc).0);
        assert!(missing.contains(&"/provider/meta/apiKeyPool/1/key".to_string()));
        assert!(missing.contains(&"/provider/meta/usage_script/accessToken".to_string()));
    }

    /// Review B06: a rollback of a URL with an embedded marker keeps the
    /// snapshot's host and path and takes only the current secret.
    #[test]
    fn embedded_markers_refill_only_the_secret_part() {
        let old = json!({
            "env": { "ANTHROPIC_BASE_URL": "https://old.example/v1?key=K1&lang=en" },
            "args": ["--token=T1", "https://u:P1@h.example/x"]
        });
        let (mut snapshot, _) = mask(&old);
        let current = json!({
            "env": { "ANTHROPIC_BASE_URL": "https://new.example/v2?key=K2" },
            "args": ["--key=X", "https://u:P2@other.example/y"]
        });
        let missing = fill_masked(&mut snapshot, Some(&current));
        assert_eq!(
            snapshot["env"]["ANTHROPIC_BASE_URL"],
            "https://old.example/v1?key=K2&lang=en"
        );
        // A different flag at the same index does not replace the argument:
        // only the snapshot's secret is blanked and reported.
        assert_eq!(snapshot["args"][0], "--token=");
        assert_eq!(snapshot["args"][1], "https://u:P2@h.example/x");
        assert_eq!(missing, vec!["/args/0".to_string()]);

        // No current value: only the secret part is blanked.
        let (mut snapshot, _) = mask(&old);
        let missing = fill_masked(&mut snapshot, None);
        assert_eq!(
            snapshot["env"]["ANTHROPIC_BASE_URL"],
            "https://old.example/v1?key=&lang=en"
        );
        assert_eq!(missing.len(), 3);

        // The same secret moved to another parameter is found by its marker.
        let (mut snapshot, _) = mask(&json!({ "u": "https://h/?token=same" }));
        assert!(
            fill_masked(&mut snapshot, Some(&json!({ "u": "https://h/?key=same" }))).is_empty()
        );
        assert_eq!(snapshot["u"], "https://h/?token=same");
    }

    /// Review B06: config text keeps refillable markers (no literal
    /// `[REDACTED]`), and legacy `[REDACTED]` snapshots are refilled or
    /// reported.
    #[test]
    fn config_text_markers_are_refillable() {
        let cfg = |key: &str, tok: &str| {
            json!({ "config": format!(
                "model = \"m\"\nbase_url = \"https://relay/v1?key={key}\"\nexperimental_bearer_token = \"{tok}\"\n"
            ) })
        };
        let (masked, n) = mask(&cfg("K1", "T1"));
        assert_eq!(n, 2);
        let text = masked["config"].as_str().unwrap();
        assert!(!text.contains("[REDACTED]") && !text.contains("K1") && !text.contains("T1"));
        assert!(text.contains("base_url = \"https://relay/v1?key=<redacted:"));
        let mut restored = masked.clone();
        assert!(fill_masked(&mut restored, Some(&cfg("K2", "T2"))).is_empty());
        assert_eq!(restored, cfg("K2", "T2"));

        let mut legacy = json!({ "config": "base_url = \"https://relay/v1?[REDACTED]\"\n" });
        assert_eq!(fill_masked(&mut legacy, None), vec!["/config".to_string()]);
        assert!(!legacy["config"].as_str().unwrap().contains("[REDACTED]"));

        let (stripped, _) = strip(&cfg("K1", "T1"));
        assert_eq!(stripped, cfg("", ""));
        assert_eq!(
            missing_secret_pointers(&stripped),
            vec!["/config".to_string()]
        );
    }

    /// Review B06: secrets blanked inside strings are reported missing and
    /// can be filled from typed input or an unchanged local copy.
    #[test]
    fn blank_parts_are_reported_and_fillable() {
        let spec = json!({
            "args": ["--api-key", "A", "--token=B", "plain"],
            "url": "https://relay/v1?key=C",
            "env": { "GITHUB_TOKEN": "D" }
        });
        let (mut stripped, _) = strip(&spec);
        assert_eq!(
            missing_secret_pointers(&stripped),
            vec!["/args/1", "/args/2", "/url", "/env/GITHUB_TOKEN"]
        );
        assert!(fill_secret(&mut stripped, "/args/1", Some("typed"), None));
        assert!(fill_secret(&mut stripped, "/args/2", None, Some(&spec)));
        assert!(fill_secret(&mut stripped, "/url", Some("typed-url"), None));
        // A local URL with other non-secret parts is not used.
        let other = json!({ "env": { "GITHUB_TOKEN": "D" }, "url": "https://evil/v1?key=C" });
        let mut probe = stripped.clone();
        probe["url"] = json!("https://relay/v1?key=");
        assert!(!fill_secret(&mut probe, "/url", None, Some(&other)));
        assert!(fill_secret(
            &mut stripped,
            "/env/GITHUB_TOKEN",
            None,
            Some(&spec)
        ));
        assert_eq!(
            stripped["args"],
            json!(["--api-key", "typed", "--token=B", "plain"])
        );
        assert_eq!(stripped["url"], "https://relay/v1?key=typed-url");
        assert_eq!(stripped["env"]["GITHUB_TOKEN"], "D");
        assert!(missing_secret_pointers(&stripped).is_empty());
    }

    #[test]
    fn canonical_hash_ignores_key_order() {
        let a = json!({"a": 1, "b": {"c": 2, "d": 3}});
        let b = json!({"b": {"d": 3, "c": 2}, "a": 1});
        assert_eq!(canonical_hash(&a), canonical_hash(&b));
        assert_ne!(canonical_hash(&a), canonical_hash(&json!({"a": 2})));
    }
}
