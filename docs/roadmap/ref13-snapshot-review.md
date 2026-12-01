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
