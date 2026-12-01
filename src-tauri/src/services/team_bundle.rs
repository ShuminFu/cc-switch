//! Team workspaces (TS-03): signed bundles of providers (without secrets),
//! MCP servers, skill repositories, prompts and profiles.
//!
//! A bundle is a JSON document hosted on any URL (a release asset, a raw
//! file in a Git repository, an internal web server, or a local path) next
//! to `<url>.sig`, a minisign signature made with `minisign -S` or
//! `tauri signer sign`. Members subscribe with the URL and the team's public
//! key; the signature is verified like the preset catalog
//! (`catalog::verify`). Bundles that contain any secret value are rejected:
//! members are asked for their own keys when a provider is added.
//!
//! Updating shows a per-item diff first. Items the member edited locally
//! since the last apply, and items pinned as local overrides, are kept
//! unless the member explicitly selects them.
//!
//! Phase 3: an optional signed `policy` (CL-02, `policy.rs`), a daily
//! update check (CL-03, `updates.rs`) and signing inside the app (CL-05,
//! `signing.rs`).

pub mod policy;
pub mod signing;
pub mod updates;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::app_config::{AppType, McpServer};
use crate::database::dao::library::{LibraryItem, LibraryKind};
use crate::error::AppError;
use crate::prompt::Prompt;
use crate::provider::Provider;
use crate::services::sync_records::{self, record_key};
use crate::store::AppState;

pub const BUNDLE_FORMAT: &str = "cc-switch-team-bundle";
pub(crate) const SUBSCRIPTIONS_KEY: &str = "team_subscriptions";
const MAX_BUNDLE_BYTES: usize = 4 * 1024 * 1024;

// ─── Bundle document ─────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BundleProvider {
    pub app: String,
    pub id: String,
    pub name: String,
    pub settings_config: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BundleSkillRepo {
    pub owner: String,
    pub name: String,
    #[serde(default = "default_branch")]
    pub branch: String,
}

fn default_branch() -> String {
    "main".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BundlePrompt {
    pub app: String,
    pub id: String,
    pub name: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// AG-06 / AG-07: a subagent or slash command (Markdown, no secrets).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BundleLibraryItem {
    pub id: String,
    pub name: String,
    pub content: String,
    /// Apps the item is enabled for.
    #[serde(default)]
    pub apps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BundleProfile {
    pub id: String,
    pub name: String,
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamBundle {
    pub format: String,
    pub version: u32,
    pub team: String,
    pub bundle_version: u64,
    #[serde(default)]
    pub generated_at: String,
    #[serde(default)]
    pub providers: Vec<BundleProvider>,
    #[serde(default)]
    pub mcp_servers: Vec<McpServer>,
    #[serde(default)]
    pub skills: Vec<BundleSkillRepo>,
    #[serde(default)]
    pub prompts: Vec<BundlePrompt>,
    #[serde(default)]
    pub profiles: Vec<BundleProfile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<BundleLibraryItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<BundleLibraryItem>,
    /// CL-02: rules members see but cannot change while subscribed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<policy::TeamPolicy>,
}

/// One item of a bundle, keyed like a sync record (`provider:claude/x`).
#[derive(Debug, Clone)]
enum Item {
    Provider(BundleProvider),
    Mcp(McpServer),
    SkillRepo(BundleSkillRepo),
    Prompt(BundlePrompt),
    Profile(BundleProfile),
    Agent(BundleLibraryItem),
    Command(BundleLibraryItem),
}

impl Item {
    fn key(&self) -> String {
        let esc = |s: &str| s.replace('%', "%25").replace('/', "%2F");
        match self {
            Item::Provider(p) => record_key("provider", &[esc(&p.app), esc(&p.id)]),
            Item::Mcp(m) => record_key("mcp", &[esc(&m.id)]),
            Item::SkillRepo(r) => record_key("skill_repo", &[esc(&r.owner), esc(&r.name)]),
            Item::Prompt(p) => record_key("prompt", &[esc(&p.app), esc(&p.id)]),
            Item::Profile(p) => record_key("profile", &[esc(&p.id)]),
            Item::Agent(a) => record_key("agent", &[esc(&a.id)]),
            Item::Command(c) => record_key("command", &[esc(&c.id)]),
        }
    }
    fn kind(&self) -> &'static str {
        match self {
            Item::Provider(_) => "provider",
            Item::Mcp(_) => "mcp",
            Item::SkillRepo(_) => "skill_repo",
            Item::Prompt(_) => "prompt",
            Item::Profile(_) => "profile",
            Item::Agent(_) => "agent",
            Item::Command(_) => "command",
        }
    }
    fn name(&self) -> String {
        match self {
            Item::Provider(p) => p.name.clone(),
            Item::Mcp(m) => m.name.clone(),
            Item::SkillRepo(r) => format!("{}/{}", r.owner, r.name),
            Item::Prompt(p) => p.name.clone(),
            Item::Profile(p) => p.name.clone(),
            Item::Agent(a) | Item::Command(a) => a.name.clone(),
        }
    }
    fn json(&self) -> Value {
        let v = match self {
            Item::Provider(p) => serde_json::to_value(p),
            Item::Mcp(m) => serde_json::to_value(m),
            Item::SkillRepo(r) => serde_json::to_value(r),
            Item::Prompt(p) => serde_json::to_value(p),
            Item::Profile(p) => serde_json::to_value(p),
            Item::Agent(a) | Item::Command(a) => serde_json::to_value(a),
        };
        v.unwrap_or(Value::Null)
    }
    fn hash(&self) -> String {
        super::sync_protocol::sha256_hex(self.json().to_string().as_bytes())
    }
}

fn items(bundle: &TeamBundle) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    out.extend(bundle.providers.iter().cloned().map(Item::Provider));
    out.extend(bundle.mcp_servers.iter().cloned().map(Item::Mcp));
    out.extend(bundle.skills.iter().cloned().map(Item::SkillRepo));
    out.extend(bundle.prompts.iter().cloned().map(Item::Prompt));
    out.extend(bundle.profiles.iter().cloned().map(Item::Profile));
    out.extend(bundle.agents.iter().cloned().map(Item::Agent));
    out.extend(bundle.commands.iter().cloned().map(Item::Command));
    out
}

/// JSON paths of secret fields (any value) in `v`.
fn secret_paths(v: &Value, path: &mut Vec<String>, out: &mut Vec<(String, bool)>) {
    match v {
        Value::Object(map) => {
            for (k, val) in map {
                path.push(k.clone());
                match val {
                    Value::String(s) if crate::secrets::is_secret_key(k) => {
                        out.push((path.join("."), !s.trim().is_empty()));
                    }
                    _ => secret_paths(val, path, out),
                }
                path.pop();
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                path.push(i.to_string());
                secret_paths(item, path, out);
                path.pop();
            }
        }
        _ => {}
    }
}

fn bundle_err(msg: impl Into<String>) -> AppError {
    let msg = msg.into();
    AppError::localized(
        "team.bundle_invalid",
        format!("团队配置包无效: {msg}"),
        format!("Invalid team bundle: {msg}"),
    )
}

/// Parse a bundle and enforce "no secrets".
pub fn parse_bundle(data: &[u8]) -> Result<TeamBundle, AppError> {
    let raw: Value = serde_json::from_slice(data).map_err(|e| bundle_err(e.to_string()))?;
    let mut found = Vec::new();
    secret_paths(&raw, &mut Vec::new(), &mut found);
    if let Some((path, _)) = found.iter().find(|(_, filled)| *filled) {
        return Err(AppError::localized(
            "team.bundle_contains_secret",
            format!("团队配置包包含密钥（{path}），已拒绝"),
            format!("The team bundle contains a secret ({path}) and was rejected"),
        ));
    }
    let bundle: TeamBundle = serde_json::from_value(raw).map_err(|e| bundle_err(e.to_string()))?;
    if bundle.format != BUNDLE_FORMAT || bundle.version != 1 {
        return Err(bundle_err(format!(
            "unsupported format {} v{}",
            bundle.format, bundle.version
        )));
    }
    for p in &bundle.providers {
        p.app.parse::<AppType>()?;
    }
    for p in &bundle.prompts {
        p.app.parse::<AppType>()?;
    }
    if let Some(policy) = &bundle.policy {
        policy
            .validate()
            .map_err(|e| bundle_err(format!("policy: {e}")))?;
    }
    Ok(bundle)
}

/// Verify `data` against `signature` with the team's public key, then parse.
pub fn verify_bundle(
    data: &[u8],
    signature: &str,
    public_key: &str,
) -> Result<TeamBundle, AppError> {
    super::catalog::verify(data, signature, public_key).map_err(|e| {
        AppError::localized(
            "team.signature_invalid",
            format!("团队配置包签名校验失败: {e}"),
            format!("Team bundle signature verification failed: {e}"),
        )
    })?;
    parse_bundle(data)
}

// ─── Subscriptions ───────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct TeamSubscription {
    pub id: String,
    pub name: String,
    pub url: String,
    /// Base64 minisign public key (as printed by `tauri signer generate`).
    pub public_key: String,
    #[serde(default)]
    #[cfg_attr(test, ts(type = "number | null"))]
    pub bundle_version: Option<u64>,
    #[serde(default)]
    pub team: Option<String>,
    #[serde(default)]
    #[cfg_attr(test, ts(type = "number | null"))]
    pub last_applied_at: Option<i64>,
    /// Item key → hash of the bundle item as last applied.
    #[serde(default)]
    pub applied: BTreeMap<String, String>,
    /// Item key → local record hash right after applying (detects local edits).
    #[serde(default)]
    pub applied_local: BTreeMap<String, String>,
    /// Items pinned to the local version.
    #[serde(default)]
    pub overrides: Vec<String>,
    /// CL-02: the policy of the last applied bundle (locks its items).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub policy: Option<policy::TeamPolicy>,
    /// CL-03: when the background check last reached the bundle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "number"))]
    pub last_checked_at: Option<i64>,
    /// CL-03: a newer, correctly signed `bundleVersion` that is not applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "number"))]
    pub available_version: Option<u64>,
}

pub fn list_subscriptions(state: &AppState) -> Result<Vec<TeamSubscription>, AppError> {
    Ok(state
        .db
        .get_setting(SUBSCRIPTIONS_KEY)?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

/// Public keys of every team subscription. SR-03 trusts them for signed
/// `ccswitch://` links as well.
pub fn subscription_public_keys(db: &crate::database::Database) -> Vec<String> {
    db.get_setting(SUBSCRIPTIONS_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Vec<TeamSubscription>>(&s).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|sub| sub.public_key)
        .filter(|k| !k.trim().is_empty())
        .collect()
}

fn save_subscriptions(state: &AppState, subs: &[TeamSubscription]) -> Result<(), AppError> {
    let text = serde_json::to_string(subs).map_err(|e| AppError::JsonSerialize { source: e })?;
    state.db.set_setting(SUBSCRIPTIONS_KEY, &text)
}

fn find_sub(state: &AppState, id: &str) -> Result<TeamSubscription, AppError> {
    list_subscriptions(state)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| {
            AppError::localized(
                "team.subscription_not_found",
                "找不到该团队订阅",
                "Team subscription not found.",
            )
        })
}

fn update_sub(state: &AppState, sub: TeamSubscription) -> Result<(), AppError> {
    let mut subs = list_subscriptions(state)?;
    match subs.iter_mut().find(|s| s.id == sub.id) {
        Some(s) => *s = sub,
        None => subs.push(sub),
    }
    save_subscriptions(state, &subs)
}

pub fn subscribe(
    state: &AppState,
    name: &str,
    url: &str,
    public_key: &str,
) -> Result<TeamSubscription, AppError> {
    let url = url.trim();
    let public_key = public_key.trim();
    if url.is_empty() || public_key.is_empty() {
        return Err(AppError::localized(
            "team.subscription_incomplete",
            "请填写配置包地址和团队公钥",
            "Enter the bundle URL and the team's public key.",
        ));
    }
    // Reject an unusable key right away.
    if super::catalog::verify(b"", "", public_key)
        .err()
        .is_some_and(|e| e.to_string().contains("public key"))
    {
        return Err(AppError::localized(
            "team.public_key_invalid",
            "团队公钥无效",
            "The team public key is not valid.",
        ));
    }
    let sub = TeamSubscription {
        id: uuid::Uuid::new_v4().to_string(),
        name: if name.trim().is_empty() {
            url.to_string()
        } else {
            name.trim().to_string()
        },
        url: url.to_string(),
        public_key: public_key.to_string(),
        ..Default::default()
    };
    update_sub(state, sub.clone())?;
    Ok(sub)
}

pub fn unsubscribe(state: &AppState, id: &str) -> Result<(), AppError> {
    let mut subs = list_subscriptions(state)?;
    subs.retain(|s| s.id != id);
    save_subscriptions(state, &subs)
}

// ─── Fetching ────────────────────────────────────────────────

fn local_path(url: &str) -> Option<PathBuf> {
    if let Some(rest) = url.strip_prefix("file://") {
        return Some(PathBuf::from(rest));
    }
    let p = PathBuf::from(url);
    p.is_absolute().then_some(p)
}

async fn fetch_bytes(url: &str) -> Result<Vec<u8>, AppError> {
    if let Some(path) = local_path(url) {
        return std::fs::read(&path).map_err(|e| AppError::io(&path, e));
    }
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(bundle_err("the URL must start with https://"));
    }
    let resp = crate::proxy::http_client::get()
        .get(url)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| AppError::Message(format!("team bundle download failed: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::Message(format!(
            "team bundle download failed: HTTP {}",
            resp.status()
        )));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| AppError::Message(format!("team bundle download failed: {e}")))?;
    if bytes.len() > MAX_BUNDLE_BYTES {
        return Err(bundle_err("too large"));
    }
    Ok(bytes.to_vec())
}

/// Download and verify the subscription's bundle.
pub async fn fetch_bundle(sub: &TeamSubscription) -> Result<TeamBundle, AppError> {
    let data = fetch_bytes(&sub.url).await?;
    let sig = fetch_bytes(&format!("{}.sig", sub.url)).await?;
    let sig = String::from_utf8(sig).map_err(|e| bundle_err(e.to_string()))?;
    verify_bundle(&data, &sig, &sub.public_key)
}

// ─── Diff ────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub enum BundleChange {
    Added,
    Changed,
    Removed,
    Unchanged,
    /// Not from this bundle, but an item with the same id exists locally.
    Exists,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct BundleItemDiff {
    pub key: String,
    pub kind: String,
    pub name: String,
    pub change: BundleChange,
    /// Edited locally since the last apply.
    pub local_modified: bool,
    pub overridden: bool,
    /// Applied when the member accepts the defaults.
    pub selected_by_default: bool,
    /// Secret fields the member must fill in (new providers).
    pub required_secrets: Vec<String>,
    pub fields: Vec<super::sync_merge::ConflictField>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct BundlePreview {
    pub subscription_id: String,
    pub team: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub bundle_version: u64,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub previous_version: Option<u64>,
    pub items: Vec<BundleItemDiff>,
    /// CL-02: the bundle's policy (installed and locked on apply).
    pub policy: Option<policy::TeamPolicy>,
}

fn field_diff(old: Option<&Value>, new: Option<&Value>) -> Vec<super::sync_merge::ConflictField> {
    let empty = Map::new();
    let o = old.and_then(Value::as_object).unwrap_or(&empty);
    let n = new.and_then(Value::as_object).unwrap_or(&empty);
    let mut keys: Vec<&String> = o.keys().chain(n.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter(|k| o.get(*k) != n.get(*k))
        .map(|k| {
            let show = |v: Option<&Value>| {
                v.map(|v| {
                    let mut v = v.clone();
                    sync_records::mask_secrets(&mut v);
                    match v {
                        Value::String(s) => s,
                        other => other.to_string(),
                    }
                })
            };
            super::sync_merge::ConflictField {
                field: k.clone(),
                local: show(o.get(k)),
                remote: show(n.get(k)),
            }
        })
        .collect()
}

/// Bundle-shaped JSON of the local item, for the field diff.
fn local_item_json(state: &AppState, item: &Item) -> Result<Option<Value>, AppError> {
    Ok(match item {
        Item::Provider(p) => state.db.get_provider_by_id(&p.id, &p.app)?.map(|l| {
            serde_json::json!({
                "app": p.app, "id": l.id, "name": l.name,
                "settingsConfig": l.settings_config, "websiteUrl": l.website_url,
            })
        }),
        Item::Mcp(m) => state
            .db
            .get_all_mcp_servers()?
            .get(&m.id)
            .and_then(|l| serde_json::to_value(l).ok()),
        Item::SkillRepo(r) => state
            .db
            .get_skill_repos()?
            .into_iter()
            .find(|l| l.owner == r.owner && l.name == r.name)
            .map(|l| serde_json::json!({"owner": l.owner, "name": l.name, "branch": l.branch})),
        Item::Prompt(p) => state.db.get_prompts(&p.app)?.get(&p.id).map(
            |l| serde_json::json!({"app": p.app, "id": l.id, "name": l.name, "content": l.content}),
        ),
        Item::Profile(p) => state
            .db
            .get_profile(&p.id)?
            .map(|l| serde_json::json!({"id": l.id, "name": l.name, "payload": l.payload})),
        Item::Agent(a) => library_json(state, LibraryKind::Agent, &a.id)?,
        Item::Command(c) => library_json(state, LibraryKind::Command, &c.id)?,
    })
}

fn library_json(state: &AppState, kind: LibraryKind, id: &str) -> Result<Option<Value>, AppError> {
    Ok(state.db.get_library_item(kind, id)?.map(
        |l| serde_json::json!({"id": l.id, "name": l.name, "content": l.content, "apps": l.apps}),
    ))
}

/// Upsert a bundled library item and enable it for exactly its apps.
fn apply_library_item(
    state: &AppState,
    kind: LibraryKind,
    b: &BundleLibraryItem,
) -> Result<(), AppError> {
    use crate::services::library;
    let existing = state.db.get_library_item(kind, &b.id)?;
    let item = LibraryItem {
        id: b.id.clone(),
        name: b.name.clone(),
        content: b.content.clone(),
        apps: Vec::new(),
        created_at: existing.as_ref().and_then(|e| e.created_at),
        updated_at: None,
    };
    library::upsert(&state.db, kind, item)?;
    for app in kind.apps() {
        let want = b.apps.iter().any(|a| a == app.as_str());
        let has = existing
            .as_ref()
            .is_some_and(|e| e.apps.iter().any(|a| a == app.as_str()));
        if want != has {
            library::set_enabled(&state.db, kind, &b.id, app, want)?;
        }
    }
    Ok(())
}

fn local_record_hashes(state: &AppState) -> Result<HashMap<String, String>, AppError> {
    Ok(sync_records::local_records(&state.db)?
        .into_iter()
        .map(|(k, r)| (k, r.hash))
        .collect())
}

/// What [`diff`] decides for one item (pure; QA-02 property tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ItemDecision {
    pub change: BundleChange,
    /// Edited locally since the last apply.
    pub local_modified: bool,
    /// Applied when the member accepts the defaults. Never true for an
    /// item the member edited or pinned: their version is not overwritten
    /// without an explicit choice.
    pub selected_by_default: bool,
}

/// Classify a bundle item. `applied` is its hash as last applied, `hash`
/// its hash in this bundle, `local` the local record hash (`None` when the
/// item does not exist locally) and `applied_local` the local hash right
/// after the last apply.
pub(crate) fn classify(
    applied: Option<&str>,
    hash: &str,
    local: Option<&str>,
    applied_local: Option<&str>,
    overridden: bool,
) -> ItemDecision {
    let change = match applied {
        None if local.is_some() => BundleChange::Exists,
        None => BundleChange::Added,
        Some(prev) if prev == hash && local.is_some() => BundleChange::Unchanged,
        Some(_) if local.is_none() => BundleChange::Added,
        Some(_) => BundleChange::Changed,
    };
    let local_modified = match (applied_local, local) {
        (Some(at_apply), Some(now)) => at_apply != now,
        _ => false,
    };
    let selected_by_default = match change {
        BundleChange::Added => true,
        BundleChange::Changed => !local_modified && !overridden,
        _ => false,
    };
    ItemDecision {
        change,
        local_modified,
        selected_by_default,
    }
}

/// Classify an item that left the bundle (`None`: already gone locally).
pub(crate) fn classify_removed(
    local: Option<&str>,
    applied_local: Option<&str>,
    overridden: bool,
) -> Option<ItemDecision> {
    local?;
    let local_modified = applied_local != local;
    Some(ItemDecision {
        change: BundleChange::Removed,
        local_modified,
        selected_by_default: !local_modified && !overridden,
    })
}

pub fn diff(
    state: &AppState,
    sub: &TeamSubscription,
    bundle: &TeamBundle,
) -> Result<BundlePreview, AppError> {
    let local_hashes = local_record_hashes(state)?;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in items(bundle) {
        let key = item.key();
        seen.insert(key.clone());
        let hash = item.hash();
        let local_exists = local_hashes.contains_key(&key);
        let overridden = sub.overrides.contains(&key);
        let ItemDecision {
            change,
            local_modified,
            selected_by_default,
        } = classify(
            sub.applied.get(&key).map(String::as_str),
            &hash,
            local_hashes.get(&key).map(String::as_str),
            sub.applied_local.get(&key).map(String::as_str),
            overridden,
        );
        let mut required = Vec::new();
        if let Item::Provider(p) = &item {
            let mut paths = Vec::new();
            secret_paths(&p.settings_config, &mut Vec::new(), &mut paths);
            if !local_exists {
                required = paths.into_iter().map(|(p, _)| p).collect();
            }
        }
        let local_json = local_item_json(state, &item)?;
        out.push(BundleItemDiff {
            key,
            kind: item.kind().to_string(),
            name: item.name(),
            change,
            local_modified,
            overridden,
            selected_by_default,
            required_secrets: required,
            fields: if matches!(change, BundleChange::Unchanged) {
                Vec::new()
            } else {
                field_diff(local_json.as_ref(), Some(&item.json()))
            },
        });
    }
    for key in sub.applied.keys().filter(|k| !seen.contains(*k)) {
        let overridden = sub.overrides.contains(key);
        let Some(d) = classify_removed(
            local_hashes.get(key).map(String::as_str),
            sub.applied_local.get(key).map(String::as_str),
            overridden,
        ) else {
            continue;
        };
        out.push(BundleItemDiff {
            key: key.clone(),
            kind: sync_records::kind_of_key(key).to_string(),
            name: key
                .split_once(':')
                .map(|(_, r)| r)
                .unwrap_or(key)
                .to_string(),
            change: d.change,
            local_modified: d.local_modified,
            overridden,
            selected_by_default: d.selected_by_default,
            required_secrets: Vec::new(),
            fields: Vec::new(),
        });
    }
    Ok(BundlePreview {
        subscription_id: sub.id.clone(),
        team: bundle.team.clone(),
        bundle_version: bundle.bundle_version,
        previous_version: sub.bundle_version,
        items: out,
        policy: bundle.policy.clone().filter(|p| !p.is_empty()),
    })
}

// ─── Apply ───────────────────────────────────────────────────

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct BundleApplyResult {
    pub applied: Vec<String>,
    pub removed: Vec<String>,
    pub errors: Vec<String>,
}

fn set_path(v: &mut Value, path: &str, value: &str) {
    let mut cur = v;
    let parts: Vec<&str> = path.split('.').collect();
    for (i, part) in parts.iter().enumerate() {
        let last = i == parts.len() - 1;
        cur = match cur {
            Value::Object(m) => {
                if last {
                    m.insert(part.to_string(), Value::String(value.to_string()));
                    return;
                }
                match m.get_mut(*part) {
                    Some(next) => next,
                    None => return,
                }
            }
            Value::Array(a) => match part.parse::<usize>().ok().and_then(|i| a.get_mut(i)) {
                Some(next) if !last => next,
                _ => return,
            },
            _ => return,
        };
    }
}

fn get_path<'a>(v: &'a Value, path: &str) -> Option<&'a str> {
    let mut cur = v;
    for part in path.split('.') {
        cur = match cur {
            Value::Object(m) => m.get(part)?,
            Value::Array(a) => a.get(part.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    cur.as_str()
}

fn apply_item(
    state: &AppState,
    item: &Item,
    secrets: Option<&HashMap<String, String>>,
) -> Result<(), AppError> {
    match item {
        Item::Provider(p) => {
            let app: AppType = p.app.parse()?;
            let existing = state.db.get_provider_by_id(&p.id, &p.app)?;
            let mut cfg = p.settings_config.clone();
            let mut paths = Vec::new();
            secret_paths(&cfg, &mut Vec::new(), &mut paths);
            for (path, _) in paths {
                let value = secrets
                    .and_then(|s| s.get(&path))
                    .map(String::as_str)
                    .filter(|v| !v.is_empty())
                    .or_else(|| {
                        existing
                            .as_ref()
                            .and_then(|e| get_path(&e.settings_config, &path))
                    });
                if let Some(v) = value {
                    set_path(&mut cfg, &path, v);
                }
            }
            let mut provider = existing.clone().unwrap_or_else(|| {
                Provider::with_id(p.id.clone(), p.name.clone(), Value::Null, None)
            });
            provider.name = p.name.clone();
            provider.settings_config = cfg;
            provider.website_url = p.website_url.clone();
            if p.notes.is_some() {
                provider.notes = p.notes.clone();
            }
            if p.category.is_some() {
                provider.category = p.category.clone();
            }
            if p.icon.is_some() {
                provider.icon = p.icon.clone();
            }
            if p.icon_color.is_some() {
                provider.icon_color = p.icon_color.clone();
            }
            if existing.is_some() {
                crate::services::ProviderService::update(state, app, None, provider)?;
            } else {
                provider.created_at = Some(chrono::Utc::now().timestamp_millis());
                crate::services::ProviderService::add(state, app, provider, false)?;
            }
        }
        Item::Mcp(m) => {
            // EX-01: bundles carry no MCP secrets; keep the member's own
            // env / headers values for the fields the bundle left blank.
            let mut server = m.clone();
            if let Some(local) = state.db.get_all_mcp_servers()?.get(&m.id) {
                keep_local_mcp_secrets(&mut server.server, &local.server);
            }
            crate::services::McpService::upsert_server(state, server)?
        }
        Item::SkillRepo(r) => state
            .db
            .save_skill_repo(&crate::services::skill::SkillRepo {
                owner: r.owner.clone(),
                name: r.name.clone(),
                branch: r.branch.clone(),
                enabled: true,
            })?,
        Item::Prompt(p) => {
            let app: AppType = p.app.parse()?;
            let now = chrono::Utc::now().timestamp();
            let existing = state.db.get_prompts(&p.app)?.get(&p.id).cloned();
            let prompt = Prompt {
                id: p.id.clone(),
                name: p.name.clone(),
                content: p.content.clone(),
                description: p.description.clone(),
                enabled: existing.as_ref().is_some_and(|e| e.enabled),
                created_at: existing.as_ref().and_then(|e| e.created_at).or(Some(now)),
                updated_at: Some(now),
                ..Default::default()
            };
            crate::services::PromptService::upsert_prompt(state, app, &p.id, prompt)?;
        }
        Item::Profile(p) => {
            let now = chrono::Utc::now().timestamp_millis();
            let existing = state.db.get_profile(&p.id)?;
            state.db.save_profile(&crate::database::Profile {
                id: p.id.clone(),
                name: p.name.clone(),
                payload: p.payload.to_string(),
                sort_order: existing.as_ref().and_then(|e| e.sort_order),
                created_at: existing.as_ref().and_then(|e| e.created_at).or(Some(now)),
                updated_at: Some(now),
            })?;
        }
        Item::Agent(a) => apply_library_item(state, LibraryKind::Agent, a)?,
        Item::Command(c) => apply_library_item(state, LibraryKind::Command, c)?,
    }
    Ok(())
}

/// Fill blank secret `env` / `headers` values of `incoming` from `local`.
fn keep_local_mcp_secrets(incoming: &mut Value, local: &Value) {
    for section in ["env", "headers", "http_headers"] {
        let Some(map) = incoming.get_mut(section).and_then(Value::as_object_mut) else {
            continue;
        };
        for (k, v) in map.iter_mut() {
            let blank = v.as_str().is_some_and(str::is_empty);
            if blank && crate::secrets::is_secret_key(k) {
                if let Some(old) = local.get(section).and_then(|m| m.get(k)) {
                    *v = old.clone();
                }
            }
        }
    }
}

fn remove_item(state: &AppState, key: &str) -> Result<(), AppError> {
    let (kind, rest) = key.split_once(':').unwrap_or(("", key));
    let unesc = |s: &str| s.replace("%2F", "/").replace("%25", "%");
    let parts: Vec<String> = rest.split('/').map(unesc).collect();
    match (kind, parts.as_slice()) {
        ("provider", [app, id]) => {
            if state.db.get_current_provider(app)?.as_deref() == Some(id.as_str()) {
                return Err(AppError::Message(format!(
                    "{id} is the current provider and was kept"
                )));
            }
            state.db.delete_provider(app, id)?;
        }
        ("mcp", [id]) => {
            crate::services::McpService::delete_server(state, id)?;
        }
        ("skill_repo", [owner, name]) => state.db.delete_skill_repo(owner, name)?,
        ("prompt", [app, id]) => {
            let app: AppType = app.parse()?;
            crate::services::PromptService::delete_prompt(state, app, id)?;
        }
        ("profile", [id]) => {
            state.db.delete_profile(id)?;
        }
        ("agent", [id]) => crate::services::library::delete(&state.db, LibraryKind::Agent, id)?,
        ("command", [id]) => crate::services::library::delete(&state.db, LibraryKind::Command, id)?,
        _ => {}
    }
    Ok(())
}

/// Apply the selected items of `bundle`. `secrets` maps item key → field
/// path → value for keys the member entered; `overrides` replaces the
/// subscription's pinned items.
pub fn apply(
    state: &AppState,
    sub_id: &str,
    bundle: &TeamBundle,
    selected: &[String],
    secrets: &HashMap<String, HashMap<String, String>>,
    overrides: Option<Vec<String>>,
) -> Result<BundleApplyResult, AppError> {
    let mut sub = find_sub(state, sub_id)?;
    if let Some(o) = overrides {
        sub.overrides = o;
    }
    let mut result = BundleApplyResult::default();
    let bundle_items = items(bundle);
    let in_bundle: std::collections::HashSet<String> = bundle_items.iter().map(Item::key).collect();
    let mut touched = Vec::new();
    for item in &bundle_items {
        let key = item.key();
        if !selected.contains(&key) || sub.overrides.contains(&key) {
            continue;
        }
        match apply_item(state, item, secrets.get(&key)) {
            Ok(()) => {
                sub.applied.insert(key.clone(), item.hash());
                touched.push(key.clone());
                result.applied.push(key);
            }
            Err(e) => result.errors.push(format!("{key}: {e}")),
        }
    }
    let removed_keys: Vec<String> = sub
        .applied
        .keys()
        .filter(|k| !in_bundle.contains(*k))
        .cloned()
        .collect();
    for key in removed_keys {
        if selected.contains(&key) && !sub.overrides.contains(&key) {
            match remove_item(state, &key) {
                Ok(()) => result.removed.push(key.clone()),
                Err(e) => {
                    result.errors.push(format!("{key}: {e}"));
                    continue;
                }
            }
        }
        // Not selected: it stays as a local item, no longer tracked.
        sub.applied.remove(&key);
        sub.applied_local.remove(&key);
    }
    // CL-02: install the policy's budgets and rules, then lock them.
    let new_policy = bundle.policy.clone().filter(|p| !p.is_empty());
    if let Some(p) = &new_policy {
        if let Err(e) = policy::install(&state.db, p) {
            result.errors.push(format!("policy: {e}"));
        }
    }
    sub.policy = new_policy;
    let local_hashes = local_record_hashes(state)?;
    for key in touched {
        if let Some(h) = local_hashes.get(&key) {
            sub.applied_local.insert(key, h.clone());
        }
    }
    sub.bundle_version = Some(bundle.bundle_version);
    if sub
        .available_version
        .is_some_and(|v| v <= bundle.bundle_version)
    {
        sub.available_version = None;
    }
    sub.team = Some(bundle.team.clone());
    sub.last_applied_at = Some(chrono::Utc::now().timestamp_millis());
    update_sub(state, sub)?;
    Ok(result)
}

// ─── Export (for team admins) ────────────────────────────────

/// Blank every secret value.
fn strip(v: &mut Value) {
    match v {
        Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                match val {
                    Value::String(s) if crate::secrets::is_secret_key(k) => s.clear(),
                    _ => strip(val),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strip),
        _ => {}
    }
}

/// Build an unsigned bundle from local items. `keys` limits the export
/// (record keys); `None` exports everything shareable.
pub fn export_bundle(
    state: &AppState,
    team: &str,
    bundle_version: u64,
    keys: Option<&[String]>,
) -> Result<String, AppError> {
    export_bundle_with_policy(state, team, bundle_version, keys, None)
}

/// [`export_bundle`] with an optional team policy (CL-02).
pub fn export_bundle_with_policy(
    state: &AppState,
    team: &str,
    bundle_version: u64,
    keys: Option<&[String]>,
    policy: Option<policy::TeamPolicy>,
) -> Result<String, AppError> {
    let wanted = |k: &str| keys.is_none_or(|ks| ks.iter().any(|x| x == k));
    let mut bundle = TeamBundle {
        format: BUNDLE_FORMAT.into(),
        version: 1,
        team: team.to_string(),
        bundle_version,
        generated_at: chrono::Utc::now().to_rfc3339(),
        providers: Vec::new(),
        mcp_servers: Vec::new(),
        skills: Vec::new(),
        prompts: Vec::new(),
        profiles: Vec::new(),
        agents: Vec::new(),
        commands: Vec::new(),
        policy: policy.filter(|p| !p.is_empty()),
    };
    for app in AppType::all() {
        for (id, p) in state.db.get_all_providers(app.as_str())? {
            let item = BundleProvider {
                app: app.as_str().into(),
                id: id.clone(),
                name: p.name.clone(),
                settings_config: p.settings_config.clone(),
                website_url: p.website_url.clone(),
                notes: p.notes.clone(),
                category: p.category.clone(),
                icon: p.icon.clone(),
                icon_color: p.icon_color.clone(),
            };
            if wanted(&Item::Provider(item.clone()).key()) {
                bundle.providers.push(item);
            }
        }
        for (_, pr) in state.db.get_prompts(app.as_str())? {
            let item = BundlePrompt {
                app: app.as_str().into(),
                id: pr.id.clone(),
                name: pr.name.clone(),
                content: pr.content.clone(),
                description: pr.description.clone(),
            };
            if wanted(&Item::Prompt(item.clone()).key()) {
                bundle.prompts.push(item);
            }
        }
    }
    for (_, m) in state.db.get_all_mcp_servers()? {
        if wanted(&Item::Mcp(m.clone()).key()) {
            bundle.mcp_servers.push(m);
        }
    }
    for r in state.db.get_skill_repos()? {
        let item = BundleSkillRepo {
            owner: r.owner,
            name: r.name,
            branch: r.branch,
        };
        if keys.is_some() && wanted(&Item::SkillRepo(item.clone()).key()) {
            bundle.skills.push(item);
        }
    }
    for p in state.db.get_all_profiles()? {
        let item = BundleProfile {
            id: p.id,
            name: p.name,
            payload: serde_json::from_str(&p.payload).unwrap_or(Value::Null),
        };
        if wanted(&Item::Profile(item.clone()).key()) {
            bundle.profiles.push(item);
        }
    }
    for kind in [LibraryKind::Agent, LibraryKind::Command] {
        for l in state.db.list_library_items(kind)? {
            let item = BundleLibraryItem {
                id: l.id,
                name: l.name,
                content: l.content,
                apps: l.apps,
            };
            let wrapped = match kind {
                LibraryKind::Agent => Item::Agent(item.clone()),
                LibraryKind::Command => Item::Command(item.clone()),
            };
            if wanted(&wrapped.key()) {
                match kind {
                    LibraryKind::Agent => bundle.agents.push(item),
                    LibraryKind::Command => bundle.commands.push(item),
                }
            }
        }
    }
    let mut value =
        serde_json::to_value(&bundle).map_err(|e| AppError::JsonSerialize { source: e })?;
    strip(&mut value);
    let mut text =
        serde_json::to_string_pretty(&value).map_err(|e| AppError::JsonSerialize { source: e })?;
    text.push('\n');
    // Guard: what we hand out must pass our own import checks.
    parse_bundle(text.as_bytes())?;
    Ok(text)
}

#[cfg(test)]
mod phase3_tests;
#[cfg(test)]
mod props_tests;
#[cfg(test)]
mod tests;
