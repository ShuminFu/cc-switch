//! Human-readable output of the CLI parity commands (CCS-1301). `--json`
//! prints the result value itself instead.

use serde_json::Value;

use super::ops::Request;

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// `seconds` (or milliseconds when `ms`) since the epoch as UTC RFC 3339.
fn time(v: &Value, ms: bool) -> String {
    let Some(n) = v.as_i64() else {
        return "-".to_string();
    };
    let at = if ms {
        chrono::DateTime::from_timestamp_millis(n)
    } else {
        chrono::DateTime::from_timestamp(n, 0)
    };
    at.map(|t| t.format("%Y-%m-%d %H:%M:%SZ").to_string())
        .unwrap_or_else(|| n.to_string())
}

fn provider_label(name: &Value, id: &Value) -> String {
    match (name.as_str(), id.as_str()) {
        (Some(name), Some(id)) if name != id => format!("{name} ({id})"),
        (_, Some(id)) => id.to_string(),
        (Some(name), None) => name.to_string(),
        _ => "-".to_string(),
    }
}

fn warnings(value: &Value, out: &mut String) {
    for w in value["warnings"].as_array().into_iter().flatten() {
        out.push_str(&format!("\nwarning: {}", w.as_str().unwrap_or_default()));
    }
}

fn history_line(e: &Value) -> String {
    let mut line = format!(
        "{}  {}  {:<14} {} -> {}",
        s(e, "id"),
        time(&e["at"], true),
        s(e, "app"),
        provider_label(&e["fromName"], &e["fromId"]),
        provider_label(&e["toName"], &e["toId"]),
    );
    let source = s(e, "source");
    if !source.is_empty() {
        line.push_str(&format!("  [{source}]"));
    }
    if s(e, "kind") == "revert" && source != "revert" {
        line.push_str("  (revert)");
    }
    if let Some(group) = e["groupId"].as_str() {
        line.push_str(&format!("  group {group}"));
    }
    line
}

/// Output of the requests added for CLI parity.
pub(super) fn render_more(request: &Request, value: &Value) -> String {
    match request {
        Request::Preview { .. } => {
            let mut out = format!(
                "Dry run: switching {} to {} ({}) would",
                s(value, "app"),
                s(value, "name"),
                s(value, "providerId")
            );
            if s(value, "mode") == "proxyHotSwitch" {
                out.push_str(" only change the provider the proxy routes to (no files).");
            } else {
                let files: Vec<&Value> = value["files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|f| f["changed"] == true)
                    .collect();
                if files.is_empty() {
                    out.push_str(" change no files.");
                }
                for (i, f) in files.iter().enumerate() {
                    out.push_str(if i == 0 { " write:" } else { "" });
                    let verb = if f["deleted"] == true {
                        "delete"
                    } else if f["existed"] == true {
                        "update"
                    } else {
                        "create"
                    };
                    out.push_str(&format!("\n  {verb} {}", s(f, "path")));
                }
                for f in files {
                    let diff = s(f, "diff");
                    if !diff.is_empty() {
                        out.push_str("\n\n");
                        out.push_str(diff.trim_end());
                    }
                }
            }
            warnings(value, &mut out);
            out
        }
        Request::History { .. } => {
            let lines: Vec<String> = value
                .as_array()
                .into_iter()
                .flatten()
                .map(history_line)
                .collect();
            if lines.is_empty() {
                "No switch history.".to_string()
            } else {
                lines.join("\n")
            }
        }
        Request::Revert { .. } => {
            let entries = value["entries"].as_array().cloned().unwrap_or_default();
            let mut out = format!(
                "Reverted ({} {}):",
                entries.len(),
                if entries.len() == 1 { "app" } else { "apps" }
            );
            for e in &entries {
                out.push_str(&format!("\n  {}", history_line(e)));
            }
            if value["byteIdentical"] == false {
                out.push_str("\nnote: the restored files differ from the recorded ones");
            }
            warnings(value, &mut out);
            out
        }
        Request::Bind { .. } => {
            let mode = if s(value, "mode") == "autoSwitch" {
                "auto-switch"
            } else {
                "project-local"
            };
            let mut out = format!(
                "Bound {} for {} to {} ({mode})",
                s(value, "path"),
                s(value, "app"),
                s(value, "providerId")
            );
            let keys: Vec<&str> = value["managedKeys"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            if !keys.is_empty() {
                out.push_str(&format!("\nwrote: {}", keys.join(", ")));
            }
            out
        }
        Request::SyncPush { .. } => {
            let mut out = "Uploaded to the sync remote".to_string();
            if value["mergedRemote"] == true {
                out.push_str(" (merged another device's changes first)");
            }
            if let Some(w) = value["warning"].as_str() {
                out.push_str(&format!("\nwarning: {w}"));
            }
            out
        }
        Request::SyncPull => {
            let mut out = "Downloaded from the sync remote".to_string();
            if let Some(w) = value["warning"].as_str() {
                out.push_str(&format!("\nwarning: {w}"));
            }
            out
        }
        Request::SyncStatus => value
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| {
                let backend = s(row, "backend");
                if row["configured"] != true {
                    return format!("{backend:<8} not configured");
                }
                let mut line = format!(
                    "{backend:<8} {}{}  last sync {}",
                    if row["enabled"] == true {
                        "enabled"
                    } else {
                        "disabled"
                    },
                    if row["autoSync"] == true {
                        ", auto"
                    } else {
                        ""
                    },
                    time(&row["lastSyncAt"], false)
                );
                if let Some(e) = row["lastError"].as_str() {
                    line.push_str(&format!("  error: {e}"));
                }
                line
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Request::BackupNow => {
            let mut out = match value["lastBackupFile"].as_str() {
                Some(file) => format!("Backup created: {file}"),
                None => "No backup created".to_string(),
            };
            if let Some(e) = value["lastError"].as_str() {
                out.push_str(&format!("\nerror: {e}"));
            }
            if let Some(e) = value["lastRemoteError"].as_str() {
                out.push_str(&format!("\nremote upload error: {e}"));
            }
            out
        }
        Request::BackupList => {
            let lines: Vec<String> = value
                .as_array()
                .into_iter()
                .flatten()
                .map(|b| {
                    format!(
                        "{}  {}  {} bytes{}",
                        s(b, "filename"),
                        s(b, "createdAt"),
                        b["sizeBytes"],
                        if b["pinned"] == true {
                            "  (pinned)"
                        } else {
                            ""
                        }
                    )
                })
                .collect();
            if lines.is_empty() {
                "No backups.".to_string()
            } else {
                lines.join("\n")
            }
        }
        Request::McpHealth => {
            let lines: Vec<String> = value
                .as_array()
                .into_iter()
                .flatten()
                .map(|h| {
                    let mut line = format!(
                        "{:<24} {}",
                        provider_label(&h["name"], &h["serverId"]),
                        s(h, "status")
                    );
                    if let Some(n) = h["toolCount"].as_u64() {
                        line.push_str(&format!("  {n} {}", if n == 1 { "tool" } else { "tools" }));
                    }
                    if let Some(e) = h["error"].as_str() {
                        line.push_str(&format!("  {e}"));
                    }
                    line
                })
                .collect();
            if lines.is_empty() {
                "No MCP servers.".to_string()
            } else {
                lines.join("\n")
            }
        }
        Request::Env {
            shell: Some(shell), ..
        } => super::hook::render_env(value, shell).unwrap_or_else(|e| format!("# {e}")),
        Request::Env { shell: None, .. } => {
            let mut out = String::new();
            for b in value["bound"].as_array().into_iter().flatten() {
                out.push_str(&format!(
                    "{} -> {} (bound at {})\n",
                    s(b, "app"),
                    s(b, "providerId"),
                    s(b, "path")
                ));
            }
            for sw in value["switched"].as_array().into_iter().flatten() {
                out.push_str(&format!(
                    "switched {} to {}\n",
                    s(sw, "app"),
                    s(sw, "providerId")
                ));
            }
            if out.is_empty() {
                out.push_str("No provider is bound to this directory.");
            }
            let mut out = out.trim_end().to_string();
            warnings(value, &mut out);
            out
        }
        // Rendered by `super::render`.
        Request::Ping
        | Request::List { .. }
        | Request::Use { .. }
        | Request::Status
        | Request::ProxyStart
        | Request::ProxyStop
        | Request::ProfileList
        | Request::ProfileUse { .. }
        | Request::Export { .. } => String::new(),
    }
}
