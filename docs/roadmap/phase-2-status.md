# Phase 2 implementation status

_Tickets: [phase-2-tickets.md](./phase-2-tickets.md). Generated from `git log 74c23da..HEAD` on branch `claude/jolly-goodall-52wq8q`._

**82 done · 18 partial · 0 not done.** Each ticket landed as one commit with a regression test; "(fix)" commits are follow-ups from the read-only review of each lane.

## How it was done

- Four parallel lanes in git worktrees: proxy/transforms, sync/backup/settings, live-config/integrations, frontend.
- Before each merge the lane was rebased onto the integration branch and the full gates ran: `cargo fmt --check`, `cargo clippy --all-targets --locked -D warnings`, `cargo test --no-fail-fast`, `pnpm typecheck`, `pnpm lint`, `pnpm format:check`, `pnpm test:unit`. Merges were fast-forward only.
- After each lane merged, a separate read-only reviewer checked its commits; must-fix and should-fix findings were fixed in follow-up commits before the phase closed.

## Final gates

Run on the final branch head (the last lane merge was a fast-forward of the gated tree):

- `cargo fmt --check`: clean
- `cargo clippy --all-targets --locked -- -D warnings`: clean
- `cargo test --no-fail-fast --locked`: 15 test binaries, 2,870 passed, 0 failed, 2 ignored (phase start: 2,402 lib tests)
- `pnpm typecheck`: clean
- `pnpm lint`: 0 errors, 11 warnings (phase start: 13)
- `pnpm format:check`: clean
- `pnpm test:unit`: 144 files, 4,029 tests passed (phase start: 3,852)

## Tickets

| ID | Title | P | Status | Commits | Notes / remaining |
|---|---|---|---|---|---|
| CCS-101 | Resolve Codex base_url from the active model_provider, not the first text match | P1 | done | `3dc7e4439` |  |
| CCS-102 | A corrupt settings.json (CCS-032 write block) makes every provider switch, hot switch and failover fail, and the only reset is a dismissible startup toast | P1 | done | `baccb15e1`, `3a111375f` (fix) |  |
| CCS-103 | Restoring a .db backup overwrites device-local proxy state; on the next launch stale proxy_live_backup rows are written over the live CLI configs | P1 | done | `16386a28a`, `c9a39a4f5` (fix) |  |
| CCS-104 | Do not re-send a request via the hyper-util fallback after the raw write succeeded | P2 | done | `91a33d1a3` |  |
| CCS-105 | Classify rectifier-retry failures with categorize_proxy_error instead of a narrow match | P2 | done | `ea703d807` |  |
| CCS-106 | Use cumulative message_delta input when Anthropic server tools enlarge the context | P2 | done | `e3af853c0` | Recording web_search_requests (optional) not done. |
| CCS-107 | Send max_completion_tokens for GPT-5-family models in Chat transforms | P2 | done | `580df3e27` |  |
| CCS-108 | Strip billing header and route non-string enums to parametersJsonSchema for Gemini | P2 | done | `d18d6a6bb` |  |
| CCS-109 | Emit exactly one terminal event and never stream deltas into a closed reasoning item | P2 | done | `70c515cbc`, `f9e097827` (fix) |  |
| CCS-110 | Normalize replayed tool call ids to Anthropic's id pattern in the Codex bridge | P2 | done | `1a7f05ffe` |  |
| CCS-111 | Route only real SSE responses through stream converters | P2 | done | `c99d74437`, `afb09f55f` (fix) |  |
| CCS-112 | Replace lifetime error-rate counters with a sliding window in one atomic breaker state | P2 | done | `63a786a79`, `42d153487` (fix) | Breaker stats now count the sliding window, not lifetime totals. |
| CCS-113 | Tear down takeover per app under the switch lock and survive partial restore failures | P2 | done | `5d979f884` |  |
| CCS-114 | Unify failover enablement and circuit-reset failback behind one FailoverService | P2 | done | `20d9d53e1` |  |
| CCS-115 | Add TTLs, timeouts and 401 invalidation to Copilot model/endpoint/token caching | P2 | partial | `caeeece60` | A request that gets a 401 only invalidates the cached Copilot token; it is not retried with a fresh one. |
| CCS-116 | Parse OpenAI stream chunks leniently (function_call, refusal, reasoning variants) | P2 | done | `fb41ea09a` |  |
| CCS-117 | Keep distinct id-less Gemini function calls that arrive in separate stream chunks | P2 | partial | `f9d5684f1`, `036cc29eb` (fix) | A text-only cumulative Gemini stream cannot be told apart from an incremental one and is treated as incremental (two old fixtures were rewritten). |
| CCS-118 | Fix Gemini thoughtSignature replay: Part-level placement, fallback and session scoping | P2 | done | `a1f41639c` | The Gemini 3 signature fallback placeholder was not checked against current Google docs; configurable per provider without UI. |
| CCS-119 | Map Responses text.format (json_schema) to Chat response_format in the Codex bridge | P2 | done | `ed172e3de` |  |
| CCS-120 | Repair orphan tool outputs and unanswered tool calls before sending Chat requests | P2 | done | `074f55f2e` |  |
| CCS-121 | Pin unique response and tool-call ids instead of constant fallbacks in the Chat bridge | P2 | done | `83c90e334` |  |
| CCS-122 | Keep the converted stream alive during inline <think> buffering and keep-alive comments | P2 | done | `81fd85746` |  |
| CCS-123 | Strip bridge-owned reasoning envelopes before replaying history to native upstreams | P2 | partial | `889433312` | Envelope encode/decode not moved into reasoning_bridge. |
| CCS-124 | The caller token cannot be viewed, copied or rotated, so LAN, Docker and hand-configured clients can only use the proxy by turning authentication off | P2 | partial | `d28293d96` | The exposed-bind warning does not link to the new caller-token row. |
| CCS-125 | Serve per-request proxy config from an in-memory snapshot instead of SQLite reads | P2 | partial | `80df23d15`, `bbcec48db` (fix), `a0df7b093` (fix) | The access check still reads the caller token per request; the "<=3 DB statements per request" criterion was not measured. |
| CCS-126 | Expose live circuit-breaker state instead of the stub command and DB-only health | P2 | done | `cd16c9039`, `336406f8b` (fix) |  |
| CCS-127 | Reuse upstream connections on the header-case-preserving raw transport | P2 | done | `75bcc0088`, `6805939c9` (fix) | A request fully written to a pooled socket that the server resets is not retried (never re-sent by design); the shorter 20 s idle timeout narrows that window. |
| CCS-128 | Route coding-plan quota by the stored codingPlanProvider instead of re-sniffing base_url | P2 | done | `2e2271788` |  |
| CCS-129 | Read macOS Keychain credentials off the async runtime with a kill-on-timeout | P2 | done | `44ab41212` | Not run on macOS. |
| CCS-130 | Make Codex catalog template lookup tolerant of bad caches and stop console flashes | P2 | done | `16b2a50bf` | Windows-only lines not compiled here. |
| CCS-131 | Binary backup restore discards the per-install proxy caller token, so taken-over CLIs get 401 until takeover is re-run | P2 | done | `0cdc0ea3e` | Implemented by the live-config lane; merged into CCS-103's single preservation mechanism. |
| CCS-132 | After a sync conflict, auto-sync re-fetches the remote manifest and shows a warning toast on every later DB change | P2 | done | `3f9cf118b` |  |
| CCS-133 | JSONC writers (OpenCode, OpenClaw, Gemini settings/MCP) use umask permissions for files that hold API keys, a gap in CCS-035 | P2 | done | `067cdfafd` |  |
| CCS-134 | Warn on and gate plaintext-http WebDAV/S3 endpoints, including the Synology preset | P2 | done | `769f1170e` | Synology preset hint now recommends a DDNS hostname with a valid certificate; client-side encryption is a separate follow-up. |
| CCS-135 | Make env deletion effective: flag Unix process env as non-deletable, broadcast on Windows | P2 | done | `33e34e409` | Windows code not compiled or tested here. |
| CCS-136 | Validate and normalize MCP server specs in McpService before saving or syncing | P2 | done | `b881d43f0`, `67a017a27` (fix) |  |
| CCS-137 | CCS-012 remainder: auto-upload's check-then-upload is not atomic (no If-Match / conditional PUT) | P2 | done | `c6cd5989b` | A third device fetching between claim and commit can still race; closing it needs a protocol change (partly addressed by CCS-151). |
| CCS-138 | CCS-061 remainder: switching Codex/Grok Build drops MCP servers that were never imported, with only a log warning | P2 | done | `e242fd2ee`, `c08a7e17c` (fix) |  |
| CCS-139 | Run usage commands off the main thread and throttle dashboard refetch storms | P2 | partial | `40b63078d` | DataSourceBar mount/delete part not done. |
| CCS-140 | Disclose and gate deep-link provider side effects: usage script, extra env, activation | P2 | done | `f95d67db8`, `b85f245a1` (fix) |  |
| CCS-141 | Make skill storage migration two-phase and sync_to_app continue past failing skills | P2 | done | `9609c550a`, `b41e3a2ae` (fix) |  |
| CCS-142 | Let later reads upgrade session-usage rows (Claude in-flight snapshots, Gemini UPSERT) | P2 | done | `e430c3fae` |  |
| CCS-143 | Track session-usage sync by byte offset of complete lines, not line counts | P2 | done | `8a98e9b0a`, `d4b21303e` (fix) |  |
| CCS-144 | Run skill file ops and session-usage sync off the UI thread with a single-flight guard | P2 | done | `8d6bf78fc` |  |
| CCS-145 | Use the active Codex model_provider and keep inline config when importing deep links | P2 | partial | `77d6dc01f` | The deep-link confirmation dialog still previews the inline config, not the final config.toml (needs a backend preview command). |
| CCS-146 | Remove providers deleted by a restore from additive-mode live files | P2 | done | `a2ee72ee7` |  |
| CCS-147 | Stage SSOT skill writes atomically and extract them from the 3,150-line skill.rs | P2 | partial | `4f87328ca`, `2240f14f3` (fix) | Only the SSOT staging module was split out of skill.rs; model, sync, archive, discovery and backup code are still in it. |
| CCS-148 | Quote session-resume commands safely and reuse the cross-platform terminal launcher | P2 | done | `b8a8fa41e`, `0065b77d0` (fix) | Platform launch functions still live in commands/misc.rs behind one entry point; Windows/macOS not compiled here. |
| CCS-149 | Replace text-parsed usage error contract with structured errorKind/httpStatus fields | P2 | done | `a5910cc67`, `d252621be` (fix) |  |
| CCS-150 | Enable WAL and shorten global DB lock hold time on the proxy logging path | P2 | partial | `408cc3d33` | The proxy-side usage logger still runs on the async runtime; Codex/Gemini session importers are not batched. |
| CCS-151 | Make sync uploads atomic via content-addressed artifacts committed by the manifest | P2 | partial | `c35fd3dfc`, `477e08fd3` (fix) | Old v2 clients see "protocol version incompatible" until upgraded; no test against a real WebDAV/S3 server; orphaned artifacts from failed uploads are not swept. |
| CCS-152 | Fix inverted transient/auth classification of Codex OAuth and Copilot quota failures | P3 | done | `a0ee36a07`, `7f42c1b74` (fix) |  |
| CCS-153 | Stop fabricating 0 balance / 100% usage when vendor responses lack expected fields | P3 | done | `fc7bbd433` | Zhipu's documented fallback to 0 kept. |
| CCS-154 | Localize usage-script errors from the effective UI locale instead of a zh fallback | P3 | done | `6f4eece00` |  |
| CCS-155 | Clamp StreamCheckConfig server-side; remove unused batch check and write-only logs | P3 | done | `074c96b2e` |  |
| CCS-156 | Query StepFun international balance on api.stepfun.ai instead of the CN endpoint | P3 | done | `495cc360d` | Endpoint taken from StepFun's docs via search results (the docs page itself could not be fetched). |
| CCS-157 | Skip OpenClaw/Hermes section writes and backups when the section value is unchanged | P3 | done | `4ba102cc6` |  |
| CCS-158 | Keep the next section's comment banner when replacing a Hermes YAML section | P3 | done | `33749cbc7` |  |
| CCS-159 | Unwrap Windows `cmd /c` on Claude MCP import so stored specs stay cross-platform | P3 | done | `3ffa5319f` | Windows paths not compiled here. |
| CCS-160 | Route claude_plugin config.json writes through shared helpers and stop clobbering files | P3 | done | `7cd89371f` |  |
| CCS-161 | CCS-056 remainder: built-in prices deleted before the upgrade reappear once | P3 | done | `95a88db60` |  |
| CCS-162 | webdav_sync_save_settings and s3_sync_save_settings still read-modify-write sync settings outside the settings lock | P3 | done | `270029c2d` |  |
| CCS-163 | Show rollup data in single-day trends and use a DST-safe local-midnight helper | P3 | done | `8dd08c086` |  |
| CCS-164 | Make tray switch/Auto clicks report failures, roll back flags and resync the menu | P2 | partial | `6c5f80634` | No OS-level notification; the Auto-mode rollback is not unit-tested (needs a running proxy). |
| CCS-165 | Run CLI version probes off async workers with timeouts; fetch only npm dist-tags | P2 | partial | `97f447c0d` | Windows code paths not compiled here; the About section still calls once per tool. |
| CCS-166 | Persist 'Not set' for the OpenClaw default primary model instead of keeping the old one | P2 | done | `a6f76578a` |  |
| CCS-167 | Add Hermes to the session provider filter and derive options from one app registry | P2 | done | `0c2649b69` |  |
| CCS-168 | Run live-config sync when only the Hermes config directory changes | P2 | done | `501f86d93` |  |
| CCS-169 | Handle failures of Remove-from-config and Delete in the provider confirm dialog | P2 | partial | `e211dd217`, `7c982be1d` (fix) | Optional: remove-from-live was not moved into a useProviderActions mutation. |
| CCS-170 | Localize hard-coded Chinese names in Gemini, universal and coding-plan presets | P2 | done | `59e0feae5`, `9a32130d6` (fix) |  |
| CCS-171 | Restore direct model list when Claude Desktop model mapping is toggled back off | P2 | done | `68be22ece`, `cf30db749` (fix) |  |
| CCS-172 | Reject duplicate OpenCode model IDs and option keys instead of silently overwriting | P2 | done | `4571b2f54` |  |
| CCS-173 | Allow saving model prices with more than 4 decimals in PricingEditModal | P2 | done | `61cf3c449` | Review suggestion to compare raw ids was rejected: the backend stores the normalized id. |
| CCS-174 | Show error and retry in CopilotQuotaFooter instead of hiding it on query failure | P2 | done | `adfebad92`, `ea8e118f5` (fix) |  |
| CCS-175 | Fix AppImage autostart and deep-link handler paths; reconcile launch-on-startup | P2 | partial | `4b73f37d6`, `d380c2aa3` (fix) | Not checked with a real AppImage and desktop session; macOS and Windows unchanged. |
| CCS-176 | Call the latest onChange in JsonEditor/MarkdownEditor and reconfigure via compartments | P2 | done | `3250b8ae6` |  |
| CCS-177 | Fix TS/Rust contract drift: unpersisted autoSyncConfirmed, missing update notes | P2 | done | `1bd415470` | ts-rs code generation not done. |
| CCS-178 | CCS-019 remainder: editing the current provider during proxy takeover saves the DB row before the live backup and live write | P2 | done | `658137f1d` |  |
| CCS-179 | Sync <html lang> with the UI language and unify language/locale mapping helpers | P2 | done | `42ce78677` | src/index.html keeps lang="zh-CN" until JS updates it. |
| CCS-180 | Route universal-provider sync and delete through ProviderService current-provider rules | P2 | done | `d211c3cde`, `54be0abba` (fix) |  |
| CCS-181 | Preserve unknown or unparseable provider meta instead of defaulting and re-saving it | P2 | done | `f1cede1a6` |  |
| CCS-182 | Keep Add Provider form state across tab switches and confirm before discarding edits | P2 | done | `7a2aee86d`, `8b1e56eab` (fix) | Click-to-dirty is opt-in via data-marks-dirty. |
| CCS-183 | Expose Grok Build failover settings and derive proxy app lists from one registry | P2 | done | `d94defd1c` |  |
| CCS-184 | Keep AboutSection install/update locks alive across remounts to block concurrent runs | P2 | done | `8cd0a4b14` | ToolCard/useToolLifecycle extraction not done. |
| CCS-185 | Move blocking commands off the UI thread and periodic sync loops off async workers | P2 | partial | `bd88ff286`, `8b9c3014e` (fix) | The block_on inside switch() remains; 79 existing synchronous commands are allowlisted by the new guard test. |
| CCS-186 | Block deep-link import when config merge fails instead of offering a doomed Import | P3 | done | `2b3ee1f31` | The deep-link parser still accepts configUrl; the UI blocks the import. |
| CCS-187 | Silence cancelled-export toast and stop reusing selectFileFailed for unrelated errors | P3 | done | `9428ff0ae` |  |
| CCS-188 | Startup sweep deletes any 24-hour-old claude_*.json in the shared system temp dir | P3 | done | `77dc3db7e` |  |
| CCS-189 | Each reload of a corrupt settings.json writes another .corrupt-<ts> copy | P3 | done | `0f81b0b43` |  |
| CCS-190 | Provider launcher script interpolates paths into double-quoted trap and echo lines instead of single-quoting them | P3 | done | `ddf437ba4` |  |
| CCS-191 | Keep credentials out of Gemini/OpenCode/OpenClaw common-config snippets | P3 | done | `ec0d3579e`, `719fd333e` (fix) |  |
| CCS-192 | Align @tauri-apps npm packages with Tauri crates before CLI mismatch check fails builds | P2 | done | `95d7340d5`, `812327a54` (fix) | Paired Dependabot bumps are documented as manual. |
| CCS-193 | Test that rollup_and_prune preserves every dashboard aggregate across the cutoff | P2 | done | `e0f0a8b5c` |  |
| CCS-194 | Add unit tests for config-transforming form hooks and an extracted submit/meta builder | P2 | done | `0662af8d4` |  |
| CCS-195 | Add a Responses stream conformance checker and history-store eviction tests | P2 | done | `6b49ccd1f` |  |
| CCS-196 | Add protocol-contract validators to all Responses/Anthropic stream converter tests | P2 | done | `fcee8be43` |  |
| CCS-197 | Return structured key-based command errors and resolve backend locale in one place | P2 | partial | `877d869ab`, `1d75958ae` (fix) | Structured CommandError and a single locale resolver are in place, but only 4 commands are converted (~200 still return strings). |
| CCS-198 | Split UsageScriptModal into a template registry and drop stale credentials on switch | P2 | done | `236feab92` | No separate TestResultPanel; test results are still toasts. |
| CCS-199 | Introduce a single vendor registry and stable preset ids shared by all 7 preset catalogs | P2 | partial | `c79a56fb1`, `26b2a1775` (fix) | 60 vendors moved to the registry; DeepSeek, Bailian, Kimi, StepFun, ModelScope, BaiLing, DMXAPI and OpenRouter differ between catalogs and need a decision on the correct values. |
| CCS-200 | Split forward() into stages and a table-driven header policy that strips identity headers | P2 | partial | `175bcdbdd`, `9577c2111` (fix) | Header policy and identity-header gating done; splitting forward() into stages and a shared Copilot/Codex OAuth token source are not done. |

## Decisions for the maintainers

- **Unknown system locale default (CCS-179, CCS-197):** both the frontend and the backend still fall back to Chinese for an unrecognised OS locale. Switching to English is a product decision.
- **Relay session headers (CCS-200):** `session_id`, `conversation_id` and `x-client-request-id` are still forwarded to third-party relays (they may rely on them for cache affinity). The ticket listed them for stripping.
- **Text-only cumulative Gemini relays (CCS-117):** now treated as incremental; a relay that re-sends whole text would show duplicated text.
- **Vendor value drift (CCS-199):** which apiKeyUrl/icon/category is correct for the 8 vendors that differ between catalogs.
- **StepFun international currency (CCS-156):** assumed USD when the response has no currency field.

## Not verified in this environment

- Windows and macOS code paths (CCS-129, 130, 135, 148, 159, 165, 175) were not compiled or run; only Linux targets were available.
- No test against real WebDAV/S3 servers (CCS-137, 151) or a real AppImage desktop session (CCS-175).

## Follow-up in phase 3

_Added when phase 3 closed. Whether each follow-up is complete is recorded in [phase-3-status.md](./phase-3-status.md)._

- **Partial tickets picked up by phase 3:**
  - CCS-115 → CCS-224: a Copilot 401 is now retried once with a freshly exchanged token.
  - CCS-117 → CCS-206: text-only Gemini streams that repeat the whole text are detected, which also settles the CCS-117 decision item above.
  - CCS-124 → CCS-295: the exposed-bind warning leads to the caller-token row.
  - CCS-125 → CCS-208: the access guard no longer reads SQLite on each request.
  - CCS-150 → CCS-209: usage logs are written off the async workers.
  - CCS-151 → CCS-225 and CCS-283: artifacts left by failed uploads are swept, live WebDAV/S3 tests were added, and the incompatible-version message shows the real protocol version.
  - CCS-165 → CCS-261: the install/update path has subprocess timeouts.
- **Windows and macOS:** partway through phase 3, the merge gates began to run Windows (GNU target) and macOS clippy checks. The first run found four build breaks from phases 1 and 2, fixed in `ccfc258e4` and `91097ff62`. The code is now compiled and linted for both systems, but it has still not been run on either.
