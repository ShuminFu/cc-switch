# Bridge differential corpus (REF-04)

**These cases are generated, not recorded from real traffic.** No captured
production traffic was available, so `generate_corpus.py` builds realistic
bodies and SSE streams systematically instead. Secrets are not an issue: every
id, key and token in the corpus is synthetic.

| File | Contents |
| --- | --- |
| `generate_corpus.py` | Deterministic generator. For each format pair it crosses the content-block types, stop / finish reasons, tools / no tools and streaming / non-streaming variants the pair can carry. |
| `generated_corpus.jsonl` | One case per line: `{"id", "kind", "input", "expected"}`. 1270 cases. |
| `recorded_corpus.jsonl` | Payloads recorded from real providers or published verbatim by them (no generated cases), with pre-IR outputs. See [Recorded corpus](#recorded-corpus-recorded_corpusjsonl). |
| `anthropic_chat_corpus.jsonl` | The earlier corpus harvested from unit-test fixtures (Anthropic ↔ OpenAI Chat only), used by `bridge/differential_tests.rs`. |

Kinds (`kind`):

| kind | Pair | Function under test |
| --- | --- | --- |
| `a2o` | Anthropic request → OpenAI Chat request | `transform::anthropic_to_openai` |
| `a2g` | Anthropic request → Gemini request | `transform_gemini::anthropic_to_gemini` |
| `o2a` | OpenAI Chat response → Anthropic response | `transform::openai_to_anthropic` |
| `c2r` | OpenAI Chat response → Responses response | `transform_codex_chat::chat_completion_to_response` |
| `r2a` | Responses response → Anthropic response | `transform_responses::responses_to_anthropic` |
| `g2a` | Gemini response → Anthropic response | `transform_gemini::gemini_to_anthropic` |
| `a2r` | Anthropic response → Responses response | `transform_codex_anthropic::anthropic_response_to_responses` |
| `o2a_stream` | OpenAI Chat SSE → Anthropic SSE | `streaming::create_anthropic_sse_stream` |
| `r2a_stream` | Responses SSE → Anthropic SSE | `streaming_responses::create_anthropic_sse_stream_from_responses` |
| `g2a_stream` | Gemini SSE → Anthropic SSE | `streaming_gemini::create_anthropic_sse_stream_from_gemini` |
| `a2resp` | Anthropic request → Responses request (`{body, cache_key, codex_oauth, fast_mode}`) | `transform_responses::anthropic_to_responses` |
| `a2g_shadow` | Anthropic request → Gemini request, shadow store pre-filled with `shadow` turns | `transform_gemini::anthropic_to_gemini_with_shadow` |
| `resp2c` | Responses request → OpenAI Chat request (`{body, reasoning}`) | `transform_codex_chat::responses_to_chat_completions_with_reasoning` |
| `resp2a` | Responses request → Anthropic request (`{body, default_max_tokens}`) | `transform_codex_anthropic::responses_request_to_anthropic` |
| `c2r_ctx` | OpenAI Chat response → Responses response, Codex tool context built from `request` | `transform_codex_chat::chat_completion_to_response_with_context` |
| `a2r_ctx` | Anthropic response → Responses response, Codex tool context built from `request` | `transform_codex_anthropic::anthropic_response_to_responses_with_context` |
| `c2r_stream` | OpenAI Chat SSE → Responses SSE (`{request, sse}`) | `streaming_codex_chat::create_responses_sse_stream_from_chat_with_context` |
| `a2r_stream` | Anthropic SSE → Responses SSE (`{request, sse}`) | `streaming_codex_anthropic::create_responses_sse_stream_from_anthropic_with_context` |

## How `expected` was produced

`expected` is the output of the **legacy implementation** (the oracle):

- streaming kinds and `a2o` / `o2a`: the verbatim pre-refactor code kept as
  test-only oracles — `legacy_streams/*` next to this file (the three SSE
  converters at commit 683bebf3, compiled into the crate's tests from
  `src/proxy/providers/bridge/mod.rs`) and `bridge/legacy_oracle.rs` (the pre-IR Chat transforms);
- the other first-batch non-streaming kinds: the transforms as they were at
  commit 683bebf3 (unchanged when the corpus was recorded);
- the second-batch kinds (`a2resp` … `a2r_stream`, 681 cases): the
  point-to-point transforms and Codex stream converters at commit daeae8d2,
  recorded before any of them was moved onto the IR.

The generator keeps the `expected` of every case whose input did not change,
and the recorder only fills cases that have none, so adding kinds never
re-records existing ones.

`bridge/corpus.rs` then checks on every test run that the current code
reproduces `expected` byte for byte, and that the legacy oracles still do.
Streams are fed in 41-byte chunks, so SSE framing across chunk boundaries is
covered.

## Regenerating

```sh
cd src-tauri/tests/fixtures/bridge && python3 generate_corpus.py
cd src-tauri && BRIDGE_CORPUS_RECORD=1 cargo test --lib bridge::corpus -- --ignored
```

Record only from code whose output you trust as the oracle (i.e. before a
refactor). After a refactor, run the normal tests instead: a mismatch is a
behaviour change.

# Recorded corpus (`recorded_corpus.jsonl`)

Unlike `generated_corpus.jsonl`, this file holds only payloads that a real
provider produced or that a vendor published verbatim. Nothing in it is
generated, edited or varied. Each line is
`{"id", "kind", "payload", "source", "title", "input", "expected"}`. `kind`,
`input` and `expected` follow the table above. `payload` groups the cases that
run the same recorded payload through different bridges. `source` names where
the payload came from:

| `source` prefix | Meaning |
| --- | --- |
| `vendor-docs:<url>` | Verbatim example from the provider's official documentation: Anthropic docs pages (`platform.claude.com/docs/...`, cURL request bodies, response JSON and complete SSE streams), the OpenAI OpenAPI spec's `x-oaiMeta` examples (`openai/openai-openapi`), and the executed REST notebook outputs of the official Gemini cookbook (`google-gemini/cookbook`, real API responses). Only blocks that parsed as JSON / complete streams unchanged were taken. Fragments (single SSE events) and examples with `...` placeholders were skipped. |
| `repo:<path>#<test>` | A real payload already in this repository. Only one qualifies: the user-reported Gemini response in `proxy/usage/parser.rs`. The other provider payloads in unit tests and in the history of the deleted transform tests are hand-written minimal reproductions (ids such as `call_1`, `resp_1` and `chatcmpl_parallel`), not recordings, so they are not included. |
| `capture:cc-switch/<version>` | Traffic recorded with the capture mode below. |
| `issue:<number>` | Reserved for payloads copied from a GitHub issue. There are none yet. |

Current contents: 166 distinct payloads (165 `vendor-docs`, 1 `repo`, 0
`capture`) in 409 cases:

| Payload | Count | Kinds it runs through |
| --- | --- | --- |
| Anthropic request | 115 | `a2o`, `a2g`, `a2resp` |
| Anthropic response | 14 | `a2r` |
| Anthropic SSE stream | 6 | `a2r_stream` (`request: {}`) |
| OpenAI Chat response | 4 | `o2a`, `c2r` |
| OpenAI Chat SSE stream | 1 | `o2a_stream`, `c2r_stream` |
| Responses request | 8 | `resp2c`, `resp2a` |
| Responses response | 8 | `r2a` |
| Responses SSE stream | 1 | `r2a_stream` |
| Gemini response | 9 | `g2a` (8 cookbook, 1 repo) |

**Not yet ≥200 recorded payloads.** The 166 payloads run as 409 cases, but
the same payload through several bridges is not a new recording. The doc
examples are published verbatim by the vendors, but most were written for the
docs and are not live traffic. Only 9 payloads are known to be actual API
output: the 8 executed Gemini cookbook cells and the 1 repo payload. The
OpenAI Responses examples carry real-looking ids, but the spec does not say
they were captured. Use the capture mode below to add real traffic.

`recorded_tools/` holds the scripts that built the file:
`fetch_vendor_docs.py` downloads the pages, `harvest_vendor_docs.py` extracts
payloads that parse unchanged, and `build_recorded_corpus.py` turns them into
cases. The pages change over time, so a rerun will not reproduce the file
exactly. The `source` of each case is the record of where it came from.

`expected` was recorded with the **pre-IR code (commit 3d88e770^, before any
REF-04 change)**: that tree was checked out separately and the inputs ran
through its transforms with the same harness as `bridge/corpus.rs`.
`bridge/recorded_corpus.rs` checks on every test run that:

- every case is sourced, and its input is already clean (the capture sanitizer
  leaves it unchanged);
- the current IR pipeline reproduces the pre-IR output byte for byte, and the
  in-tree legacy oracles also do so for the kinds that have one.

## Capturing real traffic

The proxy has an opt-in capture mode. It is off unless the environment variable
`CC_SWITCH_BRIDGE_CAPTURE_DIR` is set:

```sh
CC_SWITCH_BRIDGE_CAPTURE_DIR=/tmp/cc-switch-capture pnpm tauri dev   # or launch the built app with it set
```

Every bridged exchange then appends one line per transform to
`$CC_SWITCH_BRIDGE_CAPTURE_DIR/bridge_capture.jsonl`, in the corpus schema
(without `expected`). The kinds cover the request transforms (`a2o` / `a2o_rc`,
`a2g`, `a2resp`, `resp2c`, `resp2a`) and the upstream responses (`o2a`, `r2a`,
`g2a`, `c2r_ctx`, `a2r_ctx`, and the raw upstream SSE as `o2a_stream`,
`r2a_stream`, `g2a_stream`, `c2r_stream`, `a2r_stream`). Capture writes
nothing else:

- It writes no headers, URLs, base URLs or provider names.
- Before writing, every input goes through `proxy::bridge_capture::sanitize_input`.
  This replaces the string values of credential and identity fields with
  `[REDACTED]`: API keys, `authorization` / `x-api-key`, tokens and OAuth
  tokens, secrets and passwords, `encrypted_content`, thinking and thought
  signatures, `redacted_thinking` data, account, organization, user and session
  ids, emails and prompt-cache keys. It also passes every string through
  `log_redact::redact_secrets` (sk- keys, bearer tokens, Google keys, JSON
  secret fields) and masks emails and JWTs. SSE `data:` lines, and strings
  that hold JSON (tool-call `arguments`), are cleaned as JSON. Clean events
  and strings stay byte-identical.
- The sanitizer also runs on the committed cases. Doc-example signatures and
  example emails (`john@example.com`) in 14 cases are `[REDACTED]` for that
  reason.
- Random ids that the bridges mint for Gemini function calls without an id
  (`gemini_synth_<hex>`) are numbered by first appearance before comparison.
- A stream that ends in an error, is dropped early or exceeds 16 MiB is not
  written.

To append captured traffic to the recorded corpus:

1. Review `bridge_capture.jsonl` by hand. It still holds the conversation text,
   so drop anything private or proprietary. Search it for anything secret the
   sanitizer cannot know about (internal hostnames, customer names).
2. Append the lines you keep to `recorded_corpus.jsonl`. Keep the
   `capture:` source, and add `"payload"` / `"title"` if you like.
3. Fill `expected` from code you trust as the baseline (normally the release
   the traffic was captured with), then run the normal tests:

   ```sh
   cd src-tauri
   BRIDGE_CORPUS_SANITIZE=1 cargo test --lib bridge::recorded_corpus::sanitize_recorded_corpus -- --ignored
   BRIDGE_CORPUS_RECORD=1   cargo test --lib bridge::recorded_corpus::record_recorded_corpus -- --ignored
   cargo test --lib bridge::recorded_corpus
   ```

   The record step fills only cases that have no `expected`. When it runs on
   the current code, the new cases become regression pins for later changes.
   They are not a comparison against the deleted pre-IR transforms.

Known limits: `a2g` capture leaves out the Gemini shadow store's earlier turns.
`g2a` / `g2a_stream` replay without the tool-schema hints the live handler
passes. The Codex `_stream` / `_ctx` kinds include the full client request,
because the tool context is built from it.
