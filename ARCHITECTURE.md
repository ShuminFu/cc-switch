# Architecture

CC Switch is a [Tauri 2](https://tauri.app) desktop app: a Rust backend
(`src-tauri/`) owns all state and file I/O, and a React + TypeScript frontend
(`src/`) renders it in the system webview. This page is the map; module
headers (`//!` in Rust, the top comment in TS) hold the details.

```text
┌──────────────────────── webview (src/) ────────────────────────┐
│ components/ ── hooks/ ── lib/query (TanStack Query, queryKeys) │
│                              │                                 │
│                     lib/api/*.ts ── typedInvoke ───────────────┼─┐
└────────────────────────────────▲───────────────────────────────┘ │ IPC
                                 │ events (emit / listen)          │ (invoke)
┌────────────────────── backend (src-tauri/src) ─────────────────┐ │
│ commands/*  ◄───────────────────────────────────────────────────┼─┘
│    │                                                           │
│ services/*  ── database/ (SQLite)  ── settings.rs (settings.json)
│    │                                                           │
│ services/provider/adapters.rs ──► live CLI config files        │
│ proxy/ (local HTTP proxy) ──► upstream APIs                    │
└────────────────────────────────────────────────────────────────┘
```

## Backend (`src-tauri/src`)

| Area | Where | What it does |
| --- | --- | --- |
| Start-up | `lib.rs` (`setup`), `bootstrap.rs` | Ordered, timed start-up steps: plugins (updater, store, deep link, single instance), logging, database, tray, proxy auto-start. |
| Commands | `commands/*.rs` | Every `#[tauri::command]`; thin wrappers over services. Registered in `generate_handler![…]` in `lib.rs`. |
| Services | `services/*` | Business logic: providers, MCP, prompts, skills, sync (WebDAV / S3), usage, pricing, speed tests, tool installation, terminals. |
| Storage | `database/` | One SQLite database (`~/.cc-switch/cc-switch.db`): `schema.rs` (tables + migrations), `dao/` (queries), `backup.rs` (SQL export / snapshots). |
| Device settings | `settings.rs` | `~/.cc-switch/settings.json`: UI flags, directory overrides, sync targets, update channel. Writes go through `patch_settings` under one lock (CCS-528). |
| Secrets | `auth/` | OS keychain store for provider keys and sync secrets. |
| Sessions | `session_manager/` | Indexes CLI session transcripts, search, resume in a terminal. |
| Deep links | `deeplink/` | `ccswitch://` import of providers, MCP servers, prompts, skills and signed preset packs. |
| CLI | `cli/` | `cc-switch list\|use\|status\|proxy\|profile\|export` is a mode of the app binary (`main.rs` → `cli::maybe_run`); it talks to the running app over a token-authenticated loopback socket (`cli/ipc.rs`, endpoint file `cli-endpoint.json`, 0600) or falls back to the database (CCS-718). |
| Preset packs | `packs/` | Signed (minisign) `.ccspack` archives of presets, usage scripts and icons from allowlisted vendor keys; installed from Settings or a `resource=pack` deep link; presets join the preset selector (`src/config/packPresets.ts`) (CCS-735). |
| Tray & quick switch | `tray.rs`, `services/quick_switch.rs`, `mini_switcher.rs` | Tray menu (pinned / recent providers first with health dots, proxy toggle, apply a profile to all apps) and the always-on-top mini switcher window opened by a configurable, conflict-checked global hotkey (`tauri-plugin-global-shortcut`; CCS-729). |
| Updates | `update_channel.rs` | Stable / beta updater endpoints (see [RELEASING.md](RELEASING.md)). |

### App adapters (live config)

Each client app (`AppType`: Claude, Claude Desktop, Codex, Gemini, Grok
Build, OpenCode, OpenClaw, Hermes) implements `AppAdapter` in
`services/provider/adapters.rs`. Generic code dispatches through
`adapter_for(app)` instead of matching on the app. An adapter knows:

- its live files (`~/.claude/settings.json`, `~/.codex/config.toml` +
  `auth.json`, …) and the per-app writer module (`claude_*`, `codex_config.rs`,
  `gemini_config.rs`, `opencode_config.rs`, `openclaw_config.rs`,
  `hermes_config.rs`, …);
- its `LiveMode`: **Exclusive** (the active provider owns the live file) or
  **Additive** (all providers coexist in one file);
- how to read the current live state back (import / backfill);
- its per-app capabilities (CCS-608): MCP projection, prompt file, skills
  dir, common-config extractor and snippet format, owned keys, settings
  validation, credential shapes, deep-link settings, config status.
  `scripts/check-app-type-matches.sh` rejects `AppType::X =>` arms outside
  the adapters and a few documented exceptions.

Every live write goes through `write_live_with_backup`, which keeps the last
copies of each file before overwriting it. A switch preview (CCS-716) runs
the same switch code inside a `dry_run` overlay on an in-memory copy of the
database: writes are recorded instead of performed, so the preview is
exactly what the switch writes.

### Local proxy (`proxy/`)

An optional local HTTP proxy that the CLIs are pointed at ("routing",
"takeover"). The request path:

1. `server.rs` — hyper HTTP/1.1 accept loop (preserves header casing).
2. `handlers.rs` + `handler_context.rs` — per-endpoint handlers build a
   request context: app, client protocol, selected provider.
3. `provider_router.rs` — picks the provider: current provider, failover
   queue, circuit breakers (`circuit_breaker.rs`), health probes. Routing
   inputs come from an immutable snapshot in an `ArcSwap`
   (`routing/snapshot.rs`), rebuilt when the SQLite update hook reports a
   change — no database call on a warm request path (CCS-512). Usage and
   health rows go through one batched writer thread (`usage/writer.rs`);
   dashboard queries use read-only WAL connections (`database/read_pool.rs`).
   `routing/` holds the routing policy (stored as JSON in the `settings`
   table): spend budgets (`budget.rs`), rate-limit cooldowns and quota
   demotion (`cooldown.rs`, `quota.rs`), load-balancing strategies
   (`strategy.rs`), model routing rules and aliases (`rules.rs`) and the
   retry policy (`retry_policy.rs`). Providers whose outbound model lacks a
   capability the request needs (images, tools, context size) are skipped
   (`capability.rs`); capabilities come from `model_capabilities.rs`
   (provider catalog → model-list metadata → shipped
   `resources/model_capabilities.json` → pricing data, unknown never
   skips). Optional per-provider concurrency / RPM / TPM limits
   (`limits.rs`) are enforced on the attempt path: an attempt waits for a
   slot (bounded queue) or fails over, and the slot is held until the
   response ends. Shadow routing (`shadow.rs`, `forwarder/shadow.rs`)
   mirrors a sampled share of non-streaming requests to a candidate on a
   background task after the client's response arrived (the client body
   only passes through a copying tee) and keeps an in-memory comparison
   report; a live split routes a share of traffic to a candidate first.
   Every request's decision is explained
   in one line (`decision.rs`) — log, request inspector and routing journal.
4. `forwarder/` — attempts, retries and failover across providers, header
   handling (`headers.rs`), response streaming (`response.rs`). A request
   body is prepared (mapped, bridged, serialized) once per upstream format
   and outbound model, not once per attempt (CCS-513).
5. `providers/` — **provider adapters** (`ProviderAdapter` trait in
   `adapter.rs`): per-upstream base URL, auth headers, URL building and
   whether a protocol transform is needed (Claude, Codex, Gemini, Copilot,
   Codex OAuth, …).
6. `codec/` — the **protocol codec** (CCS-201). Each wire protocol
   (Anthropic Messages, OpenAI Responses, OpenAI Chat, Gemini) implements
   `ProtocolCodec` (`protocol.rs`), decoding into a typed canonical model
   (`model.rs`, Anthropic vocabulary) and encoding back out. A bridge is
   `client_codec ∘ upstream_codec`; streams go through the canonical
   Anthropic SSE stream (`stream.rs`, `anthropic_sse.rs`). Shared mappings
   (cache tokens, stop reasons) live in `codec/mod.rs` only.
7. `usage/`, `metrics.rs`, `trace.rs` — usage parsing, cost, request log;
   `metrics/prometheus.rs` serves the opt-in `GET /metrics` and `otel.rs`
   exports OTLP spans (CCS-707/708).

In front of every route, `ingress.rs` applies the Origin / Host /
content-type guards (CCS-401) and inbound API keys (`inbound_keys.rs`,
CCS-711: attribution, budgets, model allowlists; required from non-local
callers on a network bind).

Golden tests (`proxy/golden*`) pin the bridged request/response documents.

### Events (backend → frontend)

| Event | Emitted by | Frontend |
| --- | --- | --- |
| `provider-switched` | provider switch (UI, tray, deep link, failover) | `useAppEventBridge` invalidates provider queries |
| `proxy-state-changed`, `provider-health-changed` | `ui_events.rs` (CCS-527) | `useProxyEvents` replaces polling; also refreshes the provider health dashboard (`get_provider_health_dashboard`, one query for the whole table, CCS-728) |
| `proxy-flags-changed` | proxy service | proxy status queries |
| `usage-log-recorded`, `usage-cache-updated` | `usage_events.rs`, usage cache | usage dashboard / footers |
| `webdav-sync-status-updated`, `s3-sync-status-updated` | auto sync | sync settings |
| `deeplink-import`, `deeplink-error` | `deeplink/` | deep-link import dialog |
| `update-download-progress` | `install_update_and_restart` | About → update |

## Frontend (`src/`)

| Area | Where |
| --- | --- |
| Shell | `main.tsx`, `App.tsx`, `components/app/*` (header, views) |
| Feature UI | `components/<feature>/` (providers, mcp, prompts, skills, sessions, proxy, usage, settings, …); shadcn/Radix primitives in `components/ui/` |
| State | TanStack Query: queries in `lib/query/queries.ts`, mutations in `lib/query/mutations.ts`; contexts only for app-wide UI state (`contexts/`) |
| IPC | `lib/api/*.ts` |
| i18n | `i18n/locales/{en,zh,zh-TW,ja,de}.json`; copy of lazy features in `i18n/features/<feature>/<lng>.json`, loaded with the feature's chunk (`withFeatureLocale`) so it stays out of the startup budget; `pnpm check:i18n` checks both (parity, no hard-coded copy, no untranslated values) |
| Theme | Tailwind with CSS-variable tokens (`index.css`, `tailwind.config.cjs`); dark mode via the `dark` class |

### IPC map

- `src/lib/api/commands/` is the **typed command map**: every backend
  command with its argument and result types, one file per domain
  (`providers.ts`, `proxy.ts`, `sync.ts`, …, entries in alphabetical order),
  merged in `index.ts`. `typedInvoke(name, args)` is the only way the
  frontend calls the backend (ESLint bans importing `invoke` elsewhere).
- **Generated command signatures (CCS-1205).** `scripts/ipc-commands.mjs`
  reads `generate_handler![…]` in `src-tauri/src/lib.rs` and the
  `#[tauri::command]` signatures into `src/types/generated/commands.ts`
  (camelCase argument names, `Option` arguments optional). `index.ts` checks
  the hand-written map against it at compile time (`COMMANDS_MATCH_RUST`):
  a missing or extra command, a renamed argument, or an argument or result
  type the Rust side cannot produce fails `pnpm typecheck` and
  `pnpm check:ipc-types`.
- **Generated event map (CCS-1206).** The `ipc_events!` list in
  `src-tauri/src/ipc_types.rs` names every event the backend emits with its
  payload type and generates `Events` in `src/types/generated/ipc.ts`.
  Subscribe with `useTauriEvent(name, handler)` or `typedListen` (both in
  terms of `Events`, so payloads are typed without casts);
  `tests/lib/tauriEvents.test.mjs` checks the names against the Rust `emit`
  sites.
- Feature modules in `src/lib/api/` (`providers.ts`, `settings.ts`,
  `mcp.ts`, `sessions.ts`, `proxy.ts`, …) wrap `typedInvoke` and mirror
  `src-tauri/src/commands/<feature>.rs`.
- Arguments are camelCase on the TS side and snake_case in Rust (Tauri
  converts); results are serialized with `#[serde(rename_all = "camelCase")]`.
- **Generated IPC types (CCS-616).** The argument and result structs/enums
  derive `ts_rs::TS` under `cfg(test)` (`#[cfg_attr(test, derive(ts_rs::TS))]`,
  so release builds are unchanged) and are listed in
  `src-tauri/src/ipc_types.rs`; their TypeScript shapes, following the serde
  attributes, are written to `src/types/generated/ipc.ts`. The type modules
  (`src/types.ts`, `src/types/*.ts`, `src/lib/api/*.ts`) re-export them,
  or narrow a field (a Rust `String` holding a few values, `serde_json::Value`)
  with `Refine<Generated, { field: Narrower }>` from `src/types/refine.ts`,
  which only accepts fields the Rust type has. Renaming a Rust field therefore
  changes the generated type and breaks `pnpm typecheck` wherever the old
  name is used (`tests/lib/ipcTypes.test.ts` shows this).
  - After changing an IPC type, run `pnpm gen:ipc-types` and commit the
    regenerated file. `cargo test` (and `pnpm check:ipc-types`, the CI
    `Generated IPC types are up to date` step) fails while the file is stale.
  - A new IPC type: add `#[cfg_attr(test, derive(ts_rs::TS))]` and list it in
    `ipc_types!` (types it references are collected automatically and need
    the derive too). Use `#[cfg_attr(test, ts(rename = "..."))]` to keep an
    existing TypeScript name and `ts(optional)` for a field that may be
    absent (`skip_serializing_if`).
  - A type in `src/types.ts` / `src/types/*.ts` with the name of a generated
    type must be derived from it (`G.Name`, `Refine<…>`); `pnpm
    check:ipc-types` rejects an independent declaration (CCS-1207).

### Query keys

All TanStack Query keys come from `queryKeys` in `src/lib/query/keys.ts`
(CCS-121); ESLint rejects raw array literals as keys. Prefix keys
(`queryKeys.providers.all`) invalidate everything below them. Backend events
invalidate the matching keys instead of polling.

## Quality gates

| Gate | Command / job |
| --- | --- |
| Types, lint, format, i18n, toolchain, docs | `pnpm typecheck`, `pnpm lint`, `pnpm format:check`, `pnpm check:i18n`, `pnpm check:toolchain`, `pnpm check:docs` |
| Frontend tests + coverage | `pnpm test:unit` (`tests/`, Vitest + RTL + MSW), `pnpm test:coverage` |
| Bundle budget | `pnpm build:renderer && pnpm check:bundle` |
| Rust | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `scripts/check-block-on.sh`, `cargo deny` |
| Generated IPC types | `pnpm check:ipc-types` (also part of `cargo test`); regenerate with `pnpm gen:ipc-types` |
| Desktop e2e | `pnpm test:e2e` (`e2e/smoke.test.mjs`, tauri-driver; `.github/workflows/e2e.yml`) |
| Workflows | actionlint + zizmor (`Workflow Lint` job) |

Releases: see [RELEASING.md](RELEASING.md).
