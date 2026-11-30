# Command error codes

Commands that return `Result<_, AppError>` reject with `{ code, message, params }` (`src-tauri/src/error.rs`). In the UI, `src/lib/tauri.ts` turns that into a `CommandError` (`error.code`, `error.params`; `String(error)` is the message). Use `getErrorCode(error)` to branch on codes; `extractErrorMessage` picks the UI-language text for localized errors.

| Code | Meaning | params |
|---|---|---|
| `CONFIG` | invalid configuration | – |
| `INVALID_INPUT` | invalid argument | – |
| `IO` | filesystem error | `path` (when known) |
| `JSON_PARSE` / `TOML_PARSE` | file could not be parsed | `path` |
| `JSON_SERIALIZE` | serialization failed | – |
| `LOCK` | internal lock poisoned | – |
| `MCP_ID_REQUIRED` | MCP server id is empty | – |
| `MCP_SPEC_INVALID` | MCP server spec is not a valid object / unknown type | – |
| `MCP_COMMAND_REQUIRED` | stdio MCP server without `command` | – |
| `MCP_URL_REQUIRED` | http/sse MCP server without `url` | – |
| `MCP_CONFIG_PARSE` | a CLI's MCP config file could not be parsed | – |
| `MESSAGE` | free-form error (legacy string errors) | – |
| `HTTP_STATUS` | upstream HTTP error | `status` |
| `DATABASE` | SQLite error | – |
| `OMO_CONFIG_NOT_FOUND` | OMO config missing | – |
| `ALL_PROVIDERS_CIRCUIT_OPEN` | every provider's breaker is open | – |
| `NO_PROVIDERS_CONFIGURED` | no provider for the app | – |
| `PROVIDER_LIMIT_EXCEEDED` | spend limit reached | `providers` |
| *i18n key* (e.g. `usage_script.timeout`) | `AppError::Localized` | `zh`, `en` |

Commands still returning `Result<_, String>` reject with a plain string (`code` undefined). New commands should return `AppError`.

Proxy HTTP errors use a separate envelope (`{"error": {"type", "message"}}`) with types `invalid_request_error` (400), `authentication_error` (401), `billing_error` (402, spend limit), `proxy_error`.

When every provider is unavailable (breaker open or rate limited, PX-14) the proxy answers `503` with `Retry-After` and a body in the client's protocol, whose message names the providers and the next probe time:

| Client | Body |
|---|---|
| Claude / Claude Desktop | `{"type":"error","error":{"type":"overloaded_error","message":…}}` |
| Codex / Grok Build | `{"error":{"message":…,"type":"server_error","code":"cc_switch_all_providers_circuit_open"}}` |
| Gemini | `{"error":{"code":503,"message":…,"status":"UNAVAILABLE"}}` |

When every candidate is at its concurrency limit (PX-08) the proxy answers `429` with an Anthropic `rate_limit_error` body so clients back off and retry.
