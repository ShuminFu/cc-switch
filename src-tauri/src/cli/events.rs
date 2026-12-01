//! `cc-switch-cli events` (EX-05): subscribe over the local API and print
//! each event as it arrives (one JSON object per line with `--json`).

use std::io::Write;
use std::time::Duration;

use serde_json::{json, Value};

use super::{exit, Backend, Options};

/// How long one wait for an event lasts before checking again.
const POLL: Duration = Duration::from_secs(3600);

fn human(ev: &Value) -> String {
    let ts = ev.get("ts").and_then(Value::as_i64).unwrap_or_default();
    let time = chrono::DateTime::from_timestamp_millis(ts)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%H:%M:%S")
                .to_string()
        })
        .unwrap_or_default();
    let name = ev.get("event").and_then(Value::as_str).unwrap_or_default();
    let data = ev.get("data").cloned().unwrap_or(Value::Null);
    let data = match data.as_object() {
        Some(o) if o.is_empty() => String::new(),
        _ => format!(" {data}"),
    };
    format!("{time} {name}{data}")
}

/// Print events until `--count` is reached (or forever).
pub(super) async fn watch(
    backend: &mut Backend,
    names: &[String],
    opts: &Options,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let Backend::Remote(client) = backend else {
        let _ = writeln!(
            err,
            "error: events need the running CC Switch app (local API)"
        );
        return exit::UNREACHABLE;
    };
    let filter = (!names.is_empty()).then_some(names);
    let subscribed = match client
        .call("events.subscribe", json!({ "events": filter }))
        .await
    {
        Ok(v) => v,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return exit::FAILED;
        }
    };
    if !opts.quiet && !opts.json {
        let list: Vec<&str> = subscribed
            .get("subscribed")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let _ = writeln!(err, "listening for {} (Ctrl-C to stop)", list.join(", "));
    }
    let mut seen = 0u64;
    while opts.count.is_none_or(|n| seen < n) {
        match client.next_event(POLL).await {
            Ok(Some(ev)) => {
                seen += 1;
                let line = if opts.json {
                    ev.to_string()
                } else {
                    human(&ev)
                };
                if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
                    return exit::OK; // stdout closed (e.g. `| head`)
                }
            }
            Ok(None) => {}
            Err(e) => {
                let _ = writeln!(err, "error: {e}");
                return exit::FAILED;
            }
        }
    }
    let _ = client.call("events.unsubscribe", json!({})).await;
    exit::OK
}
