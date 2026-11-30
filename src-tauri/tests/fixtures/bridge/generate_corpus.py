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

with open(OUT, "w", encoding="utf-8") as f:
    for case in cases:
        f.write(json.dumps(case, ensure_ascii=False, separators=(",", ":")) + "\n")

counts = {}
for c in cases:
    counts[c["kind"]] = counts.get(c["kind"], 0) + 1
print(f"{len(cases)} cases -> {OUT}")
for k, v in sorted(counts.items()):
    print(f"  {k}: {v}")
