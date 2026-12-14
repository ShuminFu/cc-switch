use super::codex_chat_common::{is_empty_value, response_item_call_id};
use crate::proxy::sse::{SseDecoder, SseEvent};
use bytes::Bytes;
use futures::{Stream, StreamExt};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use tokio::sync::RwLock;

const MAX_CACHED_RESPONSES: usize = 512;
/// Upper bound on cached call items across all responses, so a response id
/// shared by many turns (an upstream without ids) cannot grow without limit.
const MAX_CACHED_CALLS: usize = 4096;

#[derive(Debug, Clone, Default)]
struct CachedResponse {
    calls_by_id: HashMap<String, Value>,
    call_order: Vec<String>,
}

impl CachedResponse {
    /// A copy holding only the requested call ids (in cache order).
    fn subset(&self, call_ids: &HashSet<String>) -> Self {
        let call_order: Vec<String> = self
            .call_order
            .iter()
            .filter(|id| call_ids.contains(*id))
            .cloned()
            .collect();
        let calls_by_id = call_order
            .iter()
            .filter_map(|id| Some((id.clone(), self.calls_by_id.get(id)?.clone())))
            .collect();
        Self {
            calls_by_id,
            call_order,
        }
    }
}

#[derive(Debug)]
struct CodexChatHistoryInner {
    responses: HashMap<String, CachedResponse>,
    response_order: VecDeque<String>,
    call_index: HashMap<String, VecDeque<String>>,
    total_calls: usize,
    max_responses: usize,
    max_calls: usize,
}

impl Default for CodexChatHistoryInner {
    fn default() -> Self {
        Self {
            responses: HashMap::new(),
            response_order: VecDeque::new(),
            call_index: HashMap::new(),
            total_calls: 0,
            max_responses: MAX_CACHED_RESPONSES,
            max_calls: MAX_CACHED_CALLS,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct CachedLookup {
    previous: Option<CachedResponse>,
    fallback: CachedResponse,
}

/// Cross-request history needed when Codex Responses is bridged to Chat
/// Completions.
///
/// Chat providers such as DeepSeek require an assistant message with the
/// original tool call and its `reasoning_content` immediately before the tool
/// result. Codex often sends follow-up requests as
/// `previous_response_id + function_call_output`, so this store restores the
/// missing function call before the request is converted to Chat messages.
/// Some Codex flows such as subagents may omit or rewrite
/// `previous_response_id`, so the store can also fall back to a uniquely
/// cached `call_id`.
#[derive(Debug, Default)]
pub struct CodexChatHistoryStore {
    inner: RwLock<CodexChatHistoryInner>,
}

impl CodexChatHistoryStore {
    pub async fn record_response(&self, response: &Value) -> usize {
        let Some(response_id) = response
            .get("id")
            .and_then(|value| value.as_str())
            .filter(|value| !value.is_empty())
        else {
            return 0;
        };

        let calls = response
            .get("output")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(cached_call_item)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        if calls.is_empty() {
            return 0;
        }

        let mut inner = self.inner.write().await;
        inner.insert_calls(response_id, calls)
    }

    async fn record_call_item(&self, response_id: Option<&str>, item: &Value) -> bool {
        let Some(call) = cached_call_item(item) else {
            return false;
        };

        let mut inner = self.inner.write().await;
        if let Some(response_id) = response_id.filter(|value| !value.is_empty()) {
            inner.insert_calls(response_id, vec![call]) > 0
        } else {
            false
        }
    }

    pub async fn enrich_request(&self, body: &mut Value) -> usize {
        let previous_response_id = body
            .get("previous_response_id")
            .and_then(|value| value.as_str())
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);
        let Some(input) = body.get_mut("input") else {
            return 0;
        };

        let original_input = std::mem::take(input);
        let original_was_object = matches!(&original_input, Value::Object(_));
        let items = match original_input {
            Value::Array(items) => items,
            Value::Object(object) => vec![Value::Object(object)],
            other => {
                *input = other;
                return 0;
            }
        };

        let output_call_ids = items
            .iter()
            .filter(|item| {
                item.get("type")
                    .and_then(|value| value.as_str())
                    .is_some_and(is_call_output_item_type)
            })
            .filter_map(response_item_call_id)
            .collect::<HashSet<_>>();
        let existing_call_ids = items
            .iter()
            .filter(|item| {
                item.get("type")
                    .and_then(|value| value.as_str())
                    .is_some_and(is_call_item_type)
            })
            .filter_map(response_item_call_id)
            .collect::<HashSet<_>>();
        let requested_call_ids = output_call_ids
            .union(&existing_call_ids)
            .cloned()
            .collect::<HashSet<_>>();
        let lookup = self
            .lookup(previous_response_id.as_deref(), &requested_call_ids)
            .await;

        let restore_group = lookup.restore_group(&output_call_ids, &existing_call_ids);

        let restore_group_ids = restore_group
            .iter()
            .map(|(call_id, _)| call_id.clone())
            .collect::<HashSet<_>>();
        let mut restore_group = Some(restore_group);
        let mut seen_call_ids = HashSet::new();
        let mut restored = 0usize;
        let mut enriched = 0usize;
        let mut new_items = Vec::new();

        for mut item in items {
            match item.get("type").and_then(|value| value.as_str()) {
                Some(item_type) if is_call_item_type(item_type) => {
                    if let Some(call_id) = response_item_call_id(&item) {
                        if let Some(cached) = lookup.call(&call_id) {
                            if enrich_call_item_from_cache(&mut item, cached) {
                                enriched += 1;
                            }
                        }
                        seen_call_ids.insert(call_id);
                    }
                    new_items.push(item);
                }
                Some(item_type) if is_call_output_item_type(item_type) => {
                    if let Some(group) = restore_group.take().filter(|group| !group.is_empty()) {
                        for (call_id, cached_item) in group {
                            seen_call_ids.insert(call_id);
                            new_items.push(cached_item);
                            restored += 1;
                        }
                    }

                    if let Some(call_id) = response_item_call_id(&item) {
                        if !seen_call_ids.contains(&call_id)
                            && !restore_group_ids.contains(&call_id)
                        {
                            if let Some(cached) = lookup.call(&call_id).cloned() {
                                seen_call_ids.insert(call_id);
                                new_items.push(cached);
                                restored += 1;
                            }
                        }
                    }
                    new_items.push(item);
                }
                _ => new_items.push(item),
            }
        }

        let changed = restored + enriched;
        if changed == 0 && original_was_object && new_items.len() == 1 {
            *input = new_items.into_iter().next().unwrap_or(Value::Null);
        } else {
            *input = Value::Array(new_items);
        }
        changed
    }

    async fn lookup(
        &self,
        previous_response_id: Option<&str>,
        requested_call_ids: &HashSet<String>,
    ) -> CachedLookup {
        let inner = self.inner.read().await;
        let previous = previous_response_id
            .and_then(|id| inner.responses.get(id))
            .map(|response| response.subset(requested_call_ids));
        let fallback = inner.unique_fallback_calls(requested_call_ids, previous.as_ref());
        CachedLookup { previous, fallback }
    }
}

impl CodexChatHistoryInner {
    fn insert_calls(&mut self, response_id: &str, calls: Vec<(String, Value)>) -> usize {
        if !self.responses.contains_key(response_id) {
            self.response_order.push_back(response_id.to_string());
        }

        let cached_response = self.responses.entry(response_id.to_string()).or_default();
        let mut inserted_or_updated = 0usize;
        let mut indexed_call_ids = Vec::new();
        for (call_id, item) in calls {
            if !cached_response.calls_by_id.contains_key(&call_id) {
                cached_response.call_order.push(call_id.clone());
                self.total_calls += 1;
            }
            cached_response.calls_by_id.insert(call_id.clone(), item);
            indexed_call_ids.push(call_id);
            inserted_or_updated += 1;
        }
        for call_id in indexed_call_ids {
            self.index_call(&call_id, response_id);
        }

        self.prune();
        inserted_or_updated
    }

    fn prune(&mut self) {
        while self.response_order.len() > self.max_responses {
            let Some(response_id) = self.response_order.pop_front() else {
                break;
            };
            if let Some(response) = self.responses.remove(&response_id) {
                self.total_calls = self.total_calls.saturating_sub(response.call_order.len());
            }
            self.remove_response_from_call_index(&response_id);
        }
        // Then bound the number of calls: evict the oldest calls of the oldest
        // response first, dropping a response once it holds no calls.
        while self.total_calls > self.max_calls {
            let Some(response_id) = self.response_order.front().cloned() else {
                break;
            };
            let Some(response) = self.responses.get_mut(&response_id) else {
                self.response_order.pop_front();
                continue;
            };
            if response.call_order.is_empty() {
                self.responses.remove(&response_id);
                self.response_order.pop_front();
                continue;
            }
            let call_id = response.call_order.remove(0);
            response.calls_by_id.remove(&call_id);
            self.total_calls -= 1;
            if response.call_order.is_empty() {
                self.responses.remove(&response_id);
                self.response_order.pop_front();
            }
            if let Some(response_ids) = self.call_index.get_mut(&call_id) {
                response_ids.retain(|cached_id| cached_id != &response_id);
                if response_ids.is_empty() {
                    self.call_index.remove(&call_id);
                }
            }
        }
    }

    fn index_call(&mut self, call_id: &str, response_id: &str) {
        let response_ids = self.call_index.entry(call_id.to_string()).or_default();
        if !response_ids
            .iter()
            .any(|cached_id| cached_id == response_id)
        {
            response_ids.push_back(response_id.to_string());
        }
    }

    fn remove_response_from_call_index(&mut self, response_id: &str) {
        for response_ids in self.call_index.values_mut() {
            response_ids.retain(|cached_id| cached_id != response_id);
        }
        self.call_index
            .retain(|_, response_ids| !response_ids.is_empty());
    }

    fn unique_fallback_calls(
        &self,
        requested_call_ids: &HashSet<String>,
        previous: Option<&CachedResponse>,
    ) -> CachedResponse {
        let mut selected = HashMap::new();
        for call_id in requested_call_ids {
            if previous.is_some_and(|response| response.calls_by_id.contains_key(call_id)) {
                continue;
            }
            if let Some(item) = self.unique_call(call_id) {
                selected.insert(call_id.clone(), item.clone());
            }
        }

        let mut fallback = CachedResponse::default();
        for response_id in &self.response_order {
            let Some(response) = self.responses.get(response_id) else {
                continue;
            };
            for call_id in &response.call_order {
                if let Some(item) = selected.remove(call_id) {
                    fallback.call_order.push(call_id.clone());
                    fallback.calls_by_id.insert(call_id.clone(), item);
                }
            }
        }
        fallback
    }

    fn unique_call(&self, call_id: &str) -> Option<&Value> {
        let response_ids = self.call_index.get(call_id)?;
        let mut found = None;
        for response_id in response_ids {
            let Some(item) = self
                .responses
                .get(response_id)
                .and_then(|response| response.calls_by_id.get(call_id))
            else {
                continue;
            };
            if found.is_some() {
                return None;
            }
            found = Some(item);
        }
        found
    }
}

impl CachedLookup {
    fn call(&self, call_id: &str) -> Option<&Value> {
        self.previous
            .as_ref()
            .and_then(|previous| previous.calls_by_id.get(call_id))
            .or_else(|| self.fallback.calls_by_id.get(call_id))
    }

    fn restore_group(
        &self,
        output_call_ids: &HashSet<String>,
        existing_call_ids: &HashSet<String>,
    ) -> Vec<(String, Value)> {
        let mut group = Vec::new();
        let mut grouped_call_ids = HashSet::new();
        if let Some(previous) = &self.previous {
            append_restore_group(
                previous,
                output_call_ids,
                existing_call_ids,
                &mut grouped_call_ids,
                &mut group,
            );
        }
        append_restore_group(
            &self.fallback,
            output_call_ids,
            existing_call_ids,
            &mut grouped_call_ids,
            &mut group,
        );
        group
    }
}

fn append_restore_group(
    response: &CachedResponse,
    output_call_ids: &HashSet<String>,
    existing_call_ids: &HashSet<String>,
    grouped_call_ids: &mut HashSet<String>,
    group: &mut Vec<(String, Value)>,
) {
    for call_id in &response.call_order {
        if !output_call_ids.contains(call_id)
            || existing_call_ids.contains(call_id)
            || grouped_call_ids.contains(call_id)
        {
            continue;
        }
        if let Some(item) = response.calls_by_id.get(call_id).cloned() {
            grouped_call_ids.insert(call_id.clone());
            group.push((call_id.clone(), item));
        }
    }
}

pub fn record_responses_sse_stream(
    stream: impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static,
    history: Arc<CodexChatHistoryStore>,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    async_stream::stream! {
        let mut decoder = SseDecoder::new();
        let mut current_response_id: Option<String> = None;

        tokio::pin!(stream);

        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    decoder.push(&bytes);
                    while let Some(event) = decoder.next_event() {
                        inspect_sse_block(&event, &mut current_response_id, history.as_ref()).await;
                    }
                    yield Ok(bytes);
                }
                Err(err) => yield Err(err),
            }
        }
    }
}

async fn inspect_sse_block(
    event: &SseEvent,
    current_response_id: &mut Option<String>,
    history: &CodexChatHistoryStore,
) {
    let data = event.data().unwrap_or_default();
    if data.trim().is_empty() || data.trim() == "[DONE]" {
        return;
    }

    let Ok(value) = serde_json::from_str::<Value>(&data) else {
        return;
    };

    if let Some(response_id) = value
        .pointer("/response/id")
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
    {
        *current_response_id = Some(response_id.to_string());
    }

    match value.get("type").and_then(|value| value.as_str()) {
        Some("response.output_item.done") => {
            if let Some(item) = value.get("item") {
                history
                    .record_call_item(current_response_id.as_deref(), item)
                    .await;
            }
        }
        Some("response.completed") => {
            if let Some(response) = value.get("response") {
                history.record_response(response).await;
            }
        }
        _ => {}
    }
}

fn cached_call_item(item: &Value) -> Option<(String, Value)> {
    if !item
        .get("type")
        .and_then(|value| value.as_str())
        .is_some_and(is_call_item_type)
    {
        return None;
    }
    let call_id = response_item_call_id(item)?;
    Some((call_id, item.clone()))
}

fn is_call_item_type(item_type: &str) -> bool {
    matches!(
        item_type,
        "function_call" | "custom_tool_call" | "tool_search_call"
    )
}

fn is_call_output_item_type(item_type: &str) -> bool {
    matches!(
        item_type,
        "function_call_output" | "custom_tool_call_output" | "tool_search_output"
    )
}

fn enrich_call_item_from_cache(item: &mut Value, cached: &Value) -> bool {
    let mut changed = false;
    for key in [
        "name",
        "namespace",
        "arguments",
        "input",
        "status",
        "execution",
        "reasoning_content",
        "reasoning",
    ] {
        if item.get(key).is_some_and(|value| !is_empty_value(value)) {
            continue;
        }
        let Some(value) = cached.get(key).filter(|value| !is_empty_value(value)) else {
            continue;
        };
        if let Some(object) = item.as_object_mut() {
            object.insert(key.to_string(), value.clone());
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    use serde_json::json;

    fn call(call_id: &str) -> (String, Value) {
        (
            call_id.to_string(),
            json!({ "type": "function_call", "call_id": call_id, "name": "f", "arguments": "{}" }),
        )
    }

    #[test]
    fn call_limit_evicts_oldest_calls_under_one_response_id() {
        let mut inner = CodexChatHistoryInner {
            max_calls: 3,
            ..CodexChatHistoryInner::default()
        };
        for i in 0..5 {
            inner.insert_calls("resp_shared", vec![call(&format!("call_{i}"))]);
        }
        let response = &inner.responses["resp_shared"];
        assert_eq!(response.call_order, vec!["call_2", "call_3", "call_4"]);
        assert_eq!(response.calls_by_id.len(), 3);
        assert_eq!(inner.total_calls, 3);
        assert!(!inner.call_index.contains_key("call_0"));
        assert!(!inner.call_index.contains_key("call_1"));

        // Calls spill across responses: the oldest response is drained first.
        inner.insert_calls("resp_new", vec![call("call_x"), call("call_y")]);
        assert_eq!(inner.total_calls, 3);
        assert_eq!(inner.responses["resp_shared"].call_order, vec!["call_4"]);
        inner.insert_calls("resp_newer", vec![call("call_z")]);
        assert!(!inner.responses.contains_key("resp_shared"));
        assert_eq!(inner.response_order, vec!["resp_new", "resp_newer"]);
    }

    #[tokio::test]
    async fn lookup_copies_only_requested_calls() {
        let store = CodexChatHistoryStore::default();
        store
            .inner
            .write()
            .await
            .insert_calls("resp_1", vec![call("a"), call("b"), call("c")]);
        let requested: HashSet<String> = ["b".to_string()].into_iter().collect();
        let lookup = store.lookup(Some("resp_1"), &requested).await;
        let previous = lookup.previous.expect("previous response found");
        assert_eq!(previous.call_order, vec!["b"]);
        assert_eq!(previous.calls_by_id.len(), 1);
        assert!(previous.calls_by_id.contains_key("b"));
    }

    #[tokio::test]
    async fn enriches_tool_output_with_cached_function_call_from_previous_response() {
        let history = CodexChatHistoryStore::default();
        history
            .record_response(&json!({
                "id": "resp_1",
                "output": [
                    {
                        "type": "function_call",
                        "call_id": "call_1",
                        "name": "read_file",
                        "arguments": "{\"path\":\"README.md\"}",
                        "reasoning_content": "Need to inspect the file."
                    }
                ]
            }))
            .await;

        let mut request = json!({
            "previous_response_id": "resp_1",
            "input": [
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "ok"
                }
            ]
        });

        assert_eq!(history.enrich_request(&mut request).await, 1);
        let input = request["input"].as_array().unwrap();
        assert_eq!(input[0]["type"], "function_call");
        assert_eq!(input[0]["reasoning_content"], "Need to inspect the file.");
        assert_eq!(input[1]["type"], "function_call_output");
    }

    #[tokio::test]
    async fn restores_unique_call_id_without_matching_previous_response() {
        let history = CodexChatHistoryStore::default();
        history
            .record_response(&json!({
                "id": "resp_1",
                "output": [
                    {
                        "type": "function_call",
                        "call_id": "call_1",
                        "name": "read_file",
                        "arguments": "{}",
                        "reasoning_content": "This is the only cached call."
                    }
                ]
            }))
            .await;

        let mut missing_previous = json!({
            "input": [
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "ok"
                }
            ]
        });
        assert_eq!(history.enrich_request(&mut missing_previous).await, 1);
        assert_eq!(missing_previous["input"][0]["type"], "function_call");
        assert_eq!(
            missing_previous["input"][0]["reasoning_content"],
            "This is the only cached call."
        );
        assert_eq!(missing_previous["input"][1]["type"], "function_call_output");

        let mut different_previous = json!({
            "previous_response_id": "resp_2",
            "input": [
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "ok"
                }
            ]
        });
        assert_eq!(history.enrich_request(&mut different_previous).await, 1);
        assert_eq!(different_previous["input"][0]["type"], "function_call");
        assert_eq!(
            different_previous["input"][0]["reasoning_content"],
            "This is the only cached call."
        );
        assert_eq!(
            different_previous["input"][1]["type"],
            "function_call_output"
        );
    }

    #[tokio::test]
    async fn does_not_restore_ambiguous_call_id_without_previous_response() {
        let history = CodexChatHistoryStore::default();
        for (response_id, reasoning) in [
            ("resp_1", "This belongs to the first response."),
            ("resp_2", "This belongs to the second response."),
        ] {
            history
                .record_response(&json!({
                    "id": response_id,
                    "output": [
                        {
                            "type": "function_call",
                            "call_id": "call_1",
                            "name": "read_file",
                            "arguments": "{}",
                            "reasoning_content": reasoning
                        }
                    ]
                }))
                .await;
        }

        let mut missing_previous = json!({
            "input": [
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "ok"
                }
            ]
        });
        assert_eq!(history.enrich_request(&mut missing_previous).await, 0);
        assert_eq!(missing_previous["input"][0]["type"], "function_call_output");

        let mut different_previous = json!({
            "previous_response_id": "resp_missing",
            "input": [
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "ok"
                }
            ]
        });
        assert_eq!(history.enrich_request(&mut different_previous).await, 0);
        assert_eq!(
            different_previous["input"][0]["type"],
            "function_call_output"
        );
    }

    #[tokio::test]
    async fn enriches_existing_function_call_missing_reasoning() {
        let history = CodexChatHistoryStore::default();
        history
            .record_response(&json!({
                "id": "resp_1",
                "output": [
                    {
                        "type": "function_call",
                        "call_id": "call_1",
                        "name": "read_file",
                        "arguments": "{}",
                        "reasoning_content": "Need to inspect the file."
                    }
                ]
            }))
            .await;

        let mut request = json!({
            "previous_response_id": "resp_1",
            "input": [
                {
                    "type": "function_call",
                    "call_id": "call_1",
                    "name": "read_file",
                    "arguments": "{}"
                },
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "ok"
                }
            ]
        });

        assert_eq!(history.enrich_request(&mut request).await, 1);
        let input = request["input"].as_array().unwrap();
        assert_eq!(input[0]["reasoning_content"], "Need to inspect the file.");
        assert_eq!(input.len(), 2);
    }

    #[tokio::test]
    async fn enriches_existing_function_call_missing_name_and_arguments() {
        let history = CodexChatHistoryStore::default();
        history
            .record_response(&json!({
                "id": "resp_1",
                "output": [
                    {
                        "type": "function_call",
                        "call_id": "call_1",
                        "name": "read_file",
                        "arguments": "{\"path\":\"README.md\"}",
                        "reasoning_content": "Need to inspect the file."
                    }
                ]
            }))
            .await;

        let mut request = json!({
            "previous_response_id": "resp_1",
            "input": [
                {
                    "type": "function_call",
                    "call_id": "call_1"
                },
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "ok"
                }
            ]
        });

        assert_eq!(history.enrich_request(&mut request).await, 1);
        let input = request["input"].as_array().unwrap();
        assert_eq!(input[0]["type"], "function_call");
        assert_eq!(input[0]["name"], "read_file");
        assert_eq!(input[0]["arguments"], "{\"path\":\"README.md\"}");
        assert_eq!(input[0]["reasoning_content"], "Need to inspect the file.");
        assert_eq!(input[1]["type"], "function_call_output");
    }

    #[tokio::test]
    async fn restores_parallel_tool_calls_as_one_assistant_group() {
        let history = CodexChatHistoryStore::default();
        history
            .record_response(&json!({
                "id": "resp_1",
                "output": [
                    {
                        "type": "function_call",
                        "call_id": "call_1",
                        "name": "first",
                        "arguments": "{}",
                        "reasoning_content": "Need both tools."
                    },
                    {
                        "type": "function_call",
                        "call_id": "call_2",
                        "name": "second",
                        "arguments": "{}",
                        "reasoning_content": "Need both tools."
                    }
                ]
            }))
            .await;

        let mut request = json!({
            "previous_response_id": "resp_1",
            "input": [
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "one"
                },
                {
                    "type": "function_call_output",
                    "call_id": "call_2",
                    "output": "two"
                }
            ]
        });

        assert_eq!(history.enrich_request(&mut request).await, 2);
        let input = request["input"].as_array().unwrap();
        assert_eq!(input[0]["type"], "function_call");
        assert_eq!(input[0]["call_id"], "call_1");
        assert_eq!(input[1]["type"], "function_call");
        assert_eq!(input[1]["call_id"], "call_2");
        assert_eq!(input[2]["type"], "function_call_output");
        assert_eq!(input[3]["type"], "function_call_output");
    }

    #[tokio::test]
    async fn restores_custom_and_tool_search_calls_from_previous_response() {
        let history = CodexChatHistoryStore::default();
        history
            .record_response(&json!({
                "id": "resp_1",
                "output": [
                    {
                        "type": "custom_tool_call",
                        "call_id": "call_patch",
                        "name": "apply_patch",
                        "input": "*** Begin Patch\n*** End Patch",
                        "reasoning_content": "Need to patch the file."
                    },
                    {
                        "type": "tool_search_call",
                        "call_id": "call_search",
                        "status": "completed",
                        "execution": "client",
                        "arguments": {"query": "Gmail tools"},
                        "reasoning_content": "Need to discover tools."
                    }
                ]
            }))
            .await;

        let mut request = json!({
            "previous_response_id": "resp_1",
            "input": [
                {
                    "type": "custom_tool_call_output",
                    "call_id": "call_patch",
                    "output": "patched"
                },
                {
                    "type": "tool_search_output",
                    "call_id": "call_search",
                    "tools": []
                }
            ]
        });

        assert_eq!(history.enrich_request(&mut request).await, 2);
        let input = request["input"].as_array().unwrap();
        assert_eq!(input[0]["type"], "custom_tool_call");
        assert_eq!(input[0]["call_id"], "call_patch");
        assert_eq!(input[1]["type"], "tool_search_call");
        assert_eq!(input[1]["call_id"], "call_search");
        assert_eq!(input[2]["type"], "custom_tool_call_output");
        assert_eq!(input[3]["type"], "tool_search_output");
    }

    #[tokio::test]
    async fn records_streamed_function_call_done_items() {
        let history = Arc::new(CodexChatHistoryStore::default());
        let stream = futures::stream::iter(vec![
            Ok::<_, std::io::Error>(Bytes::from_static(
                b"event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_stream\"}}\n\n",
            )),
            Ok(Bytes::from_static(
                b"event: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"function_call\",\"call_id\":\"call_1\",\"name\":\"read_file\",\"arguments\":\"{}\",\"reasoning_content\":\"Need a file.\"}}\n\n",
            )),
        ]);

        let output = record_responses_sse_stream(stream, history.clone())
            .collect::<Vec<_>>()
            .await;
        assert_eq!(output.len(), 2);

        let mut request = json!({
            "previous_response_id": "resp_stream",
            "input": [
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "ok"
                }
            ]
        });

        assert_eq!(history.enrich_request(&mut request).await, 1);
        assert_eq!(request["input"][0]["reasoning_content"], "Need a file.");
    }

    // ==================== eviction, id keying and round trip (CCS-195) ====================

    #[tokio::test]
    async fn evicts_the_oldest_response_past_the_response_limit() {
        let history = CodexChatHistoryStore::default();
        for i in 0..=MAX_CACHED_RESPONSES {
            history
                .record_response(&json!({
                    "id": format!("resp_{i}"),
                    "output": [call(&format!("call_{i}")).1]
                }))
                .await;
        }
        {
            let inner = history.inner.read().await;
            assert_eq!(inner.responses.len(), MAX_CACHED_RESPONSES);
            assert_eq!(inner.response_order.len(), MAX_CACHED_RESPONSES);
            assert_eq!(inner.total_calls, MAX_CACHED_RESPONSES);
            assert!(!inner.responses.contains_key("resp_0"));
            assert!(!inner.call_index.contains_key("call_0"));
            assert_eq!(inner.response_order.front().unwrap(), "resp_1");
        }

        // The evicted call can no longer be restored; the newest still can.
        for (previous, call_id, restored) in [
            ("resp_0", "call_0", 0),
            (
                &*format!("resp_{MAX_CACHED_RESPONSES}"),
                &*format!("call_{MAX_CACHED_RESPONSES}"),
                1,
            ),
        ] {
            let mut request = json!({
                "previous_response_id": previous,
                "input": [{ "type": "function_call_output", "call_id": call_id, "output": "ok" }]
            });
            assert_eq!(
                history.enrich_request(&mut request).await,
                restored,
                "{previous}"
            );
        }
    }

    #[tokio::test]
    async fn many_calls_under_one_id_stay_within_the_call_limit() {
        let history = CodexChatHistoryStore::default();
        for i in 0..MAX_CACHED_CALLS + 10 {
            history
                .record_response(
                    &json!({ "id": "resp_shared", "output": [call(&format!("c{i}")).1] }),
                )
                .await;
        }
        let inner = history.inner.read().await;
        assert_eq!(inner.total_calls, MAX_CACHED_CALLS);
        assert_eq!(
            inner.responses["resp_shared"].call_order.len(),
            MAX_CACHED_CALLS
        );
        assert_eq!(inner.responses["resp_shared"].call_order[0], "c10");
        assert_eq!(inner.call_index.len(), MAX_CACHED_CALLS);
    }

    #[tokio::test]
    async fn stream_with_different_created_and_completed_ids_is_found_by_both() {
        let history = Arc::new(CodexChatHistoryStore::default());
        let item = json!({
            "type": "function_call", "call_id": "call_1", "name": "read_file",
            "arguments": "{}", "reasoning_content": "Need a file."
        });
        let sse = format!(
            "event: response.created\ndata: {}\n\nevent: response.output_item.done\ndata: {}\n\nevent: response.completed\ndata: {}\n\n",
            json!({"type": "response.created", "response": {"id": "resp_created"}}),
            json!({"type": "response.output_item.done", "output_index": 0, "item": item}),
            json!({"type": "response.completed", "response": {"id": "resp_completed", "output": [item]}}),
        );
        record_responses_sse_stream(
            futures::stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(sse))]),
            history.clone(),
        )
        .collect::<Vec<_>>()
        .await;

        for previous in ["resp_created", "resp_completed"] {
            let mut request = json!({
                "previous_response_id": previous,
                "input": [{ "type": "function_call_output", "call_id": "call_1", "output": "ok" }]
            });
            assert_eq!(history.enrich_request(&mut request).await, 1, "{previous}");
            assert_eq!(request["input"][0]["reasoning_content"], "Need a file.");
        }
    }

    #[tokio::test]
    async fn chat_tool_turn_round_trips_through_codex_history() {
        use super::super::streaming_codex_chat::create_responses_sse_stream_from_chat;
        use super::super::transform_codex_chat::responses_to_chat_completions;

        // 1. A Chat upstream streams reasoning plus two parallel tool calls.
        let chat_sse = [
            r#"data: {"id":"chatcmpl_rt","model":"m","choices":[{"delta":{"role":"assistant","reasoning_content":"Read both files."}}]}"#,
            r#"data: {"id":"chatcmpl_rt","model":"m","choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"a\"}"}},{"index":1,"id":"call_b","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"b\"}"}}]},"finish_reason":"tool_calls"}]}"#,
            "data: [DONE]",
        ]
        .map(|line| Ok::<_, std::io::Error>(Bytes::from(format!("{line}\n\n"))));

        // 2. It is converted to Responses SSE and recorded on the way to Codex.
        let history = Arc::new(CodexChatHistoryStore::default());
        let output: Vec<u8> = record_responses_sse_stream(
            create_responses_sse_stream_from_chat(futures::stream::iter(chat_sse)),
            history.clone(),
        )
        .map(|chunk| chunk.unwrap().to_vec())
        .concat()
        .await;
        let events = crate::proxy::providers::sse_contract::assert_responses_stream_contract(
            &String::from_utf8(output).unwrap(),
        );
        let completed = &events.last().unwrap().data["response"];
        let response_id = completed["id"].as_str().unwrap().to_string();

        // 3. Codex replays the calls without reasoning_content (it drops unknown
        //    fields) and appends the tool results.
        let mut replayed: Vec<Value> = completed["output"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["type"] == "function_call")
            .map(|item| {
                json!({
                    "type": "function_call", "call_id": item["call_id"],
                    "name": item["name"], "arguments": item["arguments"]
                })
            })
            .collect();
        assert_eq!(replayed.len(), 2);
        replayed.push(json!({"type": "function_call_output", "call_id": "call_a", "output": "A"}));
        replayed.push(json!({"type": "function_call_output", "call_id": "call_b", "output": "B"}));
        let mut request = json!({
            "model": "m",
            "previous_response_id": response_id,
            "input": replayed
        });

        // 4. The history store restores reasoning, then the request goes to Chat.
        assert_eq!(history.enrich_request(&mut request).await, 2);
        let chat = responses_to_chat_completions(request).unwrap();
        let messages = chat["messages"].as_array().unwrap();
        let assistant: Vec<&Value> = messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .collect();
        assert_eq!(assistant.len(), 1, "{messages:#?}");
        assert_eq!(assistant[0]["reasoning_content"], "Read both files.");
        let tool_calls = assistant[0]["tool_calls"].as_array().unwrap();
        let calls: Vec<(&str, &str, &str)> = tool_calls
            .iter()
            .map(|call| {
                (
                    call["id"].as_str().unwrap(),
                    call["function"]["name"].as_str().unwrap(),
                    call["function"]["arguments"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            calls,
            [
                ("call_a", "read_file", r#"{"path":"a"}"#),
                ("call_b", "read_file", r#"{"path":"b"}"#)
            ]
        );
        let tools: Vec<(&str, &str)> = messages
            .iter()
            .filter(|m| m["role"] == "tool")
            .map(|m| {
                (
                    m["tool_call_id"].as_str().unwrap(),
                    m["content"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(tools, [("call_a", "A"), ("call_b", "B")]);
    }
}
