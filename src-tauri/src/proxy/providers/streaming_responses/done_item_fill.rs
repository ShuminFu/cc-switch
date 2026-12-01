//! Done-item fallback for the non-streaming Responses SSE aggregator (REF-20).
//!
//! Some gateways send an output item only as its final snapshot
//! (`response.output_item.done`, or just inside `response.completed`)
//! without the text / argument deltas. The streaming converter follows the
//! deltas, so such an item would aggregate to nothing. When aggregating, the
//! decoder runs this filter first: for an item no delta was seen for, it
//! synthesizes the `output_item.added` + delta events from the snapshot, so
//! the unchanged decoder produces its text and arguments. Items with deltas
//! keep them. The streaming path never uses this filter.

use super::*;

/// Per-stream bookkeeping of which output items were announced, streamed
/// and finished. Items are identified by their `item_id` and their
/// `output_index`, whichever the event carries.
#[derive(Default)]
pub(super) struct DoneItemFill {
    added: HashSet<String>,
    streamed: HashSet<String>,
    done: HashSet<String>,
}

fn item_keys(data: &Value, item: Option<&Value>) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(id) = item
        .and_then(|item| item.get("id"))
        .or_else(|| data.get("item_id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    {
        keys.push(format!("id:{id}"));
    }
    if let Some(index) = data.get("output_index").and_then(Value::as_u64) {
        keys.push(format!("index:{index}"));
    }
    keys
}

fn seen(set: &HashSet<String>, keys: &[String]) -> bool {
    keys.iter().any(|key| set.contains(key))
}

impl DoneItemFill {
    /// The events to feed the decoder for one upstream event, in order
    /// (the event itself last).
    pub(super) fn expand(&mut self, event_name: &str, data: &Value) -> Vec<(String, Value)> {
        let mut events = Vec::new();
        match event_name {
            "response.output_item.added" => {
                self.added.extend(item_keys(data, data.get("item")));
            }
            "response.output_text.delta"
            | "response.refusal.delta"
            | "response.function_call_arguments.delta" => {
                self.streamed.extend(item_keys(data, None));
            }
            "response.output_item.done" => {
                self.fill_item(data, &mut events);
            }
            "response.completed" | "response.incomplete" => {
                let output = data
                    .get("response")
                    .unwrap_or(data)
                    .get("output")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                for (index, item) in output.into_iter().enumerate() {
                    let done = json!({
                        "type": "response.output_item.done",
                        "output_index": index,
                        "item": item,
                    });
                    if seen(&self.done, &item_keys(&done, done.get("item"))) {
                        continue;
                    }
                    self.fill_item(&done, &mut events);
                    events.push(("response.output_item.done".to_string(), done));
                }
            }
            _ => {}
        }
        events.push((event_name.to_string(), data.clone()));
        events
    }

    /// Synthesize the missing events before an item's done snapshot.
    fn fill_item(&mut self, data: &Value, events: &mut Vec<(String, Value)>) {
        let Some(item) = data.get("item") else {
            return;
        };
        let keys = item_keys(data, Some(item));
        self.done.extend(keys.iter().cloned());
        if seen(&self.streamed, &keys) {
            return;
        }
        let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
        if !matches!(item_type, "message" | "function_call") {
            return;
        }
        let item_id = item.get("id").cloned().unwrap_or(Value::Null);
        let output_index = data.get("output_index").cloned().unwrap_or(Value::Null);
        if !seen(&self.added, &keys) {
            let mut announced = item.clone();
            if item_type == "message" {
                announced["content"] = json!([]);
            } else {
                announced["arguments"] = json!("");
            }
            events.push((
                "response.output_item.added".to_string(),
                json!({
                    "type": "response.output_item.added",
                    "output_index": output_index,
                    "item": announced,
                }),
            ));
            self.added.extend(keys.iter().cloned());
        }
        // A function call's arguments come from the done item itself (the
        // decoder reads them when no delta was streamed).
        if item_type != "message" {
            return;
        }
        let parts = item.get("content").and_then(Value::as_array);
        for (content_index, part) in parts.into_iter().flatten().enumerate() {
            let (event, text) = match part.get("type").and_then(Value::as_str) {
                Some("output_text") => ("response.output_text.delta", part.get("text")),
                Some("refusal") => ("response.refusal.delta", part.get("refusal")),
                _ => continue,
            };
            let Some(text) = text.and_then(Value::as_str).filter(|t| !t.is_empty()) else {
                continue;
            };
            events.push((
                event.to_string(),
                json!({
                    "type": event,
                    "item_id": item_id,
                    "output_index": output_index,
                    "content_index": content_index,
                    "delta": text,
                }),
            ));
        }
    }
}
