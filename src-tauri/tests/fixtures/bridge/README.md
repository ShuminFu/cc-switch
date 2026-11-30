# Bridge differential corpus (REF-04)

**These cases are generated, not recorded from real traffic.** No captured
production traffic was available, so `generate_corpus.py` builds realistic
bodies and SSE streams systematically instead. Secrets are not an issue: every
id, key and token in the corpus is synthetic.

| File | Contents |
| --- | --- |
| `generate_corpus.py` | Deterministic generator. For each format pair it crosses the content-block types, stop / finish reasons, tools / no tools and streaming / non-streaming variants the pair can carry. |
| `generated_corpus.jsonl` | One case per line: `{"id", "kind", "input", "expected"}`. 589 cases. |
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

## How `expected` was produced

`expected` is the output of the **legacy implementation** (the oracle):

- streaming kinds and `a2o` / `o2a`: the verbatim pre-refactor code kept as
  test-only oracles — `bridge/legacy_streams/*` (the three SSE converters at
  commit 683bebf3) and `bridge/legacy_oracle.rs` (the pre-IR Chat transforms);
- the other non-streaming kinds: the transforms as they were at commit
  683bebf3 (unchanged when the corpus was recorded).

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
