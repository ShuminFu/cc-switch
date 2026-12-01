# REF-13 snapshot review

Every change to a bridge-parity snapshot (`src-tauri/tests/fixtures/bridge_parity/*.json`)
or a golden bridge fixture (`src-tauri/tests/fixtures/bridges/`) made while collapsing the
REF-13 quirk lists is listed here. A snapshot is only regenerated when the new output is
more correct per the protocol spec it is sent in; outputs that would merely be different
keep the old behaviour.

How the old and new outputs were compared: the parity suites can write their plain
outputs with `BRIDGE_DUMP_DIR=<dir> cargo test --lib proxy::providers` (see
`canonical/snapshot.rs`). Both trees were dumped and every changed case was diffed. The
"old vs new" lines below summarise that diff; no other byte changed in the listed cases.

## 1. `tool_use` `content_block_start` carries `"input": {}`

Spec: Anthropic Messages streaming. A `tool_use` content block starts as
`{"type":"tool_use","id":…,"name":…,"input":{}}` and the arguments then arrive as
`input_json_delta`. The Anthropic encoder (used by the Claude → Chat, Claude → Gemini and
Claude → Responses bridges) left `input` out. The Claude → Responses bridge already sent
`"input": {}` when a gateway returned one JSON document for a streaming request, and
omitted it on the real streaming path; both now match the spec.

| Suite / case | Old → new | Why more correct |
|---|---|---|
| `chat__stream_corpus_matches_snapshot` `corpus #1` | tool block start `{"type":"tool_use","id":"call_a","name":"read"}` → same plus `"input":{}` | Anthropic `content_block_start` for `tool_use` includes `input` |
| `chat__stream_corpus_matches_snapshot` `corpus #2` | tool block start without `input` → with `"input":{}` | same |
| `chat__stream_corpus_matches_snapshot` `corpus #3` | tool block start without `input` → with `"input":{}` | same |
| `chat__stream_corpus_matches_snapshot` `corpus #5` | tool block start without `input` → with `"input":{}` | same |
| `gemini__gemini_stream_corpus_matches_snapshot` `corpus #2` | tool block start without `input` → with `"input":{}` | same |
| `gemini__gemini_stream_corpus_matches_snapshot` `corpus #7` | tool block start `{"type":"tool_use","id":"f","name":"n"}` → same plus `"input":{}` | same |

## 2. Codex bridges: one terminal event per response

Spec: OpenAI Responses streaming. A response's event stream ends with exactly one
terminal event (`response.completed`, `response.incomplete` or `response.failed`); no
item or delta events follow it. The Codex → Chat bridge (the old `CodexBridge::Chat`
behaviour) still sent `response.failed` when the upstream connection broke after the
response had completed, and kept encoding chunks that arrived after `[DONE]`. The Codex →
Anthropic bridge already stopped at the terminal event; the Responses encoder now does
this for both bridges.

| Suite / case | Old → new | Why more correct |
|---|---|---|
| `codex__chat_stream_corpus_matches_snapshot` `corpus #0`, `#1`, `#2`, `#5`, `#13`, `#15`, `#16` (the 8 variants with a transport error after the stream) | `… response.completed, response.failed{error:"Stream error: connection reset"}` → `… response.completed` | the response already completed; a second terminal event contradicts it |
| `codex__chat_stream_corpus_matches_snapshot` `corpus #9` (all 16 variants; chunks after `[DONE]`, then an error chunk) | `… response.completed, output_item.added(reasoning) … output_text.delta("b"), response.failed` → `… response.completed` | no events after the terminal event |

## 3. Codex → Anthropic: custom tool input is sent as a delta before `done`

Spec: OpenAI Responses streaming. A custom tool call's input streams as
`response.custom_tool_call_input.delta` events followed by
`response.custom_tool_call_input.done`. Both Codex bridges hold the input back while
streaming (it is rewritten at the end); the Chat bridge then sent it as one delta plus
`done`, the Anthropic bridge sent only `done`, so a client that assembles the input from
deltas got an empty input. Both now send the delta.

| Suite / case | Old → new | Why more correct |
|---|---|---|
| `codex__anthropic_stream_corpus_matches_snapshot` `corpus #0` (the 8 variants with the full Codex tool context) | `custom_tool_call_input.done("*** Begin")` → `custom_tool_call_input.delta("*** Begin")`, then the same `done` | matches the delta-then-done sequence of the spec |
| `codex__response_corpus_matches_snapshot` `anthropic_response #5` (JSON-to-SSE replay with the full tool context) | same as above | same |

## 4. Claude → OpenAI Chat: URL images are sent as URLs

Spec: OpenAI Chat Completions. An `image_url` content part takes either an http(s) URL or
a base64 `data:` URL. An Anthropic image with a `url` source was sent as the empty data
URL `data:image/png;base64,` (PR 2 divergence 4), so the model received no image. It is
now sent as `{"type":"image_url","image_url":{"url":"<the URL>"}}`.

| Suite / case | Old → new | Why more correct |
|---|---|---|
| `chat__request_edge_cases_match_snapshot` `request_corpus #7` (both `preserve_reasoning_content` settings) | `{"type":"image_url","image_url":{"url":"data:image/png;base64,"}}` → `{"type":"image_url","image_url":{"url":"https://example.com/a.png"}}` | Chat accepts http(s) image URLs; the empty data URL carried no image |

## 5. Claude → OpenAI Chat streams: a malformed `usage` no longer drops the chunk

Spec: Anthropic Messages streaming (what the client receives). Every text delta the
upstream produced must reach the client. The Chat stream decoder parsed each chunk into
typed structs, so a chunk whose `usage` had `"prompt_tokens": null` or a count above
`u32::MAX` failed to parse and was dropped whole, text included (PR 2 divergence 2). The
`usage` object is now read leniently (null or non-numeric counts are 0, oversized counts
are capped); the rest of the chunk is unaffected.

| Suite / case | Old → new | Why more correct |
|---|---|---|
| `chat__stream_corpus_matches_snapshot` `corpus #6` (all 8 variants) | text `"x"` only, `message_start` taken from the third chunk (`id:"c7b"`, cache bucket 9) → text `"lost"` + `"kept"` + `"x"`, `message_start` from the first chunk (`id:"c7"`, usage 0/0); `message_delta` unchanged | the first two chunks' text was silently lost; the message now starts at the first chunk, as it does for well-formed streams |

## 6. Claude → OpenAI Chat streams: content block indices are contiguous and in start order

Spec: Anthropic Messages streaming. A content block's `index` is its position in the
final `content` array, so blocks start in index order without gaps. The Chat stream
decoder gave a tool call its block index the first time the call appeared, even when the
call only started later (its id or name came in a later chunk, or it was started at
`finish_reason`) or never started (aborted by the Copilot whitespace guard). That left
gaps and blocks starting out of order (PR 2 divergence 3). Tool blocks now get their
index when they start.

| Suite / case | Old → new | Why more correct |
|---|---|---|
| `chat__stream_corpus_matches_snapshot` `corpus #2` (all 8 variants) | block starts in the order 0, 4, 1, 2 (index 3 never used) → 0, 1, 2, 3 | indices follow the content order the client builds |
| `chat__stream_corpus_matches_snapshot` `corpus #5` (all 8 variants; the aborted whitespace tool) | text block index 2 (1 left unused by the aborted call) → 1 | no gap for a block that was never sent |

## 7. Claude → OpenAI Chat: no `tool_choice` without `tools`

Spec: OpenAI Chat Completions. `tool_choice` (and `parallel_tool_calls`) are only allowed
when `tools` is present; OpenAI answers `400 'tool_choice' is only allowed when 'tools'
are specified`, and vLLM and enterprise gateways reject it too. The Codex → Chat bridge
already dropped them; with the two Chat codecs merged, the Claude → Chat bridge does the
same.

| Suite / case | Old → new | Why more correct |
|---|---|---|
| `chat__request_edge_cases_match_snapshot` `request corpus #9`–`#21` (both `preserve_reasoning_content` settings; every `tool_choice` form with no `tools`) | `{"messages":[],"tool_choice":…}` → `{"messages":[]}` | `tool_choice` without `tools` is rejected upstream |

## 8. Claude ← OpenAI Chat responses: tool calls without id / name get the stream fallbacks

Spec: Anthropic Messages. A `tool_use` block needs a non-empty `id` (`^[a-zA-Z0-9_-]+$`)
and `name`; the client answers it with a `tool_result` that names that id. The streaming
Claude ← Chat path already filled a missing id with `tool_call_{index}` and a missing name
with `unknown_tool`; the non-streaming path sent `""` for both. Both now use the same
fallback (`ToolCallFallback` in the merged Chat codec).

| Suite / case | Old → new | Why more correct |
|---|---|---|
| `chat__response_corpus_matches_snapshot` `response corpus #6` | two `tool_use` blocks `{"id":"","name":""}` → `{"id":"tool_call_2","name":"unknown_tool"}`, `{"id":"tool_call_3","name":"unknown_tool"}` | empty id / name are invalid; same as the streaming path |
| `chat__response_corpus_matches_snapshot` `response corpus #9`, `#10`, `#11` (legacy `function_call` without name / id) | `{"id":"","name":""}` → `{"id":"tool_call_0","name":"unknown_tool"}` | same |

## 9. OpenAI Chat responses: an empty `tool_calls` array does not hide `function_call`

Spec: OpenAI Chat Completions. `function_call` is the deprecated form of a single tool
call; an empty `tool_calls` array means "no calls in the new form". The Claude-side
decoder already fell back to `function_call` when `tool_calls` was empty; the Codex-side
decoder only did when `tool_calls` was absent, so the call was lost. The merged decoder
uses the Claude-side rule.

| Suite / case | Old → new | Why more correct |
|---|---|---|
| `codex__response_corpus_matches_snapshot` `chat response #11` (`"tool_calls":[]` plus `function_call {name:"shell"}`; both tool contexts) | `"output":[]` → `"output":[{"type":"function_call","call_id":"call_0","name":"shell","arguments":"{}",…}]` | the model's call reaches the client |
| `responses__response_corpus_matches_snapshot` `corpus #36`, `#52` (the same Codex output fed back through Responses → Anthropic) | `"content":[]`, `end_turn` → one `tool_use` `shell`, `tool_use` | follows from the row above |

## 10. Claude ← OpenAI Chat streams: every block is closed, one `message_stop` per message

Spec: Anthropic Messages streaming. Every `content_block_start` is matched by a
`content_block_stop`, a message is `message_start … message_delta, message_stop`, and
nothing follows `message_stop`. The old Claude-side stream decoder opened a new block for
text that arrived after `finish_reason` and never closed it, sent a second `message_stop`
for a second `[DONE]`, and answered a stream that was only `[DONE]` with a lone
`message_stop`. The merged decoder closes all blocks before `message_delta`, ignores
everything after the message ended, and always starts the message it stops. (Streams
that end without `finish_reason` still end without `message_delta` / `message_stop` on
the Claude side, as before: `ChatStreamRules::finish_truncated` is off there.)

| Suite / case | Old → new | Why more correct |
|---|---|---|
| `chat__stream_corpus_matches_snapshot` `corpus #4` (all 8 variants; text after `finish_reason`, two `[DONE]`) | text block 1 never stopped, `message_stop` twice → `content_block_stop` for block 1 before `message_delta`, one `message_stop` | blocks are closed; one terminal event |
| `chat__stream_corpus_matches_snapshot` `corpus #8` (all 8 variants; only `[DONE]`) | `message_stop` → `message_start`, `message_delta(stop_reason:null)`, `message_stop` | a message cannot stop without starting |

## 11. Codex ← OpenAI Chat streams: late reasoning is a new reasoning item

Spec: OpenAI Responses streaming. An output item's events end with
`response.output_item.done`; no delta for that item follows, and item ids are unique
within a response. The Codex-side stream decoder kept a single reasoning block, so
reasoning that arrived after the block was closed (after a tool call or text) was sent as
`reasoning_summary_text.delta` for the already completed `rs_{id}` item. The merged
decoder starts a new reasoning block; the Responses encoder gives it a fresh id
(`rs_{id}_{output_index}`, the Anthropic-upstream shape, used only when `rs_{id}` is
taken) and the following items move up one output index.

| Suite / case | Old → new | Why more correct |
|---|---|---|
| `codex__chat_stream_corpus_matches_snapshot` `corpus #1`, `#3` (all variants) | `reasoning_summary_text.delta(item rs_resp_cN, output_index 0)` after that item's `output_item.done` → `output_item.added(rs_resp_cN_K)`, its delta / done events, `output_item.done`; following items at output index +1 | no events for a completed item; unique item ids |
| `responses__stream_corpus_matches_snapshot` `corpus #30`, `#32` (the same Codex output fed back through Responses → Anthropic) | a second `content_block_start` for the already stopped block 0 → a new thinking block (next index), started and stopped | follows from the row above; block indices are no longer reused |

## 12. Codex ← OpenAI Chat streams: items are completed at `finish_reason`

Spec: OpenAI Responses streaming. `finish_reason` means the choice is complete, so its
items are complete. The Codex-side decoder only closed items at `[DONE]`, so when the
connection broke between `finish_reason` and `[DONE]` the client got `response.failed`
with an empty `output` although every item had finished. The merged decoder (like the
Claude side always did) closes the blocks when `finish_reason` arrives; a later transport
error still ends in `response.failed`, now listing the completed items.

| Suite / case | Old → new | Why more correct |
|---|---|---|
| `codex__chat_stream_corpus_matches_snapshot` `corpus #4`, `#14` (the variants with a transport error after the last chunk) | `response.failed{output:[]}` → the items' `…done` / `output_item.done` events, then `response.failed{output:[…the completed items…]}` | the items did complete before the failure |
