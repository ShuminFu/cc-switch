//! Protocol-contract validators for converted SSE streams (test only).
//!
//! The stream converters are tested mostly with substring assertions, which
//! cannot see event-order or item-lifecycle violations. These validators check
//! the whole stream against the OpenAI Responses streaming contract and
//! panic with the offending event on a violation.

use bytes::Bytes;
use futures::{Stream, StreamExt};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// Wrap a converter's output stream so that `validate` runs on the complete
/// output once the stream ends. Items pass through unchanged.
pub(crate) fn checked_stream<E: Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
    validate: fn(&str) -> Vec<SseEvent>,
) -> impl Stream<Item = Result<Bytes, E>> + Send {
    let output = Arc::new(Mutex::new(Vec::<u8>::new()));
    let sink = output.clone();
    let check = futures::stream::once(async move {
        let bytes = std::mem::take(&mut *output.lock().unwrap());
        validate(&String::from_utf8_lossy(&bytes));
        None
    })
    .filter_map(futures::future::ready);
    stream
        .inspect(move |item| {
            if let Ok(bytes) = item {
                sink.lock().unwrap().extend_from_slice(bytes);
            }
        })
        .chain(check)
}

/// One parsed SSE event: its `event:` name (or `data.type`) and JSON payload.
#[derive(Debug, Clone)]
pub(crate) struct SseEvent {
    pub name: String,
    pub data: Value,
}

/// Parse SSE text into events. Comment-only blocks and `[DONE]` are skipped.
pub(crate) fn parse_events(sse: &str) -> Vec<SseEvent> {
    let normalized = sse.replace("\r\n", "\n");
    let mut events = Vec::new();
    for block in normalized.split("\n\n") {
        let mut name = None;
        let mut data_lines = Vec::new();
        for line in block.lines() {
            if let Some(value) = line.strip_prefix("event:") {
                name = Some(value.trim().to_string());
            } else if let Some(value) = line.strip_prefix("data:") {
                data_lines.push(value.strip_prefix(' ').unwrap_or(value));
            }
        }
        if data_lines.is_empty() {
            continue;
        }
        let data = data_lines.join("\n");
        if data.trim() == "[DONE]" {
            continue;
        }
        let data: Value = serde_json::from_str(&data)
            .unwrap_or_else(|e| panic!("SSE data is not JSON ({e}): {data}"));
        let name = name
            .or_else(|| data.get("type").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_default();
        events.push(SseEvent { name, data });
    }
    events
}

/// Items are tracked by id; items the protocol lets go without one (such as a
/// client-executed `tool_search_call`) by their output_index.
fn item_key(item: &Value, output_index: u64) -> String {
    item.get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("#{output_index}"))
}

fn is_responses_terminal(name: &str) -> bool {
    matches!(
        name,
        "response.completed" | "response.failed" | "response.incomplete" | "error"
    )
}

/// Validate an OpenAI Responses SSE stream:
/// - `response.created` comes first (or the stream is a lone failure);
/// - exactly one terminal event (`response.completed|failed|incomplete` or
///   `error`), and it is last;
/// - every `output_item.added` has exactly one `output_item.done` with the same
///   id and output_index; ids and output_index values are unique;
/// - item-scoped events (deltas, parts, `*.done`) only appear while their item
///   is open;
/// - the terminal response id equals the created id;
/// - a terminal `response.output` equals the done items in output_index order.
///
/// Returns the parsed events so callers can make further assertions.
pub(crate) fn assert_responses_stream_contract(sse: &str) -> Vec<SseEvent> {
    let events = parse_events(sse);
    if events.is_empty() {
        return events;
    }
    let fail = |index: usize, why: &str| -> ! {
        panic!(
            "Responses stream contract violated at event #{index} ({}): {why}\nstream:\n{sse}",
            events[index].name
        )
    };

    // A failure before the response started is reported as a lone terminal.
    let lone_failure =
        events.len() == 1 && matches!(events[0].name.as_str(), "response.failed" | "error");
    if events[0].name != "response.created" && !lone_failure {
        fail(0, "the first event must be response.created");
    }
    let created_id = events[0]
        .data
        .pointer("/response/id")
        .and_then(Value::as_str)
        .map(str::to_string);

    let terminals: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, event)| is_responses_terminal(&event.name))
        .map(|(index, _)| index)
        .collect();
    match terminals.as_slice() {
        [index] if *index == events.len() - 1 => {}
        [] => fail(events.len() - 1, "the stream has no terminal event"),
        [index] => fail(*index, "the terminal event must be the last event"),
        [_, second, ..] => fail(*second, "the stream has more than one terminal event"),
    }

    // item id -> output_index of items currently open
    let mut open: HashMap<String, u64> = HashMap::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut seen_indexes: HashSet<u64> = HashSet::new();
    let mut done_items: BTreeMap<u64, Value> = BTreeMap::new();

    for (index, event) in events.iter().enumerate() {
        let name = event.name.as_str();
        match name {
            "response.created" if index != 0 => fail(index, "response.created repeated"),
            "response.output_item.added" => {
                let item = event.data.get("item").unwrap_or(&Value::Null);
                let Some(output_index) = event.data.get("output_index").and_then(Value::as_u64)
                else {
                    fail(index, "output_item.added without output_index")
                };
                let id = &item_key(item, output_index);
                if !seen_ids.insert(id.to_string()) {
                    fail(index, &format!("item id {id} added twice"));
                }
                if !seen_indexes.insert(output_index) {
                    fail(index, &format!("output_index {output_index} added twice"));
                }
                open.insert(id.to_string(), output_index);
            }
            "response.output_item.done" => {
                let item = event.data.get("item").unwrap_or(&Value::Null);
                let output_index = event.data.get("output_index").and_then(Value::as_u64);
                let id = &item_key(item, output_index.unwrap_or(u64::MAX));
                match open.remove(id) {
                    Some(added_index) if Some(added_index) == output_index => {
                        done_items.insert(added_index, item.clone());
                    }
                    Some(_) => fail(
                        index,
                        &format!("item {id} done with a different output_index"),
                    ),
                    None => fail(index, &format!("item {id} done without being open")),
                }
            }
            _ if is_responses_terminal(name) => {
                let terminal_id = event.data.pointer("/response/id").and_then(Value::as_str);
                if let (Some(created), Some(terminal)) = (created_id.as_deref(), terminal_id) {
                    if created != terminal {
                        fail(
                            index,
                            &format!("terminal id {terminal} != created id {created}"),
                        );
                    }
                }
                if name != "response.failed" && name != "error" && !open.is_empty() {
                    fail(index, &format!("items still open at completion: {open:?}"));
                }
                if let Some(output) = event
                    .data
                    .pointer("/response/output")
                    .and_then(Value::as_array)
                {
                    let expected: Vec<&Value> = done_items.values().collect();
                    let actual: Vec<&Value> = output.iter().collect();
                    if name != "response.failed" && actual != expected {
                        fail(
                            index,
                            &format!(
                                "terminal output differs from done items\nexpected: {}\nactual: {}",
                                serde_json::to_string(&expected).unwrap(),
                                serde_json::to_string(&actual).unwrap()
                            ),
                        );
                    }
                }
            }
            _ => {
                if let Some(item_id) = event.data.get("item_id").and_then(Value::as_str) {
                    if !open.contains_key(item_id) {
                        fail(index, &format!("event for item {item_id} that is not open"));
                    }
                }
            }
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sse(events: &[(&str, &str)]) -> String {
        events
            .iter()
            .map(|(name, data)| format!("event: {name}\ndata: {data}\n\n"))
            .collect()
    }

    #[test]
    fn accepts_a_well_formed_responses_stream() {
        assert_responses_stream_contract(&sse(&[
            ("response.created", r#"{"response":{"id":"r1"}}"#),
            (
                "response.output_item.added",
                r#"{"output_index":0,"item":{"id":"m1"}}"#,
            ),
            (
                "response.output_text.delta",
                r#"{"item_id":"m1","delta":"hi"}"#,
            ),
            (
                "response.output_item.done",
                r#"{"output_index":0,"item":{"id":"m1","t":"hi"}}"#,
            ),
            (
                "response.completed",
                r#"{"response":{"id":"r1","output":[{"id":"m1","t":"hi"}]}}"#,
            ),
        ]));
    }

    #[test]
    #[should_panic(expected = "not open")]
    fn rejects_a_responses_delta_after_item_done() {
        assert_responses_stream_contract(&sse(&[
            ("response.created", r#"{"response":{"id":"r1"}}"#),
            (
                "response.output_item.added",
                r#"{"output_index":0,"item":{"id":"m1"}}"#,
            ),
            (
                "response.output_item.done",
                r#"{"output_index":0,"item":{"id":"m1"}}"#,
            ),
            (
                "response.output_text.delta",
                r#"{"item_id":"m1","delta":"late"}"#,
            ),
            ("response.completed", r#"{"response":{"id":"r1"}}"#),
        ]));
    }

    #[test]
    #[should_panic(expected = "more than one terminal")]
    fn rejects_a_second_responses_terminal_event() {
        assert_responses_stream_contract(&sse(&[
            ("response.created", r#"{"response":{"id":"r1"}}"#),
            ("response.completed", r#"{"response":{"id":"r1"}}"#),
            ("response.failed", r#"{"response":{"id":"r1"}}"#),
        ]));
    }

    #[test]
    #[should_panic(expected = "terminal id")]
    fn rejects_a_terminal_id_mismatch() {
        assert_responses_stream_contract(&sse(&[
            ("response.created", r#"{"response":{"id":"r1"}}"#),
            ("response.completed", r#"{"response":{"id":"r2"}}"#),
        ]));
    }

    #[test]
    #[should_panic(expected = "differs from done items")]
    fn rejects_terminal_output_that_differs_from_done_items() {
        assert_responses_stream_contract(&sse(&[
            ("response.created", r#"{"response":{"id":"r1"}}"#),
            (
                "response.output_item.added",
                r#"{"output_index":0,"item":{"id":"m1"}}"#,
            ),
            (
                "response.output_item.done",
                r#"{"output_index":0,"item":{"id":"m1"}}"#,
            ),
            (
                "response.completed",
                r#"{"response":{"id":"r1","output":[]}}"#,
            ),
        ]));
    }
}
