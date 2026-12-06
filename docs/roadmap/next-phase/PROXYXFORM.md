# PROXYXFORM — Protocol translation & provider adapters

Reviewed tickets selected for the next phase. Each ticket was drafted by an area auditor, then checked by two independent adversarial skeptics against the code at commit `c06bf59`, then ruled on and amended by a design reviewer. **Review notes** override the original proposal wherever they disagree.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [PROXYXFORM-01](#proxyxform-01) | B03 (wave 1) | fix | P1 | M | Emit Anthropic errors and finalize or flag truncated streams in the Chat→Anthropic SSE converter |
| [PROXYXFORM-02](#proxyxform-02) | B03 (wave 1) | fix | P1 | M | Parse Chat Completions chunks tolerantly and share usage/reasoning extraction between streaming and non-streaming |
| [PROXYXFORM-03](#proxyxform-03) | B04 (wave 1) | fix | P1 | M | Emit Anthropic errors for Gemini stream failures and stop reporting truncation as end_turn |
| [PROXYXFORM-04](#proxyxform-04) | B04 (wave 1) | fix | P1 | S | Strip the rotating Claude Code billing header from Gemini systemInstruction |
| [PROXYXFORM-05](#proxyxform-05) | B03 (wave 1) | fix | P1 | M | Convert tool_result media, is_error, URL images and documents faithfully on the Anthropic→Chat path |
| [PROXYXFORM-06](#proxyxform-06) | B04 (wave 1) | fix | P2 | S | Send Gemini tool-result media as inlineData and stop hard-failing non-base64 sources |
| [PROXYXFORM-08](#proxyxform-08) | B22 (wave 2) | fix | P2 | M | Make Chat→Anthropic tool_use output protocol-valid (stop_reason, id charset, ordered indices) |
| [PROXYXFORM-09](#proxyxform-09) | B04 (wave 1) | fix | P1 | S | Resolve the Codex upstream base_url with the active-provider TOML resolver instead of substring search |
| [PROXYXFORM-11](#proxyxform-11) | B22 (wave 2) | fix | P2 | S | Send max_completion_tokens for GPT-5-family models on Chat Completions upstreams |
| [PROXYXFORM-13](#proxyxform-13) | B03 (wave 1) | test | P2 | M | Add an Anthropic SSE protocol-contract checker to the Anthropic-output converter tests |
| [PROXYXFORM-15](#proxyxform-15) | B22 (wave 2) | feature | P2 | M | Stream inline <think>…</think> content as thinking blocks on the Claude Chat path |

---

<a id="proxyxform-01"></a>

### PROXYXFORM-01: Emit Anthropic errors and finalize or flag truncated streams in the Chat→Anthropic SSE converter
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/streaming.rs
- **Problem**: `create_anthropic_sse_stream` serves every `openai_chat` Claude provider (OpenRouter, DeepSeek, Kimi,
  Copilot Claude models, and others). It has four terminal-state bugs:
  1. **Mid-stream errors are swallowed or reported as success.** Every field of `OpenAIStreamChunk` is `#[serde(default)]`
     (`streaming.rs:13-23`), so `{"error":{…}}` parses as an empty chunk. There is no `else` after
     `if let Ok(chunk) = serde_json::from_str::<OpenAIStreamChunk>(data)` (`:209`), and SSE `event:` lines are never read.
     OpenRouter's mid-stream error also carries `choices[0].finish_reason:"error"`, which `map_stop_reason` turns into a
     successful turn:
     ```rust
     // streaming.rs:701-716
     "content_filter" => "end_turn",
     other => { log::warn!("…Unknown finish_reason in streaming: {other}"); "end_turn" }
     ```
  2. **`[DONE]` without a prior `finish_reason`** (`:188-206`) emits `message_stop` without a `message_delta`, without
     closing `current_non_tool_block_index` / `open_tool_block_indices`, without starting deferred tool blocks, and
     without checking `has_sent_message_start`. Chunks that arrive after `[DONE]` are still processed (only
     `has_sent_message_stop` is set), so events can follow `message_stop`.
  3. **EOF with no finish_reason and no `[DONE]`** (`:647-675`) emits nothing, so open blocks dangle and the client sees a
     stream that simply stops. The test `test_stream_end_without_finish_reason_does_not_emit_success_terminal_events`
     (`:1202`) locks this in. Both sibling converters handle the case explicitly (see Conventions).
  4. **A final SSE event without its trailing blank line is never parsed.** `take_sse_block` needs a delimiter, and this
     converter has no EOF flush (compare the EOF sentinel at `streaming_responses.rs:320-327`). Under the new truncation
     policy, that would misclassify a complete stream whose last `finish_reason` chunk lacks `\n\n`.
- **Proposed solution**:
  - Put terminal handling into plain helpers that return `Vec<Bytes>`, because `async_stream!` cannot yield from
    closures. Keep the converter state in a small struct, or pass `&mut` locals. Needed helpers: `close_open_blocks()`
    (non-tool block plus all open tool blocks, in index order), `start_pending_tool_blocks()` (the existing late-start
    logic at `:542-597`), and `finalize(stop_reason)`.
  - **Error detection** for each SSE block: record the block's `event:` name and parse `data` as `serde_json::Value`
    first. If `event == "error"`, or the value has a top-level `error`, or `choices[0].finish_reason == "error"`, emit
    exactly one `event: error` / `{"type":"error","error":{"type":T,"message":M}}`, set `terminated = true` and stop
    reading input. Take `M` from `error.message`, then `error.detail`, then a string `error`, then compact JSON. Take
    `T` from a string `error.type`, then a string `error.code`, then a **numeric** `error.code` mapped as 429→`rate_limit_error`,
    401→`authentication_error`, 403→`permission_error`, 400/422→`invalid_request_error`, 503/529→`overloaded_error`,
    else `api_error`. Do not emit `message_delta`/`message_stop`, and leave already-open blocks open, as the transport-error
    path at `:627-643` does today. The local helper can follow `streaming_codex_chat::extract_chat_sse_error`
    (`streaming_codex_chat.rs:824-843`), which does not handle numeric codes.
  - **`[DONE]`**:
    - If a finish_reason was seen, keep the current behaviour.
    - If not, call `finalize`: start pending tool blocks, close all open blocks, emit one `message_delta` with
      `tool_use` if any tool block was started (otherwise `end_turn`, with `latest_usage`), then `message_stop`.
    - If no `message_start` was ever sent (no choice at all), emit an `error` (`api_error`, "upstream stream completed
      without any choices") instead of a bare `message_stop`.
    - In all cases, set `terminated` afterwards and ignore further input.
  - **EOF with no finish_reason, no `[DONE]` and not terminated**: apply the shared truncation policy.
    - Text was produced, no tool block was started or has pending args, and no thinking block is open: close the open
      block, then emit `message_delta{stop_reason:"max_tokens"}` and `message_stop`.
    - Any other case (tool block started or pending, thinking block still open, or nothing produced): emit
      `error{type:"stream_truncated"}`.
    - EOF after a finish_reason is unchanged.
  - **EOF sentinel**: chain one `(Ok(Bytes::new()), is_eof = true)` item, as in `streaming_responses.rs:320-327`. On EOF,
    append `"\n\n"` to a non-empty buffer so the last block is parsed.
- **Acceptance criteria**:
  - An OpenRouter-style chunk with `error` plus `finish_reason:"error"` produces exactly one `error` event with no
    `message_delta`/`message_stop` and nothing after it. This holds for both string and numeric `code`, and the numeric
    code is mapped as listed.
  - An `event: error` SSE block produces an Anthropic `error` event.
  - `[DONE]` with open text/tool blocks and no finish_reason produces a `content_block_stop` for every open block, then
    one `message_delta`, then `message_stop`, with `message_start` first. Input after `[DONE]` is ignored.
  - `[DONE]` with no choices produces an `error` event and no `message_stop`.
  - A text-only stream that hits EOF without a finish_reason ends with `stop_reason:"max_tokens"` and `message_stop`,
    never `end_turn`.
  - EOF with a partial tool call, an open thinking block, or no output produces `error{type:"stream_truncated"}` and no
    `message_stop`.
  - A final event without a trailing blank line is processed, so a complete stream ends normally.
  - All existing tests pass unchanged except the truncation test at `:1202`, which is rewritten to the new contract.
- **Test plan**: add to `streaming.rs` tests: `openrouter_midstream_error_emits_anthropic_error`,
  `numeric_error_code_maps_to_anthropic_error_type`, `event_error_block_emits_anthropic_error`,
  `events_after_error_are_ignored`, `done_without_finish_reason_closes_blocks_and_emits_message_delta`,
  `done_with_pending_tool_without_finish_reason_finalizes_as_tool_use`, `done_without_any_choice_emits_error`,
  `events_after_done_are_ignored`, `truncated_text_stream_finishes_as_max_tokens` (replaces
  `test_stream_end_without_finish_reason_does_not_emit_success_terminal_events`),
  `truncated_tool_stream_emits_stream_truncated_error`, `truncated_thinking_only_stream_emits_stream_truncated_error`,
  `final_event_without_trailing_blank_line_is_processed`. If PROXYXFORM-13 has landed, collect through its
  contract-checked helper. Run `cargo test --lib -- proxy::providers::streaming::`.
- **Risks / compat**: Text-only truncation changing from a silent end to `max_tokens` is an intentional policy change
  (see Review notes). The usage collector must tolerate an `error` event with no `message_delta`; it already does for
  transport errors on this path. PROXYCORE-14 changes `take_sse_block` delimiters but keeps its contract, so the
  sentinel stays compatible. No persisted data is affected.
- **Depends on**: none
- **Review notes**: Both skeptics confirmed all four bugs. Changes from the original:
  - (a) **Policy decision.** The old test deliberately emitted nothing on truncation. This ticket overrides it on purpose
    and aligns with both in-repo siblings: `streaming_codex_chat.rs` consumes the same Chat Completions protocol and
    finalizes substantive output as `length`, and `streaming_responses.rs` maps text-only to `max_tokens`.
    `max_tokens` is truthful (the output was cut off), keeps partial text, and is not reported as a successful
    `end_turn`. Open thinking, open tools and empty output become `stream_truncated` errors, which closes the gap the
    skeptic flagged.
  - (b) Numeric `error.code` handling added.
  - (c) Input after `[DONE]` is now ignored.
  - (d) `[DONE]` with no choices emits an error instead of synthesizing an empty successful message.
  - (e) **Deferred**: the JSON-body fallback (upstream ignores `stream:true` and returns 200 JSON) is dropped to keep
    this ticket at M. The better fix covers Chat and Gemini at once: a content-type check in
    `handlers.rs::should_use_claude_transform_streaming` (`handlers.rs:1800-1807`), which is out of lane and should be
    raised with PROXYCORE. Alternatively, after PROXYXFORM-14, a short follow-up can reuse
    `anthropic_sse::message_json_to_events`.

  Implementer pitfalls:
  - Keep the existing duplicate-finish_reason dedupe (`has_emitted_message_delta`/`pending_message_delta`).
  - Do not change behaviour when a finish_reason was seen.
  - Do not trim or alter delta text.
  - Break the outer read loop on terminate; do not just `continue`.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B03 `xform-chat` (wave 1)

<a id="proxyxform-02"></a>

### PROXYXFORM-02: Parse Chat Completions chunks tolerantly and share usage/reasoning extraction between streaming and non-streaming
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/streaming.rs, src-tauri/src/proxy/providers/transform.rs
- **Problem**: When `serde_json::from_str::<OpenAIStreamChunk>` fails, the whole chunk is dropped silently, including its
  content, tool_calls and finish_reason (`streaming.rs:209`, no `else`). Brittle spots:
  ```rust
  id: String, model: String                       // streaming.rs:15-18: explicit null → error
  struct StreamChoice { delta: Delta, ... }        // :25-30, `delta` required
  #[serde(default, alias = "reasoning_content")]   // :37-38: delta with BOTH keys → serde duplicate_field error
  reasoning: Option<String>,
  struct DeltaToolCall { index: usize, ... }       // :44-45, `index` required
  prompt_tokens: u32, ... cached_tokens: u32       // :66, :82: `null` → type error (default covers only "missing")
  ```
  Reasoning extraction is inconsistent. Non-streaming `openai_to_anthropic` reads only `message.reasoning_content`
  (`transform.rs:545-550`), so OpenRouter's `message.reasoning` / `reasoning_details` are lost. The Codex path uses the
  exhaustive `codex_chat_common::extract_reasoning_field_text` (`codex_chat_common.rs:8-34`, already `pub(crate)`).
  The OpenAI→Anthropic usage math is implemented three times: `build_anthropic_usage_json` (`streaming.rs:104-124`),
  inline for `message_start` (`:228-249`), and inline in `openai_to_anthropic` (`transform.rs:657-712`). The copies
  already disagree: only non-streaming falls back to `input_tokens_details.cache_write_tokens` (`transform.rs:678-685`).
- **Proposed solution**:
  - Replace the typed chunk structs (`OpenAIStreamChunk`, `StreamChoice`, `Delta`, `DeltaToolCall`, `DeltaFunction`,
    `Usage`, `PromptTokensDetails`) with `Value` access, as `streaming_codex_chat.rs` does:
    - `id`/`model` via `as_str()`.
    - `choices[0]`, with `delta` defaulting to `{}`.
    - `content` only when it is a string. Non-string content is ignored without dropping the chunk.
  - **Tool-call key when `index` is missing**:
    1. An `id` that matches an existing tool state uses that state.
    2. A new `id` gets a fresh synthetic key (greater than any upstream index seen).
    3. With neither, use the most recently touched tool state (a continuation delta), or key 0 if there is none.
    - Do **not** fall back to array position alone. Upstreams that send one complete call per chunk would merge distinct calls.
  - Add `pub(crate) fn openai_usage_to_anthropic(usage: &Value) -> Value` in transform.rs with the **superset**
    semantics of today's non-streaming code:
    - Direct `cache_read_input_tokens` / `cache_creation_input_tokens` first, then
      `prompt_tokens_details.cached_tokens` / `.cache_write_tokens` / `input_tokens_details.cache_write_tokens`.
    - Null-tolerant `as_u64`, saturating subtraction, and cache keys only when > 0.
    - Use it in `openai_to_anthropic`, streaming `message_start`, and streaming usage chunks. Delete the streaming copies
      (`build_anthropic_usage_json`, `extract_cache_read_tokens`, `extract_cache_write_tokens`).
  - Use `extract_reasoning_field_text` on every streaming `delta` and on the non-streaming `message`. Do not trim
    streaming deltas; the helper only filters empty strings.
  - Log unparseable `data:` payloads at `debug`, with byte length only and no content.
- **Acceptance criteria**:
  - Chunks with any of the following are processed, and their content, tool_calls and finish_reason are not lost:
    - missing `delta`;
    - missing tool-call `index`;
    - `null` `id`/`model`/usage numbers;
    - both `reasoning` and `reasoning_content` (thinking emitted once, preferring `reasoning_content`).
  - Distinct tool calls without `index`, delivered in separate chunks, stay distinct blocks.
  - Non-streaming `message.reasoning` (string or object) and `reasoning_details` produce a `thinking` block.
  - One usage-mapping function remains. The existing usage tests (`test_usage_chunk_subtracts_cache_read_and_creation_from_input`,
    `test_usage_chunk_clamps_input_to_zero_when_cache_exceeds_prompt`,
    `test_message_delta_includes_zero_usage_when_stream_has_no_usage`, `test_openai_to_anthropic_with_cache_tokens`)
    pass unchanged.
- **Test plan**:
  - `streaming.rs`: `finish_chunk_without_delta_is_not_dropped`,
    `tool_call_without_index_continues_current_call`, `tool_calls_without_index_in_separate_chunks_stay_distinct`,
    `null_usage_and_id_fields_do_not_drop_chunk`, `delta_with_reasoning_and_reasoning_content_emits_thinking_once`,
    `reasoning_details_delta_emits_thinking`, `empty_reasoning_string_does_not_open_thinking_block`,
    `usage_with_input_tokens_details_cache_write_is_mapped_in_streaming`.
  - `transform.rs`: `test_openai_to_anthropic_reads_openrouter_reasoning_field`,
    `test_openai_to_anthropic_reads_reasoning_details`, `openai_usage_to_anthropic_handles_nulls`.
  - Run `cargo test --lib -- proxy::providers::streaming:: proxy::providers::transform::`.
- **Risks / compat**: Output for well-formed chunks stays the same, with two documented exceptions. Streaming now
  honours the `input_tokens_details.cache_write_tokens` fallback that non-streaming already had. `"reasoning": ""`
  no longer opens an empty thinking block. Both are improvements.
- **Depends on**: PROXYXFORM-01
- **Review notes**: Skeptic 1 confirmed the problem.
  - Corrections:
    - `"choices": []` was already handled, so it is removed from the criteria.
    - `id`/`model` null were added.
    - "Byte-identical" is replaced with the documented superset behaviour.
    - `codex_chat_common.rs` needs no change because the helper is already `pub(crate)`.
  - Reviewer change: the original "index = array position" fallback was unsafe, so it is replaced with id-based resolution.
  - Pitfall for the implementer: keep `has_sent_message_start` / usage caching semantics identical.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B03 `xform-chat` (wave 1)

<a id="proxyxform-03"></a>

### PROXYXFORM-03: Emit Anthropic errors for Gemini stream failures and stop reporting truncation as `end_turn`
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/streaming_gemini.rs
- **Problem**: `create_anthropic_sse_stream_from_gemini` treats every JSON chunk as a normal chunk:
  - An upstream `{"error":{"code":…,"message":…,"status":…}}` chunk still emits `message_start`
    (`streaming_gemini.rs:308-320`; there is no `error` check). It has no candidates, and at EOF the converter always
    emits `message_delta` plus `message_stop` (`:555-574`), with `map_finish_reason(None, …)` → `end_turn` (`:18-33`).
  - A connection that closes before any `finishReason` therefore looks like a complete turn, and an empty stream looks
    like an empty successful message.
  - Transport errors `yield Err(io::Error)` (`:405-408`). The passthrough re-yields the `Err`
    (`response_processor.rs:780-783`), which aborts the client body instead of sending an Anthropic `error` event as
    `streaming.rs:627-643` does.
  - No test covers error, truncation or prompt-block streams (tests `:576+`).
- **Proposed solution**:
  - **Error chunk**: check the parsed chunk for a top-level `error` **before** the `message_start` block (`:308`). Emit one
    `error` event:
    - Map `error.status` as RESOURCE_EXHAUSTED→`rate_limit_error`, UNAVAILABLE→`overloaded_error`,
      INVALID_ARGUMENT|FAILED_PRECONDITION→`invalid_request_error`, PERMISSION_DENIED→`permission_error`,
      UNAUTHENTICATED→`authentication_error`, else `api_error`. Fall back to a numeric `error.code` with the same HTTP
      mapping as PROXYXFORM-01.
    - The message is `error.message`, prefixed with the status when present.
    - Then `return`: no `message_delta`/`message_stop` and no shadow turn.
  - **Transport error**: replace `yield Err(..)` with `yield Ok(error event {type:"stream_error", message:"Stream error: …"})`,
    then `return`. The early return already skips shadow recording.
  - Track `saw_finish_reason`. At EOF, decide **before** the trailing `message_start` (`:410-422`):
    1. `blocked_text.is_some()` (`promptFeedback.blockReason`): unchanged, still `refusal`.
    2. finishReason seen: unchanged.
    3. No finishReason and tool calls present: unchanged (`tool_use`). Gemini delivers complete `functionCall.args`, so
       this is not a partial tool call.
    4. No finishReason and visible text only: `stop_reason:"max_tokens"` instead of `end_turn`. **Still record the
       shadow turn**, because the client keeps this message.
    5. No finishReason and nothing produced (no text, no tool calls, not blocked): emit only
       `error{type:"stream_truncated"}`. No `message_start` if none was sent, no `message_delta`/`message_stop`, and no
       shadow turn.
- **Acceptance criteria**:
  - An error chunk produces an `error` event with no `message_delta`/`message_stop` and no shadow turn. An error chunk
    that arrives before any content produces no `message_start`.
  - EOF without a finishReason never produces `stop_reason:"end_turn"`.
  - A prompt blocked via `promptFeedback.blockReason` still produces refusal text and `stop_reason:"refusal"`.
  - A text-only truncated stream ends as `max_tokens` and still records its shadow turn.
  - A transport error produces an `error` event, and the stream yields only `Ok` items.
- **Test plan**: add to `streaming_gemini.rs` tests:
  - `error_chunk_emits_anthropic_error_without_success_events`
  - `error_chunk_before_content_emits_no_message_start`
  - `error_chunk_does_not_record_shadow_turn`
  - `text_stream_without_finish_reason_ends_as_max_tokens`
  - `truncated_text_stream_still_records_shadow_turn`
  - `tool_call_stream_without_finish_reason_stays_tool_use`
  - `empty_stream_emits_stream_truncated_error`
  - `prompt_block_reason_still_emits_refusal`
  - `transport_error_becomes_error_event`. Use a collector that asserts every item is `Ok`, because `collect_stream_output` unwraps.

  Run `cargo test --lib -- proxy::providers::streaming_gemini::`.
- **Risks / compat**: A relay that drops `finishReason` on complete streams now gets `max_tokens` instead of
  `end_turn`. The text stays visible, so the cost is a warning at worst. The official API always sends finishReason. No
  data-format changes.
- **Depends on**: none
- **Review notes**: Skeptic 1 confirmed the problem and required two amendments, both adopted:
  - (a) The blocked-prompt (`promptFeedback.blockReason`, no candidates) path must stay `refusal`. The original
    "nothing produced → error" rule would have regressed it silently.
  - (b) Shadow turns are matched to assistant messages by position (`transform_gemini.rs:366-447`), so a turn the client
    keeps as `max_tokens` **must** still be recorded. Skip the shadow turn only when an `error` event is emitted.
    Otherwise every older shadow turn, including `thoughtSignature`, shifts onto the wrong message.

  Reviewer changes:
  - "Tool calls present without finishReason" now keeps `tool_use` rather than `max_tokens`, because Gemini args are complete.
  - Added the status→error-type mapping.
  - Effort raised to M.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B04 `xform-gemini-codex` (wave 1)

<a id="proxyxform-04"></a>

### PROXYXFORM-04: Strip the rotating Claude Code billing header from Gemini `systemInstruction`
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/transform_gemini.rs
- **Problem**: Claude Code prefixes `system` with an `x-anthropic-billing-header: …; cch=…` line that rotates on every
  request. Forwarding it "changes the prompt prefix on every request and prevents prefix cache reuse (#2350)"
  (`transform.rs:11-17`). The Chat path (`transform.rs:142-158`) and the Responses path (`transform_responses.rs:193-202`)
  strip it with `strip_leading_anthropic_billing_header`. The Gemini path copies system text verbatim, and this is the
  production path for `gemini_native` (`claude.rs:431`):
  ```rust
  // transform_gemini.rs:313-317
  fn collect_system_texts(value: &Value, texts: &mut Vec<String>) -> Result<(), ProxyError> {
      if let Some(text) = value.as_str() {
          if !text.is_empty() {
              texts.push(text.to_string());
  ```
  `systemInstruction` is the very start of the Gemini prompt, so per the repo's own #2350 analysis, Gemini implicit
  prefix caching effectively never hits for Claude Code traffic.
- **Proposed solution**: add a `strip_billing_header: bool` parameter to `collect_system_texts`. Pass `true` only for
  the top-level `system` field in `build_system_instruction` (`:283-311`), and `false` for `role:"system"` messages
  (`:293-301`). When the flag is true, apply `super::transform::strip_leading_anthropic_billing_header` to the system
  string and to each text block, and skip results that become empty.
- **Acceptance criteria**:
  - `anthropic_to_gemini_with_shadow` output has no `x-anthropic-billing-header` when that is the leading line of the
    top-level system string or of a system block.
  - Non-leading occurrences are preserved.
  - The CRLF variant is handled.
  - `role:"system"` message text is untouched.
- **Test plan**: in `transform_gemini.rs` tests add `strips_leading_billing_header_from_system_string`,
  `strips_billing_header_from_system_array_parts`, `keeps_non_leading_billing_header_text`,
  `strips_billing_header_with_crlf`, `does_not_strip_role_system_messages`. Fixtures follow
  `transform_responses.rs:897-985`. Run `cargo test --lib -- proxy::providers::transform_gemini::`.
- **Risks / compat**: None. These semantics already ship for Chat and Responses. Prompt bytes change once, so the
  first request after upgrade misses the cache.
- **Depends on**: none
- **Review notes**: Both skeptics confirmed the problem. The only clarification is the explicit flag, because
  `collect_system_texts` also serves `role:"system"` messages. The "never hits" claim relies on the repo's #2350
  comment and is worded softer.
- **Verdict**: ACCEPT
- **Batch**: B04 `xform-gemini-codex` (wave 1)

<a id="proxyxform-05"></a>

### PROXYXFORM-05: Convert tool_result media, `is_error`, URL images and documents faithfully on the Anthropic→Chat path
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/transform.rs
- **Problem**: `convert_message_to_openai` (`transform.rs:347+`) loses or corrupts non-text content:
  ```rust
  // transform.rs:416-422  tool_result
  let content_str = match content_val {
      Some(Value::String(s)) => s.clone(),
      Some(v) => canonical_json_string(v),   // array of blocks → raw JSON text (incl. base64)
      None => String::new(),
  };
  ```
  - When Claude Code reads a screenshot, it sends `tool_result.content = [{"type":"image","source":{"type":"base64",…}}]`.
    The upstream receives it as a JSON *string* containing the whole base64 payload. That is hundreds of thousands of
    text tokens, and the model never sees the image.
  - Text-block arrays become `[{"text":"…","type":"text"}]`.
  - `is_error` is never read.
  - Image blocks with `source.type:"url"` become `data:image/png;base64,` with an empty payload (`:386-398` reads only
    `source.data`).
  - `document` blocks fall into `_ => {}` (`:446`) and vanish silently.
  - The Responses path handles all of these with `anthropic_image_to_responses_part`,
    `anthropic_document_to_responses_part` and `anthropic_tool_result_to_responses_output` (`transform_responses.rs:20-135`).
  - Media prevention for Claude runs *before* this transform (`forwarder.rs:1338`) and does handle nested tool_result
    images. So only confirmed text-only models are protected today. Vision and unknown models get base64-as-text.
- **Proposed solution**:
  - Add `fn anthropic_image_to_chat_part(block) -> Option<Value>`:
    - A base64 source (or missing type) with non-empty data becomes `{"type":"image_url","image_url":{"url":"data:<mt>;base64,<data>"}}`.
    - An `url` source with an http(s) URL becomes `image_url.url = <url>`.
    - Otherwise return `None`, and the caller emits a text placeholder `[image omitted: unsupported <type> source]`
      and logs `log::warn!`.
    - Use it for top-level image blocks too, replacing `:386-398`.
  - `document` blocks, both top-level and inside tool_result:
    - `source.type:"text"` becomes a text part with `source.data`.
    - `source.type:"content"` becomes its text blocks.
    - Everything else (base64 PDF, url, file) becomes a text placeholder `[document omitted: <title or media_type> is
      not supported on this upstream]`.
    - **No `file` parts** in this ticket; see Review notes.
  - `tool_result`:
    - String content: unchanged, byte-for-byte.
    - Array content: the tool message content is the text blocks joined with `\n`. Converted image and document parts
      are appended to this Anthropic message's existing `content_parts`. That list already becomes the user message
      pushed *after* all tool messages, so tool messages stay contiguous with no extra message type. Precede them once
      per tool_result with a text part `[attachments from tool_result <tool_use_id>]`. If the array had no text, the
      tool content is a non-empty placeholder `[see attached media]`.
    - Other non-string values: unchanged (`canonical_json_string`).
    - `is_error: true`: prefix the tool content with `Error: ` (or use `Error` alone if empty).
- **Acceptance criteria**:
  - No `;base64,` substring appears in any `role:"tool"` message.
  - Tool messages stay contiguous right after the assistant `tool_calls` message, and moved media follow in one user message.
  - URL images produce `image_url.url == source.url`, and no empty `data:…;base64,` URL is ever produced.
  - Documents are never silently dropped.
  - `is_error` is visible to the model.
  - String tool_results are unchanged, and `test_anthropic_to_openai_tool_result` passes as is.
- **Test plan**: `transform.rs` tests:
  - `tool_result_text_array_becomes_plain_text`
  - `tool_result_image_is_moved_to_following_user_message`
  - `tool_result_images_follow_all_tool_messages_of_parallel_calls`
  - `tool_result_is_error_is_prefixed`
  - `tool_result_string_content_is_unchanged`
  - `url_image_source_maps_to_image_url`
  - `unsupported_image_source_becomes_placeholder`
  - `text_document_becomes_text_part`
  - `pdf_document_becomes_placeholder_not_dropped`

  Run `cargo test --lib -- proxy::providers::transform::`.
- **Risks / compat**:
  - Upstreams that the vision heuristic does not know are text-only will now receive `image_url` parts for tool
    screenshots. They may answer with a 400. The forwarder's reactive retry (`media_sanitizer::is_unsupported_image_error`,
    `forwarder.rs:193`) strips media and retries.
  - Prompt bytes change for sessions that have array tool_results, which causes a one-time prompt-cache miss.
- **Depends on**: none
- **Review notes**: Skeptic 1 confirmed the problem.
  - Fixes and changes:
    - Fixed the `_ => {}` line ref (:446).
    - Spelled out the "append to `content_parts`" mechanism so the implementer does not build a separate message type.
    - **Changed**: the original mapped PDFs to Chat `file` parts behind a model-name allow-check. That needs the model
      plumbed into `convert_message_to_openai`, and many compat servers reject `file` parts. This ticket always uses a
      placeholder instead, which is strictly better than today's silent drop or base64 text. OpenAI `file`-part
      support is a deferred follow-up.
    - Narrowed Files to `transform.rs`. The Responses helpers are a reference only, so do not make them shared.
  - Pitfall for the implementer: a single text content part is collapsed to a string today. With media present it must
    stay an array.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B03 `xform-chat` (wave 1)

<a id="proxyxform-06"></a>

### PROXYXFORM-06: Send Gemini tool-result media as `inlineData` and stop hard-failing non-base64 sources
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/transform_gemini.rs
- **Problem**: `normalize_tool_result_response` (`transform_gemini.rs:727-745`) drops images whenever any text exists.
  When a tool result is image-only, it embeds the raw Anthropic blocks, base64 included, as JSON inside
  `functionResponse.response`:
  ```rust
  // transform_gemini.rs:736-740
  if texts.is_empty() {
      json!({ "content": Value::Array(blocks.clone()) })
  } else {
      json!({ "content": texts.join("\n") })
  ```
  - The `tool_result` branch (`:679-724`) ignores `is_error`.
  - Top-level image and document blocks whose `source.type != "base64"` abort the *entire* request with `TransformError`
    (`:600-605`, `:623-628`). This includes Anthropic plain-text documents (`source.type:"text"`/`"content"`).
  - History is re-converted on every request, so one such block makes every later request to this provider fail.
- **Proposed solution**:
  - In the `tool_result` branch, build `(text, media)` from the content:
    - A string is the text.
    - For an array: join the text blocks with `\n`. Base64 image and document blocks become
      `{"inlineData":{"mimeType","data"}}` parts in a per-message `deferred_media` list. Text/content-source documents
      are appended to the text. Other sources append `[image omitted: unsupported <type> source]` (or the document
      equivalent).
    - `functionResponse.response` is `{"content": text}` on success (the current key) or `{"error": text}` when
      `is_error:true`. Raw blocks never go into the response.
  - After the block loop of the message, append `deferred_media`, so every `functionResponse` part comes before the
    media parts in the user turn. Explain this in a code comment: sibling `inlineData` next to `functionResponse` is the
    shape gemini-cli uses for multimodal tool results.
  - Top-level image and document blocks: `text`/`content` documents become text parts. URL, file or missing sources
    become a text placeholder plus `log::warn!`. These cases never return an error.
- **Acceptance criteria**:
  - No base64 appears inside `functionResponse.response`.
  - Image-only tool results produce an `inlineData` part.
  - Mixed text and image keeps both.
  - `is_error` produces `response.error`.
  - URL images, URL documents and text documents in history no longer fail the request.
  - `functionResponse` parts come before media parts within the user turn.
- **Test plan**: `transform_gemini.rs` tests:
  - `tool_result_image_becomes_inline_data_part`
  - `tool_result_mixed_text_and_image_keeps_both`
  - `tool_result_is_error_maps_to_response_error`
  - `parallel_tool_results_put_function_responses_before_media`
  - `url_image_in_history_does_not_fail_request`
  - `text_document_in_history_becomes_text_part`

  Run `cargo test --lib -- proxy::providers::transform_gemini::`.
- **Risks / compat**: Whether Gemini accepts sibling `inlineData` next to `functionResponse` cannot be verified in this
  container. gemini-cli sends this shape. Keep the media placement in one small helper, so that if a rejection is
  reported, switching to "media in a following user Content" is a one-line change.
- **Depends on**: none
- **Review notes**: Skeptic 1 confirmed the problem.
  - Added text- and content-source documents, which hit the same hard error.
  - Kept the `content` key for success results to avoid changing prompt bytes.
  - Documented the unverifiable upstream assumption and the fallback.
  - Effort stays S because the change is local to one branch and one helper.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B04 `xform-gemini-codex` (wave 1)

<a id="proxyxform-08"></a>

### PROXYXFORM-08: Make Chat→Anthropic `tool_use` output protocol-valid (stop_reason, id charset, ordered indices)
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/streaming.rs, src-tauri/src/proxy/providers/transform.rs
- **Problem**:
  1. *stop_reason*: both paths map `finish_reason:"stop"` to `end_turn` even when tool calls were emitted.
     - Streaming: `map_stop_reason` (`streaming.rs:701-716`).
     - Non-streaming: `transform.rs:643-656`. Its `.or(if has_tool_use …)` applies only when finish_reason is missing.
     - The Gemini and Responses converters promote this case to `tool_use` (`transform_gemini.rs:1142-1150`,
       `transform_responses.rs:357-364`).
     - Clients that dispatch on `stop_reason` see a tool call wrapped in an `end_turn`.
  2. *ids*:
     - Non-streaming uses `""` when `id` is missing (`transform.rs:594`, and the legacy `function_call` at `:612-616`).
     - Streaming late starts fall back to `format!("tool_call_{tool_idx}")` (`streaming.rs:553-557`), which repeats on
       every turn.
     - Ids outside Anthropic's `^[a-zA-Z0-9_-]+$`, such as Kimi-style `functions.Bash:0`, pass through unchecked.
     - Nothing in the proxy sanitizes tool ids. When a session that contains such history fails over or is switched to
       an Anthropic-native provider (a core cc-switch flow), the upstream rejects it.
  3. *index order*: the Anthropic index is reserved when a tool delta is first seen (`streaming.rs:383-396`
     `.entry(tool_call.index).or_insert_with(|| next_content_index…)`), but `content_block_start` waits for id and name
     (`:413-418`). A block started in the meantime gets a higher index and is emitted first, so indices go out of order.
     This needs an unusual upstream sequence, but it breaks SDKs that push blocks in arrival order.
- **Proposed solution**:
  - (1) In both paths: if any tool_use block was emitted (including late starts) and the mapped reason is `end_turn`,
    use `tool_use`. Keep `max_tokens` and all other mappings.
  - (2) Add `pub(crate) fn anthropic_safe_tool_id(raw: &str) -> String` and `pub(crate) fn upstream_tool_id(id: &str) -> Cow<str>`
    in transform.rs:
    - An empty id becomes `toolu_ccs_<uuid v4 simple>` (unique).
    - An id that already matches `^[A-Za-z0-9_-]+$` is returned unchanged.
    - Anything else becomes `ccsx_` + base64url-no-pad(raw).
    - `upstream_tool_id` decodes only when the `ccsx_` prefix is present and `URL_SAFE_NO_PAD` decode gives valid UTF-8.
      Otherwise it passes the id through.
    - Apply `anthropic_safe_tool_id` to every emitted tool_use id: streaming normal start, streaming late start
      (replacing `tool_call_{idx}`), non-streaming `tool_calls`, and the legacy `function_call`.
    - Apply `upstream_tool_id` in `convert_message_to_openai` to `tool_use.id` and `tool_result.tool_use_id`.
    - `uuid` and `base64` are already dependencies.
  - (3) Change `ToolBlockState.anthropic_index` to `Option<u32>`. Assign it from `next_content_index` when the block
    actually starts (normal or late start). Order late starts by first-seen order.
- **Acceptance criteria**:
  - `stop` with tool_calls produces `tool_use` on both paths.
  - Every emitted tool_use id matches `^[a-zA-Z0-9_-]+$`, and ids synthesized for missing ids are unique across calls.
  - `openai_to_anthropic` followed by `anthropic_to_openai` restores the original upstream ids.
  - Valid ids such as `call_abc123` are byte-identical.
  - `content_block_start` indices are 0,1,2… in emission order.
- **Test plan**:
  - `streaming.rs`: `stop_finish_with_tool_calls_maps_to_tool_use`,
    `missing_tool_id_gets_unique_synthesized_id_across_streams`, `invalid_tool_id_is_encoded_in_stream`,
    `tool_start_index_order_is_monotonic_when_text_interleaves`.
  - `transform.rs`: `test_openai_to_anthropic_stop_with_tool_calls_is_tool_use`,
    `test_invalid_tool_call_id_round_trips_through_safe_encoding`, `test_missing_tool_call_id_is_synthesized`,
    `test_valid_tool_call_id_is_untouched`, `test_non_prefixed_id_is_not_decoded`.
  - Run `cargo test --lib -- proxy::providers::streaming:: proxy::providers::transform::`.
- **Risks / compat**:
  - `ccsx_` ids reach Responses and Gemini upstreams unchanged if a session later fails over to them. They are opaque
    ids, so this is fine; document it in a comment.
  - Histories that already contain `tool_call_0` duplicates are not repaired.
- **Depends on**: PROXYXFORM-02, PROXYXFORM-05
- **Review notes**: Skeptic 1 rated this partially confirmed. The code facts are true, but the impact was overstated:
  Claude Code itself runs tools from `tool_use` blocks, not from `stop_reason`, so the "will not run the tools" claim is
  withdrawn. The value lies in protocol consistency and in failover safety for ids.
  - **Scope narrowed**: the deterministic encoding fixes only the *charset* and *missing* ids. Upstream ids that repeat
    across turns stay duplicated. That is intentional: the mapping must be deterministic for reversibility and
    prompt-cache stability. Do not claim a global uniqueness fix.
  - Added a dependency on 05, because both edit the tool_use and tool_result branches of `convert_message_to_openai`.
  - Not split into three tickets: each part is small, and they share the same test scaffolding.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B22 `xform-chat-2` (wave 2)

<a id="proxyxform-09"></a>

### PROXYXFORM-09: Resolve the Codex upstream `base_url` with the active-provider TOML resolver instead of substring search
- **Type**: fix
- **Priority**: P1
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/codex.rs
- **Problem**: `CodexAdapter::extract_base_url` (`codex.rs:654-703`) produces the URL the forwarder actually sends
  Codex traffic and the API key to (`forwarder.rs:1126`). For a TOML `config` it falls back to a naive substring search:
  ```rust
  // codex.rs:688-693
  if let Some(start) = config_str.find("base_url = \"") {
      let rest = &config_str[start + 12..];
      if let Some(end) = rest.find('"') {
          return Ok(rest[..end].trim_end_matches('/').to_string());
  ```
  - The search matches commented-out lines (`# base_url = "https://old…"`), an inactive `[model_providers.X]` table
    listed first, and longer keys such as `chatgpt_base_url = "…"` or `openai_base_url = "…"`.
  - It misses `base_url="…"` written without spaces, which gives a `ConfigError`.
  - Meanwhile the routing decisions in the same file (chat vs responses at `codex.rs:67-73`, prompt-cache routing at
    `:103-115`) use the active-provider-aware `codex_config::extract_codex_base_url` (`codex_config.rs:342-359`). The
    proxy can therefore decide based on one URL and send traffic, with the user's key, to another host.
  - `grok_config::extract_base_url` returns `None` for Codex TOML, so it does not shield the bug.
- **Proposed solution**: keep the existing order up to and including the `grok_config` branch. Then:
  1. `extract_codex_base_url_from_toml(config_str)` returns the active `model_provider` table's `base_url`, else a
     top-level `base_url`.
  2. If the TOML **parses**, step 1 returned `None`, the `model_provider` key is **absent**, and exactly one
     `[model_providers.*]` table has a string `base_url`, use that URL.
  3. **Only if the TOML fails to parse**, use a line scanner. It skips lines whose first non-whitespace character is
     `#`, matches a key-anchored `^\s*base_url\s*=\s*(["'])(.*?)\1`, and takes the first match.
  4. Otherwise return the existing `ConfigError`.

  Document this precedence in a doc comment, and keep `trim_end_matches('/')`.
- **Acceptance criteria**:
  - Commented `base_url` lines are ignored.
  - With two providers, the one named by `model_provider` wins even when it is listed second.
  - `base_url="x"` works.
  - `chatgpt_base_url` / `openai_base_url` are never picked.
  - `model_provider = "openai"` next to an unrelated custom table gives `ConfigError`, not the unrelated URL.
  - A single provider without a `model_provider` key works.
  - Invalid TOML still resolves through the scanner.
  - Existing `codex.rs` tests stay green.
- **Test plan**: `codex.rs` tests: `extract_base_url_ignores_commented_line`, `extract_base_url_uses_active_model_provider`,
  `extract_base_url_accepts_no_space_assignment`, `extract_base_url_ignores_chatgpt_base_url_key`,
  `extract_base_url_single_provider_without_model_provider_key`,
  `extract_base_url_does_not_fall_back_when_model_provider_names_missing_table`,
  `extract_base_url_scans_lines_when_toml_is_invalid`. Run `cargo test --lib -- proxy::providers::codex::`.
- **Risks / compat**: A config that worked only by accident, because `model_provider` names a missing or built-in
  table, now fails with a clear `ConfigError` instead of silently sending the key to another host. That is intended.
  cc-switch's own templates generate single-provider configs with `model_provider` set, so they are unaffected.
- **Depends on**: none
- **Review notes**: Skeptic 1 confirmed the problem and tightened the fallback order. All three amendments are adopted:
  - Run the scanner only when the TOML does not parse. Otherwise it could still pick an inactive provider.
  - Use the single-provider fallback only when `model_provider` is absent.
  - Anchor the key so `chatgpt_base_url` does not match. The ticket also adds `chatgpt_base_url` as evidence.

  P1 is kept because of the wrong-host credential exposure, even though few users are affected.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B04 `xform-gemini-codex` (wave 1)

<a id="proxyxform-11"></a>

### PROXYXFORM-11: Send `max_completion_tokens` for GPT-5-family models on Chat Completions upstreams
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/transform.rs, src-tauri/src/proxy/providers/transform_codex_chat.rs
- **Problem**: OpenAI reasoning models reject `max_tokens` on Chat Completions ("use `max_completion_tokens`").
  `supports_reasoning_effort` (`transform.rs:62-68`) already treats `gpt-5*` as a reasoning model, but the token-limit
  mapping checks only the o-series:
  ```rust
  // transform.rs:174-181
  if let Some(v) = body.get("max_tokens") {
      if is_openai_o_series(model) {
          result["max_completion_tokens"] = v.clone();
      } else {
          result["max_tokens"] = v.clone();
  ```
  The same check exists for `max_output_tokens` in `transform_codex_chat.rs:288-301`. Model mapping runs before the
  transform (`forwarder.rs:1158-1165`, then `:1515`), so the checked name is the real upstream model. As a result, every
  Claude Code request routed to an official `gpt-5*` model via `openai_chat` fails with HTTP 400. Copilot routes
  OpenAI-vendor models to `openai_responses` (`forwarder.rs:2432-2453`), except when the vendor lookup fails (see Risks).
- **Proposed solution**: add `pub fn uses_max_completion_tokens(model: &str) -> bool { supports_reasoning_effort(model) }`
  with a doc comment, and use it in both places. Leave the Codex path's precedence for explicit client-supplied
  `max_tokens` / `max_completion_tokens` (`:297-302`) unchanged.
- **Acceptance criteria**: `gpt-5`, `GPT-5`, `gpt-5.1`, `gpt-5.4`, `gpt-5-codex`, `gpt-5-chat-latest` and `o3` get
  only `max_completion_tokens`. `gpt-4o`, `gpt-4.1`, `deepseek-chat`, `kimi-k2` and `openai/gpt-5` (OpenRouter-prefixed)
  get only `max_tokens`.
- **Test plan**: extend `test_anthropic_to_openai_o_series_max_completion_tokens` with the gpt-5 variants. Add
  `test_anthropic_to_openai_prefixed_gpt5_keeps_max_tokens`. In `transform_codex_chat.rs`, **update**
  `responses_request_to_chat_maps_messages_tools_and_limits` (`:2001`; it uses `gpt-5.4`, and its assertion at `:2053`
  must now expect `max_completion_tokens == 100` and no `max_tokens`). Add `responses_to_chat_gpt4o_keeps_max_tokens`.
  Run `cargo test --lib -- proxy::providers::transform proxy::providers::transform_codex_chat`.
- **Risks / compat**:
  - Third-party relays exposing bare `gpt-5*` names on old compat servers might ignore `max_completion_tokens`. The
    result is no cap and longer outputs, not failures.
  - When the Copilot vendor lookup fails, the request falls back to `openai_chat` (`forwarder.rs:2520-2527`), and
    `gpt-5*` on Copilot will now receive `max_completion_tokens`. That is an untested third-party assumption; note it
    in a code comment.
  - Codex CLI rarely sends `max_output_tokens`, so the Claude half of the change matters most.
  - Out of scope: GPT-5 also rejects non-default `temperature` on Chat Completions.
- **Depends on**: none
- **Review notes**: Skeptic 2 confirmed the problem. The existing Codex test that will break is now listed. Added
  `GPT-5` (case) and `gpt-5-chat-latest` to the table. The Copilot fallback caveat is documented.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B22 `xform-chat-2` (wave 2)

<a id="proxyxform-13"></a>

### PROXYXFORM-13: Add an Anthropic SSE protocol-contract checker to the Anthropic-output converter tests
- **Type**: test
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/anthropic_sse_contract.rs (new, test-only), src-tauri/src/proxy/providers/mod.rs,
  src-tauri/src/proxy/providers/streaming.rs, src-tauri/src/proxy/providers/streaming_responses.rs,
  src-tauri/src/proxy/providers/streaming_gemini.rs
- **Problem**:
  - The three converters that emit Anthropic SSE have 47 in-module tests: streaming.rs 12, streaming_responses.rs 21,
    streaming_gemini.rs 14.
  - Each test checks a few events ad hoc, for example `streaming.rs:725-745 collect_anthropic_events` followed by
    `any(...)`.
  - No test verifies the global contract that Anthropic SDKs rely on:
    - a single `message_start` first;
    - block indices 0..n in push order;
    - delta type matching block type;
    - every block stopped before `message_delta`;
    - `message_stop` last;
    - valid tool JSON.
  - Real violations exist:
    - `"response.created"` always emits another `message_start` without checking `has_sent_message_start`
      (`streaming_responses.rs:453-488`). This is reachable with gateways that send a delta first or send
      `response.created` twice.
    - The out-of-order late tool start in PROXYXFORM-08.
- **Proposed solution**:
  - Add `#[cfg(test)] mod anthropic_sse_contract;` in mod.rs, with:
    - `parse_anthropic_sse(raw: &str) -> Vec<(Option<String>, Value)>`;
    - `assert_anthropic_sse_contract(raw: &str)`.
  - The mode is **inferred**: if any `error` event is present, apply the Errored rules, otherwise the Complete rules.
  - **Complete rules**:
    1. Exactly one `message_start`, as the first non-`ping` event.
    2. `content_block_start.index` is 0,1,2… in emission order.
    3. Deltas and stops reference a currently open block, and the delta type matches the block:
       - `text_delta` / `citations_delta` ↔ text;
       - `thinking_delta` / `signature_delta` ↔ thinking;
       - `input_json_delta` ↔ tool_use;
       - no deltas for `redacted_thinking`;
       - no double start or stop.
    4. All blocks are closed before `message_delta`.
    5. Exactly one `message_delta`, then `message_stop` as the last event.
    6. The concatenated `input_json_delta` of each tool_use block is empty or parses to a JSON object.
    7. The `event:` name equals `data.type` when both are present.
  - **Errored rules**:
    - Exactly one `error` event, and it is last.
    - Zero or one `message_start`; if present, it is first.
    - No `message_stop`.
    - Rules 2, 3, 6 (closed blocks only) and 7 hold for the events before the error.
    - Unclosed blocks are allowed.
  - Panic messages name the rule and the event index.
  - Wire the checker into the **existing shared helpers only**: `streaming.rs::collect_anthropic_events`,
    `streaming_responses.rs::convert_stream_text`, `streaming_gemini.rs::collect_stream_output`. Converting inline-collecting
    tests is optional, and only where it is trivial.
  - **Escape hatch**: add an `*_unchecked` variant of each helper. Use it only for tests that currently exercise a
    known violation, and mark each one with a `// KNOWN VIOLATION: fixed by PROXYXFORM-NN` comment. Example:
    `test_stream_end_without_finish_reason_does_not_emit_success_terminal_events` until 01 lands. Converter behaviour
    must not change in this ticket, except for the fix below.
  - Fix the `response.created` arm. When `has_sent_message_start` is already true, update `message_id`/`current_model`
    but do not emit a second `message_start`.
  - Add one contract-only scenario test per realistic transcript, with no exact-sequence goldens:
    - OpenAI parallel tool calls with interleaved args;
    - DeepSeek reasoning, then text, then a tool;
    - Responses reasoning plus function_call;
    - Gemini parallel calls without ids;
    - a Gemini prompt block.
- **Acceptance criteria**:
  - All three shared helpers assert the contract.
  - Every unchecked use carries a KNOWN VIOLATION comment naming a ticket.
  - A delta before `response.created` and a duplicate `response.created` each produce exactly one `message_start`.
  - Checker violations name the rule and the event index.
- **Test plan**:
  - Checker unit tests: `contract_rejects_duplicate_message_start`, `contract_rejects_out_of_order_index`,
    `contract_rejects_unclosed_block_before_message_delta`, `contract_rejects_delta_type_mismatch`,
    `contract_rejects_invalid_tool_json`, `contract_rejects_event_after_message_stop`,
    `contract_accepts_error_terminal_without_message_start`, `contract_accepts_minimal_complete_stream`.
  - `streaming_responses.rs`: `duplicate_response_created_emits_single_message_start`,
    `delta_before_response_created_emits_single_message_start`.
  - Scenario tests: `scenario_*`, one per transcript.
  - Run `cargo test --lib -- proxy::providers::`.
- **Risks / compat**: Test-only, apart from the one guard. If PROXYXFORM-01 or -03 land first, their new tests should
  move onto the checked helpers. If this ticket lands first, those tickets remove the matching escape hatches.
- **Depends on**: none
- **Review notes**: Skeptic 2 rated this partially confirmed.
  - Corrections:
    - The test count is 47, not ~70.
    - Many tests collect inline, so wiring is limited to the shared helpers.
  - Adopted amendments:
    - Errored mode allows zero `message_start` and unclosed blocks, matching the existing error paths.
    - An explicit known-violation escape hatch, so the implementer does not "fix" converter behaviour in a test ticket.
  - **Dropped**: exact-sequence golden files and the `testdata/` directory. They would be churned by 01/03/08/12 and
    need uuid normalization. The byte- and sequence-level guard for the PROXYXFORM-14 refactor now lives in 14 itself.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B03 `xform-chat` (wave 1)

<a id="proxyxform-15"></a>

### PROXYXFORM-15: Stream inline `<think>…</think>` content as thinking blocks on the Claude Chat path
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/codex_chat_common.rs, src-tauri/src/proxy/providers/streaming.rs,
  src-tauri/src/proxy/providers/transform.rs
- **Problem**:
  - Some OpenAI-compatible reasoning deployments emit thinking inline as `<think>…</think>` in `content`. Examples are
    R1-style models on NVIDIA NIM `openai_chat` presets and self-hosted vLLM without a reasoning parser.
  - The Codex path handles this: `streaming_codex_chat.rs:41-53, 175-265 InlineThinkState`,
    `codex_chat_common.rs:211-227 split_leading_think_block`, and the test
    `converts_inline_think_chat_sse_to_reasoning_without_leaking_tags` at `streaming_codex_chat.rs:916`.
  - The Claude path has no `<think>` handling; there are zero matches in streaming.rs and transform.rs. Claude Code
    users therefore see raw tags and the reasoning as answer text.
  - That text is then sent back to the model as visible assistant content on the next turn.
  - streaming.rs already emits thinking blocks for `reasoning`/`reasoning_content` deltas (`streaming.rs:268-308`), so
    the block machinery exists.
- **Proposed solution**:
  - Add a protocol-agnostic `InlineThinkSplitter` in codex_chat_common.rs with `push(&str) -> Vec<ThinkSegment>`,
    `finish() -> Vec<ThinkSegment>`, and `ThinkSegment::{Reasoning(String), Text(String)}`. Its semantics must match
    `split_leading_think_block` / `strip_think_answer_separator` exactly:
    - It activates only if the first non-whitespace content starts with `<think>`. While undecided, it buffers
      whitespace and any partial `<think>` prefix.
    - Content that does not start with `<think>` passes through untouched, including its leading whitespace.
    - It drops whitespace right after `<think>`, and **holds back** trailing whitespace together with any suffix that
      could start `</think>`. That way reasoning is trimmed exactly as `.trim()` would trim it, while still streaming
      incrementally.
    - It strips `\r\n\t ` after `</think>`.
    - `finish()` flushes an unterminated think as Reasoning (end-trimmed). An undecided buffer is flushed as Text.
  - In streaming.rs, feed `delta.content` through the splitter. Reasoning segments go to the existing thinking-block
    path, and Text segments go to the text path. Call `finish()` before finalize at finish_reason, `[DONE]` or EOF.
  - In `openai_to_anthropic`, only when no reasoning field was extracted (PROXYXFORM-02): if
    `split_leading_think_block` succeeds, emit a thinking block and then a text block. For an unterminated think
    (`strip_leading_think_open_tag`), emit a thinking block only.
  - **The Codex path is not migrated in this ticket** (deferred; see Review notes).
- **Acceptance criteria**:
  - `<think>a</think>b`, split at *every* byte position, yields thinking "a" and text "b" with no tag leakage.
  - For a table of inputs, the splitter's concatenated output equals `split_leading_think_block`.
  - Content that does not start with `<think>` is byte-identical.
  - An unterminated `<think>` at EOF is flushed as thinking.
  - Reasoning streams before `</think>` arrives.
  - The next-turn request (`anthropic_to_openai`) does not resend the think text as visible assistant content.
  - Codex streaming tests are untouched.
- **Test plan**:
  - `codex_chat_common.rs`: `splitter_handles_tag_split_across_chunks`,
    `splitter_passthrough_without_leading_tag`, `splitter_streams_reasoning_incrementally`,
    `splitter_matches_split_leading_think_block_table`, `splitter_holds_back_trailing_whitespace_before_close`,
    `splitter_flushes_unterminated_think`.
  - `streaming.rs`: `inline_think_becomes_thinking_block`, `inline_think_split_across_chunks_has_no_tag_leakage`.
  - `transform.rs`: `test_openai_to_anthropic_splits_leading_think_block`,
    `test_openai_to_anthropic_prefers_reasoning_field_over_inline_think`,
    `inline_think_is_not_resent_as_visible_assistant_text`.
  - Run `cargo test --lib -- proxy::providers::`.
- **Risks / compat**:
  - A model that answers with a literal `<think>` at the very start is reinterpreted. The Codex path already accepts
    this trade-off.
  - Models whose template injects the opening tag (output starts mid-reasoning and contains only `</think>`) are not
    handled. That is out of scope.
- **Depends on**: PROXYXFORM-02, PROXYXFORM-08
- **Review notes**: Both skeptics confirmed the problem.
  - Corrections:
    - Real exposure is NIM and self-hosted vLLM `openai_chat` providers. The Claude MiniMax preset uses the
      Anthropic-native endpoint, so it is not affected.
    - Line refs fixed.
  - **Scope narrowed**: migrating the Codex converter to the new splitter is deferred to a follow-up. It changes
    reasoning bytes unless the trimming is reproduced exactly, and it would push this ticket past M.
  - The exact-trim and hold-back semantics are spelled out so the follow-up can be a drop-in.
  - Added the dependency on 08 because both edit the same function, and added the next-turn replay test.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Batch**: B22 `xform-chat-2` (wave 2)

