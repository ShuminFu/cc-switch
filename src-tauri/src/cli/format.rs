//! Human-readable output of the CLI.

use serde_json::Value;

use super::Command;

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn n(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn warnings(v: &Value, out: &mut String) {
    for w in v
        .get("warnings")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        out.push_str(&format!("warning: {}\n", w.as_str().unwrap_or_default()));
    }
}

fn duration(secs: u64) -> String {
    let (h, m) = (secs / 3600, (secs % 3600) / 60);
    if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

pub fn human(cmd: &Command, v: &Value, remote: bool) -> String {
    let mut out = String::new();
    match cmd {
        Command::Status => {
            out.push_str(&format!(
                "CC Switch {} — {}\n",
                s(v, "version"),
                if remote {
                    "app running (local API)"
                } else {
                    "app not running (database mode)"
                }
            ));
            out.push_str(&format!("data: {}\n", s(v, "dataDir")));
            if v.get("portable").and_then(Value::as_bool) == Some(true) {
                out.push_str("portable mode\n");
            }
        }
        Command::List { .. } => {
            let groups = v.as_array().cloned().unwrap_or_default();
            if groups.is_empty() {
                out.push_str("no providers\n");
            }
            for group in groups {
                out.push_str(&format!("{}:\n", s(&group, "app")));
                for p in group
                    .get("providers")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let mark = if p.get("current").and_then(Value::as_bool) == Some(true) {
                        '*'
                    } else {
                        ' '
                    };
                    out.push_str(&format!("  {mark} {}  ({})\n", s(p, "name"), s(p, "id")));
                }
            }
        }
        Command::Switch { .. } => {
            out.push_str(&format!(
                "Switched {} to {}.\n",
                s(v, "app"),
                s(v, "providerName")
            ));
            warnings(v, &mut out);
        }
        Command::ProfileList => {
            let current = v.get("current").cloned().unwrap_or_default();
            let profiles = v
                .get("profiles")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if profiles.is_empty() {
                out.push_str("no projects\n");
            }
            for p in profiles {
                let id = s(&p, "id");
                let scopes: Vec<&str> = current
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter(|(_, cur)| cur.as_str() == Some(id))
                    .map(|(scope, _)| scope.as_str())
                    .collect();
                let mark = if scopes.is_empty() { ' ' } else { '*' };
                let active = if scopes.is_empty() {
                    String::new()
                } else {
                    format!("  [active: {}]", scopes.join(", "))
                };
                out.push_str(&format!("{mark} {}  ({id}){active}\n", s(&p, "name")));
            }
        }
        Command::ProfileActivate { .. } => {
            out.push_str(&format!(
                "Activated project {} ({}).\n",
                s(v, "profileName"),
                s(v, "scope")
            ));
            warnings(v, &mut out);
        }
        Command::ProxyStatus => {
            if v.get("running").and_then(Value::as_bool) == Some(true) {
                out.push_str(&format!(
                    "proxy: running on {}:{} for {}, {} requests ({:.0}% ok)\n",
                    s(v, "address"),
                    n(v, "port"),
                    duration(n(v, "uptime_seconds").max(n(v, "uptimeSeconds"))),
                    n(v, "total_requests").max(n(v, "totalRequests")),
                    v.get("success_rate")
                        .or_else(|| v.get("successRate"))
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0)
                ));
            } else {
                out.push_str("proxy: stopped\n");
            }
            for (app, flags) in v
                .get("takeover")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                let on = |k: &str| {
                    if flags.get(k).and_then(Value::as_bool) == Some(true) {
                        "on"
                    } else {
                        "off"
                    }
                };
                out.push_str(&format!(
                    "  {app}: takeover {}, failover {}\n",
                    on("enabled"),
                    on("autoFailover")
                ));
            }
        }
        Command::UsageToday { .. } => {
            let scope = v
                .get("app")
                .and_then(Value::as_str)
                .map(|a| format!(" ({a})"))
                .unwrap_or_default();
            out.push_str(&format!(
                "today{scope}: {} requests, ${}, {} input / {} output tokens, {} cache read\n",
                n(v, "totalRequests"),
                s(v, "totalCost"),
                n(v, "totalInputTokens"),
                n(v, "totalOutputTokens"),
                n(v, "totalCacheReadTokens"),
            ));
        }
        Command::ProxyStart => out.push_str(&format!(
            "proxy: running on {}:{}\n",
            s(v, "address"),
            n(v, "port")
        )),
        Command::ProxyStop => out.push_str(
            if v.get("restored").and_then(Value::as_bool) == Some(true) {
                "proxy: stopped, live configs restored\n"
            } else {
                "proxy: stopped\n"
            },
        ),
        Command::Budgets
        | Command::BudgetsSave { .. }
        | Command::SessionCost { .. }
        | Command::McpList
        | Command::McpToggle { .. }
        | Command::PromptsList { .. }
        | Command::PromptsToggle { .. }
        | Command::PinList
        | Command::PinSet { .. }
        | Command::PinRemove { .. } => v2(cmd, v, &mut out),
        Command::Help
        | Command::Version
        | Command::Hook { .. }
        | Command::Statusline { .. }
        | Command::Completions { .. }
        | Command::Run { .. }
        | Command::Events { .. }
        | Command::ProxyServe { .. }
        | Command::Complete { .. } => {}
    }
    out
}

fn f(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn on(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool) == Some(true)
}

fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v.get(key).and_then(Value::as_array).into_iter().flatten()
}

/// EX-05 commands.
fn v2(cmd: &Command, v: &Value, out: &mut String) {
    match cmd {
        Command::Budgets | Command::BudgetsSave { .. } => {
            if list(v, "budgets").next().is_none() {
                out.push_str("no budgets\n");
            }
            for b in list(v, "budgets") {
                let budget = b.get("budget").cloned().unwrap_or_default();
                out.push_str(&format!(
                    "{}: ${:.2} / ${:.2} ({:.0}%){}  [{}]{}\n",
                    s(&budget, "name"),
                    f(b, "spentUsd"),
                    f(&budget, "amountUsd"),
                    f(b, "percent"),
                    if on(b, "exceeded") { " exceeded" } else { "" },
                    s(b, "periodKey"),
                    if budget.get("enabled").and_then(Value::as_bool) == Some(false) {
                        " (off)"
                    } else {
                        ""
                    },
                ));
            }
        }
        Command::SessionCost { .. } => out.push_str(&format!(
            "session {}: {} requests, ${}, {} input / {} output tokens, {} cache read\n",
            s(v, "sessionId"),
            n(v, "requests"),
            s(v, "totalCostUsd"),
            n(v, "inputTokens"),
            n(v, "outputTokens"),
            n(v, "cacheReadTokens"),
        )),
        Command::McpList => {
            if list(v, "servers").next().is_none() {
                out.push_str("no MCP servers\n");
            }
            for server in list(v, "servers") {
                let apps: Vec<&str> = server
                    .get("apps")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten()
                    .filter(|(_, on)| on.as_bool() == Some(true))
                    .map(|(app, _)| app.as_str())
                    .collect();
                out.push_str(&format!(
                    "{}  ({}, {}): {}\n",
                    s(server, "name"),
                    s(server, "id"),
                    s(server, "transport"),
                    if apps.is_empty() {
                        "off".to_string()
                    } else {
                        apps.join(", ")
                    }
                ));
            }
        }
        Command::McpToggle { .. } => out.push_str(&format!(
            "{} MCP server {} for {}.\n",
            if on(v, "enabled") {
                "Enabled"
            } else {
                "Disabled"
            },
            s(v, "serverName"),
            s(v, "app")
        )),
        Command::PromptsList { .. } => {
            out.push_str(&format!(
                "{}{}:\n",
                s(v, "app"),
                if on(v, "compose") {
                    " (composition on)"
                } else {
                    ""
                }
            ));
            for p in list(v, "prompts") {
                let mark = if on(p, "enabled") { '*' } else { ' ' };
                let shared = p
                    .get("ownerApp")
                    .and_then(Value::as_str)
                    .map(|o| format!("  [from {o}]"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "  {mark} {}  ({}){shared}\n",
                    s(p, "name"),
                    s(p, "id")
                ));
            }
        }
        Command::PromptsToggle { .. } => out.push_str(&format!(
            "{} {} prompt {}.\n",
            if on(v, "enabled") {
                "Enabled"
            } else {
                "Disabled"
            },
            s(v, "app"),
            s(v, "promptName")
        )),
        Command::PinList => {
            if list(v, "pins").next().is_none() {
                out.push_str(&format!("no pins in {}\n", s(v, "dir")));
            }
            for p in list(v, "pins") {
                let mode = p
                    .get("mode")
                    .and_then(Value::as_str)
                    .map(|m| format!("  ({m})"))
                    .unwrap_or_else(|| "  (not applied on this device)".into());
                out.push_str(&format!("{}: {}{mode}\n", s(p, "app"), s(p, "provider")));
            }
        }
        Command::PinSet { .. } => {
            out.push_str(&format!(
                "Pinned {} to {} in {} ({}).\n",
                s(v, "app"),
                s(v, "provider"),
                s(v, "dir"),
                s(v, "mode")
            ));
            warnings(v, out);
            if let Some(hint) = v.get("hint").and_then(Value::as_str) {
                out.push_str(&format!("use: {hint}\n"));
            }
        }
        Command::PinRemove { .. } => out.push_str(&format!(
            "Removed the {} pin in {}.\n",
            s(v, "app"),
            s(v, "dir")
        )),
        _ => {}
    }
}
