//! The single description of the local API (QA-05): every method with its
//! parameters, result, error codes and CLI command, and every event a
//! subscriber can receive. [`super::methods::dispatch`] refuses names that
//! are not listed here, `app.info` reports them, and
//! `docs/reference/local-api.md` / `local-api.schema.json` are generated from
//! it (`spec_tests.rs` fails when they or `dispatch` drift).

#[cfg(test)]
use serde_json::{json, Map, Value};

/// JSON type of a parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ty {
    String,
    Bool,
    StringArray,
    /// An array of JSON objects.
    ObjectArray,
    /// A string from a fixed set.
    OneOf(&'static [&'static str]),
}

#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(test), allow(dead_code))]
pub struct Param {
    pub name: &'static str,
    pub ty: Ty,
    pub required: bool,
    pub doc: &'static str,
}

#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(test), allow(dead_code))]
pub struct Method {
    pub name: &'static str,
    /// Protocol version that added the method.
    pub since: u32,
    /// Changes data (the CLI asks for confirmation).
    pub mutation: bool,
    pub summary: &'static str,
    pub params: &'static [Param],
    /// Shape of `result`.
    pub result: &'static str,
    /// `error.data.code` values the method itself returns (besides
    /// `INVALID_INPUT` for a missing / malformed parameter).
    pub errors: &'static [&'static str],
    /// The `cc-switch-cli` command that calls it.
    pub cli: &'static str,
}

#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(test), allow(dead_code))]
pub struct Event {
    pub name: &'static str,
    pub doc: &'static str,
    /// Shape of the notification's `data`.
    pub data: &'static str,
}

const fn req(name: &'static str, ty: Ty, doc: &'static str) -> Param {
    Param {
        name,
        ty,
        required: true,
        doc,
    }
}

const fn opt(name: &'static str, ty: Ty, doc: &'static str) -> Param {
    Param {
        name,
        ty,
        required: false,
        doc,
    }
}

pub const APPS: &[&str] = &[
    "claude",
    "claude-desktop",
    "codex",
    "gemini",
    "grokbuild",
    "opencode",
    "openclaw",
    "hermes",
];
const APP: Ty = Ty::OneOf(APPS);
const PIN_APPS: Ty = Ty::OneOf(&["claude", "codex", "gemini"]);
const SCOPES: Ty = Ty::OneOf(&["claude", "codex", "claude-desktop"]);

/// Every method, in documentation order.
pub const METHODS: &[Method] = &[
    Method {
        name: "app.info",
        since: 1,
        mutation: false,
        summary: "Version, protocol, data folder and the method / event lists.",
        params: &[],
        result: "`{ version, protocol, minProtocol, portable, dataDir, methods: [{ name, mutation, since }], events: [name] }`",
        errors: &[],
        cli: "status",
    },
    Method {
        name: "apps.list",
        since: 1,
        mutation: false,
        summary: "Supported apps.",
        params: &[],
        result: "`[{ id, additive }]`",
        errors: &[],
        cli: "list [APP]",
    },
    Method {
        name: "providers.list",
        since: 1,
        mutation: false,
        summary: "Providers of one app (ids, names and categories only).",
        params: &[req("app", APP, "App id")],
        result: "`{ app, current, providers: [{ id, name, category, current }] }`",
        errors: &[],
        cli: "list [APP]",
    },
    Method {
        name: "providers.switch",
        since: 1,
        mutation: true,
        summary: "Switch an app's current provider, like the tray.",
        params: &[
            req("app", APP, "App id"),
            req("provider", Ty::String, "Provider id or name (case-insensitive)"),
        ],
        result: "`{ app, providerId, providerName, warnings: [string] }`",
        errors: &["switch.official_blocked_by_proxy"],
        cli: "switch <APP> <PROVIDER>",
    },
    Method {
        name: "profiles.list",
        since: 1,
        mutation: false,
        summary: "Projects and the active one per scope.",
        params: &[],
        result: "`{ current: { <scope>: id | null }, profiles: [{ id, name }] }`",
        errors: &[],
        cli: "profile list",
    },
    Method {
        name: "profiles.activate",
        since: 1,
        mutation: true,
        summary: "Activate a project.",
        params: &[
            req("profile", Ty::String, "Project id or name"),
            opt("scope", SCOPES, "Project scope (default `claude`)"),
            opt("cwd", Ty::String, "Folder the activation comes from (project variables, CA-13)"),
        ],
        result: "`{ profileId, profileName, scope, warnings: [string] }`",
        errors: &[],
        cli: "profile activate <PROJECT>",
    },
    Method {
        name: "proxy.status",
        since: 1,
        mutation: false,
        summary: "Local proxy state and per-app takeover flags.",
        params: &[],
        result: "proxy status (`running`, `address`, `port`, counters, …) plus `takeover: { <app>: { enabled, autoFailover } }`",
        errors: &[],
        cli: "proxy status",
    },
    Method {
        name: "usage.today",
        since: 1,
        mutation: false,
        summary: "Requests, cost and tokens since local midnight.",
        params: &[opt("app", APP, "Only this app")],
        result: "`{ totalRequests, totalCost, totalInputTokens, totalOutputTokens, totalCacheReadTokens, …, since, app }`",
        errors: &[],
        cli: "usage today [APP]",
    },
    Method {
        name: "proxy.start",
        since: 2,
        mutation: true,
        summary: "Start the local proxy (no takeover change).",
        params: &[],
        result: "`{ address, port, startedAt }`",
        errors: &["MESSAGE"],
        cli: "proxy start",
    },
    Method {
        name: "proxy.stop",
        since: 2,
        mutation: true,
        summary: "Stop the local proxy. Refused while an app is taken over, unless `restore` also restores the live configs.",
        params: &[opt("restore", Ty::Bool, "End every takeover and restore the live configs first")],
        result: "`{ stopped: true, restored }`",
        errors: &["local_api.proxy_takeover_active", "MESSAGE"],
        cli: "proxy stop [--restore]",
    },
    Method {
        name: "mcp.list",
        since: 2,
        mutation: false,
        summary: "MCP servers and the apps each is enabled for. Server specs (commands, URLs, env, headers) are never returned.",
        params: &[],
        result: "`{ servers: [{ id, name, description, transport, tags, apps: { <app>: bool } }] }`",
        errors: &[],
        cli: "mcp list",
    },
    Method {
        name: "mcp.toggle",
        since: 2,
        mutation: true,
        summary: "Enable or disable an MCP server for one app (writes the app's MCP config).",
        params: &[
            req("server", Ty::String, "Server id or name"),
            req("app", APP, "App id"),
            req("enabled", Ty::Bool, "Enable (`true`) or disable"),
        ],
        result: "`{ serverId, serverName, app, enabled }`",
        errors: &["mcp.claude_desktop_stdio_only"],
        cli: "mcp enable|disable <SERVER> <APP>",
    },
    Method {
        name: "prompts.list",
        since: 2,
        mutation: false,
        summary: "Prompts of an app (without their text).",
        params: &[req("app", APP, "App id")],
        result: "`{ app, compose, prompts: [{ id, name, description, enabled, ownerApp }] }`",
        errors: &[],
        cli: "prompts list <APP>",
    },
    Method {
        name: "prompts.enable",
        since: 2,
        mutation: true,
        summary: "Enable a prompt (the only one, unless composition is on) or disable it.",
        params: &[
            req("app", APP, "App id"),
            req("prompt", Ty::String, "Prompt id or name"),
            opt("enabled", Ty::Bool, "Default `true`"),
        ],
        result: "`{ app, promptId, promptName, enabled, compose }`",
        errors: &["prompt.unknown_variables"],
        cli: "prompts enable|disable <APP> <PROMPT>",
    },
    Method {
        name: "budgets.list",
        since: 2,
        mutation: false,
        summary: "Budgets with their spend in the current period (OB-01).",
        params: &[],
        result: "`{ budgets: [{ budget, spentUsd, remainingUsd, percent, periodKey, exceeded, sessionId?, lockedByTeam }] }`",
        errors: &[],
        cli: "budgets",
    },
    Method {
        name: "budgets.save",
        since: 2,
        mutation: true,
        summary: "Replace the whole budget list. Budgets locked by a team policy (CL-02) cannot be changed or removed.",
        params: &[req("budgets", Ty::ObjectArray, "The complete list of budgets, as `budgets.list` returns them under `budget`")],
        result: "Same as `budgets.list`",
        errors: &["team.policy_locked"],
        cli: "budgets save <FILE>",
    },
    Method {
        name: "sessions.cost",
        since: 2,
        mutation: false,
        summary: "Requests, tokens and cost logged for one session id.",
        params: &[req("sessionId", Ty::String, "Client session id (e.g. Claude Code's)")],
        result: "`{ sessionId, requests, inputTokens, outputTokens, cacheReadTokens, totalCostUsd (decimal string), providers: [id], firstTs, lastTs }`",
        errors: &[],
        cli: "session cost <SESSION>",
    },
    Method {
        name: "pins.list",
        since: 2,
        mutation: false,
        summary: "Providers pinned in a project folder's `.cc-switch.toml` (AG-01).",
        params: &[req("dir", Ty::String, "Project folder")],
        result: "`{ dir, pins: [{ app, provider, mode?, files }] }`",
        errors: &["project_pin.project_missing"],
        cli: "pin list [--dir DIR]",
    },
    Method {
        name: "pins.set",
        since: 2,
        mutation: true,
        summary: "Pin a provider for a project folder without switching globally.",
        params: &[
            req("dir", Ty::String, "Project folder"),
            req("app", PIN_APPS, "App id"),
            req("provider", Ty::String, "Provider id or name"),
        ],
        result: "`{ dir, app, provider, mode, files, warnings, hint? }`",
        errors: &["project_pin.unsupported_app", "project_pin.project_missing"],
        cli: "pin set <APP> <PROVIDER> [--dir DIR]",
    },
    Method {
        name: "pins.remove",
        since: 2,
        mutation: true,
        summary: "Remove a project pin and exactly what it wrote.",
        params: &[req("dir", Ty::String, "Project folder"), req("app", PIN_APPS, "App id")],
        result: "`{ dir, app, removed: true }`",
        errors: &["project_pin.unsupported_app", "project_pin.project_missing"],
        cli: "pin remove <APP> [--dir DIR]",
    },
    Method {
        name: "events.subscribe",
        since: 2,
        mutation: false,
        summary: "Receive events on this connection as JSON-RPC notifications. Calling it again replaces the filter. Only over the socket (not in the CLI's database mode).",
        params: &[opt("events", Ty::StringArray, "Event names (default: all)")],
        result: "`{ subscribed: [name] }`",
        errors: &["local_api.events_need_app"],
        cli: "events [EVENT...] [--count N]",
    },
    Method {
        name: "events.unsubscribe",
        since: 2,
        mutation: false,
        summary: "Stop notifications on this connection.",
        params: &[],
        result: "`{ subscribed: [] }`",
        errors: &["local_api.events_need_app"],
        cli: "events [EVENT...] [--count N]",
    },
];

/// Events delivered to subscribers.
pub const EVENTS: &[Event] = &[
    Event {
        name: "provider-switched",
        doc: "An app's current provider changed (window, tray, API, CLI, project activation or failover).",
        data: "`{ appType, providerId, source: \"app\" | \"failover\" }`",
    },
    Event {
        name: "profile-applied",
        doc: "A project was activated.",
        data: "`{ profileId, scope }`",
    },
    Event {
        name: "usage-log-recorded",
        doc: "New usage rows were logged (coalesced over 200 ms); re-read `usage.today` / `budgets.list`.",
        data: "`{}`",
    },
    Event {
        name: "budget-threshold",
        doc: "A budget crossed one of its thresholds (OB-01).",
        data: "`{ budgetId, budgetName, threshold, percent, spentUsd, amountUsd, period, sessionId, action }`",
    },
    Event {
        name: "limit-reached",
        doc: "A provider spend limit was reached.",
        data: "`{ app, … }` (the activity event's payload)",
    },
    Event {
        name: "proxy-state-changed",
        doc: "The proxy started, stopped or changed takeover (coalesced over 200 ms).",
        data: "`{}`",
    },
    Event {
        name: "mcp-toggled",
        doc: "An MCP server was enabled or disabled for an app.",
        data: "`{ serverId, app, enabled }`",
    },
    Event {
        name: "prompt-changed",
        doc: "A prompt was enabled or disabled.",
        data: "`{ app, promptId, enabled }`",
    },
    Event {
        name: "events.lagged",
        doc: "The subscriber fell behind and missed events; re-read what it shows.",
        data: "`{ missed }`",
    },
];

pub fn method(name: &str) -> Option<&'static Method> {
    METHODS.iter().find(|m| m.name == name)
}

pub fn event(name: &str) -> Option<&'static Event> {
    EVENTS.iter().find(|e| e.name == name)
}

#[cfg(test)]
fn ty_text(ty: Ty) -> String {
    match ty {
        Ty::String => "string".into(),
        Ty::Bool => "boolean".into(),
        Ty::StringArray => "string[]".into(),
        Ty::ObjectArray => "object[]".into(),
        Ty::OneOf(values) => values
            .iter()
            .map(|v| format!("`{v}`"))
            .collect::<Vec<_>>()
            .join(" \\| "),
    }
}

#[cfg(test)]
/// The generated part of `docs/reference/local-api.md`.
pub fn render_markdown() -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Protocol version **{}** (clients of version {} keep working).\n\n",
        super::PROTOCOL_VERSION,
        super::MIN_PROTOCOL_VERSION
    ));
    out.push_str("| Method | Since | Changes data | CLI |\n|---|---|---|---|\n");
    for m in METHODS {
        out.push_str(&format!(
            "| [`{}`](#{}) | v{} | {} | `{}` |\n",
            m.name,
            m.name.replace('.', ""),
            m.since,
            if m.mutation { "yes" } else { "no" },
            m.cli.replace('|', "\\|")
        ));
    }
    for m in METHODS {
        out.push_str(&format!("\n### `{}`\n\n{}\n\n", m.name, m.summary));
        if m.params.is_empty() {
            out.push_str("Params: none.\n\n");
        } else {
            out.push_str("| Param | Type | Required | |\n|---|---|---|---|\n");
            for p in m.params {
                out.push_str(&format!(
                    "| `{}` | {} | {} | {} |\n",
                    p.name,
                    ty_text(p.ty),
                    if p.required { "yes" } else { "no" },
                    p.doc
                ));
            }
            out.push('\n');
        }
        out.push_str(&format!("Result: {}\n\n", m.result));
        if !m.errors.is_empty() {
            let codes: Vec<String> = m.errors.iter().map(|e| format!("`{e}`")).collect();
            out.push_str(&format!("Errors: {}\n\n", codes.join(", ")));
        }
        out.push_str(&format!("CLI: `cc-switch-cli {}`\n", m.cli));
    }
    out.push_str("\n### Events\n\n| Event | When | `data` |\n|---|---|---|\n");
    for e in EVENTS {
        out.push_str(&format!("| `{}` | {} | {} |\n", e.name, e.doc, e.data));
    }
    out
}

#[cfg(test)]
fn ty_schema(ty: Ty, doc: &str) -> Value {
    let mut v = match ty {
        Ty::String => json!({ "type": "string" }),
        Ty::Bool => json!({ "type": "boolean" }),
        Ty::StringArray => json!({ "type": "array", "items": { "type": "string" } }),
        Ty::ObjectArray => json!({ "type": "array", "items": { "type": "object" } }),
        Ty::OneOf(values) => json!({ "type": "string", "enum": values }),
    };
    v["description"] = json!(doc);
    v
}

#[cfg(test)]
/// JSON Schema (2020-12) of a request line, a notification line, and the
/// method / event names, for third-party clients
/// (`docs/reference/local-api.schema.json`).
pub fn json_schema() -> Value {
    let mut defs = Map::new();
    let mut requests = vec![json!({ "$ref": "#/$defs/auth" })];
    defs.insert(
        "auth".into(),
        json!({
            "description": "First request on every connection.",
            "type": "object",
            "required": ["jsonrpc", "method", "params"],
            "properties": {
                "jsonrpc": { "const": "2.0" },
                "id": { "type": ["integer", "string"] },
                "method": { "const": "auth" },
                "params": {
                    "type": "object",
                    "required": ["token"],
                    "properties": { "token": { "type": "string" } }
                }
            }
        }),
    );
    for m in METHODS {
        let mut props = Map::new();
        let mut required = Vec::new();
        for p in m.params {
            props.insert(p.name.into(), ty_schema(p.ty, p.doc));
            if p.required {
                required.push(p.name);
            }
        }
        let key = m.name.replace('.', "_");
        defs.insert(
            key.clone(),
            json!({
                "description": m.summary,
                "type": "object",
                "required": ["jsonrpc", "method"],
                "properties": {
                    "jsonrpc": { "const": "2.0" },
                    "id": { "type": ["integer", "string"] },
                    "method": { "const": m.name },
                    "params": {
                        "type": "object",
                        "properties": props,
                        "required": required,
                    }
                },
                "x-since": m.since,
                "x-mutation": m.mutation,
                "x-result": m.result,
                "x-errors": m.errors,
                "x-cli": format!("cc-switch-cli {}", m.cli),
            }),
        );
        requests.push(json!({ "$ref": format!("#/$defs/{key}") }));
    }
    defs.insert("request".into(), json!({ "oneOf": requests }));
    defs.insert(
        "notification".into(),
        json!({
            "description": "Pushed to connections that called events.subscribe (no id).",
            "type": "object",
            "required": ["jsonrpc", "method", "params"],
            "properties": {
                "jsonrpc": { "const": "2.0" },
                "method": { "const": "event" },
                "params": {
                    "type": "object",
                    "required": ["event", "data", "ts"],
                    "properties": {
                        "event": { "enum": EVENTS.iter().map(|e| e.name).collect::<Vec<_>>() },
                        "data": { "type": "object" },
                        "ts": { "type": "integer", "description": "Unix milliseconds" }
                    }
                }
            }
        }),
    );
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://github.com/farion1231/cc-switch/docs/reference/local-api.schema.json",
        "title": "CC Switch local API",
        "description": "Newline-delimited JSON-RPC 2.0. Generated from src-tauri/src/local_api/spec.rs.",
        "x-protocol": super::PROTOCOL_VERSION,
        "x-min-protocol": super::MIN_PROTOCOL_VERSION,
        "oneOf": [
            { "$ref": "#/$defs/request" },
            { "$ref": "#/$defs/notification" }
        ],
        "$defs": defs,
    })
}
