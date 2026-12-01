# Architecture decision records

We record significant technical decisions here (DX-06). Copy [0000-template.md](0000-template.md) to start a new record.

| ADR | Decision |
|---|---|
| [0001](0001-keychain-references.md) | Store CC Switch secrets as keychain references |
| [0002](0002-encrypted-sync-envelope.md) | Versioned encryption envelope for sync payloads |
| [0003](0003-signed-catalog.md) | Remote preset/pricing catalog signed with the updater key |
| [0004](0004-activity-center.md) | Activity events persisted in a capped table |
| [0005](0005-enablement-table.md) | Per-app enablement in a normalized table |
| [0006](0006-structured-errors.md) | Structured AppError across IPC |
| [0007](0007-ts-rs-bindings.md) | ts-rs and a hand-rolled command table instead of tauri-specta |
| [0008](0008-session-index.md) | Persistent session index keyed by file stamp |
| [0009](0009-trash.md) | File-based trash for destructive actions |
| [0010](0010-declarative-plugins.md) | Declarative, data-only plugins and apps |
| [0011](0011-update-rollback.md) | Keep the previous version for rollback; no delta updates |
| [0012](0012-converter-fed-usage.md) | Protocol converters feed the usage collector directly |
| [0013](0013-streamed-request-bodies.md) | Borrowed request bodies, parsed from frames and serialized in chunks |
| [0014](0014-shared-config-ownership.md) | Writing into files CC Switch does not own (ownership records, in-place edits, no shared secrets) |
| [0015](0015-live-overlay-and-launcher.md) | Live-config overlay for agent settings; unswitched CLI launcher |
| [0016](0016-route-planning-and-provider-transport.md) | One route planner, per-provider transport, and scanned prompts |
| [0017](0017-project-pins-and-agent-libraries.md) | Per-project provider pins (recorded keys, proxy rules) and file-based agent libraries |
| [0018](0018-request-scoped-budgets-and-status-line.md) | Request-scoped budgets, rolling windows and the Claude Code status line |
| [0019](0019-otlp-trace-export.md) | Hand-written OTLP/HTTP JSON trace export, recorded per attempt |
| [0020](0020-passthrough-routes.md) | Passthrough routes (per provider) for additive and declarative apps |
| [0021](0021-sync-scope-team-policies-and-folder-sync.md) | Sync of routing rules, proxy hooks and prompt history; team policies, in-app signing and folder sync |
| [0022](0022-signed-catalog-plugins-and-declarative-extras.md) | Signed catalog plugins, usage-script templates, declarative prompts, skills and sessions |
| [0023](0023-local-api-v2-events-and-reference.md) | Local API v2: event subscriptions on the API connection, one method description generating the reference |
| [0024](0024-remote-companion.md) | Headless proxy, named client keys, web dashboard and remote CLI |
| [0025](0025-latency-day-cache.md) | Exact latency percentiles from a per-day cache of the log (QA-07) |
| [0026](0026-owner-gated-activation.md) | Owner-gated activation: dormant-until-secret jobs, verify before publish, recorded evidence |
| [0027](0027-typed-ipc-returns-and-coded-errors.md) | Every command returns a generated type; user-facing errors are coded and translated in the UI (CA-09, QA-04) |
| [0028](0028-test-gates-coverage-fuzzing-visual-e2e.md) | Test gates: Rust coverage, invariant-checking fuzz targets, visual snapshots, quarantined desktop E2E (QA-01, QA-03, CA-10, CA-11) |
