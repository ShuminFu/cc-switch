# PROXYXFORM — Protocol translation and provider adapters

Reviewed tickets selected for the v3.19 development phase. Each ticket was drafted by an area auditor (carried backlog items were re-validated against the code at commit `8e8ebd9`), checked by two independent adversarial skeptics, then ruled on and amended by a design reviewer. The **Review notes** of a ticket override its proposal where they differ. Line numbers refer to `8e8ebd9`.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [PROXYXFORM-12](#proxyxform-12) | C09 (wave 1) | fix | P2 | S | Unify Gemini finish-reason mapping and surface tool-call failure reasons (MALFORMED_FUNCTION_CALL) |
| [PROXYXFORM-21](#proxyxform-21) | C09 (wave 1) | fix | P1 | M | Validate Gemini shadow-turn matches before replacing assistant history, and stop recording shadow turns for generated session ids |
| [PROXYXFORM-23](#proxyxform-23) | C09 (wave 1) | fix | P2 | S | Route Gemini tool schemas with non-string enums, uncommon formats or boolean subschemas to parametersJsonSchema |
| [PROXYXFORM-26](#proxyxform-26) | C09 (wave 1) | feature | P2 | M | Map Anthropic thinking / effort to Gemini thinkingConfig |
| [FU-06](#fu-06) | C10 (wave 1) | fix | P2 | M | Convert a 200 JSON body returned for a streaming Claude request into Anthropic SSE (Chat and Gemini converters) |
| [FU-07](#fu-07) | C10 (wave 1) | fix | P2 | S | Codex Chat→Responses stream: ignore placeholder error fields, fail on finish_reason "error", parse a final unterminated event (same placeholder rule for Gemini) |
| [PROXYXFORM-22](#proxyxform-22) | C10 (wave 1) | fix | P2 | S | Stop later no-id Gemini function calls from overwriting earlier ones in the stream merger |
| [PROXYXFORM-29](#proxyxform-29) | C10 (wave 1) | feature | P2 | S | Request reasoning summaries on Codex OAuth so Claude Code shows thinking |

---

<a id="proxyxform-12"></a>

### PROXYXFORM-12: Unify Gemini finish-reason mapping and surface tool-call failure reasons (MALFORMED_FUNCTION_CALL)
- **Origin**: backlog PROXYXFORM-12
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/transform_gemini.rs, src-tauri/src/proxy/providers/streaming_gemini.rs
- **Problem**:
  - Two mappers diverge. Non-streaming `transform_gemini.rs:1333-1357` maps unknown reasons to `end_turn` **even when
    tools were called** (`Some(other) => { log::warn!(…); Some("end_turn") }`) and maps `None` to
    `end_turn`/`tool_use`. Streaming `streaming_gemini.rs:18-41` maps unknown + tool calls to `tool_use`, has a
    `blocked` flag, and maps `None` (EOF without finishReason) to `max_tokens` (the PROXYXFORM-03 truncation rule).
    `OTHER` plus a tool call is therefore `tool_use` when streaming and `end_turn` otherwise.
  - `MALFORMED_FUNCTION_CALL` / `UNEXPECTED_TOOL_CALL` / `TOO_MANY_TOOL_CALLS` (and Gemini 3's
    `MISSING_THOUGHT_SIGNATURE`) usually arrive with no parts. Both paths then produce an **empty** `end_turn`
    message. In the stream, `latest_finish_reason` is `Some`, so the empty-stream `stream_truncated` guard at
    `streaming_gemini.rs:537-549` does not fire. Claude Code silently stops mid-task.
  - `IMAGE_SAFETY` / `IMAGE_PROHIBITED_CONTENT` / `IMAGE_RECITATION` map to `end_turn` instead of `refusal`.
- **Proposed solution**:
  - Add `pub(crate) fn map_gemini_finish_reason(reason: Option<&str>, has_tool_use: bool, blocked: bool) -> &'static str`
    in transform_gemini.rs and use it on both paths: `blocked` → `refusal`; `MAX_TOKENS` → `max_tokens`;
    `SAFETY|RECITATION|SPII|BLOCKLIST|PROHIBITED_CONTENT|IMAGE_SAFETY|IMAGE_PROHIBITED_CONTENT|IMAGE_RECITATION` →
    `refusal`; everything else (including `STOP`, `FINISH_REASON_UNSPECIFIED`, `MALFORMED_FUNCTION_CALL`, `OTHER`,
    unknown values and non-stream `None`) → `tool_use` if `has_tool_use`, else `end_turn`. Log unknown values with
    `log::warn!`.
  - Keep the streaming-only EOF rule outside the shared function: the streaming caller maps `None` without tool calls
    to `max_tokens` before delegating.
  - Add `pub(crate) fn gemini_finish_notice(reason: Option<&str>, finish_message: Option<&str>) -> Option<String>`.
    It returns `"[Gemini stopped: <REASON>]"`, plus `" <finishMessage>"` when present, for `MALFORMED_FUNCTION_CALL`,
    `UNEXPECTED_TOOL_CALL`, `TOO_MANY_TOOL_CALLS` and `MISSING_THOUGHT_SIGNATURE`. `finishMessage` is optional.
  - When the response has no other visible content (no text, no tool calls, no blocked text):
    - Streaming: keep a **separate** `notice_text: Option<String>`. Emit it through the same text-block code that
      emits `blocked_text` (`streaming_gemini.rs:564-594`). The shadow text falls back to `notice_text` after
      `blocked_text` (`:613-617`). `blocked` passed to the mapper stays `blocked_text.is_some()`.
    - Non-streaming: push a `{"type":"text","text":notice}` block. For the shadow record, if `candidate.content` is
      missing (common for MALFORMED candidates), synthesize `{"role":"model","parts":[{"text":notice}]}` so the turn
      is still recorded (`transform_gemini.rs:258-275` currently needs `candidate.get("content")`).
  - Usage is unchanged.
- **Acceptance criteria**:
  - Both paths map every row of a shared reason table identically (including unknown + tool calls); streaming still
    maps EOF-without-reason text to `max_tokens`.
  - A malformed-call response with no parts contains exactly one visible text block on both paths, with
    `stop_reason: end_turn` (never `refusal`).
  - Image-safety reasons map to `refusal`; a notice turn is recorded in the shadow store with the notice text on both
    paths.
- **Test plan**: `transform_gemini.rs`: `finish_reason_table_matches_between_paths` (table through both public
  conversion paths), `malformed_function_call_is_surfaced_as_text`, `malformed_without_content_records_notice_shadow`,
  `notice_without_finish_message`, `unknown_reason_with_tool_call_is_tool_use`, `image_safety_maps_to_refusal`.
  `streaming_gemini.rs`: `streaming_malformed_function_call_emits_text_block_with_end_turn`,
  `streaming_missing_thought_signature_emits_notice`; existing
  `text_stream_without_finish_reason_ends_as_max_tokens` (`:1415`) stays green. Run
  `cargo test --lib -- proxy::providers::transform_gemini proxy::providers::streaming_gemini`.
- **Risks / compat**: More reasons map to `refusal`, consistent with `SAFETY` today. The notice text is replayed to
  Gemini as the model's previous output on the next turn, which is what the client shows anyway.
- **Depends on**: none (PROXYXFORM-03 landed)
- **Prior review notes**: Usage changes were removed (`total - prompt` is deliberate; `usage/parser.rs` documents it).
  Unknown reasons with tool calls unify on `tool_use`. Notice turns must keep shadow alignment. The streaming
  `None → max_tokens` rule from PROXYXFORM-03 must be preserved.
- **Review notes**: Both skeptics confirmed it (0.8). Fixed a pitfall in the original text: "reuse the `blocked_text`
  path" would make the stream's `map_finish_reason(…, blocked_text.is_some())` (`streaming_gemini.rs:693-697`) report
  `refusal` for MALFORMED, contradicting the table. A separate `notice_text` is now required. Added
  `MISSING_THOUGHT_SIGNATURE` to the notice reasons (directly relevant to shadow replay), made `finishMessage`
  optional, and required a synthesized shadow `content` for non-stream candidates that have none. Implementer: keep
  the stream's `stream_truncated` guard (`:537-549`) unchanged. It only fires when `latest_finish_reason` is `None`.
  Land before PROXYXFORM-21, whose text validation must see the notice text recorded in the shadow.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-21"></a>

### PROXYXFORM-21: Validate Gemini shadow-turn matches before replacing assistant history, and stop recording shadow turns for generated session ids
- **Origin**: new (plus the shadow-eviction finding of both skeptic reviews)
- **Type**: fix
- **Priority**: P1
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/transform_gemini.rs, src-tauri/src/proxy/handlers.rs
- **Problem**:
  - `convert_messages_to_contents` (`transform_gemini.rs:383-480`) aligns the **last** K shadow turns with the K
    assistant messages of the request (`:393-397`,
    `effective_shadow_turns = &shadow_turns[shadow_turns.len() - total_assistant_messages..]`; `shadow_start_index`
    `:431`). For any assistant message without a tool-id match it takes the positional turn (`:446-452`,
    `tool_use_match_index.or(positional_shadow_index)`), and the chosen turn **replaces** the client's message content
    (`:458-461`, `if let Some(parts) = shadow_parts(&shadow_turn.assistant_content) { ConvertedParts::parts_only(parts) }`).
  - Nothing checks that the shadow turn is the same message. The shadow session is keyed only by
    `(provider_id, session_id)` (`handlers.rs:446`, `:609`), and every Gemini response is recorded
    (`transform_gemini.rs:258-275`, `streaming_gemini.rs:607-628`). That includes side requests issued in the same
    Claude Code session (compaction summaries, subagents, title requests; that they share the session id is likely
    but not verifiable here) and turns the user later rewinds. Example: shadow `[S1 "A", S2 "B", S3 "C"]`, the user
    rewinds to after turn 1, so the request has one assistant message "A". Tail alignment maps it to `S3`, and Gemini
    receives "C" as its previous answer. If a text-only message is replaced by a turn that carries a `functionCall`,
    Gemini gets a call without a matching `functionResponse` and rejects the request with 400.
  - `find_matching_shadow_turn_for_assistant_message` (`:529-570`) falls back to **name** matching even when the
    message carries tool ids that matched nothing (`if !tool_use_ids.is_empty() { … }` followed by an unconditional
    name search), so a turn with the same tool name but another call can be substituted.
  - Related bug in the same lane: the request side reads the shadow only for client-provided sessions
    (`forwarder.rs:1446-1447`, `self.session_client_provided.then_some(...)`), but the response side always records
    under `ctx.session_id` (`handlers.rs:446` stream, `:609` non-stream), which is a fresh UUID when the client sent no
    session (`session.rs`, `client_provided: false`). Every such request creates a write-only shadow session. The
    store is an LRU with 200 sessions (`gemini_shadow.rs:119`), so after 200 such requests real Claude Code sessions
    are evicted and lose thought-signature replay (Gemini 3 rejects current-turn function calls without signatures).
- **Proposed solution**:
  - **A. Validated matching** (transform_gemini.rs):
    - `fn shadow_turn_tool_ids(turn) -> HashSet<&str>`: ids from `turn.tool_calls[].id` **and** from
      `turn.assistant_content.parts[].functionCall.id`.
    - `fn shadow_turn_visible_text(turn) -> String`: the concatenated `text` of parts that are not `thought:true` and
      carry no `functionCall`. `fn message_visible_text(content) -> String`: a string `content`, or the concatenated
      `text` blocks (thinking, redacted_thinking and tool_use blocks ignored).
    - `fn shadow_turn_matches_message(turn, content) -> bool`:
      - message has tool_use ids → every id is in `shadow_turn_tool_ids(turn)` (text is **not** compared);
      - message has tool_use blocks without ids → a tool name matches (as today) **and** the trimmed visible texts
        are equal;
      - text-only message → the turn has no tool calls and the trimmed visible texts are equal and non-empty;
      - a message with neither text nor tool_use (thinking-only) never matches.
    - Per assistant message, in order: (1) id search over **all** `shadow_turns` (unused only); (2) the positional
      candidate from the tail window, accepted only if `shadow_turn_matches_message`; (3) a search over **all**
      `shadow_turns`, newest first, unused only, for a turn that passes `shadow_turn_matches_message`; (4) otherwise
      convert the client content (`convert_message_content_to_parts`), exactly as today for a missing shadow.
    - `used_shadow_indices` indexes the full `shadow_turns` slice (not the tail window).
    - In `find_matching_shadow_turn_for_assistant_message`, use name matching only when the message has **no** ids.
    - `log::debug!` when a positional candidate is rejected.
  - **B. Record only client-provided sessions** (handlers.rs): add
    `fn gemini_shadow_session(session_id: &str, client_provided: bool) -> Option<&str>` and pass its result
    instead of `Some(ctx.session_id…)` at `:446` and `:609` (`ctx.session_client_provided` exists,
    `handler_context.rs:66`). Both converters already skip recording when the session is `None`.
- **Acceptance criteria**:
  - Rewind case: the request carries "A" and replays S1's parts (S1's `thoughtSignature` present); "C" never
    appears.
  - Interleaved side-request turn: shadow `[S1 "A", Sx "summary", S2 "B"]`, request with "A","B" → A replays S1, B
    replays S2, and "summary" never appears.
  - A message with ids `[call_9]` and a shadow turn with the same tool name but id `call_1` → not substituted.
  - A text-only message whose positional shadow turn is a tool-call turn → client content is used and no
    `functionCall` part appears for it.
  - `shadow_replay_aligns_to_latest_turns_after_client_truncation` (`:2136`, updated as below),
    `…matches_tool_use_turn_by_id_when_position_drifts` (`:2203`),
    `…prefers_exact_id_match_over_normalized_name_collision` (`:2275`) and `…falls_back_to_name_when_ids_absent`
    (`:2380`) pass.
  - A non-client-provided session records no shadow turn; a client-provided one still does.
- **Test plan**: transform_gemini.rs tests `shadow_replay_ignores_rewound_tail_turns`,
  `shadow_replay_skips_interleaved_side_request_turn`, `shadow_replay_rejects_name_match_when_ids_differ`,
  `shadow_replay_text_mismatch_uses_client_content`, `shadow_replay_text_only_message_never_takes_tool_turn`,
  `shadow_replay_matches_after_trailing_whitespace_difference`, `shadow_ids_read_from_function_call_parts`. Update
  `shadow_replay_aligns_to_latest_turns_after_client_truncation` so the recorded parts carry a `thoughtSignature` and
  the test asserts it is replayed (today it only asserts names, which the client-content fallback also produces).
  handlers.rs: `gemini_shadow_session_only_for_client_provided_ids`. Run
  `cargo test --lib -- proxy::providers::transform_gemini proxy::handlers`.
- **Risks / compat**: A client that edits assistant text loses replay for that text-only turn and falls back to its
  own content, the same as a turn without a shadow. Tool turns are matched by ids alone, and thought signatures
  for tool calls still attach through `thought_signature_by_id`, which is built from all turns (`:401`). Clients
  without a session id no longer get shadow recording; they never read it anyway.
- **Depends on**: none (land after PROXYXFORM-12 so notice turns are recorded with the text the client sees)
- **Review notes**: Both skeptics confirmed it (0.8). Changes: (1) the original "search the unused **effective**
  turns" made the interleaved acceptance criterion unreachable (S1 lies outside the tail window), so the id search and
  the validated search now cover **all** shadow turns; (2) an id match alone is sufficient, and text is compared only
  for text-only and name-only candidates; (3) ids are also read from `functionCall` parts, because existing tests
  (and possibly older records) store `vec![]` tool-call meta; (4) the shadow-eviction bug both reviews found was
  folded in as part B. It is a two-line change on the same data structure, and it is cheaper to review together.
  Implementer: the visible-text comparison must exclude `thought:true` parts on the shadow side and thinking blocks on
  the message side (PROXYXFORM-27 will add thinking blocks). Do not change `build_thought_signature_map_from_shadow_turns`
  or the client-content conversion. handlers.rs is also edited by PROXYCORE-21/26/29; the change here is two call
  arguments plus a helper.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-23"></a>

### PROXYXFORM-23: Route Gemini tool schemas with non-string enums, uncommon formats or boolean subschemas to parametersJsonSchema
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/gemini_schema.rs
- **Problem**:
  - `object_requires_parameters_json_schema` (`gemini_schema.rs:103-165`) treats `format` and `enum` as always
    supported (`:111-113`), and `to_gemini_schema` (`:167-215`) copies them into the restricted `parameters` Schema.
    Gemini's `Schema.enum` is a repeated **string** field, so `{"type":"integer","enum":[1,2,3]}` (pydantic
    `Literal[1,2,3]`) or an enum containing `null` (`Optional[Literal[…]]`) fails request parsing with 400. FastMCP /
    pydantic schemas carry no `additionalProperties`, so they really take the `parameters` channel. zod-based servers
    and Claude Code built-ins usually emit `additionalProperties:false` and already route to `parametersJsonSchema`
    (`:139`).
  - The `format` whitelist (STRING: `enum`/`date-time`; INTEGER: `int32`/`int64`; NUMBER: `float`/`double`) was
    enforced by older Gemini/Vertex versions; current Gemini API docs accept any value. Routing uncommon formats
    (`uri`, `email`, `uuid`) to `parametersJsonSchema` is therefore a conservative choice, not a proven 400 fix.
  - Boolean subschemas in `properties` values (`"properties": {"x": true}`) and `anyOf` entries (`[true]`) fall
    through `requires_parameters_json_schema` (`:95-101`, `_ => false`) and are emitted raw into `parameters`.
    (`"items": false` is already routed by the `!value.is_object()` check at `:121-124`.)
- **Proposed solution**: in `object_requires_parameters_json_schema`:
  - `"enum"`: return `true` when the value is not an array, when any element is not a string (numbers, booleans,
    `null`), or when the node has a `type` other than `"string"`;
  - `"format"`: return `true` unless (`type == "string"` and format ∈ {`enum`, `date-time`}) or
    (`type == "integer"` and format ∈ {`int32`, `int64`}) or (`type == "number"` and format ∈ {`float`, `double`});
  - `"properties"`: return `true` when any property value is not an object (in addition to today's recursion);
  - `"anyOf"`: return `true` when any entry is not an object.
  No change to the content of `parametersJsonSchema` (it accepts full JSON Schema).
- **Acceptance criteria**: integer enum → `parametersJsonSchema`; enum containing `null` → `parametersJsonSchema`;
  string enum on `type:"string"` stays on `parameters`; `format: "uri"` on a string → `parametersJsonSchema`;
  `format: "date-time"` stays on `parameters`; `properties: {"x": true}` and `anyOf: [true, {…}]` →
  `parametersJsonSchema`; the existing gemini_schema tests (`:242-337`) pass unchanged.
- **Test plan**: gemini_schema.rs tests `integer_enum_uses_parameters_json_schema`,
  `nullable_enum_with_null_uses_parameters_json_schema`, `string_enum_stays_on_parameters`,
  `unsupported_string_format_uses_parameters_json_schema`, `date_time_format_stays_on_parameters`,
  `boolean_property_schema_uses_parameters_json_schema`, `boolean_any_of_entry_uses_parameters_json_schema`;
  transform_gemini.rs `mcp_tool_with_integer_enum_builds_json_schema_declaration`. Run
  `cargo test --lib -- proxy::providers::gemini_schema proxy::providers::transform_gemini`.
- **Risks / compat**: More tools use `parametersJsonSchema`, which the module already prefers for anything uncertain
  ("Be conservative for unknown keywords"). Gemini-compatible relays that accept only `parameters` would reject these
  declarations, but they already reject every Claude Code tool that carries `additionalProperties`, so the population
  is negligible.
- **Depends on**: none
- **Review notes**: Skeptic 1 confirmed it (0.75); skeptic 2 rated it PARTIALLY_CONFIRMED (0.65). Corrections applied:
  `items: false` is already handled, so the boolean gap is in `properties` values and `anyOf` entries (tests
  retargeted); `null` enum values and an `enum` on a non-string `type` are added; the format rule is presented as
  conservative routing, because current docs accept any format; the impact statement is narrowed to
  pydantic/FastMCP-style schemas. Implementer: the non-string enum case is the real 400. Do not touch `to_gemini_schema`
  beyond what the routing needs.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-26"></a>

### PROXYXFORM-26: Map Anthropic thinking / effort to Gemini thinkingConfig
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/transform_gemini.rs, src-tauri/src/proxy/providers/claude.rs
- **Problem**:
  - `build_generation_config` (`transform_gemini.rs:359-381`) maps only `max_tokens`, `temperature`, `top_p` and
    `stop_sequences`; there is no `thinkingConfig` anywhere in the proxy. Claude Code's `thinking`
    (`{type:"enabled", budget_tokens}` / `adaptive` / `disabled`) and `output_config.effort` are silently ignored on
    `gemini_native` providers, while the Chat/Responses paths map them to `reasoning_effort`
    (`transform.rs:175-206 resolve_reasoning_effort`, used at `:289-294` and `transform_responses.rs:233-239`). Users
    who pick low effort or a small budget get Gemini's default dynamic thinking either way (cost and latency cannot be
    controlled), and Gemini 3's `thinkingLevel` is unreachable.
  - Model mapping happens before the transform (`forwarder.rs:1440-1450` passes the mapped body), so `body["model"]`
    is the upstream Gemini model.
- **Proposed solution**:
  - Add `fn gemini_thinking_config(body: &Value) -> Option<Value>` and insert its result as
    `generationConfig.thinkingConfig` (create `generationConfig` if needed).
  - Model family from `gemini_url::normalize_gemini_model_id(body["model"]).to_lowercase()`, checked in this order:
    1. contains `-image`, `-tts`, `-live`, `native-audio` or `embedding` → `None` (non-thinking variants);
    2. starts with `gemini-3` → level family;
    3. starts with `gemini-2.5-flash-lite` → budget range 512..=24576, can disable;
    4. starts with `gemini-2.5-flash` → budget range 1..=24576, can disable;
    5. starts with `gemini-2.5-pro` → budget range 128..=32768, cannot disable;
    6. anything else (gemini-2.0, gemma, `*-latest` aliases, unknown) → `None`.
  - Input precedence:
    1. `thinking.type == "disabled"` → 2.5 Flash/Flash-Lite `thinkingBudget: 0`; 2.5 Pro and Gemini 3 → `None`.
    2. `output_config.effort` present → 2.5: `low` 2048, `medium` 8192, `high` 24576, `max` = the range maximum
       (each clamped to the range); Gemini 3: `low` → `thinkingLevel:"low"`, `medium`/`high`/`max` → `"high"`.
       Unknown effort values are ignored (fall through to step 3).
    3. `thinking.type == "enabled"`: 2.5 → budget ≥ 24576, or a missing budget → `-1` (dynamic, today's default);
       otherwise clamp to the range. Gemini 3 → `"low"` when `budget_tokens < 4000`, else `None` (Gemini 3 defaults to
       high).
    4. `thinking.type == "adaptive"` → 2.5 `-1`; Gemini 3 `None`.
    5. no thinking and no effort → `None` (generationConfig unchanged).
  - Never emit both `thinkingBudget` and `thinkingLevel`. Do not set `includeThoughts` here (PROXYXFORM-27).
  - Provider overrides: `localProxyRequestOverrides.body` is deep-merged after the transform
    (`forwarder.rs:1464-1474`, `merge_json_override_inner` `:3213-3233`). If the provider's override body contains
    `generationConfig.thinkingConfig`, the merge could produce an object with both `thinkingBudget` and
    `thinkingLevel` (400). In `claude.rs` (`transform_claude_request_for_api_format`, `gemini_native` arm,
    `:432-437`), remove the converter's `generationConfig.thinkingConfig` (and an emptied `generationConfig`) when
    `provider.meta.local_proxy_request_overrides.body` has `/generationConfig/thinkingConfig`, so the user's override
    wins as a whole.
- **Acceptance criteria**: `gemini-2.5-flash` + `budget_tokens: 4096` → `thinkingBudget: 4096`; `gemini-2.5-pro` +
  `budget_tokens: 64` → `128`; `gemini-2.5-flash` + `budget_tokens: 31999` → `-1`; `gemini-2.5-flash` + `disabled` →
  `0`; `gemini-2.5-pro` + `disabled` → no thinkingConfig; `gemini-2.5-flash-lite` + `effort: low` → `2048`;
  `gemini-2.5-flash-image` + thinking → no thinkingConfig; `gemini-3-pro-preview` + `effort: low` →
  `thinkingLevel: "low"` and no `thinkingBudget`; `effort` wins over `budget_tokens`; `gemini-2.0-flash` + thinking →
  no thinkingConfig; no thinking → generationConfig byte-identical to today; a provider whose override body sets
  `generationConfig.thinkingConfig` gets no converter thinkingConfig.
- **Test plan**: transform_gemini.rs tests `thinking_budget_maps_to_gemini_25_flash`,
  `thinking_budget_clamped_for_25_pro`, `large_budget_maps_to_dynamic`, `thinking_disabled_sets_zero_budget_on_flash`,
  `thinking_disabled_omitted_on_pro`, `effort_takes_precedence_over_budget`, `effort_maps_to_thinking_level_on_gemini_3`,
  `adaptive_thinking_uses_dynamic_budget`, `non_thinking_variants_get_no_thinking_config`,
  `non_thinking_model_gets_no_thinking_config`, `no_thinking_leaves_generation_config_unchanged`; claude.rs
  `gemini_thinking_config_dropped_when_override_sets_it`. Run
  `cargo test --lib -- proxy::providers::transform_gemini proxy::providers::claude`.
- **Risks / compat**: A wrong range would 400; ranges are clamped, non-thinking variants and unknown models are
  untouched, and requests without thinking are byte-identical. Gemini 3 `thinkingLevel` values other than `low`/`high`
  are never sent (Pro does not accept them).
- **Depends on**: none
- **Review notes**: Skeptic 1 rated it PARTIALLY_CONFIRMED (0.6), skeptic 2 CONFIRMED (0.75). Every gap they raised is
  now pinned: (1) the override deep-merge conflict is handled in claude.rs, which has the provider; (2) Claude Code's
  large default budget (about 32k) must not force the maximum budget on every turn, so budgets ≥ 24576 map to `-1`,
  today's behaviour; (3) the prefix match is guarded against `-image`/`-tts`/`-live`/`native-audio` variants; (4)
  precedence and `max`/unknown efforts are specified. Effort raised to M because of the override handling and the
  test table. Value caveat: `adaptive` → `-1` equals Gemini's default, so the gain is bounded budgets, disabling on
  Flash, and Gemini 3 `low`. Whether Claude Code sends `thinking` for mapped non-Claude names is unverified; the
  mapping is a no-op without it. Implementer: keep `gemini_thinking_config` a pure function of the body so
  PROXYXFORM-27 can extend it with `includeThoughts`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-06"></a>

### FU-06: Convert a 200 JSON body returned for a streaming Claude request into Anthropic SSE (Chat and Gemini converters)
- **Origin**: follow-up FU-06
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/streaming.rs, src-tauri/src/proxy/providers/streaming_gemini.rs,
  src-tauri/src/proxy/providers/streaming_responses.rs, src-tauri/src/proxy/providers/streaming_codex_anthropic.rs,
  src-tauri/src/proxy/sse.rs
- **Problem**:
  - `handlers.rs:1825-1832 should_use_claude_transform_streaming` returns true for every request that asked for
    streaming, and the dispatch (`handlers.rs:435-452`) never checks the response Content-Type. A relay that ignores
    `stream:true` (or a Gemini relay that drops `alt=sse`) therefore sends one `200 application/json` body into an SSE
    converter.
  - Chat: `handle_sse_block` (`streaming.rs:185-210`) acts only on `data:` lines, so the body produces nothing; the
    EOF sentinel (`:906-909`) flushes it as a block and `handle_eof` (`:292-341`) emits `error{stream_truncated}`.
    Gemini: the block loop skips blocks without a `data:` line (`streaming_gemini.rs:362-372`) and EOF emits
    `stream_truncated` (`:537-549`). The call was billed, the status is 2xx (no failover), and every request to that
    provider fails.
  - A 2xx JSON error envelope (`{"error":{…}}`) is also reported as `stream_truncated` instead of its own message.
  - Only the Responses converter handles this (`streaming_responses.rs:395-425`, replay via
    `responses_json_to_anthropic_sse` `:66-201`). A third copy of the "looks like JSON" check lives in
    `streaming_codex_anthropic.rs:579-582 json_document_candidate`.
- **Proposed solution**:
  - Add one shared `pub(crate) fn json_document_candidate(buffer: &str) -> Option<&str>` (skip whitespace and BOM;
    first byte `{` or `[`) in `crate::proxy::sse`, and use it in all four converters (Responses and Codex-Anthropic
    keep their current behaviour, only the helper is shared).
  - Extract the message-to-events part of `responses_json_to_anthropic_sse` into
    `pub(crate) fn message_json_to_events(message: &Value) -> Vec<Bytes>` in streaming_responses.rs (PROXYXFORM-14 may
    move it later). It already emits text, tool_use, thinking and redacted_thinking blocks.
  - Detection rule for Chat and Gemini: keep a `body_mode: Undecided | Sse | Json` flag. While `Undecided`, skip
    leading whitespace/BOM; if the buffer is still empty, read the next chunk. The first significant byte decides:
    `{` or `[` → `Json`, anything else → `Sse` (never re-checked). In `Json` mode, buffer until the EOF sentinel, then
    parse.
  - Chat: a top-level `error` accepted by `codex_chat_common::chat_error_is_reportable` (`codex_chat_common.rs:210-232`)
    → exactly one error event with type/message from `detect_chat_stream_error` (`streaming.rs:101-142`). Otherwise
    `transform::openai_to_anthropic(body)` → `message_json_to_events`.
  - Gemini: re-frame the object as `data: <compact json>\n\n` (or each element of a JSON array, in order) and run it
    through the existing block loop, so error-chunk handling, shadow recording and tool-schema hints stay identical.
  - Unparseable JSON → one `api_error` event. Do not add a handlers.rs Content-Type check (one implementation only).
- **Acceptance criteria**:
  - A stream:true request to an `openai_chat` mock returning `200 application/json` (text "hi" + usage) yields
    message_start, a text block "hi", message_delta `end_turn` with mapped usage and message_stop; it passes
    `assert_anthropic_sse_contract` and has no error event. Pretty-printed JSON split across chunks, and a body whose
    first chunk is only whitespace, convert the same way.
  - Chat JSON with tool_calls → a tool_use block whose input parses, and stop_reason `tool_use`. Chat JSON with
    `reasoning_content` → a thinking block before the text block.
  - `{"error":{"message":"quota","code":429}}` → exactly one `rate_limit_error` event carrying "quota".
  - Gemini object or two-element array → the same blocks as the equivalent SSE stream, and exactly one shadow turn.
  - Unparseable JSON → one `api_error`; an empty body still → `stream_truncated`; SSE input (including one starting
    with a `:` comment line) is unchanged.
- **Test plan**: `streaming.rs`: `json_body_is_replayed_as_anthropic_sse`, `pretty_json_body_split_across_chunks`,
  `whitespace_first_chunk_then_json_body`, `json_body_with_tool_calls_emits_tool_use`,
  `json_body_with_reasoning_content_emits_thinking`, `json_error_envelope_emits_single_error_event`,
  `invalid_json_body_emits_api_error`, `sse_with_leading_comment_is_unchanged`. `streaming_gemini.rs`:
  `json_object_body_matches_sse_output`, `json_array_body_records_one_shadow_turn`. `sse.rs`:
  `json_document_candidate_cases`. The existing `streaming_responses.rs` JSON tests (`:1990`, `:2006`) stay unchanged.
  Run `cargo test --lib -- proxy::providers::streaming proxy::providers::streaming_gemini proxy::providers::streaming_responses proxy::providers::streaming_codex_anthropic proxy::sse`.
- **Risks / compat**: A real SSE stream never starts with `{`/`[`, so detection cannot misfire on valid SSE. JSON
  bodies are buffered until EOF (same as the Responses converter today).
- **Depends on**: none
- **Prior review notes**: Converter-level sniffing was chosen over the backlog note's handlers.rs Content-Type check
  because it also covers relays that send JSON with a missing or wrong Content-Type, and does not wait for
  PROXYXFORM-14.
- **Review notes**: Both skeptics confirmed it (0.8); `git log 83f6c07..8e8ebd9` only touches docs, so the bug is still
  present. Changes: "while no SSE block has been handled" was made precise (a one-shot `body_mode` decision on the
  first significant byte, which handles whitespace-only first chunks), a `reasoning_content` case was added, and the
  helper's home was fixed to `proxy::sse`. Implementer: in `Sse` mode the code path must be byte-for-byte today's.
  Do not re-sniff after the first decision. Land before FU-31 and PROXYXFORM-31 (same file) and before PROXYXFORM-32
  (which tests these sniffers).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-07"></a>

### FU-07: Codex Chat→Responses stream: ignore placeholder error fields, fail on finish_reason "error", parse a final unterminated event (same placeholder rule for Gemini)
- **Origin**: follow-up FU-07
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/streaming_codex_chat.rs, src-tauri/src/proxy/providers/codex_chat_common.rs,
  src-tauri/src/proxy/providers/streaming.rs, src-tauri/src/proxy/providers/streaming_gemini.rs
- **Problem**:
  - `streaming_codex_chat.rs:777`: `if event_name.as_deref() == Some("error") || chunk.get("error").is_some()` is true
    for `"error": null`, `{}` and `false`; `extract_chat_sse_error` (`:824-843`) then reports `"null"`/`"{}"`. Gateways
    that attach placeholders to every chunk fail at the first chunk, while the Claude Chat stream already uses
    `codex_chat_common::chat_error_is_reportable` (`codex_chat_common.rs:210-232`) via `detect_chat_stream_error`
    (`streaming.rs:101-142`).
  - `finish_reason:"error"` (OpenRouter) is stored as-is, and `response_status_from_finish_reason`
    (`transform_codex_chat.rs:1757-1762`) maps everything except `"length"` to `completed`.
  - The read loop (`streaming_codex_chat.rs:738-801`) has no EOF sentinel: a final `data:` block without a trailing
    blank line stays in `buffer`, and the EOF decision (`:804-819`) reports `incomplete` or `stream_truncated`. After
    `[DONE]` the loop only `continue`s (`:765-770`); `handle_chat_chunk` has no completed guard, so later chunks can
    emit deltas after `response.completed`.
  - `streaming_gemini.rs:96-99 extract_gemini_stream_error` treats any non-null `error` (including `{}`) as fatal.
- **Proposed solution**:
  1. Move the detection half of `detect_chat_stream_error` into `codex_chat_common` as
     `pub(crate) fn chat_stream_error_signal<'a>(event_name: Option<&str>, value: &'a Value) -> Option<(&'a Value, String)>`
     returning the error source (the reportable `error` value, or the chunk itself) and the message (`chat_error_text`,
     else `Upstream stream finished with finish_reason "error"`, else compact JSON). streaming.rs keeps its Anthropic
     type mapping on top of it (behaviour unchanged). The Codex converter uses it instead of the raw
     `chunk.get("error").is_some()` check and keeps its own Responses code extraction (`type`, else string `code`) from
     the returned source.
  2. Chain the `(Ok(Bytes::new()), true)` EOF sentinel as streaming.rs does (`streaming.rs:896-909`); at EOF append
     `"\n\n"` to a non-empty buffer before draining. After `[DONE]` (finalize) or a failure, `break` out of the read
     loop instead of `continue`.
  3. Gemini: an error is fatal only if `chat_error_is_reportable(error)` or it is an object with a non-empty string
     `status`.
- **Acceptance criteria**: a Codex stream whose every chunk carries `"error":null`, `{}`, `false` or `{"message":""}`
  completes with its text; `{"error":{"code":429}}` and `event: error` still emit `response.failed`;
  `finish_reason:"error"` + `"error":{}` → `response.failed` and no `response.completed`; a final unterminated
  `data: {…"finish_reason":"stop"}` is processed (status completed); chunks after `[DONE]` produce no events; Gemini
  `"error":{}` gives normal output, and `{"error":{"code":429,"message":"x","status":"RESOURCE_EXHAUSTED"}}` still emits
  `rate_limit_error`; all existing streaming.rs error tests pass unchanged.
- **Test plan**: `streaming_codex_chat.rs`: `placeholder_error_fields_are_ignored`, `reportable_error_still_fails`,
  `finish_reason_error_fails_response`, `final_event_without_blank_line_is_processed`, `chunks_after_done_are_ignored`.
  `codex_chat_common.rs`: `chat_stream_error_signal_cases`. `streaming_gemini.rs`:
  `placeholder_error_object_is_not_fatal`, `real_error_object_still_maps_to_rate_limit`. Run
  `cargo test --lib -- proxy::providers::streaming_codex_chat proxy::providers::codex_chat_common proxy::providers::streaming proxy::providers::streaming_gemini`.
- **Risks / compat**: A gateway that reports real errors only as `{"error":{}}` would now complete; such an error is not
  actionable anyway and matches the Claude path.
- **Depends on**: none
- **Prior review notes**: Relaxing only the error check is wrong on its own: OpenRouter `finish_reason:"error"` with a
  placeholder error would be reported as completed. Hence the `finish_reason` clause. The Gemini part rests on the
  B04 review's observation, not on a reported gateway.
- **Review notes**: Skeptic 2 confirmed it (0.85): the file was not touched by the last phase, and the AUDIT-XFORM
  placeholder fix covered only streaming.rs/handlers.rs. Changed: the predicate is no longer re-implemented. The
  detection/message logic of `detect_chat_stream_error` moves to `codex_chat_common` and both converters use it, so
  the two Chat paths fail on exactly the same shapes. Out of scope (follow-up note): the non-stream Codex path also
  calls `response_status_from_finish_reason` (`transform_codex_chat.rs:1353`), so a JSON body with
  `finish_reason:"error"` still maps to completed there. Do not change that shared function here. Land before
  FU-32 (same driver file).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-22"></a>

### PROXYXFORM-22: Stop later no-id Gemini function calls from overwriting earlier ones in the stream merger
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/streaming_gemini.rs
- **Problem**:
  - `merge_tool_call_snapshots` (`streaming_gemini.rs:159-252`) assumes every chunk is a cumulative snapshot (module
    comment at `:163-165`). It merges an id-less incoming call into the snapshot at the **same position** whenever that
    slot holds a synthesized id or no id (`:212-224`), then overwrites it (`:248-250`). The synth→real-id upgrade
    fallback (`:183-208`) does the same for a real id. Name and args are never compared.
  - The converter already accepts **incremental** chunks for text (`:461-468`, `is_cumulative =
    visible_text.starts_with(&accumulated_text)`, test `stores_full_text_for_shadow_replay_across_delta_chunks`), and
    Gemini's `streamGenerateContent?alt=sse` is incremental (each chunk carries new parts). For a stream that sends
    `functionCall get_weather(Tokyo)` in chunk 1 and `functionCall read_file(a.rs)` in chunk 2 (both id-less, each at
    position 0 of its chunk), the second call overwrites the first. One tool_use is lost, its result is never
    requested, and the shadow turn records only the second call. Tool_use events are built from
    `tool_call_snapshots` at the end, so nothing reveals the loss.
  - Existing tests cover cumulative same-call growth (`:1100`, `:1165`) and parallel calls within one chunk (`:1046`,
    `:1074`), not different calls across chunks.
- **Proposed solution**:
  - Add `fn is_same_call_snapshot(existing: &GeminiToolCallMeta, incoming: &GeminiToolCallMeta) -> bool`: names
    equal **and** args compatible. Compatible means: both are objects and every top-level key of `existing.args` is
    present in `incoming.args` with an equal value or, for string values, a value that starts with the existing
    string (cumulative growth); non-object args must be equal.
  - In the `None` (no incoming id) branch, merge into the positional slot only when its id is synthesized or missing
    **and** `is_same_call_snapshot` holds; otherwise push a new snapshot with a fresh synthesized id.
  - Apply the same check to the synth→real-id upgrade fallback.
  - Rewrite the module comment: chunks may be cumulative (some relays) or incremental (the official API).
- **Acceptance criteria**:
  - Two chunks, each with one different id-less call → two `tool_use` blocks with distinct ids, `stop_reason:
    tool_use`, and the shadow turn records both calls.
  - Two chunks with the same name but conflicting args (`Read{file_path:"a"}`, `Read{file_path:"b"}`) → two calls.
  - Cumulative growth (`{"city":"Tokyo"}` → `{"city":"Tokyo","units":"c"}`, and `{"q":"ab"}` → `{"q":"abc"}`) still
    yields one tool_use with the final args.
  - Documented limitation, pinned by a test: an incremental stream that sends `Read{file_path:"a"}` and then
    `Read{file_path:"a", offset:10}` as separate calls at position 0 is merged into one call.
  - All existing streaming_gemini tests pass unchanged.
- **Test plan**: streaming_gemini.rs tests `incremental_no_id_calls_in_separate_chunks_are_both_kept`,
  `incremental_same_name_conflicting_args_are_both_kept`, `cumulative_string_arg_growth_merges`,
  `superset_args_same_name_merge_is_documented_limitation`, `upgrade_to_real_id_requires_same_name`; existing
  `no_id_tool_call_reuses_synthesized_id_across_cumulative_chunks` and
  `upgraded_real_id_merges_into_existing_synthesized_snapshot` stay. Run
  `cargo test --lib -- proxy::providers::streaming_gemini`.
- **Risks / compat**: An incremental stream that repeats the *same* call with identical args in two chunks is merged
  (treated as a cumulative re-send), the same result as today.
- **Depends on**: none
- **Review notes**: Both skeptics confirmed the defect (0.7-0.75). Whether Gemini actually splits parallel calls
  across chunks, or always fills `functionCall.id`, cannot be verified here, but the failure is demonstrable with a
  unit test and the fix is cheap. Changes: the "args superset" rule now accepts string prefix growth (otherwise a
  cumulative relay whose string value grows would emit a duplicate tool_use). The superset edge case is pinned as a
  documented limitation, and the misleading "cumulative snapshot" comment must be fixed. Implementer: keep the
  thought-signature preservation (`:236-244`) and the empty-id normalization exactly as they are.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-29"></a>

### PROXYXFORM-29: Request reasoning summaries on Codex OAuth so Claude Code shows thinking
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/transform_responses.rs
- **Problem**:
  - `anthropic_to_responses` maps Claude thinking to `result["reasoning"] = json!({ "effort": effort })`
    (`transform_responses.rs:233-239`, only when `supports_reasoning_effort(model)` and
    `resolve_reasoning_effort` returns an effort) and never sets `reasoning.summary`. The Responses API emits
    reasoning-summary events only when a summary mode is requested, so the converter's summary handling
    (`streaming_responses.rs:1024 response.reasoning_summary_text.delta`, `:1103 …done`; non-stream summaries near
    `transform_responses.rs:1415`) never fires. Claude Code users on a ChatGPT (Codex OAuth) account therefore see no
    thinking text, only opaque encrypted reasoning.
  - The Codex OAuth branch already mirrors codex-rs request fields (`:295-325`: `store:false`,
    `include: ["reasoning.encrypted_content"]`); `reasoning.summary` is part of codex-rs's `Reasoning` struct, and
    codex-rs requests `summary: "auto"` by default.
- **Proposed solution**: in the `is_codex_oauth` branch, when `result["reasoning"]` is an object without `summary`, set
  `reasoning.summary = "auto"`. Non-OAuth Responses upstreams stay unchanged (OpenAI API organisations need
  verification before summaries are allowed, so enabling them there could 400).
- **Acceptance criteria**: Codex OAuth + a reasoning-capable mapped model + thinking or effort present →
  `reasoning == {"effort": …, "summary": "auto"}`; Codex OAuth without thinking/effort, or with a model that does not
  support reasoning effort → no `reasoning`; non-OAuth → `reasoning == {"effort": …}` as today; a summary is converted
  to a thinking block on both the stream path and the non-stream aggregation path that Codex OAuth uses
  (`handlers.rs:421-423` aggregates SSE, then `responses_to_anthropic`).
- **Test plan**: transform_responses.rs tests `codex_oauth_requests_auto_reasoning_summary`,
  `codex_oauth_without_thinking_has_no_reasoning`, `non_oauth_reasoning_has_no_summary`,
  `aggregated_codex_oauth_summary_becomes_thinking_block` (feed an aggregated response with a reasoning item carrying
  `summary` through `responses_to_anthropic`). Existing reasoning tests (`:1720-1786`) assert only `reasoning.effort`
  and stay green. Run `cargo test --lib -- proxy::providers::transform_responses`.
- **Risks / compat**: Slightly more output on Codex OAuth (summaries); this matches what codex-rs sends to the same
  backend. That the ChatGPT backend accepts `summary:"auto"` rests on codex-rs's default and cannot be verified here.
- **Depends on**: none
- **Review notes**: Both skeptics confirmed it (0.7-0.75). Added: the acceptance criteria state that summaries appear
  only when the mapped model supports reasoning effort and thinking/effort is present, and a test for the non-stream
  Codex OAuth aggregation path. Cheap and visible to users (value 4). Land after PROXYXFORM-10 and FU-34 if they are in
  the same batch (same function).
- **Verdict**: ACCEPT_WITH_CHANGES

---
