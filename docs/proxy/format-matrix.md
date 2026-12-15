# Proxy format matrix

How cc-switch's local proxy maps fields between the four wire protocols it
bridges: Anthropic Messages, OpenAI Chat Completions, OpenAI Responses and
Gemini `generateContent` (PROV-31).

Responses are converted through one canonical IR
(`src-tauri/src/proxy/providers/ir/`): every upstream response is decoded once
into IR parts, stop reason and usage, then encoded once for the client protocol.
Requests still use the per-bridge transforms listed below.

Legend: **mapped** (converted to the target's equivalent), **dropped** (removed
by design, the target has no equivalent), **error** (the request is rejected
with a transform error instead of being silently changed).

## Anthropic request → upstream

| Anthropic field | OpenAI Chat (`openai_chat`) | OpenAI Responses (`openai_responses`) | Gemini (`gemini_native`) |
|---|---|---|---|
| `model` | mapped | mapped | mapped to the URL model |
| `system` | mapped (system message) | mapped (`instructions`) | mapped (`systemInstruction`) |
| `max_tokens` | mapped (`max_tokens`, or `max_completion_tokens` for gpt-5 / o-series) | mapped (`max_output_tokens`) | mapped (`generationConfig.maxOutputTokens`) |
| `temperature`, `top_p` | mapped (dropped for gpt-5 / o-series, which reject custom sampling) | mapped | mapped (`generationConfig`) |
| `top_k` | dropped | dropped | mapped (`generationConfig.topK`) |
| `stop_sequences` | mapped (`stop`) | dropped (not supported by Responses) | mapped (`generationConfig.stopSequences`) |
| `stream` | mapped (plus `stream_options.include_usage`) | mapped | selects `streamGenerateContent` |
| `thinking`, `output_config.effort` | mapped (`reasoning_effort`, or the provider's vendor reasoning form) | mapped (`reasoning.effort`, `reasoning.summary: "auto"`) | mapped (`generationConfig.thinkingConfig`) |
| `tools` | mapped (`function` tools; schema sanitized; a missing, null or empty `description` is omitted, never sent as `null`) | mapped (same as Chat) | mapped (`functionDeclarations`; schema sanitized; a non-string `enum` selects `parametersJsonSchema`) |
| Anthropic server tools (a `type` other than `custom`: `web_search_*`, `web_fetch_*`, `code_execution_*`, `bash_*`, `text_editor_*`, `computer_*`, `memory_*`, `BatchTool`) | dropped (logged at debug; never sent as a parameterless function) | `web_search_*` mapped to the hosted `web_search` tool; the others dropped | `BatchTool` dropped; others mapped as functions |
| `tool_choice` | mapped (`any` becomes `required`; `disable_parallel_tool_use` becomes `parallel_tool_calls: false`; a forced dropped server tool becomes `auto`, and is omitted when no tools remain) | mapped (same as Chat; a forced dropped server tool becomes `auto`, and is omitted when no tools remain) | mapped (`functionCallingConfig`); unknown values are an error |
| `metadata`, `service_tier`, `container`, `mcp_servers` | dropped | dropped (Codex OAuth fast mode sets `service_tier` itself) | dropped |

### Content blocks

| Anthropic block | Chat | Responses | Gemini |
|---|---|---|---|
| `text` | mapped | mapped (`input_text` / `output_text`) | mapped (`text` part) |
| `image` (base64) | mapped (`image_url` data URL) | mapped (`input_image`) | mapped (`inlineData`) |
| `image` (url) | mapped (`image_url` with the http(s) URL) | mapped | error: Gemini Native only accepts base64 media |
| `document` (base64 PDF) | mapped (`file` part) | mapped (`input_file`) | mapped (`inlineData`) |
| `tool_use` | mapped (`tool_calls`) | mapped (`function_call` item) | mapped (`functionCall`); synthesized ids are not forwarded |
| `tool_result` | mapped (`role: tool` message; a string stays a string, a block list without media stays the legacy canonical-JSON string for prompt-cache stability, pinned by the `anthropic_chat_request_tool_use_roundtrip` golden; media moved to a follow-up user message; `is_error` prefixes `[error]`) | mapped (`function_call_output`; `is_error` adds a marker) | mapped (`functionResponse`; `is_error` uses the `error` key; returned images/PDFs follow as `inlineData` parts) |
| `thinking` / `redacted_thinking` | replayed as `reasoning_content` for providers that need it, otherwise dropped | the cc-switch reasoning envelope is restored as the original `reasoning` item; other thinking is dropped | dropped; a `ccswitch-gemini-thought-v1` envelope restores `thoughtSignature`s |
| assistant history (Gemini) | | | always converted from the client's own content; the shadow store adds `thoughtSignature`s only for matching tool-call ids, or for a text-only turn whose recorded text is identical (turns are recorded only for a client-provided session id) |

## Codex (Responses request) → OpenAI Chat

| Responses field | Chat |
|---|---|
| `text.format` | mapped to `response_format` (`json_schema` keeps `name`, `schema`, `strict`, `description` under `json_schema`; `json_object` as is; `text` omitted). A Chat-native `response_format` in the body wins. |
| tool-call turns without reasoning | get a `reasoning_content: "tool call"` placeholder only when the provider's reasoning output format is `reasoning_content` (Kimi, DeepSeek, ...); otherwise no `reasoning_content` is invented |

## Upstream response → client

These rows come from the IR codecs, so streaming and non-streaming responses
follow the same rules.

| Concern | Rule |
|---|---|
| Usage | IR `input` is always fresh (cache-exclusive) input. Chat, Responses and Gemini decoders subtract cache reads and writes from their inclusive input count; the Responses encoder adds them back. `input + cache_read + cache_write` equals the upstream's input count on every bridge. Chat cache reads come from `cache_read_input_tokens`, then `prompt_tokens_details` / `input_tokens_details.cached_tokens`, then DeepSeek's `prompt_cache_hit_tokens`. Responses usage always carries `input_tokens_details` (strict clients such as Grok Build require it). |
| Hosted WebSearch | Responses `web_search_call` items become Anthropic `server_tool_use` + `web_search_tool_result` blocks under the client's tool name, URL annotations are rendered as inline citations, calls past the client's `max_uses` become `max_uses_exceeded`, and the count is reported as `usage.server_tool_use.web_search_requests`. |
| Dropped tool calls | A Chat turn whose tool calls all lack a function name is a transform error for Responses clients instead of an empty `completed` turn (unless the turn was truncated). |
| Stop reason | `length` / `MAX_TOKENS` / `incomplete(max_output_tokens)` map to `max_tokens`; content filters and Gemini safety reasons map to `refusal` (Responses: `incomplete` with `content_filter`); tool calls without an explicit reason map to `tool_use`. |
| Reasoning | Chat `reasoning_content` / `reasoning` / `reasoning_details` and Gemini `thought` parts become `thinking`; Responses `reasoning` items keep their encrypted state in a `ccswitch-openai-reasoning-v1` envelope; Anthropic signed thinking keeps its state in a `ccswitch-anthropic-thinking-v1` envelope towards Responses clients. |
| Refusals | Chat and Responses `refusal` content becomes Anthropic `text` (Responses clients keep a `refusal` part). |
| Tool ids | A missing Chat tool-call id becomes `call_<index>`; a missing Gemini id is synthesized and never forwarded upstream. |
| Unknown Anthropic blocks | Passed through unchanged to Anthropic clients and dropped for Responses clients. |
