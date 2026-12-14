# Implementation status

Branch `claude/jolly-goodall-52wq8q`, from roadmap commit `f0331f6` to `613ec97`. Every ticket has at least one commit; tickets marked **partial** have a remainder listed below.

| Ticket                          | Status  | Commits                       | Title                                                                                        |
| ------------------------------- | ------- | ----------------------------- | -------------------------------------------------------------------------------------------- |
| [CCS-001](./tickets.md#ccs-001) | done    | `023dca9` `71d09b2` `e10bc7f` | Enforce backend test isolation: ban direct dirs::home_dir and share one TestHome guard       |
| [CCS-002](./tickets.md#ccs-002) | done    | `feec040`                     | Add an i18n integrity test to CI and add the 10 keys missing from every locale               |
| [CCS-003](./tickets.md#ccs-003) | done    | `219615d`                     | Fail tests on unmocked Tauri commands and add an invoke/generate_handler contract test       |
| [CCS-004](./tickets.md#ccs-004) | done    | `b9d74d0` `3cb2231`           | Build the renderer and Tauri app in PR CI rather than first building at release time         |
| [CCS-005](./tickets.md#ccs-005) | partial | `613ec97` `abb782e`           | Unify frontend toolchain: pin Node/pnpm, run Vitest on Vite 7, add coverage and ESLint       |
| [CCS-006](./tickets.md#ccs-006) | partial | `85f7bbc`                     | Scope release workflow token and keep signing secrets away from third-party build code       |
| [CCS-007](./tickets.md#ccs-007) | done    | `9f9d8a4`                     | Fail releases on version drift, missing signatures or an incomplete updater latest.json      |
| [CCS-008](./tickets.md#ccs-008) | done    | `8991bd4` `1b125ee` `b85e722` | Grant process:allow-exit so the database-upgrade Quit button can exit the app                |
| [CCS-009](./tickets.md#ccs-009) | done    | `fd8c472` `b43a768`           | Prevent backup restore from rotating away its own source and restoring an empty database     |
| [CCS-010](./tickets.md#ccs-010) | done    | `0f5c58b` `8d73182`           | Fix zip-slip in skill repo download and validate repo owner/name/branch                      |
| [CCS-011](./tickets.md#ccs-011) | done    | `da2e318`                     | Re-sync live app configs after restoring a DB backup to avoid cross-provider backfill        |
| [CCS-012](./tickets.md#ccs-012) | partial | `5a50de7`                     | Detect remote changes before auto-sync uploads instead of blindly overwriting the remote     |
| [CCS-013](./tickets.md#ccs-013) | done    | `8f0dd62` `04bbcc8`           | Parse Gemini settings.json as JSONC and stop resetting it to {} on parse errors              |
| [CCS-014](./tickets.md#ccs-014) | done    | `86cfe3e`                     | Stop Codex history migration from replacing rollout files Codex is appending to              |
| [CCS-015](./tickets.md#ccs-015) | done    | `90d5ea8`                     | Stop prompt saves and disables from wiping live CLAUDE.md/AGENTS.md without backfill         |
| [CCS-016](./tickets.md#ccs-016) | done    | `8d970b5`                     | Stop skill installs from deleting or silently adopting unmanaged SSOT directories            |
| [CCS-017](./tickets.md#ccs-017) | done    | `ea5100c`                     | Fix session tail reader losing all tail lines when the 16 KB window splits a UTF-8 char      |
| [CCS-018](./tickets.md#ccs-018) | done    | `8589672`                     | Make shell-rc env deletion line-precise, syntax-safe, newline-preserving and atomic          |
| [CCS-019](./tickets.md#ccs-019) | partial | `0a623b5`                     | Commit the current provider only after the live config write succeeds (switch/add/update)    |
| [CCS-020](./tickets.md#ccs-020) | partial | `6e89877`                     | Isolate per-app failures in sync_current_to_live and gate Claude Desktop by platform         |
| [CCS-021](./tickets.md#ccs-021) | done    | `a2bf81d`                     | Preserve in-app edits to taken-over Claude/Codex live configs on restore and hot switch      |
| [CCS-022](./tickets.md#ccs-022) | done    | `e952bcd`                     | Stop per-app failover config saves from overwriting takeover and auto-failover flags         |
| [CCS-023](./tickets.md#ccs-023) | partial | `afb92cc`                     | Authenticate local proxy callers and reject browser/DNS-rebinding requests                   |
| [CCS-024](./tickets.md#ccs-024) | partial | `18c2821`                     | Stop provider terminals from leaving API keys in world-readable temp files                   |
| [CCS-025](./tickets.md#ccs-025) | partial | `cdd7b12`                     | Unify deep-link intake: buffer cold-start links, dedupe macOS, stop logging raw URLs         |
| [CCS-026](./tickets.md#ccs-026) | done    | `005bfc8` `bf2b864`           | Show full MCP server specs and an always-on write warning in the deep-link confirmation      |
| [CCS-027](./tickets.md#ccs-027) | done    | `33d4d24` `5013a81`           | Honor the deep-link enabled flag for MCP/prompt imports and stop blanking prompt files       |
| [CCS-028](./tickets.md#ccs-028) | done    | `3ab84b8`                     | Reject CR/LF in Gemini .env values and control characters in deep-link parameters            |
| [CCS-029](./tickets.md#ccs-029) | done    | `6413270`                     | Treat MCP headers as a core field in Codex TOML conversion to stop logging tokens            |
| [CCS-030](./tickets.md#ccs-030) | partial | `c070575`                     | Freeze the effective app config dir at startup; stop runtime override refreshes              |
| [CCS-031](./tickets.md#ccs-031) | partial | `dad6932`                     | Keep backend-owned fields out of save_settings and merge under the settings lock             |
| [CCS-032](./tickets.md#ccs-032) | done    | `75bcdf0`                     | Write settings.json atomically and stop silently resetting it on parse errors                |
| [CCS-033](./tickets.md#ccs-033) | done    | `b129cf8`                     | Warn before binding the proxy to a non-loopback address and de-duplicate proxy-config toasts |
| [CCS-034](./tickets.md#ccs-034) | done    | `17e2f9b`                     | Sandbox usage scripts: CPU deadline, memory/stack limits, off-runtime execution, body cap    |
| [CCS-035](./tickets.md#ccs-035) | done    | `b744427`                     | Create secret-bearing live config and backup files with 0600 instead of the umask            |
| [CCS-036](./tickets.md#ccs-036) | done    | `2d18c83`                     | Harden config::atomic_write: no delete-before-rename on Windows, fsync, temp cleanup         |
| [CCS-037](./tickets.md#ccs-037) | done    | `39cbb2e`                     | Restrict SQL backup/sync import to expected statements; block ATTACH and triggers            |
| [CCS-038](./tickets.md#ccs-038) | done    | `f6c3aee`                     | Enforce a real request-body limit and header-read timeout on the local proxy                 |
| [CCS-039](./tickets.md#ccs-039) | done    | `6e9b782`                     | Keep device-local state out of sync (usage scan offsets, proxy flags, current project)       |
| [CCS-040](./tickets.md#ccs-040) | done    | `81140f6` `62db230`           | Release HalfOpen circuit-breaker permits when a forwarding attempt is cancelled              |
| [CCS-041](./tickets.md#ccs-041) | done    | `8964313`                     | Preserve upstream status semantics and headers when relaying failures to clients             |
| [CCS-042](./tickets.md#ccs-042) | done    | `33c9e7b`                     | Apply first-byte, connect and body timeouts consistently on the hyper raw transport          |
| [CCS-043](./tickets.md#ccs-043) | done    | `71d09b2` `4288d54`           | Honor system proxy settings on the hyper raw transport like the reqwest client does          |
| [CCS-044](./tickets.md#ccs-044) | partial | `5b7ca3e`                     | Fix cost backfill over-billing cached input tokens for Grok Build rows                       |
| [CCS-045](./tickets.md#ccs-045) | done    | `ec1c321`                     | Normalize model IDs on save so custom prices with uppercase letters are matched              |
| [CCS-046](./tickets.md#ccs-046) | done    | `0639799`                     | Stop failing Codex chat streams on `error: null` chunks; port aggregator chunk hardening     |
| [CCS-047](./tickets.md#ccs-047) | done    | `b886bea` `9251047`           | Handle JSON bodies and an unterminated final SSE frame on the Codex chat stream path         |
| [CCS-048](./tickets.md#ccs-048) | done    | `df43a7f`                     | Convert structured function_call_output content instead of JSON-stringifying it              |
| [CCS-049](./tickets.md#ccs-049) | done    | `775062a`                     | Stop Gemini shadow replay from overwriting client assistant turns by position or name        |
| [CCS-050](./tickets.md#ccs-050) | done    | `7ac8b3a`                     | Fix tool_result, image and document conversion in the Anthropic→Chat transform               |
| [CCS-051](./tickets.md#ccs-051) | done    | `269a234`                     | Report mid-stream errors and unfinished streams in the OpenAI→Anthropic SSE converter        |
| [CCS-052](./tickets.md#ccs-052) | done    | `8ec8942`                     | Stop stripping underscore-prefixed keys inside tool-call arguments and schema values         |
| [CCS-053](./tickets.md#ccs-053) | done    | `fb7a733`                     | Handle response.incomplete, error and data-only events in the Responses SSE aggregator       |
| [CCS-054](./tickets.md#ccs-054) | done    | `5a5b9f4`                     | Treat empty upstream message ids as missing so usage rows stop overwriting each other        |
| [CCS-055](./tickets.md#ccs-055) | done    | `d5f61b6`                     | Stop quit cleanup from copying Claude's retries/timeouts onto every app's proxy_config       |
| [CCS-056](./tickets.md#ccs-056) | partial | `a0f2e9f`                     | Stop re-seeding deleted built-in model prices on every pricing read and startup              |
| [CCS-057](./tickets.md#ccs-057) | done    | `e650607`                     | Fix Chat-to-Responses termination: empty [DONE] streams, truncated tools, content_filter     |
| [CCS-058](./tickets.md#ccs-058) | done    | `674bed2`                     | Report truncated, errored and malformed Gemini streams instead of a fake end_turn            |
| [CCS-059](./tickets.md#ccs-059) | done    | `09eab14`                     | Drop the outer RwLock write guard on CopilotAuthManager so login can't stall proxying        |
| [CCS-060](./tickets.md#ccs-060) | done    | `cf2bf4d`                     | Bound Codex OAuth token calls with timeouts and stop holding the state write lock            |
| [CCS-061](./tickets.md#ccs-061) | partial | `6f850ba`                     | Fix MCP import transport inference: Codex url-only servers are skipped, then deleted         |
| [CCS-062](./tickets.md#ccs-062) | done    | `59bac00`                     | Stop Gemini MCP sync from overwriting every server's timeout with 60 s                       |
| [CCS-063](./tickets.md#ccs-063) | done    | `9a5abf9`                     | Make MCP delete/upsert best-effort per app and stop orphaning live entries on failure        |
| [CCS-064](./tickets.md#ccs-064) | done    | `6655179`                     | Preserve OpenCode/Hermes per-server fields and enabled:false across MCP sync and toggle      |
| [CCS-065](./tickets.md#ccs-065) | done    | `bf09d64`                     | Fix OMO custom agent/category rows vanishing on first edit                                   |
| [CCS-066](./tickets.md#ccs-066) | done    | `6091dac`                     | Stop Grok Build form from discarding or reformatting the user's raw config.toml              |
| [CCS-067](./tickets.md#ccs-067) | done    | `34b019d`                     | Block Codex/Gemini save on invalid JSON instead of silently re-saving the stale config       |
| [CCS-068](./tickets.md#ccs-068) | done    | `06b5282`                     | Give the Claude common-config modal a draft; persist only on Save and make Cancel revert     |
| [CCS-069](./tickets.md#ccs-069) | done    | `1b8fcc2`                     | Stop Claude structured field edits from overwriting raw JSON edits (stale snapshots)         |
| [CCS-070](./tickets.md#ccs-070) | partial | `8c0c76a`                     | Fix protocol-specific base-URL paths in OpenCode, OpenClaw and Hermes presets                |
| [CCS-071](./tickets.md#ccs-071) | partial | `046b51b`                     | Make FullScreenPanel stack-aware so Escape and scroll lock affect only the top panel         |
| [CCS-072](./tickets.md#ccs-072) | done    | `33d4d24` `73800ea`           | Detect conflicting same-ID MCP specs on import and deep link instead of overwriting          |
| [CCS-073](./tickets.md#ccs-073) | done    | `23be53f`                     | Make Codex history migrations skip failing files instead of aborting the whole run           |
| [CCS-074](./tickets.md#ccs-074) | done    | `c9d0b6f`                     | Normalize curly quotes only when they break TOML parsing, not inside string values           |
| [CCS-075](./tickets.md#ccs-075) | done    | `9bf1829`                     | Persist preset partner metadata (isPartner, partnerPromotionKey) without draft endpoints     |
| [CCS-076](./tickets.md#ccs-076) | done    | `0476026`                     | Reset preset-scoped state on preset switch (apiFormat, key field, full URL, endpoints)       |
| [CCS-077](./tickets.md#ccs-077) | done    | `683a327`                     | Localize provider-form validation messages and add the two missing i18n keys                 |
| [CCS-078](./tickets.md#ccs-078) | done    | `83e87ee`                     | Correct OpenClaw preset costs (~1000x too low) and the Bedrock Haiku model id/pricing        |
| [CCS-079](./tickets.md#ccs-079) | done    | `8a57999`                     | Keep monochrome provider icons visible in dark mode (#000000 on currentColor SVGs)           |
| [CCS-080](./tickets.md#ccs-080) | done    | `6d08929`                     | Keep cwd, unknown fields and the server ID when applying the MCP wizard in edit mode         |
| [CCS-081](./tickets.md#ccs-081) | done    | `b415b95`                     | Report skill update-check failures instead of claiming all skills are up to date             |
| [CCS-082](./tickets.md#ccs-082) | done    | `e880d4d`                     | Normalize Tauri invoke rejections into Error objects so failure toasts are never blank       |
| [CCS-083](./tickets.md#ccs-083) | done    | `c7d728f`                     | Fix cloud-sync enabled-state mismatch that makes Upload fail with a generic error            |
| [CCS-084](./tickets.md#ccs-084) | done    | `b8e25cb`                     | Let profiles record 'no active prompt' so applying a project disables the old prompt         |
| [CCS-085](./tickets.md#ccs-085) | done    | `92f6e6d`                     | Build S3 keys from encoded segments, sign the same path, and handle AWS China endpoints      |
| [CCS-086](./tickets.md#ccs-086) | partial | `bd40a4c` `fc8e7bd`           | Add a mock-upstream integration harness for the forwarder retry loop and transports          |
| [CCS-087](./tickets.md#ccs-087) | done    | `90caf19`                     | Add tests for quit restore, crash recovery, Gemini takeover and failover enablement          |
| [CCS-088](./tickets.md#ccs-088) | done    | `1615eae`                     | Add parser and transport tests for subscription.rs (1 test) and balance.rs (0 tests)         |
| [CCS-089](./tickets.md#ccs-089) | done    | `c95d537`                     | Add catalog-wide invariant tests for all provider preset catalogs                            |
| [CCS-090](./tickets.md#ccs-090) | done    | `d1d82ab`                     | Stamp fresh databases at SCHEMA_VERSION and test schema equivalence with upgrades            |
| [CCS-091](./tickets.md#ccs-091) | done    | `9d52225`                     | Split services/proxy.rs (7,215 lines) into a services/proxy/ module tree                     |
| [CCS-092](./tickets.md#ccs-092) | done    | `7018705`                     | Split forward_with_retry_inner into an attempt state machine with single bookkeeping         |
| [CCS-093](./tickets.md#ccs-093) | done    | `ef6ffb7`                     | Extract a shared Anthropic SSE writer and finish/usage mappers for all converters            |
| [CCS-094](./tickets.md#ccs-094) | done    | `ffd4882`                     | Introduce an McpTarget trait and project MCP with one read and one write per app             |
| [CCS-095](./tickets.md#ccs-095) | done    | `4b34ad3`                     | Split schema.rs into DDL, per-version migration modules and pricing seed data                |
| [CCS-096](./tickets.md#ccs-096) | done    | `df5c3d8`                     | Introduce a query-key registry and shared invalidation helpers for the data layer            |
| [CCS-097](./tickets.md#ccs-097) | done    | `e3f2d36`                     | Decompose App.tsx and replace scattered app checks with a capability map                     |
| [CCS-098](./tickets.md#ccs-098) | done    | `ce8c6a9` `80c375d`           | Split ProviderFormFull into per-app editors and stop mounting other apps' hooks/queries      |
| [CCS-099](./tickets.md#ccs-099) | done    | `ed179d5`                     | Split lib.rs run() into bootstrap modules with table-driven startup imports                  |
| [CCS-100](./tickets.md#ccs-100) | done    | `c9f9a60`                     | Delete dead response_handler.rs, ProxySession and unused usage parsers                       |

## Partial: what remains

- **CCS-005**: ESLint runs with no-explicit-any off (~230 uses) and 13 hook-dependency warnings; tightening is follow-up work.
- **CCS-006**: Not exercised on a real tagged release; AppImage bundling untested here (download blocked).
- **CCS-012**: If-Match on manifest upload not sent (some servers reject it).
- **CCS-019**: Update of the current provider while proxy takeover is active still saves the row first (unchanged).
- **CCS-020**: Optional UI disabling of Claude Desktop on unsupported platforms not done; backend rejects it.
- **CCS-023**: No OpenCode takeover path exists; Gemini ?key= tokens and a configurable Origin allowlist not added.
- **CCS-024**: Manual check in a real macOS/Linux terminal not done (script behaviour is tested with sh).
- **CCS-025**: Real cold-start launches on Windows/macOS/Linux not verified.
- **CCS-030**: Getter still returns the configured path only; {configured, effective, exists} API not added.
- **CCS-031**: Manual check (tray switch with Settings open) needs the running app.
- **CCS-044**: Rows already over-billed are not re-priced.
- **CCS-056**: Built-in prices deleted before upgrading reappear once (no prior record of deletions).
- **CCS-061**: Unmanaged live Codex/Grok servers are logged before a switch, not auto-imported.
- **CCS-070**: Codex Unity2.ai/FennoAI base paths unverified; Kimi coding-plan User-Agent not added.
- **CCS-071**: No full focus trap (would need a new dependency).
- **CCS-086**: "Removing any release_permit_neutral fails a test" is impossible by design (RAII guard releases on drop).

## Behaviour decisions to confirm

- **CCS-052**: Should values under request `metadata` also be exempt from underscore-key stripping? Currently still stripped (an existing test expects it).
- **CCS-039**: `global_proxy_url` still syncs across devices. Keep, or make it device-local?
- **CCS-048**: Images in tool output are always forwarded as a follow-up user message (text-only providers rely on existing media filtering).
- **CCS-021**: On a failed proxy hot switch the captured in-app edits are saved before rollback so they are not lost.
- **CCS-083**: Switching WebDAV→S3 re-enables a previously saved S3 config (symmetric with S3→WebDAV).
- **CCS-026**: MCP deep links without `enabled=true` now import disabled (manuals updated).

## Follow-ups found during implementation

- Tightening ESLint (`no-explicit-any`, exhaustive-deps warnings).
- `ProviderCard`/`ProviderActions` still compute additive mode locally instead of `APP_CAPABILITIES`.
- Unused hooks `useStartProxyServer`/`useStopProxyServer`.
- Proxy caller token is device-local, but a DB restore from another device still needs takeover to re-run (happens on next launch).
- Codex history migration status is in-memory only (covers runs since app start).
