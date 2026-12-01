//! Declarative quota adapter schema (FEAT-15) and its validation.
//!
//! Every struct rejects unknown fields, and [`QuotaAdapter::validate`] checks
//! everything serde cannot: one operator per condition, one tier source per
//! tier, known tier names, templates that only name declared variables, https
//! literal URLs and no secret in a template. The schema is data only: paths,
//! comparisons, lookup tables and a fixed set of arithmetic forms. There are no
//! loops the data controls, no user-defined functions and no eval.

use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// Tier names the frontend and tray know how to label.
pub(super) const TIER_NAMES: &[&str] = &[
    "five_hour",
    "weekly_limit",
    "monthly",
    "seven_day",
    "30_day",
];

/// Variables a request template may use. The secret access key and the access
/// key id are only ever read by the signer, never interpolated.
pub(super) const REQUEST_VARS: &[&str] = &["apiKey", "teamOrganizationId", "teamProjectId"];

const MAX_REQUESTS: usize = 4;
const FORBIDDEN_HEADERS: &[&str] = &[
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "cookie",
    "proxy-authorization",
];

/// One JSON path (`a.b[0].c`, `$.` = response root) or a list tried in order.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum PathList {
    One(String),
    Many(Vec<String>),
}

impl PathList {
    pub(super) fn paths(&self) -> &[String] {
        match self {
            PathList::One(p) => std::slice::from_ref(p),
            PathList::Many(v) => v,
        }
    }
}

/// Credentials the user supplies; every listed one must be non-blank.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Credential {
    ApiKey,
    AccessKeyId,
    SecretAccessKey,
    TeamOrganizationId,
    TeamProjectId,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct QuotaAdapter {
    pub id: String,
    /// Substrings of the lower-cased provider base URL; adapters are matched
    /// in order, the first hit wins.
    #[serde(default)]
    pub hosts: Vec<String>,
    /// Explicit `coding_plan_provider` value (case-insensitive). Adapters with
    /// a provider match are checked before any host match.
    #[serde(default)]
    pub provider: Option<String>,
    pub requires: Vec<Credential>,
    /// NotFound message when a required credential is blank.
    #[serde(default)]
    pub missing_credentials_message: Option<String>,
    /// Values derived from the base URL, usable in request templates.
    #[serde(default)]
    pub vars: BTreeMap<String, DerivedVar>,
    /// Tried in order (see [`Flow`]).
    pub requests: Vec<RequestSpec>,
    /// Error prefix when every request answered without quota (`onEmpty: continue`).
    #[serde(default)]
    pub no_result_message: Option<String>,
}

/// A label of the base URL host that starts with one of `hostLabelPrefix`
/// (e.g. `ark.cn-beijing.volces.com` → `cn-beijing`), else `default`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct DerivedVar {
    pub host_label_prefix: Vec<String>,
    pub default: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub(crate) enum Method {
    #[default]
    Get,
    Post,
}

/// `stop`: return this outcome. `continue`: remember it and try the next request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Flow {
    #[default]
    Stop,
    Continue,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct RequestSpec {
    /// Prefix for this request's errors and raw summaries (e.g. an API action).
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub method: Method,
    /// A literal https URL, or exactly `{baseUrl}` (the provider's own URL).
    pub url: String,
    /// Query parameters, sent sorted by name and RFC 3986 encoded.
    #[serde(default)]
    pub query: BTreeMap<String, String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub auth: Option<AuthScheme>,
    /// Where the API reports errors inside a JSON body (on any status).
    #[serde(default)]
    pub error_envelope: Option<ErrorEnvelope>,
    /// Appended to authentication errors.
    #[serde(default)]
    pub auth_hint: Option<String>,
    /// Non-auth errors (HTTP, parse, envelope, `errorWhen`, missing root).
    #[serde(default)]
    pub on_error: Flow,
    /// A response that yields no tier: `stop` reports success with no tiers.
    #[serde(default)]
    pub on_empty: Flow,
    #[serde(default)]
    pub error_when: Vec<ErrorRule>,
    #[serde(default)]
    pub root: Option<RootSpec>,
    #[serde(default)]
    pub tiers: Vec<TierRule>,
    /// Plan label shown with the quota (`credentialMessage`).
    #[serde(default)]
    pub plan: Option<TextTemplate>,
}

/// Built-in request signers. Only named, fixed algorithms; no user code.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase", tag = "scheme")]
pub(crate) enum AuthScheme {
    /// Volcengine OpenAPI signature V4 with the account AccessKey ID / Secret.
    #[serde(rename = "volcengineV4", rename_all = "camelCase")]
    VolcengineV4 {
        service: String,
        /// Template, e.g. `{region}`.
        region: String,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ErrorEnvelope {
    /// First present path is the error object.
    pub paths: Vec<String>,
    pub code: String,
    pub message: String,
    /// Lower-case substrings of the code that mean bad credentials.
    #[serde(default)]
    pub auth_code_keywords: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ErrorRule {
    /// All must hold (paths relative to the response root).
    pub when: Vec<Condition>,
    pub message: TextTemplate,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct RootSpec {
    pub path: String,
    /// Missing root is an error; otherwise the response itself is the root.
    #[serde(default)]
    pub required: bool,
}

/// One comparison against the value at `path`. Exactly one operator is set.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Condition {
    pub path: String,
    /// Strict JSON equality (`1` does not equal `1.0` or `"1"`); missing is unequal.
    #[serde(default)]
    pub equals: Option<Value>,
    #[serde(default)]
    pub not_equals: Option<Value>,
    /// String compared ignoring ASCII case; a non-string is unequal.
    #[serde(default)]
    pub equals_ignore_case: Option<String>,
    /// Present (even `null`) or absent.
    #[serde(default)]
    pub exists: Option<bool>,
    /// Number or numeric string strictly greater; missing / not numeric is false.
    #[serde(default)]
    pub greater_than: Option<f64>,
}

/// `{name}` placeholders filled from `vars`. When a variable without a
/// default resolves to nothing the whole text is absent.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct TextTemplate {
    pub template: String,
    #[serde(default)]
    pub vars: BTreeMap<String, TextVar>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum TextKind {
    #[default]
    String,
    Integer,
    Number,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct TextVar {
    pub path: String,
    #[serde(default, rename = "as")]
    pub kind: TextKind,
    #[serde(default)]
    pub default: Option<Value>,
    #[serde(default)]
    pub trim: bool,
    /// Treat an empty string as missing.
    #[serde(default)]
    pub non_empty: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct TierRule {
    /// Array to iterate (first path that is an array). Without it the rule has
    /// one candidate: the root.
    #[serde(default)]
    pub each: Option<PathList>,
    /// Sub-path inside each candidate; candidates without it are skipped.
    #[serde(default)]
    pub at: Option<String>,
    /// Candidate filter (all must hold).
    #[serde(default, rename = "where")]
    pub filter: Vec<Condition>,
    /// Keep only the first candidate that passes the filter.
    #[serde(default)]
    pub first: bool,
    /// Assign candidates to fixed windows instead of naming the tier in `emit`.
    #[serde(default)]
    pub slots: Option<Slots>,
    pub emit: Vec<TierSpec>,
}

/// Window classification ("tier lookup table" by fields): a candidate goes
/// to the first slot whose `when` holds if that slot is still free; all other
/// candidates fill the free slots in `fallbackOrder`. Extra candidates are
/// dropped. Tiers come out in slot order.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Slots {
    pub assign: Vec<Slot>,
    /// Integer path; ascending, candidates without it first. Without it the
    /// response order is kept.
    #[serde(default)]
    pub fallback_order: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Slot {
    pub tier: String,
    pub when: Vec<Condition>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct TierSpec {
    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default)]
    pub tier_from: Option<TierLookup>,
    #[serde(default)]
    pub when: Vec<Condition>,
    pub utilization: Utilization,
    #[serde(default)]
    pub resets_at: Option<ResetSpec>,
    #[serde(default)]
    pub used_value_usd: Option<NumberSpec>,
    #[serde(default)]
    pub max_value_usd: Option<NumberSpec>,
    /// Documented window length (seconds); informational.
    #[serde(default)]
    pub window_seconds: Option<u64>,
}

/// Tier name from a label: the first path holding a string, looked up in
/// `table` (unknown labels skip the tier).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct TierLookup {
    pub path: PathList,
    #[serde(default)]
    pub ignore_case: bool,
    pub table: BTreeMap<String, String>,
}

/// Computed utilization (percent used). Exactly one form:
/// - `percent`
/// - `remainingPercent` → 100 − value
/// - `used` + `limit` → used / limit × 100 (0 when limit ≤ 0)
/// - `remaining` + `limit` → used = max(limit − remaining, 0), as above
///
/// A number without a value or default skips the tier.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Utilization {
    #[serde(default)]
    pub percent: Option<NumberSpec>,
    #[serde(default)]
    pub remaining_percent: Option<NumberSpec>,
    #[serde(default)]
    pub used: Option<NumberSpec>,
    #[serde(default)]
    pub remaining: Option<NumberSpec>,
    #[serde(default)]
    pub limit: Option<NumberSpec>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct NumberSpec {
    /// First path that yields a number.
    pub path: PathList,
    /// Only JSON numbers (numeric strings do not count).
    #[serde(default)]
    pub strict: bool,
    #[serde(default)]
    pub default: Option<f64>,
    /// Multiplier applied last (e.g. 100 for a 0–1 ratio).
    #[serde(default)]
    pub scale: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ResetFormat {
    /// String as-is; integer seconds (< 1e12) or milliseconds; ≤ 0 is none.
    #[default]
    Auto,
    EpochMillis,
    EpochSeconds,
    Text,
}

/// Window reset time: read from `path`, or computed from a window start plus
/// `addSeconds` (rolling windows that report when they started).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ResetSpec {
    pub path: PathList,
    #[serde(default)]
    pub format: ResetFormat,
    /// Use the first path that is present (even if it cannot be read) instead
    /// of the first one that can be read.
    #[serde(default)]
    pub first_present: bool,
    #[serde(default)]
    pub add_seconds: Option<i64>,
}

// ── validation ──────────────────────────────────────────────

fn check_path(path: &str, what: &str) -> Result<(), String> {
    let rest = path.strip_prefix("$.").unwrap_or(path);
    if rest.is_empty()
        || rest.len() > 200
        || !rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '[' | ']'))
    {
        return Err(format!("{what}: invalid path '{path}'"));
    }
    Ok(())
}

fn check_paths(list: &PathList, what: &str) -> Result<(), String> {
    if list.paths().is_empty() || list.paths().len() > 8 {
        return Err(format!("{what}: needs 1 to 8 paths"));
    }
    list.paths().iter().try_for_each(|p| check_path(p, what))
}

/// Placeholder names in `template`; rejects stray braces.
pub(super) fn placeholders(template: &str) -> Result<Vec<&str>, String> {
    let mut names = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find(['{', '}']) {
        if rest[open..].starts_with('}') {
            return Err(format!("unbalanced '}}' in template '{template}'"));
        }
        let after = &rest[open + 1..];
        let close = after
            .find('}')
            .ok_or_else(|| format!("unclosed '{{' in template '{template}'"))?;
        let name = &after[..close];
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!(
                "bad placeholder '{{{name}}}' in template '{template}'"
            ));
        }
        names.push(name);
        rest = &after[close + 1..];
    }
    Ok(names)
}

fn check_text(t: &TextTemplate, what: &str, need_defaults: bool) -> Result<(), String> {
    for name in placeholders(&t.template)? {
        if !t.vars.contains_key(name) {
            return Err(format!("{what}: template uses undeclared '{name}'"));
        }
    }
    for (name, var) in &t.vars {
        check_path(&var.path, what)?;
        if need_defaults && var.default.is_none() {
            return Err(format!("{what}: variable '{name}' needs a default"));
        }
    }
    Ok(())
}

fn check_condition(c: &Condition, what: &str) -> Result<(), String> {
    check_path(&c.path, what)?;
    let ops = [
        c.equals.is_some(),
        c.not_equals.is_some(),
        c.equals_ignore_case.is_some(),
        c.exists.is_some(),
        c.greater_than.is_some(),
    ];
    if ops.iter().filter(|x| **x).count() != 1 {
        return Err(format!(
            "{what}: condition on '{}' needs exactly one operator",
            c.path
        ));
    }
    Ok(())
}

fn check_conditions(cs: &[Condition], what: &str) -> Result<(), String> {
    cs.iter().try_for_each(|c| check_condition(c, what))
}

fn check_tier_name(name: &str, what: &str) -> Result<(), String> {
    if TIER_NAMES.contains(&name) {
        Ok(())
    } else {
        Err(format!("{what}: unknown tier '{name}'"))
    }
}

fn check_number(n: &NumberSpec, what: &str) -> Result<(), String> {
    check_paths(&n.path, what)?;
    let finite = |x: Option<f64>| x.is_none_or(f64::is_finite);
    if !finite(n.default) || !finite(n.scale) {
        return Err(format!("{what}: default / scale must be finite"));
    }
    Ok(())
}

fn check_tier_spec(spec: &TierSpec, slotted: bool, what: &str) -> Result<(), String> {
    match (&spec.tier, &spec.tier_from, slotted) {
        (Some(t), None, false) => check_tier_name(t, what)?,
        (None, Some(lookup), false) => {
            check_paths(&lookup.path, what)?;
            if lookup.table.is_empty() {
                return Err(format!("{what}: empty tier table"));
            }
            for (label, tier) in &lookup.table {
                check_tier_name(tier, what)?;
                if lookup.ignore_case && label.to_lowercase() != *label {
                    return Err(format!(
                        "{what}: tier table key '{label}' must be lower case with ignoreCase"
                    ));
                }
            }
        }
        (None, None, true) => {}
        _ => {
            return Err(format!(
                "{what}: a tier needs exactly one of tier, tierFrom or rule slots"
            ))
        }
    }
    check_conditions(&spec.when, what)?;
    if spec.window_seconds == Some(0) {
        return Err(format!("{what}: windowSeconds must be positive"));
    }
    let u = &spec.utilization;
    let form = (
        u.percent.is_some(),
        u.remaining_percent.is_some(),
        u.used.is_some(),
        u.remaining.is_some(),
        u.limit.is_some(),
    );
    match form {
        (true, false, false, false, false)
        | (false, true, false, false, false)
        | (false, false, true, false, true)
        | (false, false, false, true, true) => {}
        _ => {
            return Err(format!(
                "{what}: utilization needs percent, remainingPercent, used+limit or remaining+limit"
            ))
        }
    }
    for n in [
        &u.percent,
        &u.remaining_percent,
        &u.used,
        &u.remaining,
        &u.limit,
        &spec.used_value_usd,
        &spec.max_value_usd,
    ]
    .into_iter()
    .flatten()
    {
        check_number(n, what)?;
    }
    if let Some(r) = &spec.resets_at {
        check_paths(&r.path, what)?;
        if r.add_seconds.is_some()
            && !matches!(
                r.format,
                ResetFormat::EpochMillis | ResetFormat::EpochSeconds
            )
        {
            return Err(format!(
                "{what}: addSeconds needs format epochMillis or epochSeconds"
            ));
        }
    }
    Ok(())
}

fn check_rule(rule: &TierRule, what: &str) -> Result<(), String> {
    if let Some(each) = &rule.each {
        check_paths(each, what)?;
    }
    if let Some(at) = &rule.at {
        check_path(at, what)?;
    }
    check_conditions(&rule.filter, what)?;
    if rule.emit.is_empty() || rule.emit.len() > 8 {
        return Err(format!("{what}: emit needs 1 to 8 tiers"));
    }
    if let Some(slots) = &rule.slots {
        if slots.assign.is_empty() || rule.emit.len() != 1 {
            return Err(format!(
                "{what}: slots need assignments and exactly one emit"
            ));
        }
        for slot in &slots.assign {
            check_tier_name(&slot.tier, what)?;
            check_conditions(&slot.when, what)?;
        }
        if let Some(p) = &slots.fallback_order {
            check_path(p, what)?;
        }
    }
    rule.emit
        .iter()
        .try_for_each(|e| check_tier_spec(e, rule.slots.is_some(), what))
}

fn check_request_template(value: &str, vars: &[&str], what: &str) -> Result<(), String> {
    for name in placeholders(value)? {
        if !REQUEST_VARS.contains(&name) && !vars.contains(&name) {
            return Err(format!("{what}: template may not use '{name}'"));
        }
    }
    if value.contains(['\r', '\n']) {
        return Err(format!("{what}: line breaks are not allowed"));
    }
    Ok(())
}

/// A literal request URL: https, a host, no credentials, query or fragment and
/// no template. Returns the lower-cased host.
pub(super) fn literal_url_host(url: &str) -> Result<String, String> {
    if url.contains(['{', '}']) {
        return Err(format!(
            "url '{url}' may only be a literal or exactly {{baseUrl}}"
        ));
    }
    let parsed = url::Url::parse(url).map_err(|e| format!("bad url '{url}': {e}"))?;
    if parsed.scheme() != "https" {
        return Err(format!("url '{url}' must be https"));
    }
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(format!(
            "url '{url}' may not carry credentials, a query or a fragment (use `query`)"
        ));
    }
    parsed
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        .ok_or_else(|| format!("url '{url}' has no host"))
}

pub(super) const BASE_URL: &str = "{baseUrl}";

impl QuotaAdapter {
    pub(crate) fn validate(&self) -> Result<(), String> {
        let what = format!("quota adapter '{}'", self.id);
        let what = what.as_str();
        if self.id.trim().is_empty() {
            return Err("quota adapter without an id".into());
        }
        if self.hosts.is_empty() && self.provider.is_none() {
            return Err(format!("{what}: needs hosts or a provider"));
        }
        if self.hosts.iter().any(|h| h.trim().is_empty())
            || self.provider.as_ref().is_some_and(|p| p.trim().is_empty())
        {
            return Err(format!("{what}: empty host or provider"));
        }
        if self.requires.is_empty() {
            return Err(format!("{what}: requires at least one credential"));
        }
        for (name, var) in &self.vars {
            if REQUEST_VARS.contains(&name.as_str())
                || name == "baseUrl"
                || name.is_empty()
                || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                || var.host_label_prefix.is_empty()
            {
                return Err(format!("{what}: bad variable '{name}'"));
            }
        }
        let vars: Vec<&str> = self.vars.keys().map(String::as_str).collect();
        if self.requests.is_empty() || self.requests.len() > MAX_REQUESTS {
            return Err(format!("{what}: needs 1 to {MAX_REQUESTS} requests"));
        }
        for req in &self.requests {
            if req.url != BASE_URL {
                literal_url_host(&req.url).map_err(|e| format!("{what}: {e}"))?;
            }
            if req.on_empty == Flow::Continue && req.label.is_none() {
                return Err(format!("{what}: onEmpty continue needs a label"));
            }
            for (k, v) in &req.query {
                if k.is_empty() || k.contains(['{', '}']) {
                    return Err(format!("{what}: bad query name '{k}'"));
                }
                check_request_template(v, &vars, what)?;
            }
            for (k, v) in &req.headers {
                let lower = k.to_ascii_lowercase();
                if k.is_empty()
                    || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                    || FORBIDDEN_HEADERS.contains(&lower.as_str())
                    || (req.auth.is_some()
                        && matches!(
                            lower.as_str(),
                            "authorization" | "x-date" | "x-content-sha256" | "content-type"
                        ))
                {
                    return Err(format!("{what}: header '{k}' is not allowed"));
                }
                check_request_template(v, &vars, what)?;
            }
            if let Some(AuthScheme::VolcengineV4 { service, region }) = &req.auth {
                if service.is_empty() || !service.chars().all(|c| c.is_ascii_alphanumeric()) {
                    return Err(format!("{what}: bad signing service"));
                }
                check_request_template(region, &vars, what)?;
                if !(self.requires.contains(&Credential::AccessKeyId)
                    && self.requires.contains(&Credential::SecretAccessKey))
                {
                    return Err(format!(
                        "{what}: volcengineV4 needs accessKeyId and secretAccessKey"
                    ));
                }
            }
            if let Some(env) = &req.error_envelope {
                if env.paths.is_empty() {
                    return Err(format!("{what}: error envelope needs paths"));
                }
                env.paths.iter().try_for_each(|p| check_path(p, what))?;
                check_path(&env.code, what)?;
                check_path(&env.message, what)?;
            }
            for rule in &req.error_when {
                if rule.when.is_empty() {
                    return Err(format!("{what}: errorWhen needs conditions"));
                }
                check_conditions(&rule.when, what)?;
                check_text(&rule.message, what, true)?;
            }
            if let Some(root) = &req.root {
                check_path(&root.path, what)?;
            }
            if req.tiers.is_empty() || req.tiers.len() > 8 {
                return Err(format!("{what}: needs 1 to 8 tier rules"));
            }
            req.tiers.iter().try_for_each(|r| check_rule(r, what))?;
            if let Some(plan) = &req.plan {
                check_text(plan, what, false)?;
            }
        }
        Ok(())
    }
}
