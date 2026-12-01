use super::*;
use futures::StreamExt;
use serde_json::json;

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
