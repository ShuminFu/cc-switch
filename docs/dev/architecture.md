# Architecture

CC Switch is a Tauri v2 desktop app: a React 18 + TypeScript UI (`src/`) on top of a Rust backend (`src-tauri/src/`). The backend owns all state; the UI talks to it only through Tauri commands.

```
┌──────────── React UI (src/) ────────────┐
│ views/components ─ react-query hooks    │
│        │                                │
│  src/lib/api/*  ──►  src/lib/tauri.ts   │  invoke() + CommandError normalisation
└───────────────────────│─────────────────┘
                        ▼  Tauri IPC (JSON)
┌──────────── Rust backend (src-tauri/src/) ───────────────────────────────┐
│ commands/*      thin #[tauri::command] wrappers (validation, threading)  │
│ services/*      business logic (provider, proxy, mcp, skills, sync, ...) │
│ database/*      SQLite (rusqlite) — single source of truth (SSOT)        │
│ *_config.rs     per-app live-config readers/writers (Claude, Codex, ...) │
│ app_adapter.rs  registry of supported apps + capabilities                │
│ proxy/*         local HTTP proxy (failover, protocol bridges, usage)     │
└──────────────────────────────────────────────────────────────────────────┘
```

## Core model: SSOT database → live configs

* Providers, MCP servers, skills, prompts and settings live in `~/.cc-switch/cc-switch.db`.
* Each app (Claude Code, Codex, Gemini CLI, Grok Build, OpenCode, OpenClaw, Hermes, Claude Desktop) has a **live config** on disk that the CLI itself reads (e.g. `~/.claude/settings.json`, `~/.codex/config.toml` + `auth.json`).
* *Switching* a provider = write the provider's settings (plus the app's common-config snippet) into the live config. See `services/provider/switch.rs` and `services/provider/live/`.
* *Additive* apps (OpenCode, OpenClaw, Hermes) keep several providers in the live config at once instead of one current provider.
* All config writes go through `config::atomic_write` (temp file + fsync + rename; new files `0600`). `clippy.toml` forbids raw `std::fs::write` outside tests.
* `config::capture_writes` runs writers as a dry run: `atomic_write` / `delete_file` record instead of writing, and readers that use `config::read_to_string_overlaid` / `overlay_exists` see the recorded state. `ProviderService::preview_switch` uses it to show a masked per-file diff before a switch (UX-07). New live-config readers should use the overlay helpers.
* Crash reports (SR-04): the panic hook appends to `<config dir>/crash.log` (`panic_hook::format_crash_entry`). `services/crash_report.rs` parses the newest entries into a redacted report (`redact_text` removes paths, URLs, e-mails, keys and long tokens; only file names and backtrace function names stay). Settings → Advanced → Logs offers **Copy diagnostics** (Markdown, nothing is sent) and an opt-in upload (`crashReportUpload`, off by default) to a self-hosted `crashReportEndpoint`: the UI shows the exact JSON first, and `send_crash_report` only POSTs a payload that parses as a `cc-switch-crash/v1` report and is unchanged by redaction.
* `config::apply_staged` builds on the capture for real writes (SR-06): the writers run captured, the new contents are staged as temp files next to their targets, then renamed in sequence. If a rename fails, the files already replaced are restored from snapshots, the caller's `on_rollback` runs (provider switches record an `apply_rolled_back` activity event and restore the previous current provider) and the error is returned. Provider switches (`switch_normal`, OMO variants) use it, so live config + MCP projection change together. Tests inject a failure with `config::inject_staged_commit_failure`.
* `atomic_write` also records a fingerprint of every file it writes (`config::own_writes`). `services/live_watch.rs` watches the live configs (notify, debounced) and reports only changes that do not match CC Switch's own last write (UX-08).

## Local proxy (`proxy/`)

```
client CLI ──► server.rs (hyper accept loop, access control, header-case recording)
                 │
                 ▼
          handlers/{claude,codex,gemini}.rs ── RequestContext (config snapshot, provider list)
                 │
                 ▼
          forwarder/retry.rs  ── tries providers in failover order
                 │               (circuit_breaker.rs, provider_router.rs, spend limits)
                 ▼
          forwarder/attempt.rs ── model mapping, body transform, headers, transport
                 │                  (hyper_client.rs raw-write path w/ pooling, or reqwest)
                 ▼
          providers/transform_*.rs / streaming_*.rs  protocol bridges
          (Anthropic ⇄ Chat ⇄ Responses ⇄ Gemini; SSE via sse.rs)
                 │
                 ▼
          response_processor.rs ── usage collection → usage/logger.rs (SQLite)
```

* **Takeover**: when the proxy "takes over" an app, its live config is rewritten to point at the proxy with the placeholder key `PROXY_MANAGED`; the original is backed up and restored on stop (`services/proxy/`).
* **Passthrough routes** (RT-01/RT-02/CA-18, ADR-0020, `passthrough.rs`, `handlers/passthrough.rs`): `/<opencode|openclaw|hermes>/<provider-id>/*` and `/x/<app-id>/<provider-id>/*` forward to that provider's own base URL (path kept) with its own key and protocol; usage rows carry the app id, budgets / limits / breakers / inspector apply, and an optional same-protocol fallback list per provider (`proxy_passthrough.<app>`) is tried behind it. Opted-in providers (declarative: the spec's `proxy.baseUrlField`) have only their base URL rewritten while the proxy runs (`services/proxy/passthrough_takeover.rs`); stop restores the snapshotted files byte for byte, or only our base URLs if the files were edited since.
* **Failover**: with auto-failover on, providers in the failover queue are tried in order; each has a circuit breaker (sliding-window error rate + consecutive failures). Automatic live-config switches have a 5-minute dwell (`failover_switch.rs`).
* **Failover policy** (`FailoverPolicy`, JSON in the `settings` table under `failover_policy.<app>`) also controls:
  * **Rate-limit parking** (PX-01, `rate_limit.rs`): a 429/503 with `Retry-After` / `anthropic-ratelimit-*-reset` / `x-ratelimit-reset-*` parks the provider in its breaker until the reset (1 s – 1 h) instead of counting a failure. The UI shows "rate limited until HH:MM" (`CircuitBreakerStats.rateLimitedUntil`).
  * **Balancing** (PX-06, `balancing.rs`): `ordered` (queue order), `weighted` (static weights; others stay as fallbacks) or `fastest` (EWMA of time-to-first-byte from real traffic and health probes). Breaker, park and spend-limit filtering runs first.
  * **Sticky sessions** (PX-07): a conversation (client session id, else a hash of system prompt + first message) is pinned to the provider that served it for `stickyTtlSeconds`; it only moves when that provider is unavailable or fails.
  * **Concurrency limits** (PX-08): per-provider semaphores; a full provider is skipped, the last candidate waits up to `queueTimeoutMs`. The slot is held until the response body ends.
  * **All providers down** (PX-14): the client gets a 503 in its own protocol (Anthropic `overloaded_error`, OpenAI `error.code`, Gemini `UNAVAILABLE`) naming the providers and the next probe time, plus `Retry-After`. An opt-in emergency provider is appended as the last resort and ignores breakers and the attempt cap.
* **Long-lived state** (breakers, Gemini shadow, Codex chat history, failover hysteresis, response cache) lives in `ProxySharedState` and survives proxy restarts.

### Traffic tools (PX-02..PX-12)

* **Request metadata** (`request_meta.rs`): the request-tools middleware (`request_tools.rs`, layered on every route in `server::build_router`) puts an `Arc<RequestMeta>` into the request extensions. `RequestContext`, the forwarder and the usage logger annotate it; the logger copies `routing_rule_id/name`, `queue_wait_ms` (PX-08), `request_tag` (`cache_hit`) and `capture_id` onto the `proxy_request_logs` row.
* **Routing rules** (PX-02, `routing.rs`, table `routing_rules`): ordered per app; match on model glob, serialized request size, `stream`, tool use and a local time window. Evaluated in `RequestContext::new` after provider selection: the target moves to the front (or is inserted when it is routable) and the failover chain stays behind it; an optional model rewrite applies only to the target. Routed requests never switch the live provider.
* **Inspector** (PX-03, `inspector.rs`): the UI's *Live* tab lists `proxy_request_logs` rows and refetches on `usage-log-recorded`. Body capture is opt-in (`proxy_body_capture` setting): the middleware tees request and response bodies after the response is delivered, redacts them (`redact::redact_json`, SSE line by line; a JSON body cut at the collection limit is never stored), caps them and stores them in `proxy_request_bodies`; rows older than 24 h are purged on insert and by `usage_controls::run_periodic`, and never returned.
* **Side requests** (PX-04 replay, PX-05 shadow, `side_request.rs`): an in-process call through the same router with a `SideRequest` in `RequestMeta`. They are pinned to one provider, non-streaming, use a throwaway `ProviderRouter::isolated` (no breaker / health / sticky / active-target updates), never switch live configs, and are logged to `proxy_tagged_logs` (tag `replay` / `shadow`), so they never count toward limits or budgets. Shadow duplicates go through a bounded queue (16 jobs, 2 in flight) drained by a separate task; a full queue drops the duplicate.
* **Response cache** (PX-09, `response_cache.rs`): opt-in per app (`proxy_response_cache.<app>`); non-streaming `200` responses keyed by SHA-256 of (provider, model, canonical body), size-capped LRU with TTL. Tools or temperature > 0 are skipped unless forced. Hits return `x-cc-switch-cache: hit` and are logged with `request_tag = cache_hit` and cost 0.
* **Hooks** (PX-10, `hooks.rs`, table `provider_hooks`): per-provider QuickJS `onRequest(request)` / `onResponse(response)` run in `forwarder/attempt.rs` with the usage-script limits (32 MB, 10 s). Credential headers are hidden and protected; the URL is read-only. A failing hook sends the unmodified request and records a `hook_failed` activity event (once a minute per provider).
* **Trace export** (OB-08, `otel.rs`, ADR-0019): opt-in (`proxy_otel`). `RequestForwarder::forward` records each upstream attempt in `RequestMeta` while export is on; the usage logger turns the finished request into one OTLP trace (root span + one child per attempt: provider, model, status, tokens, cost; never bodies, headers or error texts) and `try_send`s it to a bounded queue drained by one batching task that posts OTLP/HTTP JSON to `<endpoint>/v1/traces`. The task only exists while export is enabled (`otel::exporter_running`); the collector token is a keychain reference.
* **Metrics** (PX-12, `metrics.rs`): `GET /metrics` (Prometheus text 0.0.4), off by default (`proxy_metrics`). Counters are in-process and fed by the usage logger; breaker states come from the router. On a LAN listen address the remote-access token check in the accept loop applies to it like to every route. Example recording/alerting rules: `integrations/prometheus/cc-switch.rules.yml` (unit tests in `cc-switch.rules.test.yml`). Grafana dashboard (OB-09): `integrations/grafana/cc-switch.json` (spend, tokens, cache hits, status and error rate, latency percentiles + heatmap, breaker states; `$app` / `$provider` variables). `metrics::tests::grafana_dashboard_queries_reference_emitted_metrics` fails when a dashboard query (or a rule in the Prometheus file) names a metric `render` does not emit.

### Upstream connections (PX-13)

* Anthropic-format Claude providers use the raw HTTP/1.1 path in `hyper_client.rs` (exact header casing, pooled keep-alive connections). Everything else uses the shared reqwest client (HTTP/1.1, pooled).
* `prewarm.rs` opens one pooled connection per routable provider (failover queue, or the current provider) when the proxy starts, after a provider switch and when failover / the queue changes, so the first request skips TCP + TLS setup (`prewarm_cuts_first_request_ttfb` e2e). Raw-path providers get an idle connection put into the raw pool; reqwest-path providers get a credential-less `HEAD` on the base URL.
* **HTTP/2: evaluated, not adopted.** (1) HTTP/2 lowercases header names on the wire, which defeats the header-case fidelity the raw path exists for (PRX-05), and the Anthropic-format upstreams are exactly the ones that need it. (2) The reqwest path would need the `http2` feature and ALPN; relays in front of OpenAI-compatible APIs are inconsistent about h2 with long-lived SSE, so a regression is likely for little gain. (3) The first-request cost was the handshake, which pooling plus pre-warming already removes; CLI workloads stay well within HTTP/1.1 keep-alive pools (8 idle connections per host). Revisit if a provider requires h2 or connection counts become a problem.
* **Network exposure** (SEC-05, MO-05): binding to a non-loopback address requires remote clients to send a named client key with the route's scope (`proxy/access.rs`, `proxy/client_keys.rs`; the per-install token is the key `legacy`). The check runs once per request in the accept loop, before routing; failures are rate limited per address. See ADR-0024.
* **Remote companion** (MO-01..MO-07, ADR-0024): `cc-switch-cli proxy serve` runs the proxy without the window (`ProxyService::start_headless`); `proxy/instance_lock.rs` keeps one proxy per database (the app shows "proxy running elsewhere"). The optional web dashboard (`proxy/remote/`: static assets, read-only JSON, cookie session, CSRF-protected actions) is served under `/ui/`. `cc-switch-cli --ssh host …` runs the CLI on another machine through `ssh`. Container image and service units: `packaging/docker`, `packaging/systemd`, `packaging/launchd`.

## Sync, teams and backups (N3)

* **Merge sync** (`services/sync_merge.rs`, TS-01): records (`services/sync_records.rs`) are compared three-way — local hash, remote hash (from the remote `db.sql`), and the base hash at the last sync in `sync_changelog`. One-sided changes merge automatically; true conflicts are returned to the UI (`SyncConflictDialog`) and resolved per record. The merged database is uploaded as a normal snapshot (plus `changelog.json`), so older clients still read it. Transports implement `SyncTransport` (`services/sync_transport.rs`: WebDAV, S3, memory for tests). The legacy whole-snapshot mode stays behind `syncMode = "snapshot"` for one release.
* **Background sync** (`services/sync_poll.rs`, TS-02): polls the manifest hash, pulls only when it changed and nothing local is unsynced; exponential backoff on errors.
* **Devices / passphrase rotation** (TS-05): `devices.json` next to the manifest; rotation re-encrypts every artifact and stamps `passphraseRotatedAt` so other devices get `sync.passphrase_rotated`.
* **Team bundles** (`services/team_bundle.rs`, TS-03), **git export** (`services/git_export.rs`, TS-04), **scheduled encrypted backups** (`services/scheduled_backup.rs`, TS-06) and **key rotation** (`services/key_rotation.rs`, TS-07).

## Automation, local models and portable mode (N4)

* **Local API** (`local_api/`, PL-02): newline-delimited JSON-RPC 2.0 over a Unix socket (`<data>/run/api.sock`, `0600` in a `0700` dir) or a named pipe with a current-user-only DACL. Every connection starts with `auth`; the token is kept through `secrets.rs` (keychain reference in `local-api.json`, the discovery file). `local_api::methods::dispatch` holds the methods (reads + `providers.switch` / `profiles.activate`); mutations call the services and emit through `EventSink` (implemented for `AppHandle`), i.e. the same `provider-switched` / `profile-applied` events and tray refresh as the UI.
* **CLI** (`cli/`, `src/bin/cc-switch-cli.rs`, PL-01): a second binary in the crate. It connects over the local API, or — when the app is closed — opens the database and calls the same `dispatch` with `NoEvents`. `cc-switch-cli hook <shell>` prints the FEAT-09 project hook with the deeplink replaced by `profile activate --yes` (`profile_link::hook_script_cli`). Launcher scripts in `integrations/` (PL-04) wrap it.
* **VS Code extension** (`integrations/vscode/`, PL-03): separate npm package (not in the pnpm workspace). Speaks the local API protocol directly (`src/core/rpc.ts`: connect, `auth`, call, close) when `local-api.json` holds a plain token, else shells out to `cc-switch-cli --json` (keychain-held tokens). `npm test` runs node:test against a fake API server.
* **Local models** (`services/local_models.rs`, PL-07): probes Ollama / LM Studio / llama.cpp default ports on demand (200 ms budget, parallel), builds `openai_chat` providers with `costMultiplier = 0`.
* **Portable mode** (`portable.rs`, PL-09): `portable.ini` next to the executable moves `get_app_config_dir()` / `cc_switch_data_dir()` to `<exe dir>/data`, disables the keychain (`SecretStatus.reason = "portable"`), redirects WebView2 data and skips the window-state plugin.
* **MCP registry + health** (PL-12, `services/mcp_registry.rs`, `services/mcp_health.rs`): the registry list comes from the `mcp_registry_url` setting (format `cc-switch-mcp-registry`), else its last good download (`<data>/mcp-registry/`), else `resources/mcp_registry.json`; entries only prefill the MCP form. *Test* starts stdio servers through `process_util::isolated` (minimal env + the server's own `env`, temp cwd, whole tree killed after 10 s) and speaks `initialize` / `tools/list`; http servers get the same over streamable HTTP. Results are cached in `settings.mcp_health_cache`. A remote server that answers `401` with an OAuth `WWW-Authenticate` challenge is `needsSignIn`; **Sign in** (`services/mcp_oauth.rs`, EX-04) runs RFC 9728 / 8414 discovery, dynamic client registration and an authorization-code + PKCE flow with a loopback redirect, and keeps the tokens (keychain) for health checks only. **Context cost** (OB-11, `services/mcp_context.rs`): the check also keeps each tool's description and input schema (`toolDefs`) and estimates the tokens of their definitions (`contextTokens`, a BPE-like heuristic checked against `cl100k_base` and Anthropic's tokenizer on `mcp_context_fixtures/`); the MCP panel sums the servers enabled per app, largest first (`McpContextCost`).
* **MCP beyond user configs** (M4): secrets in server `env` / `headers` are keychain references (EX-01). Claude Desktop (stdio only) and OpenClaw are MCP targets that remove only the ids recorded in `<data>/mcp-managed.json` (EX-03). Project servers (EX-02, `services/mcp_project.rs`) go into a repository's `.mcp.json` / `.gemini/settings.json` with secrets as `${VAR}` references; CC Switch's ids per project are in `settings.mcp_project_managed`.
* **Declarative apps and plugins** (PL-05/PL-06, `services/declarative_apps/`, ADR-0010, `docs/dev/plugins.md`): Qwen Code and Crush are spec documents in `app_adapter.rs`; enabled plugins from `<data>/plugins` add more apps and presets. A fixed engine writes provider fields and MCP servers only into the files a spec declares (home-relative, protected locations refused, symlink escapes refused at write time). State is JSON in `settings` (`declarative_app.<id>`, `plugins_enabled`); the UI is the **More apps** view.
* **Skills update checker** (PL-13, `services/skill/update_check.rs`): daily (first run 2 min after start), only while `catalogAutoUpdate` is on. Per source repo it asks GitHub for the branch head commit; only a changed head triggers the download + content-hash comparison shared with the manual check. Network errors keep the previous result silently. New updates are recorded once as a `skill_updates_available` activity event and announced with `skill-updates-available`; state lives in `settings.skill_update_state`. Skills are never updated automatically.
* **Update rollback** (PL-10, `services/rollback.rs`, ADR-0011): before the updater installs, the running `.app` / install folder / AppImage is copied to `<data>/rollback/previous` with its `SCHEMA_VERSION`; Settings → Extensions can restore it unless the database is newer. No delta updates (the Tauri updater has none).
* **Prompt history** (PL-14): see `docs/dev/database.md` (v24). Composition, shared prompts and variables (AG-13/14, CA-13): `services/prompt_compose.rs` (marker blocks, user text kept byte for byte), `services/prompt_vars.rs`; all affected prompt files are written in one `apply_staged` (v26).
* **Live overlay** (ADR-0015, `services/live_overlay/`): Claude Code hooks (AG-05), permission presets (AG-08) and Codex `[profiles.cc-*]` (AG-04) are re-applied by every Claude / Codex live writer (`finalize_*`) and stripped by the readers used for backfill, import and takeover backups (`strip_*`), so they survive switches and takeover and never leak into providers.
* **Per-project pins** (AG-01, ADR-0017, `services/project_pin.rs`): `[provider]` in `.cc-switch.toml`; file mode writes `.claude/settings.local.json` env / `.gemini/.env` + workspace auth, Codex uses its AG-04 profile, proxy mode adds RT-05 routing rules on the project directory. Every key is recorded with the value it replaced in `<config dir>/project-pins.json`; unpin restores exactly that. `cc-switch-cli run` without `--provider` uses the pin.
* **Subagent and command libraries** (AG-06, AG-07, `services/library/`): items are Markdown in the database (`subagents`, `slash_commands`, v28), enabled per app through `resource_app_enablement` (`agent` / `command`). `render.rs` writes Claude Code files verbatim, strips Claude-only front-matter keys for OpenCode agents and Codex prompts, and turns commands into Gemini CLI TOML (`$ARGUMENTS` → `{{args}}`, read back before writing). Following ADR-0014, every written file is recorded with its hash in `<config dir>/library-managed.json`; disabling removes a file only when it is recorded and unchanged, and a file CC Switch did not write is never overwritten (`library.file_conflict`). Import adopts existing files. Items are sync records (`agent:` / `command:`), team-bundle items and global-search results; `post_apply_sync` rewrites enabled files after a merge.
* **Unswitched launcher** (ADR-0015, `services/launch/`): `LaunchPlan` per app (Claude `--settings` temp file, Codex `-c` overrides + `env_key`, Gemini env + system settings, Grok `GROK_HOME` overlay) used by `cc-switch-cli run` (AG-02, `launch::runner`: exit code / signals pass through, temp files removed), the provider terminal (AG-03, `launch::render`) and resume with provider (AG-09).

## Threading

* Synchronous commands run on the Tauri main thread — avoid blocking IO there. Heavy provider commands are `async` and move work onto the blocking pool (`commands/provider.rs::run_blocking`).
* SQLite access is synchronous behind one `Mutex<Connection>` (WAL mode). Hot proxy reads go through `database::ReadCache`; usage inserts run in `spawn_blocking`.

## Frontend

* Server state: `@tanstack/react-query` hooks in `src/lib/query/*` and `src/hooks/*`.
* All IPC goes through `src/lib/tauri.ts` (`invoke`, `CommandError`, `getErrorCode`).

### Typed IPC (REF-04, NX-05)

* Callers use the generated wrappers in `src/types/generated/commands.ts` (`commands.getProviders(app)`), never a raw `invoke("…")`: ESLint rejects importing `invoke` from `@/lib/tauri` and any `invoke("literal")` call outside `src/lib/tauri.ts`.
* `cargo test` writes the wrappers from two tables: the positional ones in `src-tauri/src/ipc_bindings.rs` and the object-argument ones in `src-tauri/src/ipc_bindings/generate/object_commands.rs` (`commands.getMcpServers({ app })`, the default for new commands). Tests there fail when a wrapper names an unregistered command or its argument names drift from the `#[tauri::command]` signature.
* Argument and return types come from ts-rs. Commands whose DTOs do not derive `ts_rs::TS` yet are `cmd_untyped`: the wrapper is generic (`<R = unknown>`) and the caller passes the frontend type from `src/types` (UI-declared DTOs, e.g. MCP servers, skills, prompts, usage stats). To type one, derive `ts_rs::TS` on the DTO and turn the entry into `cmd(…)`.
* `src/types/generated/commandNames.ts` lists every registered command (MSW mocks, QA-06), camelCase ones (`queryProviderUsage`) included.
* i18n: `src/i18n/locales/{en,ja,zh,zh-TW}.json`; `pnpm i18n:check` enforces key parity.

## Sessions (FEAT-05, UX-11..13)

* **Full-text search** (UX-11): see `docs/dev/database.md` (session full-text search). `session_manager/search.rs`; masking in `session_manager/mask.rs`.
* **Export** (UX-12, `session_manager/export.rs`): Markdown, or one HTML file with inline CSS, a `default-src 'none'` CSP and escaped text (no scripts, no remote resources). Masking (on by default in the UI) uses the same patterns as the search index. A 5 MB session exports in < 2 s (`export_tests.rs`, also end to end from a JSONL file).
* **Tool calls** (AG-10, `session_manager/parts.rs`): `SessionMessage.parts` carries text, tool calls (name + input) and tool results for Claude Code and Codex; strings are capped at 20 000 characters. The view renders `Edit` / `MultiEdit` / `Write` as diffs and `Bash` / Codex `shell` with the output of their result; masking covers every part; export renders the same as fenced `diff` / `sh` blocks.
* **Annotations and cleanup** (AG-11, AG-12, `session_manager/cleanup.rs`): pins, notes and tags (`session_annotations`, v28) are joined in the UI; `#tag` in the search filters by tag and pinned sessions sort first. *Clean up* plans by app, age, size and project (a dry run listing the exact files), never includes pinned sessions, and moves the files of file-based sessions (Claude Code transcript + sidecar folder, Codex, Gemini CLI, Grok Build session folder) into a `session` trash entry; restoring moves them back and never overwrites.
* **Cost per session** (UX-13, `services/session_cost.rs`): usage rows are linked to listed sessions in two ways, and nothing else is attributed:
  1. **Session id** — `proxy_request_logs.session_id` equals the session id. The proxy reads it from the client (Claude Code `metadata.user_id` / `x-claude-code-session-id`, Codex `session_id` header, `metadata.session_id`); rows imported from Claude Code session logs carry it too. *Accuracy:* exact; a row is only skipped when the same id belongs to two listed sessions.
  2. **Working directory + time window** — for proxied rows whose session id the proxy had to generate (`client_session = 0`), the working directory named in the prompt (`client_cwd`, read by `proxy/client_cwd.rs` from Claude Code's `Working directory:`, Codex's `<cwd>`, Gemini CLI's `I'm currently working in the directory:`) must equal the project directory of exactly one listed session of the same app (claude / codex / gemini / grokbuild) whose active period, ± 120 s, contains the request. *Accuracy:* if two sessions of that app overlap in the same directory the row is left unattributed (lower recall, no guess). A row can still be credited to the wrong session if traffic from something that is *not* a listed session (e.g. a deleted session, or another tool using the proxy from the same directory) falls inside a session's window.
  * Rows without hints (older than v23, `client_session` NULL, no cwd) are only matched by session id. Unmatched rows are never shown per session; they still count in the usage dashboard.
