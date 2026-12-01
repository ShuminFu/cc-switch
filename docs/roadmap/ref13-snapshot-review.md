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
