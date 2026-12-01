# ADR-0023: Local API v2 — event subscriptions and a single method description

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** EX-05, EX-06, QA-05

## Context

The local automation API (PL-02) served eight methods, two of them mutations. Editor integrations (VS Code, JetBrains) had to poll it every 30 s to notice a provider switch or new spend, and the only description of the methods was prose in `architecture.md` and the user manual, which drifted from `dispatch`. EX-05 adds MCP, prompt, proxy, budget, session-cost and project-pin methods and asks for pushed events; QA-05 asks for a reference that cannot drift.

## Decision

1. **One description.** `local_api/spec.rs` lists every method (params with types, result shape, error codes, protocol version that added it, the CLI command calling it) and every event. `dispatch` refuses names that are not in it; `app.info` reports it; `docs/reference/local-api.md` (method table) and `docs/reference/local-api.schema.json` (JSON Schema 2020-12 of requests and notifications) are generated from it. `cli/spec.rs` does the same for the CLI (`--help`, `docs/reference/cli.md`). Tests fail when the docs, the `dispatch` match arms (read from the source), the CLI parser, the shell completions or the error-code catalogue drift; `CC_SWITCH_UPDATE_REFERENCE=1 cargo test reference` regenerates the docs.
2. **Events on the same connection.** `events.subscribe` (optionally filtered by name) turns a connection into a subscriber: the server loop `select!`s between the next request line and the next event, writing JSON-RPC notifications (`{"method":"event","params":{"event","data","ts"}}`) between responses, never inside one. Subscribed connections are exempt from the idle timeout. A per-connection filter can be replaced or dropped (`events.unsubscribe`).
3. **Publish at the services.** An in-process `tokio::sync::broadcast` bus (`local_api::events`, capacity 256) receives events where the change happens, not where the UI is told: `ProviderService::switch` (window, tray, API, CLI, project activation), `ProxyService::hot_switch_provider` (failover), `usage_events` (coalesced 200 ms), `activity::record` (budget threshold, limit reached), `McpService::toggle_app`, `PromptService` enable paths and project activation. Publishing is a no-op without subscribers. Slow subscribers get `events.lagged` instead of blocking publishers.
4. **Versioning.** `PROTOCOL_VERSION` is 2 and `MIN_PROTOCOL_VERSION` 1; both are in `local-api.json` (`version`, `minVersion`) and `app.info`. v2 only adds methods, fields and the notification message; v1 clients never receive notifications because they never subscribe.
5. **No secrets.** New results carry ids, names, flags, paths and amounts only: `mcp.list` omits server specs (commands, URLs, env, headers — EX-01 keychain references included), `prompts.list` omits texts, pins return file paths.

## Consequences

- Clients (VS Code status bar, EX-06; JetBrains) update within milliseconds of a change made anywhere, and fall back to polling over `cc-switch-cli` when they cannot read the keychain-held token.
- Every new method needs a spec entry, a CLI command and a documented error code, or the tests fail.
- The bus lives in the app process only; the CLI's database mode answers `events.subscribe` with `local_api.events_need_app`.
- `ProviderService::switch` now publishes even when called from tests or the CLI's direct mode; with no subscribers this costs one atomic read.

## Alternatives considered

- **Listening to Tauri events** (`AppHandle::listen_any`): only sees what is emitted to the window. The window's own switches are not emitted (the frontend updates itself), so a UI switch would be missed, and headless use would see nothing.
- **A separate event socket or long polling:** a second endpoint to secure and discover, for no gain over notifications on the authenticated connection.
- **Generating `dispatch` from the spec with a macro:** removes the source scan, but makes the methods harder to read and review; the scan plus the `dispatch` gate gives the same guarantee.
