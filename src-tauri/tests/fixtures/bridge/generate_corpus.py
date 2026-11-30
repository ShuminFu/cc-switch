#!/usr/bin/env python3
"""Generate the systematic bridge differential corpus (REF-04).

The cases are GENERATED, not recorded from real traffic: for every format
pair the bridges implement, this script crosses the content-block types,
stop reasons, tools / no tools and streaming / non-streaming variants that
pair can carry, and writes one JSON line per case to
`generated_corpus.jsonl` with `"expected": null`.

The expected outputs are then filled in from the legacy implementation by

    BRIDGE_CORPUS_RECORD=1 cargo test --lib bridge::corpus -- --ignored

(see README.md). The script is deterministic; re-running it reproduces the
same inputs in the same order.
"""

import itertools
import json
import os

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "generated_corpus.jsonl")

cases = []


def add(kind, case_id, input_value):
    cases.append({"id": f"{kind}/{case_id}", "kind": kind, "input": input_value, "expected": None})


def sse(event_name, payload):
    data = json.dumps(payload, separators=(",", ":"), ensure_ascii=False)
    if event_name is None:
        return f"data: {data}\n\n"
    return f"event: {event_name}\ndata: {data}\n\n"


# ---------------------------------------------------------------- schemas
SCHEMAS = {
    "plain": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]},
    "missing_type": {"properties": {"q": {"type": "string", "format": "uri"}}},
    "empty": {},
    "nested_uri": {
        "type": "object",
        "$schema": "http://json-schema.org/draft-07/schema#",
        "properties": {
            "links": {"type": "array", "items": {"type": "string", "format": "uri"}},
            "meta": {"type": "object", "$id": "m", "properties": {"u": {"type": "string", "format": "uri"}}},
        },
    },
    "rich": {
        "type": "object",
        "properties": {
            "mode": {"oneOf": [{"type": "string"}, {"type": "integer"}]},
            "extra": {"type": "object", "additionalProperties": {"type": "string"}},
        },
    },
    "union_type": {"type": "object", "properties": {"v": {"type": ["string", "null"]}}},
}

# ------------------------------------------------- Anthropic request (a2o, a2g)
ANTHROPIC_BLOCKS = {
    "text": [{"role": "user", "content": "What is the weather in Paris?"}],
    "text_blocks": [{"role": "user", "content": [{"type": "text", "text": "Part one."}, {"type": "text", "text": "Part two."}]}],
    "image": [{"role": "user", "content": [
        {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="}},
        {"type": "text", "text": "Describe this."}]}],
    "tool_roundtrip": [
        {"role": "user", "content": "Weather in Paris?"},
        {"role": "assistant", "content": [
            {"type": "text", "text": "Let me check."},
            {"type": "tool_use", "id": "toolu_01", "name": "get_weather", "input": {"city": "Paris"}}]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "toolu_01", "content": "18C, cloudy"}]}],
    "tool_result_blocks": [
        {"role": "assistant", "content": [{"type": "tool_use", "id": "toolu_02", "name": "search", "input": {"q": "rust"}}]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "toolu_02", "content": [{"type": "text", "text": "result A"}], "is_error": False},
            {"type": "text", "text": "Summarise."}]}],
    "thinking": [
        {"role": "user", "content": "Solve 2+2."},
        {"role": "assistant", "content": [
            {"type": "thinking", "thinking": "Add the numbers.", "signature": "sig-abc"},
            {"type": "text", "text": "4"}]},
        {"role": "user", "content": "And 3+3?"}],
    "redacted_thinking": [
        {"role": "assistant", "content": [
            {"type": "redacted_thinking", "data": "ENCRYPTED"},
            {"type": "text", "text": "Done."}]},
        {"role": "user", "content": "Continue."}],
}
TOOL_CHOICES = [None, {"type": "auto"}, {"type": "any"}, {"type": "tool", "name": "get_weather"}]
MODELS_A2O = ["gpt-4o", "o3-mini", "deepseek-chat"]

for (block_name, messages), with_tools, stream in itertools.product(ANTHROPIC_BLOCKS.items(), [False, True], [False, True]):
    for model in MODELS_A2O:
        body = {"model": model, "max_tokens": 1024, "system": "You are terse.", "messages": messages}
        if stream:
            body["stream"] = True
        if model == "o3-mini":
            body["thinking"] = {"type": "enabled", "budget_tokens": 4096}
        if with_tools:
            body["tools"] = [
                {"name": "get_weather", "description": "Weather by city", "input_schema": SCHEMAS["plain"]},
                {"name": "search", "description": "Search", "input_schema": SCHEMAS["nested_uri"]},
            ]
        add("a2o", f"{block_name}-{'tools' if with_tools else 'notools'}-{'stream' if stream else 'once'}-{model}", body)

for schema_name, schema in SCHEMAS.items():
    for choice in TOOL_CHOICES:
        body = {"model": "gpt-4o", "max_tokens": 256, "messages": ANTHROPIC_BLOCKS["text"],
                "tools": [{"name": "get_weather", "description": "d", "input_schema": schema}]}
        if choice is not None:
            body["tool_choice"] = choice
        add("a2o", f"schema-{schema_name}-choice-{(choice or {}).get('type', 'none')}", body)

for (block_name, messages), schema_name, stream in itertools.product(
        [(k, v) for k, v in ANTHROPIC_BLOCKS.items() if k in ("text", "image", "tool_roundtrip", "thinking")],
        list(SCHEMAS) + [None], [False, True]):
    body = {"model": "gemini-2.5-pro", "max_tokens": 512, "system": "Be brief.", "messages": messages}
    if stream:
        body["stream"] = True
    if schema_name:
        body["tools"] = [{"name": "get_weather", "description": "Weather", "input_schema": SCHEMAS[schema_name]}]
    add("a2g", f"{block_name}-{schema_name or 'notools'}-{'stream' if stream else 'once'}", body)

# ------------------------------------------- OpenAI Chat response (o2a, o2a_stream, c2r)
CHAT_CONTENT = {
    "text": {"content": "It is sunny."},
    "reasoning_text": {"content": "The answer is 4.", "reasoning_content": "2+2=4"},
    "tool_call": {"content": None, "tool_calls": [{"id": "call_1", "type": "function", "function": {"name": "get_weather", "arguments": "{\"city\":\"Paris\"}"}}]},
    "text_tool_calls": {"content": "Checking both.", "tool_calls": [
        {"id": "call_1", "type": "function", "function": {"name": "get_weather", "arguments": "{\"city\":\"Paris\"}"}},
        {"id": "call_2", "type": "function", "function": {"name": "get_weather", "arguments": "{\"city\":\"Rome\"}"}}]},
    "refusal": {"content": None, "refusal": "I can't help with that."},
    "empty": {"content": ""},
}
FINISH = ["stop", "length", "tool_calls", "content_filter", "function_call", "eos_unknown", None]
USAGES = {
    "plain": {"prompt_tokens": 20, "completion_tokens": 7, "total_tokens": 27},
    "cached": {"prompt_tokens": 120, "completion_tokens": 9, "total_tokens": 129,
               "prompt_tokens_details": {"cached_tokens": 100, "cache_write_tokens": 4}},
}

for (content_name, message), finish, (usage_name, usage) in itertools.product(CHAT_CONTENT.items(), FINISH, USAGES.items()):
    msg = {"role": "assistant"}
    msg.update(message)
    body = {"id": "chatcmpl-1", "object": "chat.completion", "created": 1700000000, "model": "gpt-4o",
            "choices": [{"index": 0, "message": msg, "finish_reason": finish}], "usage": usage}
    add("o2a", f"{content_name}-{finish}-{usage_name}", body)
    if usage_name == "plain":
        add("c2r", f"{content_name}-{finish}", body)


def chat_stream(content_name, finish, usage, usage_in_final_chunk):
    m = CHAT_CONTENT[content_name]
    base = {"id": "chatcmpl-s", "object": "chat.completion.chunk", "created": 1700000000, "model": "gpt-4o"}
    out = []

    def chunk(delta, finish_reason=None, usage_value=None):
        c = dict(base)
        c["choices"] = [{"index": 0, "delta": delta, "finish_reason": finish_reason}]
        if usage_value is not None:
            c["usage"] = usage_value
        out.append(sse(None, c))

    chunk({"role": "assistant", "content": ""})
    if m.get("reasoning_content"):
        for piece in ["2+2", "=4"]:
            chunk({"reasoning_content": piece})
    text = m.get("content") or ""
    for i in range(0, len(text), 8):
        chunk({"content": text[i:i + 8]})
    for idx, call in enumerate(m.get("tool_calls") or []):
        chunk({"tool_calls": [{"index": idx, "id": call["id"], "type": "function",
                               "function": {"name": call["function"]["name"], "arguments": ""}}]})
        args = call["function"]["arguments"]
        half = len(args) // 2
        chunk({"tool_calls": [{"index": idx, "function": {"arguments": args[:half]}}]})
        chunk({"tool_calls": [{"index": idx, "function": {"arguments": args[half:]}}]})
    if finish is not None:
        chunk({}, finish, usage if usage_in_final_chunk else None)
    if not usage_in_final_chunk:
        c = dict(base)
        c["choices"] = []
        c["usage"] = usage
        out.append(sse(None, c))
    out.append("data: [DONE]\n\n")
    return "".join(out)


for content_name, finish, usage_in_final in itertools.product(
        [c for c in CHAT_CONTENT if c != "refusal"], FINISH, [True, False]):
    add("o2a_stream", f"{content_name}-{finish}-{'usage_final' if usage_in_final else 'usage_trailer'}",
        chat_stream(content_name, finish, USAGES["cached"], usage_in_final))

# ------------------------------------------- OpenAI Responses (r2a, r2a_stream)
RESP_OUTPUT = {
    "text": [{"type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
              "content": [{"type": "output_text", "text": "Sunny today.", "annotations": []}]}],
    "refusal": [{"type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
                 "content": [{"type": "refusal", "refusal": "I can't help with that."}]}],
    "function_call": [{"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "get_weather",
                       "arguments": "{\"city\":\"Paris\"}", "status": "completed"}],
    "reasoning_text": [
        {"type": "reasoning", "id": "rs_1", "summary": [{"type": "summary_text", "text": "Thinking about weather."}]},
        {"type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
         "content": [{"type": "output_text", "text": "Sunny.", "annotations": []}]}],
    "reasoning_encrypted_call": [
        {"type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "gAAAA-encrypted"},
        {"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "get_weather",
         "arguments": "{\"city\":\"Rome\"}", "status": "completed"}],
    "empty": [],
}
RESP_STATUS = [
    ("completed", None),
    ("incomplete", "max_output_tokens"),
    ("incomplete", "content_filter"),
    ("incomplete", None),
]
RESP_USAGE = {
    "plain": {"input_tokens": 30, "output_tokens": 12, "total_tokens": 42},
    "cached": {"input_tokens": 300, "input_tokens_details": {"cached_tokens": 250}, "output_tokens": 12,
               "output_tokens_details": {"reasoning_tokens": 5}, "total_tokens": 312},
}

for (out_name, output), (status, reason), (usage_name, usage) in itertools.product(
        RESP_OUTPUT.items(), RESP_STATUS, RESP_USAGE.items()):
    body = {"id": "resp_1", "object": "response", "created_at": 1700000000, "model": "gpt-5.4",
            "status": status, "output": output, "usage": usage}
    if status == "incomplete":
        body["incomplete_details"] = {"reason": reason} if reason else None
    add("r2a", f"{out_name}-{status}-{reason}-{usage_name}", body)


def responses_stream(out_name, terminal):
    output = RESP_OUTPUT[out_name]
    resp = {"id": "resp_s", "object": "response", "created_at": 1700000000, "model": "gpt-5.4", "status": "in_progress", "output": []}
    ev = [sse("response.created", {"type": "response.created", "response": resp})]
    for oi, item in enumerate(output):
        if item["type"] == "message":
            ev.append(sse("response.output_item.added", {"type": "response.output_item.added", "output_index": oi,
                                                         "item": {"type": "message", "id": item["id"], "role": "assistant", "content": []}}))
            for ci, part in enumerate(item["content"]):
                if part["type"] == "output_text":
                    ev.append(sse("response.content_part.added", {"type": "response.content_part.added", "item_id": item["id"],
                                                                  "output_index": oi, "content_index": ci,
                                                                  "part": {"type": "output_text", "text": ""}}))
                    text = part["text"]
                    for i in range(0, len(text), 6):
                        ev.append(sse("response.output_text.delta", {"type": "response.output_text.delta", "item_id": item["id"],
                                                                     "output_index": oi, "content_index": ci, "delta": text[i:i + 6]}))
                    ev.append(sse("response.output_text.done", {"type": "response.output_text.done", "item_id": item["id"],
                                                                "output_index": oi, "content_index": ci, "text": text}))
                else:
                    ev.append(sse("response.content_part.added", {"type": "response.content_part.added", "item_id": item["id"],
                                                                  "output_index": oi, "content_index": ci,
                                                                  "part": {"type": "refusal", "refusal": ""}}))
                    ev.append(sse("response.refusal.delta", {"type": "response.refusal.delta", "item_id": item["id"],
                                                             "output_index": oi, "content_index": ci, "delta": part["refusal"]}))
                    ev.append(sse("response.refusal.done", {"type": "response.refusal.done", "item_id": item["id"],
                                                            "output_index": oi, "content_index": ci, "refusal": part["refusal"]}))
                ev.append(sse("response.content_part.done", {"type": "response.content_part.done", "item_id": item["id"],
                                                             "output_index": oi, "content_index": ci, "part": part}))
            ev.append(sse("response.output_item.done", {"type": "response.output_item.done", "output_index": oi, "item": item}))
        elif item["type"] == "function_call":
            added = dict(item)
            added["arguments"] = ""
            added["status"] = "in_progress"
            ev.append(sse("response.output_item.added", {"type": "response.output_item.added", "output_index": oi, "item": added}))
            args = item["arguments"]
            half = len(args) // 2
            for piece in [args[:half], args[half:]]:
                ev.append(sse("response.function_call_arguments.delta", {"type": "response.function_call_arguments.delta",
                                                                         "item_id": item["id"], "output_index": oi, "delta": piece}))
            ev.append(sse("response.function_call_arguments.done", {"type": "response.function_call_arguments.done",
                                                                    "item_id": item["id"], "output_index": oi, "arguments": args}))
            ev.append(sse("response.output_item.done", {"type": "response.output_item.done", "output_index": oi, "item": item}))
        elif item["type"] == "reasoning":
            ev.append(sse("response.output_item.added", {"type": "response.output_item.added", "output_index": oi,
                                                         "item": {"type": "reasoning", "id": item["id"], "summary": []}}))
            for si, summary in enumerate(item["summary"]):
                ev.append(sse("response.reasoning_summary_part.added", {"type": "response.reasoning_summary_part.added",
                                                                        "item_id": item["id"], "output_index": oi, "summary_index": si,
                                                                        "part": {"type": "summary_text", "text": ""}}))
                ev.append(sse("response.reasoning_summary_text.delta", {"type": "response.reasoning_summary_text.delta",
                                                                        "item_id": item["id"], "output_index": oi, "summary_index": si,
                                                                        "delta": summary["text"]}))
                ev.append(sse("response.reasoning_summary_text.done", {"type": "response.reasoning_summary_text.done",
                                                                       "item_id": item["id"], "output_index": oi, "summary_index": si,
                                                                       "text": summary["text"]}))
            ev.append(sse("response.output_item.done", {"type": "response.output_item.done", "output_index": oi, "item": item}))
    final = dict(resp)
    final["output"] = output
    final["usage"] = RESP_USAGE["cached"]
    if terminal == "completed":
        final["status"] = "completed"
        ev.append(sse("response.completed", {"type": "response.completed", "response": final}))
    elif terminal.startswith("incomplete"):
        final["status"] = "incomplete"
        reason = terminal.split(":", 1)[1]
        final["incomplete_details"] = {"reason": reason}
        ev.append(sse("response.incomplete", {"type": "response.incomplete", "response": final}))
    elif terminal == "failed":
        final["status"] = "failed"
        final["error"] = {"code": "server_error", "message": "upstream exploded"}
        ev.append(sse("response.failed", {"type": "response.failed", "response": final}))
    # "truncated": no terminal event at all
    return "".join(ev)


for out_name, terminal in itertools.product(
        RESP_OUTPUT, ["completed", "incomplete:max_output_tokens", "incomplete:content_filter", "failed", "truncated"]):
    add("r2a_stream", f"{out_name}-{terminal}", responses_stream(out_name, terminal))

# ------------------------------------------------------- Gemini (g2a, g2a_stream)
GEMINI_PARTS = {
    "text": [{"text": "Sunny in Paris."}],
    "function_call": [{"functionCall": {"id": "fc-1", "name": "get_weather", "args": {"city": "Paris"}}}],
    "thought_text": [{"text": "Considering the forecast.", "thought": True}, {"text": "Sunny.", "thoughtSignature": "c2ln"}],
    "text_function_call": [{"text": "Checking."}, {"functionCall": {"id": "fc-2", "name": "get_weather", "args": {"city": "Rome"}}}],
    "empty": [],
}
GEMINI_FINISH = ["STOP", "MAX_TOKENS", "SAFETY", "RECITATION", "FINISH_REASON_UNSPECIFIED", "MALFORMED_FUNCTION_CALL", None]
GEMINI_USAGE = {"promptTokenCount": 40, "candidatesTokenCount": 10, "totalTokenCount": 50, "cachedContentTokenCount": 8}

for (parts_name, parts), finish, blocked in itertools.product(GEMINI_PARTS.items(), GEMINI_FINISH, [False, True]):
    cand = {"content": {"role": "model", "parts": parts}, "index": 0}
    if finish:
        cand["finishReason"] = finish
    body = {"candidates": [cand], "usageMetadata": GEMINI_USAGE, "modelVersion": "gemini-2.5-pro", "responseId": "gem-1"}
    if blocked:
        body["promptFeedback"] = {"blockReason": "SAFETY"}
        if parts_name != "text":
            continue
    add("g2a", f"{parts_name}-{finish}-{'blocked' if blocked else 'ok'}", body)


def gemini_stream(parts_name, finish, cumulative, blocked):
    parts = GEMINI_PARTS[parts_name]
    chunks = []
    base = {"modelVersion": "gemini-2.5-pro", "responseId": "gem-s"}
    if blocked:
        c = dict(base)
        c["promptFeedback"] = {"blockReason": "SAFETY"}
        c["usageMetadata"] = GEMINI_USAGE
        chunks.append(c)
    else:
        texts = [p["text"] for p in parts if "text" in p and not p.get("thought")]
        visible = "".join(texts)
        steps = [visible[: len(visible) // 2], visible] if visible else [""]
        for i, step in enumerate(steps):
            if cumulative:
                current = [{"text": step}] if step else []
            else:
                prev = steps[i - 1] if i else ""
                current = [{"text": step[len(prev):]}] if step[len(prev):] else []
            last = i == len(steps) - 1
            if last:
                current += [p for p in parts if "functionCall" in p or p.get("thought")]
            cand = {"content": {"role": "model", "parts": current}, "index": 0}
            if last and finish:
                cand["finishReason"] = finish
            c = dict(base)
            c["candidates"] = [cand]
            c["usageMetadata"] = GEMINI_USAGE
            chunks.append(c)
    return "".join(sse(None, c) for c in chunks)


for parts_name, finish, cumulative in itertools.product(GEMINI_PARTS, GEMINI_FINISH, [True, False]):
    add("g2a_stream", f"{parts_name}-{finish}-{'cumulative' if cumulative else 'delta'}",
        gemini_stream(parts_name, finish, cumulative, False))
for finish in GEMINI_FINISH:
    add("g2a_stream", f"blocked-{finish}", gemini_stream("text", finish, True, True))

# --------------------------------------- Anthropic response → Responses (a2r)
A2R_CONTENT = {
    "text": [{"type": "text", "text": "Sunny."}],
    "thinking_text": [{"type": "thinking", "thinking": "Hmm.", "signature": "sig-1"}, {"type": "text", "text": "Sunny."}],
    "tool_use": [{"type": "tool_use", "id": "toolu_1", "name": "get_weather", "input": {"city": "Paris"}}],
    "text_tool_use": [{"type": "text", "text": "Checking."},
                      {"type": "tool_use", "id": "toolu_2", "name": "get_weather", "input": {"city": "Rome"}}],
}
A2R_STOP = ["end_turn", "max_tokens", "tool_use", "stop_sequence", "refusal", "pause_turn",
            "model_context_window_exceeded", None]
for (content_name, content), stop in itertools.product(A2R_CONTENT.items(), A2R_STOP):
    body = {"id": "msg_01", "type": "message", "role": "assistant", "model": "claude-sonnet-4-6",
            "content": content, "stop_reason": stop, "stop_sequence": None,
            "usage": {"input_tokens": 12, "output_tokens": 6, "cache_read_input_tokens": 3}}
    add("a2r", f"{content_name}-{stop}", body)

# =====================================================================
# Directions added for the second REF-04 batch (request bridges and the
# Codex-side converters). Recorded from the pre-migration code.
# =====================================================================
import base64


def b64(value):
    raw = json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode()
    return base64.urlsafe_b64encode(raw).decode().rstrip("=")


def openai_reasoning_envelope(item):
    return "ccswitch-openai-reasoning-v1:" + b64(item)


def anthropic_thinking_envelope(block):
    return "ccswitch-anthropic-thinking-v1:" + b64(block)


RS_ITEM = {"type": "reasoning", "id": "rs_9", "summary": [{"type": "summary_text", "text": "Plan it."}],
           "encrypted_content": "gAAAA-enc"}

# ------------------------------------- Anthropic request → Responses (a2resp)
A2RESP_MESSAGES = dict(ANTHROPIC_BLOCKS)
A2RESP_MESSAGES.update({
    "image_url": [{"role": "user", "content": [
        {"type": "image", "source": {"type": "url", "url": "https://example.com/cat.png"}},
        {"type": "image", "source": {"type": "url", "url": "ftp://example.com/cat.png"}},
        {"type": "image", "source": {"type": "base64", "data": ""}},
        {"type": "text", "text": "Which is it?"}]}],
    "document": [{"role": "user", "content": [
        {"type": "document", "title": "spec.pdf", "source": {"type": "base64", "media_type": "application/pdf", "data": "JVBERi0="}},
        {"type": "document", "source": {"type": "url", "url": "https://example.com/a.pdf"}},
        {"type": "document", "source": {"type": "text", "data": "plain"}},
        {"type": "text", "text": "Summarise both."}]}],
    "tool_result_rich": [
        {"role": "assistant", "content": [
            {"type": "text", "text": "Running."},
            {"type": "tool_use", "id": "toolu_7", "name": "Read", "input": {"file_path": "/a", "pages": ""}},
            {"type": "tool_use", "id": "toolu_8", "name": "shot", "input": {}}]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "toolu_7", "content": "boom", "is_error": True},
            {"type": "tool_result", "tool_use_id": "toolu_8", "content": [
                {"type": "text", "text": "see image"},
                {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "/9j/"}},
                {"type": "image", "source": {"type": "file", "file_id": "f1"}},
                {"type": "document", "source": {"type": "base64", "data": "JVBERi0="}},
                {"type": "search_result", "title": "x"}]},
            {"type": "tool_result", "tool_use_id": "toolu_9", "content": {"k": 1}},
            {"type": "tool_result", "tool_use_id": "toolu_10"}]}],
    "bridge_reasoning": [
        {"role": "user", "content": "Go."},
        {"role": "assistant", "content": [
            {"type": "thinking", "thinking": "Plan it.", "signature": openai_reasoning_envelope(RS_ITEM)},
            {"type": "tool_use", "id": "call_1", "name": "get_weather", "input": {"city": "Oslo"}}]},
        {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "call_1", "content": "cold"}]}],
    "bridge_reasoning_only": [
        {"role": "user", "content": "Go."},
        {"role": "assistant", "content": [
            {"type": "redacted_thinking", "data": openai_reasoning_envelope(RS_ITEM)}]},
        {"role": "user", "content": "Again."}],
    "odd_content": [
        {"role": "user"},
        {"role": "assistant", "content": None},
        {"role": "user", "content": [{"type": "text", "text": "hi", "cache_control": {"type": "ephemeral"}}, {"type": "mystery"}]},
        {"role": "assistant", "content": "plain assistant"}],
})
A2RESP_SYSTEMS = {
    "none": None,
    "string": "You are terse.",
    "billing": "x-anthropic-billing-header: cc_version=1.0; cch=abc;\nReal system.",
    "array": [{"type": "text", "text": "x-anthropic-billing-header: cc_version=1; cch=1;"},
              {"type": "text", "text": "Rule one."}, {"type": "text", "text": "Rule two.", "cache_control": {"type": "ephemeral"}}],
    "number": 7,
}
A2RESP_FLAGS = [(None, False, False), ("ck-1", False, False), (None, True, False), ("ck-2", True, True)]
for (name, messages), (cache_key, oauth, fast) in itertools.product(A2RESP_MESSAGES.items(), A2RESP_FLAGS):
    body = {"model": "gpt-5.4", "max_tokens": 2048, "temperature": 0.3, "top_p": 0.9, "stop_sequences": ["END"],
            "system": "You are terse.", "messages": messages, "stream": False}
    add("a2resp", f"{name}-{cache_key}-{'oauth' if oauth else 'api'}-{'fast' if fast else 'std'}",
        {"body": body, "cache_key": cache_key, "codex_oauth": oauth, "fast_mode": fast})
for (sys_name, system), model in itertools.product(A2RESP_SYSTEMS.items(), ["gpt-5.4", "gpt-4o", "o3-mini"]):
    body = {"model": model, "max_tokens": 512, "messages": ANTHROPIC_BLOCKS["text"]}
    if system is not None:
        body["system"] = system
    if model != "gpt-4o":
        body["thinking"] = {"type": "enabled", "budget_tokens": 10000}
    add("a2resp", f"system-{sys_name}-{model}", {"body": body, "cache_key": None, "codex_oauth": False, "fast_mode": False})
A2RESP_CHOICES = [None, "auto", "any", {"type": "auto"}, {"type": "any"}, {"type": "none"},
                  {"type": "tool", "name": "get_weather"}, {"type": "weird"}, 3]
for choice, oauth in itertools.product(A2RESP_CHOICES, [False, True]):
    body = {"model": "gpt-5.4", "max_tokens": 128, "messages": ANTHROPIC_BLOCKS["text"],
            "tools": [{"name": "get_weather", "description": "Weather", "input_schema": SCHEMAS["nested_uri"]},
                      {"type": "BatchTool", "name": "batch"},
                      {"name": "no_schema"}],
            "include": ["file_search_call.results"] if oauth else ["reasoning.encrypted_content"]}
    if choice is not None:
        body["tool_choice"] = choice
    add("a2resp", f"choice-{json.dumps(choice)}-{'oauth' if oauth else 'api'}",
        {"body": body, "cache_key": None, "codex_oauth": oauth, "fast_mode": False})
add("a2resp", "oauth-minimal", {"body": {"messages": []}, "cache_key": None, "codex_oauth": True, "fast_mode": True})
add("a2resp", "oauth-include-present", {"body": {"model": "gpt-5.4", "messages": [], "include": ["reasoning.encrypted_content"], "stream": False,
                                                 "tools": [{"type": "BatchTool"}]},
                                        "cache_key": None, "codex_oauth": True, "fast_mode": False})

# --------------------------------- Anthropic request → Gemini, with shadow (a2g_shadow)
SHADOW_TURNS = {
    "none": [],
    "tool_turn": [{"assistant_content": {"role": "model", "parts": [
        {"text": "Let me check.", "thoughtSignature": "c2lnLTE="},
        {"functionCall": {"id": "toolu_01", "name": "get_weather", "args": {"city": "Paris"}}, "thoughtSignature": "c2lnLTI="}]},
        "tool_calls": [{"id": "toolu_01", "name": "get_weather", "args": {"city": "Paris"}, "thought_signature": "c2lnLTI="}]}],
    "synth_ids": [{"assistant_content": {"role": "model", "parts": [
        {"functionCall": {"id": "gemini_synth_00000000000000000000000000000001", "name": "get_weather", "args": {"city": "Rome"}}}]},
        "tool_calls": [{"id": "gemini_synth_00000000000000000000000000000001", "name": "get_weather", "args": {"city": "Rome"}, "thought_signature": None}]}],
    "positional": [
        {"assistant_content": {"role": "model", "parts": [{"text": "old one", "thoughtSignature": "b2xk"}]}, "tool_calls": []},
        {"assistant_content": {"role": "model", "parts": [{"text": "Shadow text.", "thoughtSignature": "c2hhZG93"}]}, "tool_calls": []},
        {"assistant_content": {"parts": "not-an-array"}, "tool_calls": []}],
    "name_match": [{"assistant_content": {"role": "model", "parts": [
        {"functionCall": {"name": "mcp__srv:get_weather", "args": {"city": "Paris"}}}]},
        "tool_calls": [{"id": None, "name": "mcp__srv:get_weather", "args": {}, "thought_signature": "bm0="}]}],
}
A2G_MESSAGES = {
    "tool_roundtrip": ANTHROPIC_BLOCKS["tool_roundtrip"],
    "thinking": ANTHROPIC_BLOCKS["thinking"],
    "synth_roundtrip": [
        {"role": "user", "content": "Weather in Rome?"},
        {"role": "assistant", "content": [{"type": "tool_use", "id": "gemini_synth_00000000000000000000000000000001", "name": "get_weather", "input": {"city": "Rome"}}]},
        {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "gemini_synth_00000000000000000000000000000001", "content": [{"type": "text", "text": "hot"}, {"type": "text", "text": "dry"}]}]}],
    "system_messages": [
        {"role": "system", "content": "Inline system."},
        {"role": "system", "content": [{"type": "text", "text": "Block system."}, {"type": "text", "text": ""}]},
        {"role": "user", "content": "Hi"},
        {"role": "assistant", "content": "Hello."},
        {"role": "user", "content": [{"type": "document", "source": {"type": "base64", "data": "JVBE"}},
                                     {"type": "image", "source": {"type": "base64", "data": "iVBO"}}]}],
    "orphan_result": [{"role": "user", "content": [{"type": "tool_result", "tool_use_id": "nope", "content": "x"}]}],
    "same_message_result": [{"role": "assistant", "content": [
        {"type": "tool_use", "id": "t1", "name": "lookup", "input": {}},
        {"type": "tool_result", "tool_use_id": "t1", "content": {"raw": True}},
        {"type": "tool_result", "tool_use_id": "t1", "content": [{"type": "image"}]},
        {"type": "tool_result", "tool_use_id": "t1"}]}],
    "user_tool_use": [{"role": "user", "content": [{"type": "tool_use", "id": "t", "name": "n", "input": {}}]}],
    "url_image": [{"role": "user", "content": [{"type": "image", "source": {"type": "url", "url": "https://x/y.png"}}]}],
    "url_document": [{"role": "user", "content": [{"type": "document", "source": {"type": "url", "url": "https://x/y.pdf"}}]}],
    "missing_source": [{"role": "user", "content": [{"type": "image"}]}],
    "number_content": [{"role": "user", "content": 5}],
    "name_match_turn": [
        {"role": "user", "content": "Go"},
        {"role": "assistant", "content": [{"type": "tool_use", "id": "x1", "name": "get_weather", "input": {"city": "Paris"}}]},
        {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "x1", "content": "ok"}]}],
    "multi_assistant": [
        {"role": "user", "content": "a"}, {"role": "assistant", "content": "first"},
        {"role": "user", "content": "b"}, {"role": "assistant", "content": [{"type": "text", "text": "second"}]},
        {"role": "user", "content": "c"}],
}
for (msg_name, messages), (shadow_name, turns) in itertools.product(A2G_MESSAGES.items(), SHADOW_TURNS.items()):
    body = {"model": "gemini-2.5-pro", "max_tokens": 300, "temperature": 0.1, "top_p": 0.5, "stop_sequences": ["x"],
            "system": "Sys.", "messages": messages}
    add("a2g_shadow", f"{msg_name}-{shadow_name}", {"body": body, "shadow": turns})
A2G_SYSTEMS = {"null": None, "number": 3, "array": [{"type": "text", "text": "A"}, {"text": ""}, {"type": "text", "text": "B"}],
               "billing": "x-anthropic-billing-header: cc_version=1; cch=1;\nKeep me.", "empty": ""}
for sys_name, system in A2G_SYSTEMS.items():
    body = {"model": "gemini-2.5-pro", "messages": ANTHROPIC_BLOCKS["text"], "system": system}
    add("a2g_shadow", f"system-{sys_name}", {"body": body, "shadow": []})
for choice in [None, "auto", "none", "any", {"type": "auto"}, {"type": "none"}, {"type": "any"},
               {"type": "tool", "name": "get_weather"}, {"type": "tool"}, {"type": "bogus"}, {"name": "x"}, 1]:
    body = {"messages": ANTHROPIC_BLOCKS["text"],
            "tools": [{"name": "get_weather", "description": "W", "input_schema": SCHEMAS["rich"]},
                      {"type": "BatchTool", "name": "b"}, {"name": "bare"}]}
    if choice is not None:
        body["tool_choice"] = choice
    add("a2g_shadow", f"choice-{json.dumps(choice)}", {"body": body, "shadow": []})
add("a2g_shadow", "only-batch-tool", {"body": {"messages": [], "tools": [{"type": "BatchTool"}]}, "shadow": []})
add("a2g_shadow", "no-messages", {"body": {"model": "gemini-2.5-flash"}, "shadow": []})

# ------------------------------------------ Responses request (shared fixtures)
CODEX_TOOLS = [
    {"type": "function", "name": "shell", "description": "Run a command",
     "parameters": {"type": "object", "properties": {"cmd": {"type": "string"}}, "required": ["cmd"]}, "strict": False},
    {"type": "function", "name": "noparams", "parameters": None},
    {"type": "function", "function": {"name": "wrapped", "description": "nested", "parameters": {"type": None, "properties": {}}}, "strict": True},
    {"type": "custom", "name": "apply_patch", "description": "Patch files", "format": {"type": "grammar", "syntax": "lark", "definition": "start: x"}},
    "exec_command",
    {"type": "tool_search"},
    {"type": "namespace", "name": "mcp__github", "tools": [
        {"type": "function", "name": "create_issue", "description": "Create", "parameters": {"type": "object", "properties": {"title": {"type": "string"}}}},
        {"type": "custom", "name": "ignored_custom"}]},
    {"type": "namespace", "name": "mcp__a_really_long_namespace_name_for_testing_hash_truncation", "children": [
        {"type": "function", "name": "another_quite_long_function_name", "parameters": {}}]},
    {"type": "web_search"},
    {"type": "function", "name": "  "},
    {"type": "function", "name": "shell", "description": "duplicate"},
]
RESP_INPUTS = {
    "string": "Hello there",
    "blank_string": "   ",
    "single_object": {"role": "user", "content": "object input"},
    "messages": [
        {"role": "developer", "content": "Dev rules."},
        {"type": "message", "role": "system", "content": [{"type": "input_text", "text": "Sys rule."}, {"type": "input_text", "text": " "}]},
        {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Hi"}, {"type": "input_text", "text": ""},
                                                         {"type": "input_image", "image_url": "data:image/png;base64,iVBO"},
                                                         {"type": "input_image", "image_url": {"url": "https://x/i.png", "detail": "high"}},
                                                         {"type": "input_file", "file_id": "file_1", "filename": "a.pdf"},
                                                         {"type": "input_file", "file_data": "data:application/pdf;base64,JVBE", "filename": "b.pdf"},
                                                         {"type": "input_file", "file_url": "https://x/c.pdf"},
                                                         {"type": "input_audio", "input_audio": {"data": "UklG", "format": "wav"}}]},
        {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Hello! "}, {"type": "refusal", "refusal": "no"}]},
        {"type": "message", "role": "latest_reminder", "content": "remember"},
        {"type": "message", "role": "user", "content": "Bye  "}],
    "tool_loop": [
        {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "List files"}]},
        {"type": "reasoning", "id": "rs_1", "summary": [{"type": "summary_text", "text": "Need ls."}]},
        {"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "shell", "arguments": "{\"cmd\": \"ls\"}"},
        {"type": "function_call", "call_id": "call_2", "name": "create_issue", "namespace": "mcp__github", "arguments": "{\"title\":\"t\"}"},
        {"type": "function_call_output", "call_id": "call_1", "output": "{\"files\": [\"a\"]}"},
        {"type": "function_call_output", "call_id": "call_2", "output": [{"type": "input_text", "text": "made"}]},
        {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Done."}]},
        {"type": "reasoning", "summary": [{"type": "summary_text", "text": "Trailing thought."}]}],
    "custom_and_search": [
        {"type": "message", "role": "user", "content": "patch it"},
        {"type": "custom_tool_call", "call_id": "ctc_1", "name": "apply_patch", "input": "*** Begin Patch", "reasoning_content": "Patch needed."},
        {"type": "custom_tool_call_output", "call_id": "ctc_1", "output": "ok"},
        {"type": "tool_search_call", "call_id": "ts_1", "arguments": {"query": "github"}, "execution": "client"},
        {"type": "tool_search_output", "call_id": "ts_1", "tools": [
            {"type": "function", "name": "loaded_tool", "parameters": {"type": "object", "properties": {}}}]},
        {"type": "function_call", "call_id": "call_3", "name": "loaded_tool", "arguments": ""}],
    "reasoning_fields": [
        {"type": "message", "role": "user", "content": "q1"},
        {"type": "reasoning", "content": "from content field"},
        {"type": "message", "role": "assistant", "content": "a1", "reasoning_content": "embedded"},
        {"type": "message", "role": "user", "content": "q2"},
        {"type": "reasoning", "summary": "summary string"},
        {"type": "function_call", "call_id": "c9", "name": "shell", "arguments": "{}", "reasoning_content": "fc reasoning"},
        {"type": "function_call", "call_id": "c10", "name": "shell", "arguments": "{}", "reasoning_content": "fc reasoning"},
        {"type": "function_call_output", "call_id": "c9", "output": {"structured": True}},
        {"type": "function_call_output", "call_id": "c10"},
        {"type": "input_text", "text": "bare text item"},
        {"type": "input_text", "text": "bare assistant text", "role": "assistant"},
        {"type": "input_image", "image_url": "https://x/bare.png"},
        {"type": "input_file", "file_id": "f9"},
        {"type": "input_audio", "input_audio": {"data": "x", "format": "mp3"}},
        {"type": "unknown_item", "role": "user", "content": "unknown with role"},
        {"type": "unknown_item"},
        {"content": "no role no type"}],
    "anthropic_thinking": [
        {"type": "message", "role": "user", "content": "Weather?"},
        {"type": "reasoning", "summary": [{"type": "summary_text", "text": "Think."}],
         "encrypted_content": anthropic_thinking_envelope({"type": "thinking", "thinking": "Think.", "signature": "sig-x"})},
        {"type": "function_call", "call_id": "toolu_1", "name": "shell", "arguments": "{\"cmd\":\"date\"}"},
        {"type": "function_call_output", "call_id": "toolu_1", "output": [{"type": "input_text", "text": "[cc-switch:tool-result-error]"},
                                                                          {"type": "input_text", "text": "failed"},
                                                                          {"type": "input_image", "image_url": "data:image/png;base64,QQ=="},
                                                                          {"type": "input_image", "image_url": "file://nope"},
                                                                          {"type": "input_file", "file_data": "data:application/pdf;base64,"},
                                                                          {"type": "input_file", "file_url": "https://x/d.pdf", "filename": "d.pdf"},
                                                                          {"type": "other", "x": 1}]}],
    "redacted_then_text": [
        {"type": "message", "role": "user", "content": "go"},
        {"type": "message", "role": "assistant", "content": "partial "},
        {"type": "reasoning", "encrypted_content": anthropic_thinking_envelope({"type": "redacted_thinking", "data": "ZZZ"})},
        {"type": "reasoning", "encrypted_content": "ccswitch-anthropic-thinking-v1:!!!"},
        {"type": "reasoning", "encrypted_content": anthropic_thinking_envelope({"type": "thinking", "thinking": "unsigned"})}],
    "incomplete_calls": [
        {"type": "function_call", "call_id": "c1", "name": "shell", "arguments": "{\"cmd\":", "status": "incomplete"},
        {"type": "message", "role": "user", "content": "retry"},
        {"type": "function_call", "call_id": "c2", "name": "shell", "arguments": "{}"},
        {"type": "message", "role": "user", "content": "no result for c2"},
        {"type": "function_call", "call_id": "c3", "name": "shell", "arguments": "{}"},
        {"type": "function_call", "call_id": "c3", "name": "shell", "arguments": "{}"},
        {"type": "function_call_output", "call_id": "c3", "output": "dup"},
        {"type": "function_call_output", "call_id": "c3", "output": "dup2"},
        {"type": "message", "role": "assistant", "content": "  trailing ws  "}],
    "only_reasoning": [{"type": "reasoning", "summary": [{"type": "summary_text", "text": "x"}]}],
    "bad_arguments": [
        {"type": "message", "role": "user", "content": "hi"},
        {"type": "function_call", "call_id": "c1", "name": "shell", "arguments": "{not json"}],
    "array_arguments": [
        {"type": "message", "role": "user", "content": "hi"},
        {"type": "function_call", "call_id": "c1", "name": "shell", "arguments": "[1,2]"}],
    "read_tool": [
        {"type": "message", "role": "user", "content": "read"},
        {"type": "function_call", "call_id": "c1", "name": "Read", "arguments": "{\"file_path\":\"/x\",\"pages\":\"\"}"},
        {"type": "function_call_output", "call_id": "c1", "output": "contents"},
        {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "and now?"}]}],
}

# ---------------------------------------------- Responses request → Chat (resp2c)
REASONING_CONFIGS = {
    "none": None,
    "deepseek": {"supportsThinking": True, "supportsEffort": True, "effortValueMode": "deepseek"},
    "openrouter": {"supportsEffort": True, "effortParam": "reasoning.effort", "effortValueMode": "openrouter"},
    "enable_thinking": {"supportsThinking": True, "thinkingParam": "enable_thinking"},
    "split_lowhigh": {"supportsThinking": True, "supportsEffort": True, "thinkingParam": "reasoning_split", "effortValueMode": "low_high"},
    "unknown_params": {"supportsEffort": True, "thinkingParam": "other", "effortParam": "other"},
}
for (input_name, input_value), with_tools in itertools.product(RESP_INPUTS.items(), [False, True]):
    body = {"model": "gpt-5.4", "instructions": "Be precise.", "input": input_value, "stream": True,
            "max_output_tokens": 1000, "temperature": 0.2}
    if with_tools:
        body["tools"] = CODEX_TOOLS
        body["tool_choice"] = "auto"
        body["parallel_tool_calls"] = True
    add("resp2c", f"{input_name}-{'tools' if with_tools else 'notools'}", {"body": body, "reasoning": None})
EFFORTS = [None, "minimal", "low", "medium", "high", "xhigh", "max", "none", "weird"]
for (cfg_name, cfg), effort in itertools.product(REASONING_CONFIGS.items(), EFFORTS):
    body = {"model": "deepseek-reasoner", "input": "think", "stream": False}
    if effort is not None:
        body["reasoning"] = {"effort": effort, "summary": "auto"}
    add("resp2c", f"reasoning-{cfg_name}-{effort}", {"body": body, "reasoning": cfg})
add("resp2c", "reasoning-null-deepseek", {"body": {"model": "m", "input": "x", "reasoning": None}, "reasoning": REASONING_CONFIGS["deepseek"]})
add("resp2c", "reasoning-null-openrouter", {"body": {"model": "m", "input": "x", "reasoning": None}, "reasoning": REASONING_CONFIGS["openrouter"]})
for model in ["o3-mini", "gpt-4o", "gpt-5.4"]:
    body = {"model": model, "input": "x", "max_output_tokens": 50, "max_tokens": 60, "reasoning": {"effort": "high"},
            "instructions": [{"type": "input_text", "text": "A"}, "B", {"text": ""}],
            "top_p": 0.4, "frequency_penalty": 0.1, "logit_bias": {"1": 2}, "logprobs": True, "metadata": {"k": "v"},
            "n": 1, "presence_penalty": 0, "response_format": {"type": "json_object"}, "seed": 7, "service_tier": "flex",
            "stop": ["Z"], "stream_options": {"include_usage": False}, "top_logprobs": 2, "user": "u", "store": True}
    add("resp2c", f"params-{model}", {"body": body, "reasoning": None})
add("resp2c", "max-completion", {"body": {"model": "gpt-4o", "input": [], "max_completion_tokens": 9, "instructions": 5,
                                          "tool_choice": "required", "parallel_tool_calls": False, "stream": True}, "reasoning": None})
for choice in ["auto", "required", {"type": "function", "name": "shell"}, {"type": "function", "name": "create_issue", "namespace": "mcp__github"},
               {"type": "function", "name": "zzz", "namespace": "mcp__other"}, {"type": "tool_search"}, {"type": "custom", "name": "apply_patch"},
               {"type": "allowed_tools", "tools": []}]:
    body = {"model": "gpt-5.4", "input": "x", "tools": CODEX_TOOLS, "tool_choice": choice}
    add("resp2c", f"choice-{json.dumps(choice, sort_keys=True)}", {"body": body, "reasoning": None})

# ---------------------------------------------- Responses request → Anthropic (resp2a)
for (input_name, input_value), with_tools in itertools.product(RESP_INPUTS.items(), [False, True]):
    body = {"model": "claude-sonnet-4-5", "instructions": "Be precise.", "input": input_value, "stream": True,
            "max_output_tokens": 4096, "temperature": 0.2, "top_p": 0.8}
    if with_tools:
        body["tools"] = CODEX_TOOLS
    add("resp2a", f"{input_name}-{'tools' if with_tools else 'notools'}", {"body": body, "default_max_tokens": 8192})
RESP2A_MODELS = ["claude-sonnet-4-5", "claude-sonnet-4-6", "claude-opus-4.7", "claude-sonnet-5", "claude-fable-5", "claude-mythos-preview"]
for model, effort, history in itertools.product(RESP2A_MODELS, [None, "low", "medium", "xhigh", "none", "bogus"],
                                                ["fresh", "signed_tool", "unsigned_tool"]):
    if history == "fresh":
        input_value = "Hi"
    elif history == "signed_tool":
        input_value = RESP_INPUTS["anthropic_thinking"]
    else:
        input_value = RESP_INPUTS["read_tool"][:3]
    body = {"model": model, "input": input_value, "temperature": 0.5, "top_p": 0.7, "tools": CODEX_TOOLS[:1]}
    if effort is not None:
        body["reasoning"] = {"effort": effort}
    add("resp2a", f"thinking-{model}-{effort}-{history}", {"body": body, "default_max_tokens": 32000})
for max_out in [None, 0, 1500, 3000, 100000]:
    body = {"model": "claude-sonnet-4-5", "input": "Hi", "reasoning": {"effort": "xhigh"}}
    if max_out is not None:
        body["max_output_tokens"] = max_out
    add("resp2a", f"budget-{max_out}", {"body": body, "default_max_tokens": 4000})
for choice, model, parallel in itertools.product(
        [None, "auto", "required", "none", "weird", {"type": "function", "name": "shell"},
         {"type": "function", "name": "create_issue", "namespace": "mcp__github"}, {"type": "custom", "name": "apply_patch"},
         {"type": "tool_search"}, {"type": "allowed_tools"}, 5],
        ["claude-sonnet-4-5", "claude-sonnet-5", "claude-fable-5"], [None, False]):
    body = {"model": model, "input": "Hi", "tools": CODEX_TOOLS, "reasoning": {"effort": "high"}, "temperature": 1}
    if choice is not None:
        body["tool_choice"] = choice
    if parallel is not None:
        body["parallel_tool_calls"] = parallel
    add("resp2a", f"choice-{json.dumps(choice, sort_keys=True)}-{model}-{parallel}", {"body": body, "default_max_tokens": 8192})
add("resp2a", "hosted-tools-only", {"body": {"model": "claude-sonnet-4-5", "input": "x", "tools": [{"type": "web_search"}],
                                             "tool_choice": "required", "parallel_tool_calls": False}, "default_max_tokens": 1024})
add("resp2a", "empty-input", {"body": {"model": "claude-sonnet-4-5", "input": []}, "default_max_tokens": 1024})
add("resp2a", "no-input", {"body": {"model": "claude-sonnet-4-5", "instructions": "  "}, "default_max_tokens": 1024})

# --------------------------------- Chat response → Responses, with tool context (c2r_ctx)
CTX_REQUEST = {"model": "gpt-5.4", "input": "x", "tools": CODEX_TOOLS}
C2R_MESSAGES = {
    "think_tag": {"content": "<think>Hidden plan.</think>Visible answer."},
    "think_only": {"content": "<think>Only thinking</think>"},
    "reasoning_field": {"content": "Answer.", "reasoning": "via reasoning field"},
    "reasoning_obj": {"content": "Answer.", "reasoning": {"text": "obj reasoning"}},
    "reasoning_details": {"content": "Answer.", "reasoning_details": [{"text": "d1"}, {"content": "d2"}]},
    "parts": {"content": [{"type": "text", "text": "A"}, {"type": "output_text", "text": ""}, {"type": "refusal", "refusal": "R"},
                          {"type": "image_url"}], "refusal": "top refusal"},
    "ns_call": {"content": None, "reasoning_content": "use github", "tool_calls": [
        {"id": "call_a", "type": "function", "function": {"name": "mcp__github__create_issue", "arguments": "{\"title\": \"x\"}"}},
        {"id": "", "type": "function", "function": {"name": "apply_patch", "arguments": "{\"input\":\"*** Begin\"}"}},
        {"type": "function", "function": {"name": "tool_search", "arguments": "{\"query\":\"gh\"}"}},
        {"id": "call_d", "type": "function", "function": {"name": "", "arguments": "{}"}},
        {"id": "call_e", "type": "function", "function": {"name": "exec_command", "arguments": "not json"}},
        {"id": "call_f", "type": "function", "function": {"name": "tool_search", "arguments": "plain query"}},
        {"id": "call_g", "type": "function", "function": {"name": "unknown_fn"}}]},
    "legacy_fc": {"content": None, "function_call": {"name": "shell", "arguments": "{\"cmd\":\"ls\"}"}},
    "legacy_fc_noname": {"content": None, "function_call": {"arguments": "{}"}},
    "legacy_fc_empty_calls": {"content": "x", "tool_calls": [], "function_call": {"name": "shell", "arguments": {"cmd": "pwd"}}},
    "custom_raw": {"content": None, "tool_calls": [{"id": "c1", "function": {"name": "apply_patch", "arguments": "raw patch text"}}]},
}
C2R_USAGES = {
    "none": None,
    "details": {"prompt_tokens": 50, "completion_tokens": 10, "total_tokens": 99,
                "prompt_tokens_details": {"cached_tokens": 20, "cache_write_tokens": 5},
                "completion_tokens_details": {"reasoning_tokens": 4, "audio_tokens": 0}, "cache_read_input_tokens": 20},
    "anthropic_style": {"input_tokens": 9, "output_tokens": 3, "cache_creation_input_tokens": 2, "completion_tokens_details": {"audio_tokens": 1}},
}
for (msg_name, message), (usage_name, usage), finish in itertools.product(C2R_MESSAGES.items(), C2R_USAGES.items(), ["stop", "length", None]):
    msg = {"role": "assistant"}
    msg.update(message)
    body = {"id": "chatcmpl-x", "created": 1700000001, "model": "kimi-k2", "choices": [{"index": 0, "message": msg, "finish_reason": finish}]}
    if usage is not None:
        body["usage"] = usage
    add("c2r_ctx", f"{msg_name}-{usage_name}-{finish}", {"request": CTX_REQUEST, "body": body})
for name, body in {
    "resp_id": {"id": "resp_abc", "model": "m", "choices": [{"message": {"content": "x"}}]},
    "no_id": {"model": "m", "created": "soon", "choices": [{"message": {"content": "x"}}]},
    "empty_id": {"id": "", "choices": [{"message": {"content": "x"}}]},
    "no_choices": {"id": "x"},
    "empty_choices": {"choices": []},
    "no_message": {"choices": [{"finish_reason": "stop"}]},
    "content_filter": {"id": "c", "choices": [{"message": {"content": "x"}, "finish_reason": "content_filter"}]},
    "tool_finish": {"id": "c", "choices": [{"message": {"content": None, "tool_calls": [{"id": "k", "function": {"name": "shell", "arguments": "{}"}}]}, "finish_reason": "tool_calls"}]},
}.items():
    add("c2r_ctx", f"shape-{name}", {"request": {"input": "x"}, "body": body})

# ---------------------------------- Anthropic response → Responses, with tool context (a2r_ctx)
A2R_CTX_CONTENT = {
    "ns_tool": [{"type": "tool_use", "id": "toolu_ns", "name": "mcp__github__create_issue", "input": {"title": "t"}}],
    "custom_tool": [{"type": "text", "text": "Patching."}, {"type": "tool_use", "id": "toolu_c", "name": "apply_patch", "input": {"input": "*** Begin"}}],
    "search_tool": [{"type": "tool_use", "id": "toolu_s", "name": "tool_search", "input": {"query": "gh"}}],
    "read_tool": [{"type": "tool_use", "id": "toolu_r", "name": "Read", "input": {"file_path": "/x", "pages": ""}}],
    "redacted": [{"type": "redacted_thinking", "data": "ENC"}, {"type": "thinking", "thinking": "unsigned"}, {"type": "text", "text": "ok"},
                 {"type": "server_tool_use", "id": "x"}],
}
for (content_name, content), usage in itertools.product(A2R_CTX_CONTENT.items(), [
        {"input_tokens": 3, "output_tokens": 4, "cache_creation_input_tokens": 5, "output_tokens_details": {"thinking_tokens": 2}}, None]):
    body = {"id": "msg_c", "type": "message", "model": "claude-sonnet-4-6", "content": content, "stop_reason": "tool_use"}
    if usage is not None:
        body["usage"] = usage
    add("a2r_ctx", f"{content_name}-{'usage' if usage else 'nousage'}", {"request": CTX_REQUEST, "body": body})
for name, body in {"error_type": {"type": "error", "error": {"type": "overloaded_error", "message": "busy"}},
                   "error_field": {"error": "bad"}, "no_id": {"content": [{"type": "text", "text": "x"}]},
                   "resp_id": {"id": "resp_1", "content": []}}.items():
    add("a2r_ctx", f"shape-{name}", {"request": {"input": "x"}, "body": body})


# ------------------------------------------- Chat SSE → Responses SSE (c2r_stream)
def chat_chunks(chunks, done=True, cid="chatcmpl-s", created=1700000002, model="kimi-k2"):
    out = []
    for c in chunks:
        if isinstance(c, str):
            out.append(c)
            continue
        delta, finish, usage = c
        body = {"id": cid, "object": "chat.completion.chunk", "created": created, "model": model,
                "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
        if usage is not None:
            body["usage"] = usage
        out.append(sse(None, body))
    if done:
        out.append("data: [DONE]\n\n")
    return "".join(out)


U = {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15, "prompt_tokens_details": {"cached_tokens": 4}}
C2R_STREAMS = {
    "text": [({"role": "assistant", "content": ""}, None, None), ({"content": "Hel"}, None, None), ({"content": "lo"}, "stop", U)],
    "reasoning_then_text": [({"reasoning_content": "Think "}, None, None), ({"reasoning": "more."}, None, None),
                            ({"content": "Answer"}, None, None), ({}, "stop", None)],
    "inline_think": [({"content": "<thi"}, None, None), ({"content": "nk>Plan</th"}, None, None), ({"content": "ink>Visible"}, None, None),
                     ({}, "stop", U)],
    "inline_think_unclosed": [({"content": "  <think>never closed"}, None, None), ({}, "length", None)],
    "inline_think_then_tool": [({"content": "<think>pre-tool"}, None, None),
                               ({"tool_calls": [{"index": 0, "id": "call_1", "function": {"name": "shell", "arguments": "{\"cmd\""}}]}, None, None),
                               ({"tool_calls": [{"index": 0, "function": {"arguments": ":\"ls\"}"}}]}, "tool_calls", U)],
    "not_think": [({"content": "<b>bold</b>"}, None, None), ({}, "stop", None)],
    "tools_mixed": [({"reasoning_content": "Use tools."}, None, None),
                    ({"tool_calls": [{"index": 0, "id": "call_ns", "type": "function", "function": {"name": "mcp__github__create_issue", "arguments": ""}}]}, None, None),
                    ({"tool_calls": [{"index": 0, "function": {"arguments": "{\"title\":"}}]}, None, None),
                    ({"reasoning_content": " Also patch."}, None, None),
                    ({"tool_calls": [{"index": 1, "id": "call_cu", "function": {"name": "apply_patch", "arguments": "{\"input\":\"*** B\"}"}}]}, None, None),
                    ({"tool_calls": [{"index": 0, "function": {"arguments": "\"x\"}"}}]}, None, None),
                    ({"tool_calls": [{"index": 2, "id": "call_ts", "function": {"name": "tool_search", "arguments": "{\"query\":\"q\"}"}}]}, None, None),
                    ({}, "tool_calls", None), ("data: " + json.dumps({"id": "chatcmpl-s", "choices": [], "usage": U}) + "\n\n")],
    "late_identity": [({"tool_calls": [{"index": 1, "id": "call_b", "function": {"name": "shell", "arguments": "{}"}}]}, None, None),
                      ({"tool_calls": [{"index": 0, "function": {"arguments": "{\"cmd\":1}"}}]}, None, None),
                      ({"tool_calls": [{"index": 0, "id": "call_a"}]}, None, None),
                      ({"tool_calls": [{"index": 0, "function": {"name": "shell"}}]}, None, None),
                      ({}, "tool_calls", None)],
    "missing_name_and_id": [({"content": "Text first. "}, None, None),
                            ({"tool_calls": [{"index": 0, "function": {"name": "shell", "arguments": "{}"}}]}, None, None),
                            ({"tool_calls": [{"index": 1, "id": "call_x", "function": {"arguments": "{}"}}]}, None, None),
                            ({}, "tool_calls", None)],
    "text_after_reasoning_tool": [({"reasoning_content": "r1"}, None, None),
                                  ({"tool_calls": [{"index": 0, "id": "c1", "function": {"name": "shell", "arguments": "{}"}}]}, None, None),
                                  ({"content": "after"}, None, None), ({"reasoning_content": "r2"}, None, None), ({}, "stop", None)],
}
for (name, chunks), done in itertools.product(C2R_STREAMS.items(), [True, False]):
    add("c2r_stream", f"{name}-{'done' if done else 'nodone'}", {"request": CTX_REQUEST, "sse": chat_chunks(chunks, done)})
add("c2r_stream", "truncated-with-output", {"request": {}, "sse": chat_chunks([({"content": "partial"}, None, None)], False)})
add("c2r_stream", "truncated-empty", {"request": {}, "sse": chat_chunks([({"role": "assistant"}, None, None)], False)})
add("c2r_stream", "empty", {"request": {}, "sse": ""})
add("c2r_stream", "error-event", {"request": {}, "sse": chat_chunks([({"content": "x"}, None, None)], False) +
                                   "event: error\ndata: {\"error\":{\"message\":\"rate limited\",\"code\":\"429\"}}\n\n"})
add("c2r_stream", "error-string", {"request": {}, "sse": "data: {\"error\":\"plain failure\"}\n\n"})
add("c2r_stream", "error-detail", {"request": {}, "sse": "data: {\"error\":{\"detail\":\"d\",\"type\":\"t\"}}\n\n"})
add("c2r_stream", "junk-and-ids", {"request": {}, "sse": "data: not json\n\n: comment\n\n" +
                                   chat_chunks([({"content": "a"}, None, None)], False, cid="resp_keep", model="") +
                                   chat_chunks([({"content": "b"}, "stop", None)], True, cid="second", created=5)})
add("c2r_stream", "multiline-data", {"request": {}, "sse": "data: {\"id\":\"m\",\n" + "data: \"choices\":[{\"delta\":{\"content\":\"ml\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"})


# --------------------------------------- Anthropic SSE → Responses SSE (a2r_stream)
def anth(events):
    return "".join(sse(e["type"], e) for e in events)


def msg_start(mid="msg_s", usage=None):
    return {"type": "message_start", "message": {"id": mid, "type": "message", "role": "assistant", "model": "claude-sonnet-4-6",
                                                 "content": [], "usage": usage or {"input_tokens": 10, "output_tokens": 1}}}


def bstart(i, block):
    return {"type": "content_block_start", "index": i, "content_block": block}


def bdelta(i, delta):
    return {"type": "content_block_delta", "index": i, "delta": delta}


def bstop(i):
    return {"type": "content_block_stop", "index": i}


def mdelta(stop, usage=None):
    return {"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": None},
            "usage": usage or {"output_tokens": 7, "cache_read_input_tokens": 3}}


MSTOP = {"type": "message_stop"}
A2R_STREAM_BODIES = {
    "text": [bstart(0, {"type": "text", "text": ""}), bdelta(0, {"type": "text_delta", "text": "Hi "}),
             bdelta(0, {"type": "text_delta", "text": "there"}), bstop(0)],
    "thinking_tool": [bstart(0, {"type": "thinking", "thinking": ""}), bdelta(0, {"type": "thinking_delta", "thinking": "Plan."}),
                      bdelta(0, {"type": "signature_delta", "signature": "sig-1"}), bstop(0),
                      bstart(1, {"type": "tool_use", "id": "toolu_1", "name": "shell", "input": {}}),
                      bdelta(1, {"type": "input_json_delta", "partial_json": "{\"cmd\": "}),
                      bdelta(1, {"type": "input_json_delta", "partial_json": "\"ls\"}"}), bstop(1)],
    "redacted": [bstart(0, {"type": "redacted_thinking", "data": "ENC"}), bstop(0),
                 bstart(1, {"type": "thinking", "thinking": ""}), bdelta(1, {"type": "thinking_delta", "thinking": "unsigned"}), bstop(1),
                 bstart(2, {"type": "text", "text": "pre"}), bdelta(2, {"type": "text_delta", "text": "-filled"}), bstop(2)],
    "tools_ctx": [bstart(0, {"type": "tool_use", "id": "t_ns", "name": "mcp__github__create_issue", "input": {}}),
                  bdelta(0, {"type": "input_json_delta", "partial_json": "{\"title\":\"x\"}"}), bstop(0),
                  bstart(1, {"type": "tool_use", "id": "t_cu", "name": "apply_patch", "input": {}}),
                  bdelta(1, {"type": "input_json_delta", "partial_json": "{\"input\":\"*** P\"}"}), bstop(1),
                  bstart(2, {"type": "tool_use", "id": "t_ts", "name": "tool_search", "input": {"query": "full on start"}}), bstop(2),
                  bstart(3, {"type": "tool_use", "id": "t_rd", "name": "Read", "input": {}}),
                  bdelta(3, {"type": "input_json_delta", "partial_json": "{\"file_path\":\"/x\",\"pages\":\"\"}"}), bstop(3),
                  bstart(4, {"type": "tool_use", "id": "t_empty", "name": "shell"}), bstop(4),
                  bstart(5, {"type": "server_tool_use", "id": "srv"}), bdelta(9, {"type": "text_delta", "text": "orphan"}), bstop(9)],
    "unclosed": [bstart(0, {"type": "text", "text": ""}), bdelta(0, {"type": "text_delta", "text": "open"}),
                 bstart(1, {"type": "tool_use", "id": "t1", "name": "shell", "input": {}}),
                 bdelta(1, {"type": "input_json_delta", "partial_json": "{\"cmd\":\"x\"}"})],
}
for (name, body), stop, ending in itertools.product(A2R_STREAM_BODIES.items(), ["end_turn", "tool_use", "max_tokens", "refusal"],
                                                    ["stop", "delta_only", "truncated"]):
    events = [msg_start()] + body
    if ending in ("stop", "delta_only"):
        events.append(mdelta(stop))
    if ending == "stop":
        events.append(MSTOP)
    if ending == "truncated" and stop != "end_turn":
        continue
    add("a2r_stream", f"{name}-{stop}-{ending}", {"request": CTX_REQUEST, "sse": anth(events)})
add("a2r_stream", "error-event", {"request": {}, "sse": anth([msg_start(), bstart(0, {"type": "text", "text": ""}),
                                                             bdelta(0, {"type": "text_delta", "text": "x"}),
                                                             {"type": "error", "error": {"type": "overloaded_error", "message": "busy"}}])})
add("a2r_stream", "error-string", {"request": {}, "sse": "event: error\ndata: {\"error\":\"oops\"}\n\n"})
add("a2r_stream", "empty", {"request": {}, "sse": ""})
add("a2r_stream", "start-only", {"request": {}, "sse": anth([msg_start("resp_already")])})
add("a2r_stream", "no-trailing-blank", {"request": {}, "sse": anth([msg_start(), bstart(0, {"type": "text", "text": ""}),
                                                                   bdelta(0, {"type": "text_delta", "text": "t"}), bstop(0), mdelta("end_turn")])
                                        + "event: message_stop\ndata: {\"type\":\"message_stop\"}"})
add("a2r_stream", "event-name-only", {"request": {}, "sse": "event: message_start\ndata: {\"message\":{\"id\":\"m\",\"model\":\"x\"}}\n\n"
                                      "event: message_stop\ndata: {}\n\n"})
add("a2r_stream", "junk", {"request": {}, "sse": "data: nope\n\nevent: ping\n\n" + anth([msg_start(), mdelta("end_turn"), MSTOP])})
JSON_BODY = {"id": "msg_json", "type": "message", "model": "claude-sonnet-4-6", "stop_reason": "tool_use",
             "usage": {"input_tokens": 4, "output_tokens": 2},
             "content": [{"type": "thinking", "thinking": "T", "signature": "s"}, {"type": "text", "text": "Hi"},
                         {"type": "tool_use", "id": "t1", "name": "apply_patch", "input": {"input": "p"}}]}
add("a2r_stream", "json-document", {"request": CTX_REQUEST, "sse": "﻿  " + json.dumps(JSON_BODY, indent=2)})
add("a2r_stream", "json-error-document", {"request": {}, "sse": json.dumps({"type": "error", "error": {"type": "invalid_request_error", "message": "bad"}})})
add("a2r_stream", "json-garbage", {"request": {}, "sse": "{not really json"})

# Keep the recorded output of cases whose input is unchanged, so re-running
# the generator never discards an oracle recording (see README).
previous = {}
if os.path.exists(OUT):
    with open(OUT, encoding="utf-8") as f:
        for line in f:
            if line.strip():
                old = json.loads(line)
                previous[old["id"]] = old
ids = set()
for case in cases:
    assert case["id"] not in ids, f"duplicate case id {case['id']}"
    ids.add(case["id"])
    old = previous.get(case["id"])
    if old is not None and old["kind"] == case["kind"] and old["input"] == case["input"]:
        case["expected"] = old["expected"]

with open(OUT, "w", encoding="utf-8") as f:
    for case in cases:
        f.write(json.dumps(case, ensure_ascii=False, separators=(",", ":")) + "\n")

counts = {}
for c in cases:
    counts[c["kind"]] = counts.get(c["kind"], 0) + 1
print(f"{len(cases)} cases -> {OUT}")
for k, v in sorted(counts.items()):
    print(f"  {k}: {v}")
