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
        Command::Help
        | Command::Version
        | Command::Hook { .. }
        | Command::Statusline { .. }
        | Command::Completions { .. }
        | Command::Run { .. }
        | Command::ProxyServe { .. }
        | Command::Complete { .. } => {}
    }
    out
}
