# ADR-0020: Passthrough routes for additive and declarative apps

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** RT-01, RT-02, CA-18

## Context

The proxy's takeover rewrites one app's live config to point at the proxy and serves "the current provider" of that app with its failover queue. OpenCode, OpenClaw and Hermes keep several providers in their config at once (FEAT-12 spike, `docs/dev/specs/proxy-additive-apps.md`), and declarative apps (ADR-0010) have no `AppType` at all, so none of them could use the proxy: no usage rows, budgets, limits or inspector. Their providers speak Anthropic, OpenAI-compatible or Gemini directly; no protocol bridge is needed. Files such as `opencode.json`, `openclaw.json` (JSON5) and Hermes' `config.yaml` are hand-edited, often with comments.

## Decision

- **Routes carry the provider.** `/<opencode|openclaw|hermes>/<provider-id>/<rest>` and `/x/<app-id>/<provider-id>/<rest>` (`proxy/handlers/passthrough.rs`). The rest of the path and the query are appended to the provider's real base URL, so the upstream sees exactly what the client would have sent. The protocol comes from the provider (`npm` package for OpenCode, `api` for OpenClaw, `api_mode` for Hermes, the spec's `proxy.protocol` for declarative apps).
- **One forwarder.** The handler builds a provider in the shape of the protocol's adapter (Claude / Gemini adapters, the Codex adapter for OpenAI via `AppType::OpenCode`) with `isFullUrl`, keeping the original id, name and the meta fields for cost, limits and transport. `RequestForwarder::with_passthrough(app, n)` accounts the request to the app id (breakers `"<app>:<id>"`, slots, hooks, status) instead of the protocol's app type and never switches a live config. Usage rows get `app_type = <app id>`; declarative ids are interned to `&'static str`.
- **Credentials.** The provider's own key from the database replaces whatever the client sends; when the provider stores none (e.g. OpenCode `{env:…}` resolved empty), the addressed provider uses the client's key.
- **Fallback (RT-02).** `proxy_passthrough.<app>` (settings JSON) holds per provider `{ takeover, fallbacks }`. Fallbacks must be other providers of the same app and protocol (validated on save, re-checked per request). `ProviderRouter::select_chain` filters the chain by limits, budgets and breakers; the existing retry loop tries the rest in order. A single provider bypasses the breaker, as with failover off.
- **Takeover rewrites only the base URL** of opted-in providers (declarative: the spec's `proxy.baseUrlField` of the current provider), while the proxy runs: `ProxyService::start` applies, `stop` and crash recovery restore (`services/proxy/passthrough_takeover.rs`). Before writing, the target files are snapshotted into `proxy_live_backup` (`passthrough:<app>`) together with the SHA-256 of what was written. Restore writes the snapshot back byte for byte when the files still hash to what we wrote; otherwise (the user, the CLI or CC Switch edited them) only base URLs that still point at a passthrough route are set back — to the value CC Switch now has if it changed in the meantime, else to the pre-takeover value. Everything else stays as it is now.
- **No leaks into the database.** Live writers for additive apps substitute the route for taken-over providers (`passthrough::active_url_for_provider`), declarative switches do the same (`live_values`), and live imports keep the stored base URL when the live one is a passthrough route (`unmask_live`). A passthrough URL is never accepted as an upstream.
- **Capabilities.** `AppCapabilities.proxyPassthrough` is true for the additive apps; `proxyTakeover` (app-wide takeover and failover queue) stays false for them.

## Consequences

- Usage, budgets, spend limits, secret scanning and the inspector work for the additive apps and for Qwen Code, Crush and Aider. Goose has no `proxy` section: it joins `OPENAI_HOST` and `OPENAI_BASE_PATH` as URLs, which would drop the route prefix.
- Timeouts follow the app's proxy config, which has failover off by default, so a hung provider is not timed out into its fallback; only errors and open breakers move a request on.
- The backup holds the original file text (including keys) in the database for the lifetime of the takeover, like the other takeover backups; it is deleted on restore and never synced.
- Response cache (PX-09), routing rules and sticky sessions do not apply to passthrough requests.

## Alternatives considered

- **Bridge everything to one protocol per app.** Unneeded: every provider already speaks its own protocol, and bridging would change behaviour the CLI relies on.
- **Store only the original base URL and re-serialize on restore.** Loses comments and formatting of hand-edited JSON5 / YAML; the byte snapshot with a written-hash check restores exactly whenever nothing else changed.
- **App-wide takeover for additive apps.** Would rewrite providers the user did not ask for and needs a "current provider" these apps do not have.
