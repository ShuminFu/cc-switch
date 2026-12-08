# Backlog — reviewed and accepted, deferred past v3.19

These 139 tickets survived cross-review but fell below the 80-ticket cut (lower value per effort, mostly P3, or depending on deferred work). They keep their full reviewed text so a later phase can pick them up directly. Line numbers refer to commit `8e8ebd9`.

The last section, [Follow-ups found during implementation](#follow-ups-found-during-implementation), adds 33 verified open items (FU-46..FU-78) that came up while the 80 tickets were implemented, reviewed and audited (see [STATUS.md](STATUS.md)). Their line numbers refer to `58aa20e`.

Sections: [Deferred tickets](#deferred-tickets), [Merged during selection](#merged-during-selection), [Rejected during review](#rejected-during-review), [Dropped carried items](#dropped-carried-items), [Follow-ups found during implementation](#follow-ups-found-during-implementation).

## Deferred tickets

| Ticket | Area | Type | Priority | Effort | Value | Title |
|---|---|---|---|---|---|---|
| [FU-05](#fu-05) | PROXYCORE | fix | P2 | S | 3 | Bind IPv6 and localhost listen addresses (parse an IpAddr, then build SocketAddr::new) |
| [PROXYCORE-04](#proxycore-04) | PROXYCORE | security | P2 | S | 3 | Redact URL credentials and proxy userinfo from proxy logs and error strings, and bound logged upstream bodies |
| [PROXYCORE-21](#proxycore-21) | PROXYCORE | fix | P2 | M | 3 | Pass upstream retry, rate-limit and request-id headers through on proxied error responses |
| [PROXYCORE-24](#proxycore-24) | PROXYCORE | fix | P3 | S | 3 | Reset an app's in-memory circuit breakers when its takeover is disabled while the proxy keeps running |
| [PROXYCORE-25](#proxycore-25) | PROXYCORE | feature | P3 | M | 3 | Show live circuit-breaker state and the next probe time in the health badge |
| [PROXYCORE-27](#proxycore-27) | PROXYCORE | feature | P3 | S | 3 | Add a "Reset circuit breaker" action to degraded or tripped providers in the failover queue |
| [PROXYCORE-31](#proxycore-31) | PROXYCORE | refactor | P3 | M | 3 | Extract upstream request-header construction from forward() into a pure, table-tested function |
| [FU-26](#fu-26) | PROXYCORE | security | P3 | S | 2 | Cap raw non-streaming 2xx upstream body reads |
| [FU-27](#fu-27) | PROXYCORE | fix | P3 | S | 2 | Base the circuit-breaker-reset recovery switch on the effective current provider and pass it as expected_current |
| [FU-28](#fu-28) | PROXYCORE | fix | P3 | S | 2 | Stop a stale HalfOpen permit from releasing the next HalfOpen cycle's probe slot (generation-tag the counter) |
| [FU-29](#fu-29) | PROXYCORE | test | P3 | S | 2 | Replace the proxy-area copies of test helpers with test_support (TempHome, MockUpstream, install_rustls_provider) |
| [PROXYCORE-08](#proxycore-08) | PROXYCORE | fix | P3 | S | 2 | Strip hop-by-hop and Connection-nominated request headers before forwarding upstream |
| [PROXYCORE-09](#proxycore-09) | PROXYCORE | refactor | P3 | S | 2 | Remove the unused update_proxy_config command and its non-transactional restart path |
| [PROXYCORE-10](#proxycore-10) | PROXYCORE | fix | P3 | S | 2 | Serialize ProxyService::start so concurrent starts cannot double-bind |
| [PROXYCORE-13](#proxycore-13) | PROXYCORE | perf | P3 | S | 2 | Cut per-key and per-message copies in upstream body preparation (filter, canonicalize, Copilot merge) |
| [PROXYCORE-14](#proxycore-14) | PROXYCORE | perf | P3 | S | 2 | Make the passthrough SSE inspector linear and bounded |
| [PROXYCORE-23](#proxycore-23) | PROXYCORE | fix | P3 | S | 2 | Close client connections after each response so header case is captured per request, and keep repeated header values |
| [PROXYCORE-26](#proxycore-26) | PROXYCORE | feature | P3 | S | 2 | Send Retry-After on the 503 returned when every queued provider's breaker is open |
| [PROXYCORE-28](#proxycore-28) | PROXYCORE | perf | P3 | M | 2 | Cut per-request SQLite work in provider selection and result recording |
| [PROXYCORE-29](#proxycore-29) | PROXYCORE | perf | P3 | S | 2 | Drop redundant deep copies of the request body in the Claude handler and the retry loop |
| [PROXYCORE-30](#proxycore-30) | PROXYCORE | fix | P3 | M | 2 | Stop following cross-origin redirects on forwarded requests and report upstream redirects as a clear 502 |
| [FU-08](#fu-08) | PROXYXFORM | fix | P2 | M | 3 | Unquote legacy Gemini env values in the proxy adapter, and make the Gemini .env editor parse and serialize like dotenv |
| [PROXYXFORM-07](#proxyxform-07) | PROXYXFORM | fix | P2 | M | 3 | Preserve typed tool-output content items (text/images) on the Codex Responses→Chat path |
| [PROXYXFORM-10](#proxyxform-10) | PROXYXFORM | fix | P2 | M | 3 | Normalize tool definitions and tool_choice for Chat / Responses / Gemini conversions |
| [PROXYXFORM-27](#proxyxform-27) | PROXYXFORM | feature | P2 | M | 3 | Surface Gemini thought summaries as Anthropic thinking blocks |
| [FU-32](#fu-32) | PROXYXFORM | fix | P3 | M | 3 | Move the Codex Chat→Responses inline &lt;think> handling onto InlineThinkSplitter |
| [FU-30](#fu-30) | PROXYXFORM | fix | P3 | S | 2 | Use the forwarder's Codex base_url resolver for chat-vs-responses, prompt-cache and reasoning routing |
| [FU-31](#fu-31) | PROXYXFORM | fix | P3 | S | 2 | Close blocks opened after the first finish_reason before emitting the deferred message_delta (Chat→Anthropic stream) |
| [FU-33](#fu-33) | PROXYXFORM | fix | P3 | S | 2 | Flush held-back Read tool arguments when response.completed arrives before the tool's done events (Responses→Anthropic) |
| [FU-34](#fu-34) | PROXYXFORM | fix | P3 | S | 2 | Drop non-default temperature/top_p for OpenAI reasoning models on Chat Completions and Responses upstreams |
| [PROXYXFORM-14](#proxyxform-14) | PROXYXFORM | refactor | P3 | S | 2 | Share one Anthropic SSE serializer across the three Anthropic-output converters and remove the inline format! sites |
| [PROXYXFORM-16](#proxyxform-16) | PROXYXFORM | perf | P3 | S | 2 | Remove redundant deep clones from the Gemini shadow-store and chunk paths |
| [PROXYXFORM-17](#proxyxform-17) | PROXYXFORM | security | P3 | M | 2 | Harden OAuth token stores: reuse the hardened atomic writer, serialize saves, redact secret Debug output |
| [PROXYXFORM-25](#proxyxform-25) | PROXYXFORM | perf | P3 | S | 2 | Skip JSON parsing of delta events in the Codex chat-history SSE recorder |
| [PROXYXFORM-28](#proxyxform-28) | PROXYXFORM | feature | P3 | S | 2 | Map Responses text.format json_schema to Chat response_format for OpenAI-family upstream models on the Codex→Chat path |
| [PROXYXFORM-30](#proxyxform-30) | PROXYXFORM | fix | P3 | S | 2 | Sanitize tool-call ids on the Responses→Anthropic paths like the Chat path |
| [PROXYXFORM-31](#proxyxform-31) | PROXYXFORM | refactor | P3 | M | 2 | Share the Chat finish_reason mapper and add Chat stream/non-stream parity tests |
| [PROXYXFORM-32](#proxyxform-32) | PROXYXFORM | test | P3 | M | 2 | Add chunk-boundary invariance tests for every streaming converter |
| [PROXYXFORM-24](#proxyxform-24) | PROXYXFORM | perf | P3 | S | 1 | Normalize tool schemas without cloning each subtree (std::mem::take in the recursive normalizers) |
| [CONFIG-24](#config-24) | CONFIG | fix | P2 | S | 3 | Remove Hermes provider fields the user deleted in cc-switch instead of re-adding them from config.yaml |
| [CONFIG-25](#config-25) | CONFIG | fix | P2 | M | 3 | Give the OpenCode writer a process-wide lock, a no-op skip, key-order preservation and pre-change backups |
| [CONFIG-18](#config-18) | CONFIG | refactor | P3 | M | 3 | Delete dead config code and dead commands, and share OpenClaw/Hermes backup rotation |
| [FU-12](#fu-12) | CONFIG | fix | P3 | S | 3 | Accept JSONC/BOM ~/.gemini/settings.json in live read, default import and Gemini MCP sync |
| [FU-13](#fu-13) | CONFIG | fix | P3 | S | 3 | Keep MCP headers stored under http_headers when exporting HTTP/SSE servers |
| [CONFIG-26](#config-26) | CONFIG | refactor | P3 | S | 2 | Load one provider by id instead of every provider in snippet extraction, usage queries and endpoint lookups |
| [CONFIG-27](#config-27) | CONFIG | perf | P3 | S | 2 | Skip byte-identical rewrites of credential-bearing live files and the Codex model catalog |
| [CONFIG-28](#config-28) | CONFIG | refactor | P3 | S | 2 | Retire the test-only ConfigService and port its sync tests to ProviderService::sync_current_to_live |
| [CONFIG-29](#config-29) | CONFIG | feature | P3 | M | 2 | List and restore OpenClaw and Hermes live-config backups from the app |
| [CONFIG-32](#config-32) | CONFIG | fix | P3 | S | 2 | Preserve the user's key order in Gemini settings.json by writing it through one order-preserving helper |
| [FU-14](#fu-14) | CONFIG | fix | P3 | S | 2 | Run the Codex bundled-template probe without a console window on Windows and kill its process group on timeout |
| [DATA-15](#data-15) | DATA | fix | P2 | S | 3 | Open external OpenCode/Hermes SQLite DBs through one helper with busy_timeout and no CREATE, and stop ignoring Hermes child-delete errors |
| [DATA-28](#data-28) | DATA | refactor | P3 | M | 3 | Extract one HTTP helper for balance and coding-plan queries with bounded bodies and truncated error text |
| [DATA-32](#data-32) | DATA | fix | P3 | M | 3 | Run all session-usage syncs through one serialized helper and report partial sync errors in the UI |
| [DATA-34](#data-34) | DATA | fix | P3 | S | 3 | Seed model pricing after SQL and cloud imports instead of on every pricing-list fetch |
| [FU-15](#fu-15) | DATA | fix | P3 | S | 3 | Do not re-import pruned history copied into branched or forked Claude sessions (forkedFrom entries) |
| [FU-17](#fu-17) | DATA | fix | P3 | S | 3 | Show the real JS exception text for usage-script errors instead of 'Exception generated by QuickJS' |
| [DATA-12](#data-12) | DATA | perf | P3 | S | 2 | Skip already-synced Claude JSONL lines without decoding them, and rescan truncated files safely |
| [DATA-22](#data-22) | DATA | security | P3 | S | 2 | Validate session source paths against provider roots before loading messages |
| [DATA-24](#data-24) | DATA | fix | P3 | S | 2 | Resolve local day starts in DST gaps instead of falling back to the current time |
| [DATA-25](#data-25) | DATA | test | P3 | S | 2 | Add a parity test between the insert-time and read-time proxy/session dedup predicates |
| [DATA-33](#data-33) | DATA | feature | P3 | M | 2 | Show what a database backup contains before restoring it |
| [FU-18](#fu-18) | DATA | test | P3 | S | 2 | Make periodic_maintenance_runs_even_when_auto_backup_disabled restore global settings and use a private test home |
| [SYNC-22](#sync-22) | SYNC | fix | P2 | S | 3 | Delete MCP servers from live configs before dropping the DB row, and keep the row for apps that failed |
| [SYNC-23](#sync-23) | SYNC | fix | P2 | S | 3 | Materialise skills imported from apps into every selected app and validate the imported directory name |
| [SYNC-24](#sync-24) | SYNC | fix | P2 | S | 3 | Refuse to upload a sync snapshot that other devices would reject on download |
| [SYNC-25](#sync-25) | SYNC | fix | P2 | M | 3 | Make skill storage migration all-or-nothing and report name conflicts instead of switching anyway |
| [SYNC-30](#sync-30) | SYNC | feature | P2 | M | 3 | Warn before updating a skill whose files differ from the installed version |
| [SYNC-31](#sync-31) | SYNC | feature | P2 | M | 3 | Add an explicit S3 addressing style, fix AWS China endpoints, and keep every working config's URLs unchanged |
| [SYNC-32](#sync-32) | SYNC | fix | P2 | S | 3 | Preserve the executable bit of skill files across sync and skill installs |
| [FU-43](#fu-43) | SYNC | i18n | P3 | S | 3 | Map INVALID_SKILL_DIRECTORY to a localized skills error and guard that every backend skill error code is mapped |
| [FU-40](#fu-40) | SYNC | docs | P3 | S | 2 | Add release notes for the auto-sync guard and S3 key changes, and fix the auto-sync description in the user manual |
| [FU-41](#fu-41) | SYNC | fix | P3 | M | 2 | Serialize SkillService SSOT mutations (commands, profile apply, tray) with the shared sync lock |
| [FU-44](#fu-44) | SYNC | docs | P3 | S | 2 | Fix the deep-link manual's MCP and prompt examples, document the import rules, and test the examples |
| [FU-45](#fu-45) | SYNC | refactor | P3 | M | 2 | Merge the WebDAV and S3 auto-sync workers into one generic worker |
| [SYNC-17](#sync-17) | SYNC | feature | P3 | S | 2 | Keep user-renamed DB backups out of automatic rotation and mark them in the list |
| [SYNC-27](#sync-27) | SYNC | perf | P3 | M | 2 | Update several skills from the same repo with one archive download |
| [SYNC-34](#sync-34) | SYNC | refactor | P3 | S | 2 | Replace the six copy-pasted MCP import wrappers with one generic path that skips no-op writes |
| [SHELL-31](#shell-31) | SHELL | fix | P2 | M | 3 | Treat a non-directory data-dir override as missing at startup, and validate changed overrides when they are saved |
| [FU-36](#fu-36) | SHELL | fix | P3 | S | 3 | Queue deep-link parse errors so the error toast survives cold start and lightweight mode, and drop the raw URL from the deeplink-error payload |
| [SHELL-11](#shell-11) | SHELL | perf | P3 | S | 3 | Route every tray rebuild through one coalesced, off-async-worker refresh_tray_menu |
| [SHELL-21](#shell-21) | SHELL | feature | P3 | S | 3 | Add an Open log folder button to the Log Management panel |
| [SHELL-22](#shell-22) | SHELL | feature | P3 | S | 3 | Re-check for app updates about every 12 hours while the app keeps running |
| [SHELL-23](#shell-23) | SHELL | feature | P3 | S | 3 | Support more Linux terminals (wezterm, foot, terminator, xterm, x-terminal-emulator), fix the xfce4-terminal flag, and list every supported terminal in the picker |
| [SHELL-32](#shell-32) | SHELL | fix | P3 | S | 3 | Restore the auto-failover flag and the tray check mark when a tray provider switch fails |
| [FU-37](#fu-37) | SHELL | fix | P3 | M | 2 | Route Restart now through restart_process and close the Windows-updater deep-link replay gap with a one-shot marker file |
| [FU-38](#fu-38) | SHELL | fix | P3 | S | 2 | Skip the Linux autostart self-heal in debug builds so tauri dev cannot repoint the user's login entry to target/debug |
| [FU-39](#fu-39) | SHELL | perf | P3 | S | 2 | Fall back to the npm packument only after an HTTP or body failure, not after a transport failure |
| [SHELL-17](#shell-17) | SHELL | refactor | P3 | S | 2 | Move tool version reporting (get_tool_versions, semver, registry fetch) into commands/misc/tool_versions.rs |
| [SHELL-18](#shell-18) | SHELL | refactor | P3 | M | 2 | Extract the startup import phase from the setup closure into a tested startup::imports module (table-driven MCP/OMO imports) |
| [SHELL-24](#shell-24) | SHELL | feature | P3 | S | 2 | Refuse to open a provider terminal for a provider that only works through local routing, and say why |
| [SHELL-25](#shell-25) | SHELL | perf | P3 | S | 2 | Load only the current provider when refreshing tray usage labels |
| [SHELL-26](#shell-26) | SHELL | perf | P3 | S | 2 | Fetch the registry version concurrently with the local version probe |
| [SHELL-28](#shell-28) | SHELL | fix | P3 | S | 2 | Stop the periodic background jobs from bursting missed ticks (e.g. after Windows sleep), using one tested periodic-loop helper |
| [SHELL-30](#shell-30) | SHELL | fix | P3 | S | 2 | Make the Linux autostart self-heal rewrite only the Exec= line, so an entry the desktop disabled stays disabled |
| [FEARCH-11](#fearch-11) | FEARCH | i18n | P2 | M | 3 | Localize provider-form and common-config JSON validation messages and delete dead schema files |
| [FEARCH-23](#fearch-23) | FEARCH | fix | P2 | S | 3 | Refresh OpenCode/OpenClaw live-id caches after adding or deleting a provider, through one shared invalidation helper |
| [FEARCH-32](#fearch-32) | FEARCH | fix | P2 | S | 3 | Extract provider duplication into a tested helper that keeps notes, localizes the copy suffix and handles add failures |
| [FEARCH-05](#fearch-05) | FEARCH | perf | P3 | M | 2 | Gate other apps' provider queries and common-config loaders in ProviderForm behind the active appId |
| [FEARCH-06](#fearch-06) | FEARCH | perf | P3 | M | 2 | Lazy-load secondary views and the provider dialogs to shrink the startup bundle |
| [FEARCH-12](#fearch-12) | FEARCH | fix | P3 | S | 2 | Make drag-sort optimistic with rollback and keep one provider comparator |
| [FEARCH-14](#fearch-14) | FEARCH | refactor | P3 | M | 2 | Extract ProviderForm's provider-meta assembly into a pure tested helper |
| [FEARCH-16](#fearch-16) | FEARCH | fix | P3 | S | 2 | Build Claude preset ids from the unfiltered preset index so hidden presets cannot shift endpoint and category lookups |
| [FEARCH-18](#fearch-18) | FEARCH | refactor | P3 | S | 2 | Type App.tsx's panel refs, drag-region styles and migration-result calls |
| [FEARCH-25](#fearch-25) | FEARCH | feature | P3 | S | 2 | Show the configured endpoint on OpenCode/OpenClaw/Hermes cards and let search match additive provider keys |
| [FEARCH-31](#fearch-31) | FEARCH | refactor | P3 | S | 2 | Use one proxy-takeover query and mutation in ProxyPanel and show app display names in proxy toasts |
| [FU-22](#fu-22) | FEARCH | refactor | P3 | S | 2 | Delete the dead is_proxy_running / is_live_takeover_active / get_request_detail IPC surface and its frontend wrappers |
| [FEUX-16](#feux-16) | FEUX | i18n | P2 | M | 3 | Format dates, numbers and relative times with the app UI language (usage + sessions + footers), and fix Japanese 億 |
| [FEUX-24](#feux-24) | FEUX | fix | P2 | S | 3 | Show one row per provider and app in the usage provider table (duplicate "default" rows, duplicate React keys) |
| [FEUX-18](#feux-18) | FEUX | feature | P3 | S | 3 | Add a search filter to the installed Skills and MCP server lists |
| [FEUX-26](#feux-26) | FEUX | fix | P3 | S | 3 | Stop the prompt list from flashing "Loading" on every toggle/save and stop unhandled rejections from the prompt switch |
| [FEUX-27](#feux-27) | FEUX | a11y | P3 | S | 3 | Expose per-app enable state and names on the MCP/Skills app toggle buttons |
| [FEUX-29](#feux-29) | FEUX | feature | P3 | S | 3 | Add "Copy conversation as Markdown" to the session detail pane |
| [FEUX-31](#feux-31) | FEUX | i18n | P3 | S | 3 | Use English plural forms for count messages ("1 skill", "Deleted 1 session") and guard new count strings |
| [FU-23](#fu-23) | FEUX | a11y | P3 | S | 3 | Make the daily-memory delete control a real keyboard-reachable button outside the row button |
| [FU-24](#fu-24) | FEUX | security | P3 | S | 3 | Show deep-link Claude config env keys and values in full instead of truncating them, and localize the Codex labels |
| [FEUX-32](#feux-32) | FEUX | test | P3 | S | 2 | Extract and test the usage date-range helpers, and fix the DST off-by-one in the 7d/14d/30d presets |
| [FEUX-34](#feux-34) | FEUX | perf | P3 | S | 2 | Replace nine copies of the dark-mode MutationObserver with useDarkMode so CodeMirror editors are built once |
| [FU-21](#fu-21) | FEUX | i18n | P3 | S | 2 | Translate the request log's Source column and guard every template-literal i18n key family |
| [FU-25](#fu-25) | FEUX | fix | P3 | M | 2 | Confirm before leaving the Hermes memory view with unsaved MEMORY.md/USER.md drafts |
| [DEVEX-07](#devex-07) | DEVEX | devex | P2 | M | 3 | Upgrade vitest to 3.2 so tests use the app's Vite, add coverage, and typecheck the config files |
| [DEVEX-10](#devex-10) | DEVEX | devex | P2 | M | 3 | Add the pnpm lint (ESLint) gate that CONTRIBUTING already promises |
| [DEVEX-11](#devex-11) | DEVEX | devex | P2 | M | 3 | Generate the updater latest.json with a tested script and fail the release on missing updater artifacts |
| [DEVEX-23](#devex-23) | DEVEX | perf | P2 | S | 3 | Build the Rust integration tests as one test binary with a per-run test home (land last) |
| [DEVEX-14](#devex-14) | DEVEX | test | P3 | M | 3 | Make unmocked Tauri commands fail loudly in tests and mock the remaining Tauri modules |
| [DEVEX-16](#devex-16) | DEVEX | docs | P3 | S | 3 | Fix contributor-facing drift in docs, the labeler, issue and PR templates, and stale config |
| [DEVEX-29](#devex-29) | DEVEX | test | P3 | S | 3 | Guard locale files against duplicate keys and key-order drift (and reorder zh-TW's codexConfig window) |
| [DEVEX-30](#devex-30) | DEVEX | test | P3 | S | 3 | Fail tests on React DOM-validity warnings and fix the switch nested in the pricing header button |
| [FU-19](#fu-19) | DEVEX | test | P3 | S | 3 | Extend the usedKeys guard to i18n keys held in data |
| [DEVEX-09](#devex-09) | DEVEX | devex | P3 | S | 2 | Extend Prettier to tests, release scripts and root config files |
| [DEVEX-15](#devex-15) | DEVEX | fix | P3 | S | 2 | Restore the main window's base settings (size, centering) in tauri.windows.conf.json |
| [DEVEX-17](#devex-17) | DEVEX | refactor | P3 | S | 2 | Remove the broken icon scripts and unused npm dependencies; guard icon metadata with a test |
| [DEVEX-22](#devex-22) | DEVEX | perf | P3 | S | 2 | Run the 42 DOM-free test files in the node environment instead of jsdom |
| [DEVEX-24](#devex-24) | DEVEX | security | P3 | M | 2 | Fail the release when an updater signature does not verify against the embedded public key |
| [DEVEX-26](#devex-26) | DEVEX | feature | P3 | S | 2 | Put the curated release-notes summary into latest.json and link the notes from the GitHub release |
| [DEVEX-27](#devex-27) | DEVEX | feature | P3 | S | 2 | Turn the About bug-report action into a pre-filled GitHub bug report (one button, merged with FEAT-08) |
| [DEVEX-28](#devex-28) | DEVEX | test | P3 | S | 2 | Stop the 8 sync command tests from leaking a fixed CC_SWITCH_TEST_HOME (shared TempHome guard) |
| [FU-20](#fu-20) | DEVEX | perf | P3 | S | 2 | Build only the .app bundle in the macOS release leg (stop building the discarded Tauri DMG) |
| [FEAT-07](#feat-07) | FEAT | feature | P3 | S | 2 | Copy a prompt to another app |
| [FEAT-10](#feat-10) | FEAT | feature | P3 | S | 2 | Add Mod+1…8 app switching and a Mod+N add-provider shortcut on the providers view |

**DEVEX-23** is deferred on purpose: it lists 23 landing-order dependencies across CONFIG, SYNC, SHELL, FEARCH and FEAT, so it can only be done after all of them have merged. Pick it up at the start of the next phase.

---

<a id="fu-05"></a>

### FU-05: Bind IPv6 and localhost listen addresses (parse an IpAddr, then build SocketAddr::new)
- **Origin**: follow-up FU-05
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/src/proxy/server.rs`
- **Problem**:
  - `ProxyServer::start` builds the socket address with
    `format!("{}:{}", self.config.listen_address, self.config.listen_port).parse()` (`server.rs:161-164`). Rust's
    `SocketAddr` parser accepts IPv6 only in brackets, so `::1`, `::` and `fe80::1` fail with
    `BindFailed("无效的地址: …")`; `localhost` fails too.
  - The UI accepts unbracketed IPv6 and saves it as typed (`src/components/proxy/listenAddress.ts:28-36,67-71`;
    `ProxyPanel.tsx:168-170` "IPv6 不做改写"), and its invalid-address toast offers `::1` as an example
    (`ProxyPanel.tsx:161-164`). The takeover URL builder already brackets IPv6 (`services/proxy.rs:1469-1495`), as does
    `claude_desktop_config.rs:1294-1306`, so the bind is the only broken step.
  - A user who saves `::1` passes UI validation, but the proxy never starts and every takeover fails until the address
    is changed back.
- **Proposed solution**: Add `fn listen_socket_addr(address: &str, port: u16) -> Result<SocketAddr, ProxyError>`: trim;
  map `localhost` (ASCII case-insensitive) to `127.0.0.1`; strip at most one pair of surrounding brackets; parse
  `IpAddr`; return `SocketAddr::new(ip, port)`; otherwise the existing `BindFailed("无效的地址: …")`. Use it in
  `start()`. Add a comment that on Windows `::` binds IPv6-only (takeover maps `::` to `[::1]`, so clients still
  connect). No change to the persisted value or the UI.
- **Acceptance criteria**:
  - `("::1", 15721)` → `[::1]:15721`; `"::"` → `[::]:p`; `"fe80::1"` and `"[::1]"` parse; `"127.0.0.1"` and
    `"0.0.0.0"` are unchanged; `"localhost"` → `127.0.0.1:p`; `"not-an-ip"` → `BindFailed`.
  - A server started with `::1` and port 0 reports `running == true` (skipped when the host has no IPv6 loopback).
- **Test plan**:
  - `server.rs`: `listen_socket_addr_accepts_ipv6_and_brackets`, `listen_socket_addr_maps_localhost`,
    `listen_socket_addr_rejects_garbage`; `#[serial]` `start_binds_ipv6_loopback`, which returns early if
    `std::net::TcpListener::bind("[::1]:0")` fails.
  - `cargo test --lib -- proxy::server`
- **Risks / compat**: None; addresses that bound before still bind identically.
- **Depends on**: none
- **Prior review notes**: Source: B19 implementation follow-up 1 and backlog "Follow-ups surfaced by review" item 1,
  verified at 83f6c07. `server.rs` is the only place the listen address becomes a socket address.
- **Review notes**:
  - Skeptic 2 confirmed: `"::1:15721".parse::<SocketAddr>()` fails, the UI saves unbracketed IPv6, and brackets or
    `localhost` can only come from hand-edited DB rows (the UI rejects brackets and rewrites localhost).
  - `fe80::1` parses but usually cannot bind without a scope id: assert parsing only.
  - Out of scope (cosmetic, FEUX/FEARCH): `ProxyToggle.tsx:52` shows `::1:15721` without brackets.
- **Verdict**: ACCEPT

---

<a id="proxycore-04"></a>

### PROXYCORE-04: Redact URL credentials and proxy userinfo from proxy logs and error strings, and bound logged upstream bodies
- **Origin**: backlog PROXYCORE-04
- **Type**: security
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/src/proxy/http_client.rs`, `src-tauri/src/proxy/forwarder.rs`, `src-tauri/src/proxy/hyper_client.rs`, `src-tauri/src/proxy/handlers.rs`
- **Problem**: The runtime log level comes from the DB log config, default `info` (`proxy/types.rs:354-360`, applied with
  `log::set_max_level` at `lib.rs:976`), and INFO lines are persisted to `cc-switch.log`. The last phase added
  `mask_url` (PROXYCORE-05, `http_client.rs:319`) and bounded `log_forward_error` (PROXYCORE-15), but these sites use
  neither:
  - **Full upstream URL at INFO on every request**: `log::info!("[{tag}] >>> 请求 URL: {url} (model={request_model})");`
    (`forwarder.rs:2020`). The query string is kept. A base URL or client endpoint that carries `?key=…`/`?token=…`
    (merged verbatim by `gemini_url::merge_queries`, `gemini_url.rs:266-279`) or `user:pass@` userinfo lands in the log
    file.
  - **reqwest error strings embed the URL**: `map_reqwest_send_error` (`forwarder.rs:3170-3178`) uses
    `error.to_string()`, and reqwest 0.12's Display appends `for url (…)`. The string flows into `status.last_error`,
    provider health (`record_result(…, Some(e.to_string()))`) and the request-log DB. The reqwest arms of
    `ProxyResponse::bytes()` (`hyper_client.rs:253-255`) and `bytes_stream()` (`:296-299`) do the same with body-read
    errors.
  - `ProxyError::ForwardFailed(format!("Invalid URL '{url}': {e}"))` (`forwarder.rs:2097`) puts the full URL into an
    error that is logged and returned to the client (rare: only when `http::Uri` cannot parse the built URL).
  - **Proxy userinfo at DEBUG**: `"[HyperClient] Sending request: uri={uri}, … proxy={:?}"` (`hyper_client.rs:347-353`).
    The proxy URL can contain `user:pass@`.
  - **Five unbounded upstream-body ERROR logs** of model output: `handlers.rs:575`, `:580`, `:1142`, `:1147`, `:1302`
    (`… body: {body_str}`). A multi-MB body that fails to parse is written to the log file in full.
- **Proposed solution**:
  - Add `pub(crate) fn redact_url_for_log(url: &str) -> String` in `http_client.rs` next to `mask_url`:
    - parse with `url::Url`, then clear the username and password;
    - replace the values of query keys matching (ASCII case-insensitive) `key|api_key|api-key|apikey|access_token|access-token|token|auth|sig|signature`
      with `***`, keeping the path and every other pair; no regex;
    - on parse failure, fall back to `mask_url` (char-safe since PROXYCORE-05).
  - Use it at `forwarder.rs:2020` and `forwarder.rs:2097`. At `hyper_client.rs:347-353`, use it for `uri` and `mask_url`
    for the proxy URL.
  - Rework `map_reqwest_send_error`: capture `error.url().map(|u| redact_url_for_log(u.as_str()))`, build the message
    from `error.without_url()` (keep the `is_timeout()`/`is_connect()` classification, which must be read before
    `without_url()` consumes the error), and append ` (url: <redacted>)`. In the two reqwest arms of `hyper_client.rs`,
    map with `e.without_url().to_string()`.
  - Handler body logs: replace `body: {body_str}` with `body: {}` over
    `crate::proxy::error::truncate_chars_with_ellipsis(&body_str, LOG_BODY_MAX_CHARS)`, with
    `const LOG_BODY_MAX_CHARS: usize = 16 * 1024` in `handlers.rs`, and log the full length (`body_len={}`) next to it.
    Update the comments at `handlers.rs:571-573` and `:1140` ("保留全量 body 服务端日志") to say the server log keeps
    the first 16 KiB. Do **not** use `summarize_text_for_log`: it collapses all whitespace and destroys the SSE line
    structure these diagnostics exist for.
- **Acceptance criteria**:
  - `grep -n "body: {body_str}" src-tauri/src/proxy/handlers.rs` returns nothing.
  - `grep -n "请求 URL: {url}" src-tauri/src/proxy/forwarder.rs` and `grep -n "Invalid URL '{url}'" src-tauri/src/proxy/forwarder.rs`
    return nothing.
  - `map_reqwest_send_error` output never contains a credential query value or userinfo, and still starts with
    `请求超时:` / `连接失败:` for timeout/connect errors.
  - A 100 KiB body logged by a handler site is cut to 16 KiB plus `…` with its newlines intact.
- **Test plan**:
  - `http_client.rs`: `redact_url_for_log_masks_credential_query_keys`
    (`https://h/v1beta/models/x:generateContent?alt=sse&key=AIza123` keeps `alt=sse`, contains `key=***`, not
    `AIza123`), `redact_url_for_log_strips_userinfo`, `redact_url_for_log_keeps_path_and_other_keys`,
    `redact_url_for_log_unparsable_non_ascii_does_not_panic`.
  - `forwarder.rs`: `map_reqwest_send_error_omits_url_credentials`. Build `reqwest::Client::builder().no_proxy().build()`
    (without `no_proxy()` the container's `HTTP_PROXY` turns the refused connection into an `Ok(403)`), send to
    `http://user:pw@127.0.0.1:1/?key=secret`, and assert the message contains neither `secret` nor `pw` and starts
    with `连接失败`.
  - `cargo test --lib -- proxy::http_client proxy::forwarder`
- **Risks / compat**: Logs and `last_error` keep less detail (the path and non-credential query keys stay). No persisted
  schema change.
- **Depends on**: none (PROXYCORE-05 is implemented). PROXYCORE-31 moves code near `forwarder.rs:2020`; whichever lands
  second rebases.
- **Prior review notes**: Skeptic rated it PARTIALLY_CONFIRMED earlier. The URL-key leak is uncommon and the userinfo
  leak is DEBUG-only, hence P2 and not P1. Keep the redaction list conservative and never redact path segments.
- **Review notes**:
  - Both skeptics confirmed every site at 8e8ebd9 and that reqwest 0.12.28 has `url()` and `without_url()`.
  - Skeptic 1 found that `handlers.rs:571-573` deliberately keeps full bodies, and that `summarize_text_for_log`
    collapses whitespace. I replaced the proposed `summarize_text_for_log(&body_str, 2000)` with
    `truncate_chars_with_ellipsis` at 16 KiB (char-safe, keeps line structure). The justification for the bound: these
    are rare parse-failure diagnostics, and the first 16 KiB shows the shape of the body.
  - I added the reqwest arms of `ProxyResponse::bytes()`/`bytes_stream()`. They leak the URL the same way.
  - Pitfalls: `without_url()` consumes the error, so read `is_timeout()`/`is_connect()`/`url()` first. Do not touch
    `mask_url`'s existing behaviour or tests.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-21"></a>

### PROXYCORE-21: Pass upstream retry, rate-limit and request-id headers through on proxied error responses
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: `src-tauri/src/proxy/error.rs`, `src-tauri/src/proxy/forwarder.rs`, `src-tauri/src/proxy/handlers.rs`, `src-tauri/src/proxy/media_sanitizer.rs`, `src-tauri/src/proxy/error_mapper.rs`, `src-tauri/src/proxy/e2e_tests.rs`
- **Problem**:
  - On a non-2xx upstream response the forwarder reads the body and returns
    `Err(ProxyError::UpstreamError { status: status_code, body: body_text })` (`forwarder.rs:2141-2174`). Every upstream
    header is dropped.
  - `IntoResponse` rebuilds the response from status + JSON only (`error.rs:121-155`). Codex forward errors go through
    `build_codex_proxy_error_response` (`handlers.rs:777`, `:863`, `:973` → `:1567-1591`), which sets only
    `content-type`. `handle_codex_chat_error_response` (`handlers.rs:1496-1540`) does copy upstream headers, but it only
    runs for a non-2xx `Ok` response, which `forward()` never returns.
  - Claude Code uses the Anthropic TS SDK, which honours `x-should-retry` and then `retry-after-ms`/`retry-after` for
    delays under 60 s. Behind cc-switch, a 429 with `retry-after: 30` is retried on the SDK's short default backoff
    (more 429s, burned retries), and an upstream `x-should-retry: false` is ignored. `request-id`/`x-request-id` (needed
    for provider support tickets) and `anthropic-ratelimit-*`/`x-ratelimit-*` are lost for every client.
  - Success responses keep upstream headers (only hop-by-hop ones are stripped, `response_processor.rs:36-68`); only the
    error path loses them.
- **Proposed solution**:
  - In `error.rs`:
    - `const UPSTREAM_ERROR_PASSTHROUGH_HEADERS: &[&str] = &["retry-after", "retry-after-ms", "x-should-retry", "request-id", "x-request-id"]`
      and prefixes `["anthropic-ratelimit-", "x-ratelimit-"]`;
    - `pub(crate) fn collect_error_passthrough_headers(headers: &HeaderMap) -> Option<Box<HeaderMap>>`: keep only
      allowlisted names whose value is visible ASCII and at most 256 bytes; at most 32 entries; `None` when empty.
  - Extend the variant to `UpstreamError { status: u16, body: Option<String>, headers: Option<Box<http::HeaderMap>> }`
    (boxed to keep `ProxyError` small). Add `ProxyError::upstream(status, body) -> Self` (headers `None`) and use it at
    the construction sites. Add `..` to the exhaustive patterns: `forwarder.rs:2636`, `media_sanitizer.rs:51`,
    `handlers.rs:1600`, `error.rs:124`, `error_mapper.rs:73`, and the test matches at `forwarder.rs:4135`, `:4158`,
    `:4217`, `:4241`, `:4265` (the compiler lists any others).
  - At `forwarder.rs:2152`, call `collect_error_passthrough_headers(response.headers())` before `read_body_bounded`
    consumes the response, and set the result on the error.
  - Add `pub(crate) fn apply_error_response_headers(error: &ProxyError, headers: &mut HeaderMap)` (appends the stored
    headers for `UpstreamError`, no-op otherwise). Call it at the end of `IntoResponse` and in
    `build_codex_proxy_error_response`.
- **Acceptance criteria**:
  - An upstream 429 with `retry-after: 7`, `x-should-retry: false`, `request-id: req_1`,
    `anthropic-ratelimit-requests-remaining: 0` and `set-cookie: a=b` reaches the Claude-route client with the first
    four headers and without `set-cookie`.
  - `build_codex_proxy_error_response` for such an error carries the same four headers.
  - Errors not produced from an upstream response (timeouts, transform errors, synthesized `UpstreamError`s such as the
    tests' and `media_sanitizer`'s) carry none of these headers.
  - Status codes and JSON bodies are unchanged.
- **Test plan**:
  - `error.rs`: `collect_error_passthrough_headers_filters_allowlist` (drops `set-cookie`, non-ASCII and over-long
    values; caps at 32), `upstream_error_response_includes_passthrough_headers`,
    `non_upstream_error_response_has_no_passthrough_headers`.
  - `handlers.rs`: `codex_proxy_error_response_includes_passthrough_headers` (unit test on the builder).
  - `e2e_tests.rs`: `e2e_upstream_429_passes_retry_headers`. Use
    `MockUpstream::respond(MockResponse::json(429, ..).header("retry-after","7").header("x-should-retry","false").header("request-id","req_1").header("set-cookie","a=b"))`,
    one provider through `start_proxy_with_claude_providers`, a request with `e2e_client()`, and assert on the
    response headers.
  - `cargo test --lib -- proxy::error proxy::handlers proxy::e2e_tests`
- **Risks / compat**: Mechanical churn at the constructor and pattern sites. With failover, the headers come from the
  last provider tried, which is the response the client sees. No persisted data.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed that every non-2xx response loses its headers and that the Anthropic SDK behaviour cited is
    accurate.
  - Both corrected the Codex claim: the Codex CLI is Rust (codex-rs), not an OpenAI SDK, and whether it honours
    `retry-after` is unverified. I limited the retry-timing justification to Claude Code and stated the Codex benefit
    as request-id/rate-limit visibility.
  - I listed the destructuring sites without `..` (skeptic 1 counted 43 `UpstreamError {` occurrences) and added
    value hardening (ASCII, ≤ 256 bytes) from skeptic 2.
  - The e2e harness builds Claude providers only, so Codex coverage is the `handlers.rs` unit test. Do not promise a
    Codex e2e test.
  - Optional and out of scope unless verified: codex-rs reads `x-codex-*` usage-limit headers on 429.
  - Ordering: land before PROXYCORE-26 and PROXYCORE-30, which edit `IntoResponse` and the same non-2xx branch.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-24"></a>

### PROXYCORE-24: Reset an app's in-memory circuit breakers when its takeover is disabled while the proxy keeps running
- **Origin**: new
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/provider_router.rs`, `src-tauri/src/proxy/server.rs`, `src-tauri/src/services/proxy.rs`
- **Problem**:
  - Disabling takeover for one app clears that app's DB health, with the comment "清除该应用的健康状态（关闭代理时重置队列状态）"
    (`services/proxy.rs:892-896`). The proxy stops only when no other app is taken over (`:899-914`). While another app
    keeps it running, the router's breakers for this app (`circuit_breakers`, keyed `"{app}:{id}"`,
    `provider_router.rs:20-22`) keep their Open state and their failure counters (`total_requests`/`failed_requests`
    accumulate since the last transition to Closed).
  - `disable_takeover_for_app_sync` (`services/proxy.rs:927-955`, called from `services/profile.rs:368` on a project
    profile switch) has the same "clear DB health, keep the proxy running" behaviour.
  - After takeover is enabled again, the UI shows the providers as healthy (no DB rows), but `select_providers` skips
    Open breakers (`provider_router.rs:66-79`), so requests fail over or get 503 `AllProvidersCircuitOpen` until
    `circuit_timeout_seconds` (60 s default, up to 300 s) after the original trip. Toggling takeover off and on is what
    users try in order to "reset" a provider, which is exactly inside that window. Closed breakers with leftover counts
    also trip earlier than configured.
  - The only in-memory reset is per provider and manual (`reset_provider_breaker`, `provider_router.rs:179`).
- **Proposed solution**:
  - `ProviderRouter::reset_app_breakers(&self, app_type: &str)`: remove every key with prefix `"{app_type}:"`. Remove
    rather than reset, so the next use builds a breaker from the current DB config. In-flight `HalfOpenPermit`s hold
    their own `Arc` counter, so removal is safe; a late `record_result` recreates a fresh breaker through
    `get_or_create_circuit_breaker`.
  - `ProxyServer::reset_app_circuit_breakers(app_type)` and `ProxyService::reset_app_circuit_breakers(app_type)` (no-op
    when stopped).
  - Call it in the `set_takeover_for_app` disable branch right after `clear_provider_health_for_app`
    (`services/proxy.rs:892-896`), and in `disable_takeover_for_app_sync` after step 4, through
    `futures::executor::block_on` like the surrounding calls (the tokio `RwLock`s are runtime-agnostic, and the caller
    is the sync `apply_profile` command).
- **Acceptance criteria**:
  - After disabling Claude takeover while Codex keeps the proxy running, a previously Open `claude:*` breaker no longer
    exists and the provider is selectable; `codex:*` breakers are untouched.
  - The same holds for `disable_takeover_for_app_sync`.
- **Test plan**:
  - `provider_router.rs`: `reset_app_breakers_only_touches_that_app` (failure_threshold 1; trip `claude:a` and `codex:b`
    through `record_result(.., false, ..)`; reset claude; `select_providers("claude")` returns `a`; codex is still
    filtered).
  - `services/proxy.rs`: `disabling_one_takeover_resets_its_breakers_while_proxy_runs`, following the existing codex
    takeover tests (around `:4176`): enable claude and codex, trip a claude breaker through the running server's router
    (`ProxyServer::state()` is available under `#[cfg(test)]`, `server.rs:143-146`), disable claude, and assert that the
    proxy still runs and the breaker is gone. Add a sync-path variant calling `disable_takeover_for_app_sync`.
  - `cargo test --lib -- proxy::provider_router services::proxy`
- **Risks / compat**: A user disabling and re-enabling takeover loses the breaker history, which is the documented
  intent.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the gap and asked to cover `disable_takeover_for_app_sync`; I added it.
  - Skeptic 1 corrected "error-rate window" (the counters are cumulative since the last Closed transition) and noted
    the window is bounded by the circuit timeout; I reworded the Problem.
  - Pitfall: in the sync path, do not hold the server read guard while acquiring the router's write lock in a way that
    could wait on an async writer; take the router `Arc` out of the guard, drop the guard, then reset.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-25"></a>

### PROXYCORE-25: Show live circuit-breaker state and the next probe time in the health badge
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: M
- **Files**: `src-tauri/src/proxy/circuit_breaker.rs`, `src-tauri/src/proxy/provider_router.rs`, `src-tauri/src/proxy/server.rs`, `src-tauri/src/proxy/types.rs`, `src-tauri/src/services/proxy.rs`, `src-tauri/src/commands/proxy.rs`, `src/types/proxy.ts`, `src/components/providers/ProviderHealthBadge.tsx`, `src/components/providers/ProviderCard.tsx`, `src/components/proxy/ProviderQueueItem.tsx` (or `ProxyPanel.tsx` if PROXYCORE-27 has not extracted it), `src/i18n/locales/{en,zh,zh-TW,ja}.json`, `tests/components/ProviderHealthBadge.test.tsx` (new)
- **Problem**:
  - The `get_circuit_breaker_stats` command is a stub: "目前先返回 None … `Ok(None)`" (`commands/proxy.rs:451-460`).
    `ProviderRouter::get_circuit_breaker_stats` (`provider_router.rs:222-236`) and `CircuitBreaker::get_stats`
    (`circuit_breaker.rs:378-387`) exist but are `#[allow(dead_code)]`. `failoverApi.getCircuitBreakerStats`
    (`src/lib/api/failover.ts:55-60`) has no caller.
  - The badge is driven only by DB health: green when `consecutiveFailures === 0`, red when `isHealthy === false`
    (`ProviderHealthBadge.tsx:23-52`). DB `is_healthy` is `failures >= failure_threshold` (`database/dao/proxy.rs:615-622`),
    but the breaker also opens on error rate (`circuit_breaker.rs:340-366`). An error-rate-tripped provider is skipped
    while the badge shows yellow "Degraded". After a proxy restart, breakers start Closed while DB rows can still say
    unhealthy, so the badge shows red for a provider that is being used.
  - Users cannot see when a tripped provider will be probed again. The manual documents Closed/Open/Half-Open
    (`docs/user-manual/en/4-proxy/4.3-failover.md:135-152`), but the UI never shows them. `CircuitBreakerStats`
    (`circuit_breaker.rs:448-455`) has no remaining-open time; `last_opened_at` (`:88`) is private.
- **Proposed solution**:
  - Backend:
    - `CircuitBreaker::open_remaining(&self) -> Option<Duration>`: `Some(timeout - elapsed)` (saturating) only in Open.
      It must not change state: Open→HalfOpen happens lazily in `is_available`/`allow_request` on the next request, so
      a breaker past its timeout with no traffic reports Open with `Some(0)`.
    - Add `open_remaining_secs: Option<u64>` (rounded up) to `CircuitBreakerStats` (serialized `openRemainingSecs`) and
      fill it in `get_stats`; drop the `#[allow(dead_code)]`s that become used.
    - `ProxyServer::get_circuit_breaker_stats` and `ProxyService::get_circuit_breaker_stats` return `None` when stopped
      or when no breaker exists.
    - Fold the live state into the existing poll: add `#[serde(default, skip_serializing_if = "Option::is_none")]`
      fields `circuit_state: Option<CircuitState>` and `circuit_open_remaining_secs: Option<u64>` to `ProviderHealth`
      (`proxy/types.rs:132-141`; the DAO constructors set `None`). The `get_provider_health` command fills them from
      `ProxyService::get_circuit_breaker_stats`. Put the merge in a pure helper `fn with_breaker_stats(health, stats)`.
    - Implement `get_circuit_breaker_stats` through the same service method (same name and signature) so the stub
      stops returning `None` for live breakers.
  - Frontend:
    - `src/types/proxy.ts`: add `circuit_state?: CircuitState | null` and `circuit_open_remaining_secs?: number | null`
      to `ProviderHealth`, and `openRemainingSecs?: number | null` to `CircuitBreakerStats`. No new hook and no second
      poll: `useProviderHealth` already refetches every 5 s.
    - `ProviderHealthBadge` gets optional `circuitState`/`openRemainingSecs` props:
      - `open` with remaining > 0 → red "Circuit Open", title `health.nextProbeIn` ("Next probe in {{seconds}}s");
      - `open` with remaining 0, or `half_open` → amber `health.recovering` ("Recovering"), title
        `health.probeOnNextRequest` ("The next request will probe this provider");
      - `closed` → green when `consecutiveFailures === 0`, otherwise yellow "Degraded" (never red: the breaker is not
        open);
      - absent → today's DB-based logic.
    - Wire the props at `ProviderCard.tsx:414` and in `ProviderQueueItem`.
  - i18n: `health.recovering`, `health.nextProbeIn`, `health.probeOnNextRequest` in all four locales. Use
    `{{seconds}}`, not `{{count}}`, so the FEUX plural-forms guard does not apply.
- **Acceptance criteria**:
  - `get_provider_health` returns the breaker fields for a provider with a live breaker while the proxy runs, and
    omits them when the proxy is stopped or no breaker exists. Older clients ignore the extra fields.
  - Open stats carry `openRemainingSecs <= timeout_seconds`; HalfOpen/Closed carry `null`. Reading stats never changes
    the breaker state.
  - The badge renders Open with the countdown, Recovering for half-open and for Open with 0 remaining, never red for a
    Closed breaker, and falls back to DB props without breaker fields.
  - All four locale files contain the new keys.
- **Test plan**:
  - `circuit_breaker.rs`: `get_stats_reports_open_remaining`, `get_stats_open_past_timeout_reports_zero_without_transition`
    (state is still Open after `get_stats`), `get_stats_half_open_has_no_remaining`.
  - `provider_router.rs`: `get_circuit_breaker_stats_none_for_unknown_provider`.
  - `commands/proxy.rs` (or wherever the helper lives): `with_breaker_stats_sets_fields`, `with_breaker_stats_none_keeps_db_health`.
  - vitest `tests/components/ProviderHealthBadge.test.tsx` (new): `renders open state with countdown`,
    `renders recovering when open timeout elapsed`, `renders recovering for half-open`,
    `closed breaker with failures is degraded not red`, `falls back to DB health without breaker fields`.
  - `tests/components/ProviderCard.health.test.tsx`: add a case with an msw override of `get_provider_health` returning
    `circuit_state: "open"`; existing cases pass unchanged.
  - Commands: `cargo test --lib -- proxy::circuit_breaker proxy::provider_router commands::proxy`,
    `pnpm vitest run tests/components/ProviderHealthBadge.test.tsx tests/components/ProviderCard.health.test.tsx`,
    `pnpm typecheck`.
- **Risks / compat**: The health DTO only gains optional fields; the command names are unchanged; no extra IPC.
- **Depends on**: none (soft: after PROXYCORE-27, which extracts `ProviderQueueItem`)
- **Review notes**:
  - Both skeptics confirmed the stub, the dead stats code and the badge mismatch.
  - Both found the lazy Open→HalfOpen gap: after the timeout with no traffic, the spec'd badge would show "Retrying in
    0s" forever. I added the "probe on next request" state and a no-transition test.
  - Both flagged that a second 5 s per-provider poll doubles IPC. I chose to fold the breaker fields into
    `get_provider_health` (additive, optional fields), so no new hook or poll is needed. I also made a Closed breaker
    never render red, which fixes the stale-DB-after-restart case.
  - Tests use msw overrides (`tests/msw/handlers.ts:399-400` already stubs the commands), not `vi.mock`.
  - Coordination: FEARCH-31 edits `ProxyPanel.tsx`; the FEUX plural ticket edits `health.consecutiveFailures`;
    PROXYCORE-27 extracts `ProviderQueueItem`. Land 27 first, or wire the badge in `ProxyPanel.tsx` if 27 is not
    selected.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-27"></a>

### PROXYCORE-27: Add a "Reset circuit breaker" action to degraded or tripped providers in the failover queue
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: `src/components/proxy/ProxyPanel.tsx`, `src/components/proxy/ProviderQueueItem.tsx` (new, extracted), `src/i18n/locales/{en,zh,zh-TW,ja}.json`, `tests/components/ProviderQueueItem.test.tsx` (new)
- **Problem**:
  - The backend command `reset_circuit_breaker` (`commands/proxy.rs:326-412`) resets DB health and the in-memory
    breaker and may switch back to a higher-priority provider. `useResetCircuitBreaker`
    (`src/lib/query/failover.ts:36-62`) wraps it with cache invalidation, but no component imports it.
  - The manual's FAQ "All Providers Circuit-Broken" tells users to "Reset circuit breaker states"
    (`docs/user-manual/en/4-proxy/4.3-failover.md:228-232`). Today the only options are waiting for
    `circuit_timeout_seconds` or restarting the proxy (which drops every client's in-flight request). Toggling takeover
    does not reset the breakers while another app keeps the proxy running (PROXYCORE-24).
  - The queue item `ProviderQueueItem` (`ProxyPanel.tsx:759-801`) shows the red/yellow badge with no action.
- **Proposed solution**:
  - Move `ProviderQueueItem` into `src/components/proxy/ProviderQueueItem.tsx` (no behaviour change) so it can be tested
    in isolation.
  - When `health && (health.consecutive_failures > 0 || health.is_healthy === false)` (and, once PROXYCORE-25 lands,
    `circuit_state` is `open` or `half_open`), render a small ghost icon button (lucide `RotateCcw`,
    `aria-label={t("health.resetBreaker")}`, same text as tooltip) next to the badge.
    - It calls `useResetCircuitBreaker().mutate({ providerId, appType })` and is disabled while pending.
    - Toasts in the component: `toast.success(t("health.resetSuccess"))`; on error
      `toast.error(t("health.resetFailed", { detail: extractErrorMessage(err) }))`.
  - Add `health.resetBreaker`, `health.resetSuccess` and `health.resetFailed` in all four locales.
  - `src/lib/query/failover.ts` needs no change (the hook already invalidates `providerHealth`, `providers` and
    `proxyStatus`).
- **Acceptance criteria**:
  - The button appears only for degraded or tripped providers and has an accessible name.
  - A click invokes `reset_circuit_breaker` with `{ providerId, appType }` exactly once and refetches that provider's
    health.
  - The four locale files contain the new keys.
- **Test plan**:
  - vitest `tests/components/ProviderQueueItem.test.tsx`: `hides reset for healthy provider`,
    `shows reset for tripped provider and calls the command once`, `disables reset while pending`,
    `shows an error toast when reset fails`. Render inside a `QueryClientProvider` as
    `tests/components/ProviderCard.health.test.tsx` does, and count calls through `server.use(http.post(`${TAURI_ENDPOINT}/reset_circuit_breaker`, …))`
    overrides (`tests/msw/handlers.ts:399` stubs it already), with a `get_provider_health` override returning a failing
    provider.
  - `pnpm vitest run tests/components/ProviderQueueItem.test.tsx tests/components/ProxyPanel.listenAddress.test.tsx`,
    `pnpm typecheck`.
- **Risks / compat**: The reset can trigger the recovery switch, so it must not ship before FU-27 (wrong current
  provider, no CAS). No backend changes.
- **Depends on**: FU-27
- **Review notes**:
  - Both skeptics confirmed the hook has no importer and the FAQ advice.
  - Skeptic 2 found the test-plan advice wrong (`ProviderCard.health.test.tsx` uses msw overrides, not `vi.mock` of
    `@/lib/api/failover`) and that `failover.ts` needs no change. I fixed the test plan and removed `failover.ts` from
    Files, which also removes a conflict with FEUX-17/FEARCH-31.
  - I added the error toast key (`resetFailed`) and noted that waiting for the timeout is also a recovery path.
  - Coordination: PROXYCORE-25 wires the badge props into the extracted file; FEARCH-31 edits `ProxyPanel.tsx`
    (separate hunks).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-31"></a>

### PROXYCORE-31: Extract upstream request-header construction from forward() into a pure, table-tested function
- **Origin**: new
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: `src-tauri/src/proxy/forwarder.rs`
- **Problem**:
  - `forward()` runs from `forwarder.rs:1051` to about `:2180`. The header block alone spans `:1706-2001`: host
    pre-computation, the `anthropic-beta` rebuild (`:1715-1743`), a loop with six `saw_*` flags (`:1749-1922`), then
    post-loop appends (auth, accept-encoding, accept, `x-app`, user-agent, `anthropic-beta`, `anthropic-version`, Codex
    OAuth session headers, `:1924-1988`) and the `content-type` default (`:1995-2000`).
  - The block depends only on the incoming headers plus a handful of precomputed values, but it can only be exercised
    through `forward()` with a live socket. Today it is covered indirectly (the e2e header-case test and a few forward
    tests).
  - Regressions here leak credentials or break providers: the client's `PROXY_MANAGED` placeholder `x-api-key`
    surviving, a duplicate `anthropic-beta`, a missing `anthropic-version` on Codex→Anthropic, or the Copilot
    fingerprint not skipped.
  - PROXYCORE-08 edits the same loop. The earlier PROXYCORE-08 review deferred this extraction until 02/04/12 landed;
    02 and 12 are implemented.
- **Proposed solution**:
  - Add `struct UpstreamHeaderPlan<'a>` with:
    - `upstream_host: Option<String>`
    - `auth_headers: &'a [(HeaderName, HeaderValue)]`
    - `anthropic_beta_value: Option<String>` (keep the beta precomputation, including `codex_anthropic_one_m`, in
      `forward()`)
    - `should_send_anthropic_headers`, `codex_responses_to_anthropic`, `codex_impersonate_claude_code`,
      `force_identity_encoding`, `is_copilot`: `bool`
    - `custom_user_agent: Option<HeaderValue>`
    - `copilot_fingerprint_headers: &'a [&'a str]`
    - `codex_oauth_session_headers: Vec<(HeaderName, HeaderValue)>`
  - Add `fn build_upstream_headers(incoming: &HeaderMap, plan: UpstreamHeaderPlan<'_>) -> HeaderMap`. Move the loop, the
    post-loop appends and the `content-type` default into it verbatim. `forward()` computes the plan and calls it.
    `apply_local_proxy_header_overrides` and `reject_proxy_placeholder_for_managed_account_upstream` stay in `forward()`
    and run after the builder, as today.
  - No behaviour change.
- **Acceptance criteria**:
  - `forward()` shrinks by about 200 lines.
  - The e2e header-case test and all forwarder tests pass unchanged.
  - One table-driven test covers at least:
    - the auth placeholder is replaced at the client's position;
    - the host is replaced in place;
    - `anthropic-beta` is emitted exactly once, with the claude-code marker;
    - `anthropic-version` defaults when missing and passes through when present;
    - `x-app: cli` under Codex impersonation;
    - Copilot fingerprint headers are skipped and the user-agent is not overridden for Copilot;
    - the unconditional skip list;
    - accept-encoding becomes identity only when forced;
    - `content-type: application/json` is added only when missing.
- **Test plan**: `forwarder.rs` tests module: `build_upstream_headers_table` (named cases, each asserting the full
  ordered `(name, value)` list). Run `cargo test --lib -- proxy::forwarder proxy::e2e_tests`.
- **Risks / compat**: Pure move. The risk is a missed variable capture, which the table test catches.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the size and value of the extraction.
  - Skeptic 1 found `is_copilot` missing from the plan (read by the user-agent arm at `:1877`) and asked to decide on
    the `content-type` default; I added the field and moved the default into the builder (it does not depend on the
    body). Skeptic 2 noted `codex_anthropic_one_m`; I kept the beta precomputation in `forward()` so the plan stays
    small.
  - Skeptic 1 showed the original motivation overstated the conflicts: PROXYCORE-04 and PROXYCORE-21 do not edit this
    loop; only PROXYCORE-08 does. Land 31 before 08.
  - Prefer one table-driven test over 8 near-identical functions.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-26"></a>

### FU-26: Cap raw non-streaming 2xx upstream body reads
- **Origin**: follow-up FU-26
- **Type**: security
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/hyper_client.rs`, `src-tauri/src/proxy/response_processor.rs`, `src-tauri/src/proxy/forwarder.rs`
- **Problem**:
  - `read_decoded_body` (`response_processor.rs:82-100`) and `prepare_success_response_for_failover`
    (`forwarder.rs:2182-2207`) read 2xx bodies with `response.bytes()`, which collects the whole body with no size limit
    for every variant (`hyper_client.rs:240-264`).
  - The only bound is time: `non_streaming_timeout` (failover on only; `read_decoded_body` skips the timeout when it is
    zero, `:89-90`) or reqwest's 600 s client timeout (`http_client.rs:218`), which bounds time, not memory. On the raw
    hyper path (native Claude) with failover off, `send_request` times out only the header wait
    (`hyper_client.rs:358-365`), so the body read has no bound at all.
  - Every non-streaming handler goes through `read_decoded_body` (`response_processor.rs:224`; `handlers.rs:549`,
    `:1132`, `:1286`, `:1508`). The 64 MiB validate cap (`forwarder.rs:46-48`) runs after
    `prepare_success_response_for_failover` has already buffered the body.
  - Other paths are capped: error bodies at 1 MiB (`forwarder.rs:44-45`), decompression at 256 MiB (PROXYCORE-07).
  - A misbehaving relay answering with a huge or endless chunked 200 makes the desktop app buffer it all; running out
    of memory takes every taken-over CLI down.
- **Proposed solution**:
  - Add `pub(crate) async fn bytes_limited(self, max: usize) -> Result<Bytes, ProxyError>` to `ProxyResponse` (no
    deadline). It reads through `bytes_stream()` (or checks the length for `Buffered`) and returns
    `ProxyError::ForwardFailed(format!("上游响应体超过 {} MiB 上限", max / (1024 * 1024)))` as soon as the total exceeds
    `max`. Read errors map exactly as `bytes()` does today.
  - Add `pub(crate) const UPSTREAM_SUCCESS_BODY_MAX_BYTES: usize = 256 * 1024 * 1024` in `hyper_client.rs`.
  - In `read_decoded_body` and `prepare_success_response_for_failover`, replace `response.bytes()` with
    `response.bytes_limited(UPSTREAM_SUCCESS_BODY_MAX_BYTES)` and keep the existing `tokio::time::timeout` wrappers, so
    the current `Timeout("响应体读取超时…")` messages and semantics are unchanged. `ForwardFailed` is retryable in
    `categorize_proxy_error` (`forwarder.rs:2537`), so the failover path moves to the next provider.
  - Keep `bytes()` for buffered/test uses.
- **Acceptance criteria**:
  - A streamed body larger than a test-sized cap returns the `ForwardFailed` error; a body exactly at the cap and one
    under it return every byte.
  - Both call sites use the limited reader; their timeout messages are unchanged.
  - Existing `response_processor`, `forwarder` and `handlers` tests pass.
- **Test plan**: `hyper_client.rs`: `bytes_limited_rejects_oversized_streamed_body`,
  `bytes_limited_accepts_body_exactly_at_cap`, `bytes_limited_rejects_oversized_buffered_body` (use
  `ProxyResponse::Streamed`/`Buffered` with small caps; no 256 MiB allocation). `response_processor.rs`:
  `read_decoded_body_keeps_timeout_message` (stalled stream, non-zero timeout). Run
  `cargo test --lib -- proxy::hyper_client proxy::forwarder proxy::response_processor`.
- **Risks / compat**: Responses over 256 MiB (none are legitimate for chat APIs) now fail instead of being buffered.
- **Depends on**: none
- **Prior review notes**: Source: B02 implementation follow-ups ("ProxyResponse::bytes has no compressed-size cap"),
  verified at 83f6c07. This is the raw-read half of the decompression-bomb protection added by PROXYCORE-07;
  PROXYCORE-14 bounds only the SSE inspector buffer.
- **Review notes**:
  - Skeptic 2 found that `read_body_bounded` (`forwarder.rs:76-102`) always takes a deadline, so moving it cannot serve
    `read_decoded_body`'s zero-timeout case. I replaced "move `read_body_bounded`" with a deadline-less
    `bytes_limited`, wrapped by the existing timeouts. I also added the exactly-at-cap test (the likely off-by-one).
  - Pitfall: a chunk that makes the total exactly `max` is accepted; only a total above `max` fails. Do not return a
    truncated body as success.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-27"></a>

### FU-27: Base the circuit-breaker-reset recovery switch on the effective current provider and pass it as expected_current
- **Origin**: follow-up FU-27
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/commands/proxy.rs`
- **Problem**:
  - `reset_circuit_breaker` (`commands/proxy.rs:326-412`) reads `db.get_current_provider(&app_type)`, the DB
    `is_current` flag (`:356-358`), compares queue `sort_index` against it (`:366-380`), and calls
    `try_switch(…, "")` (`:396-403`). `failover_switch.rs:114` maps `""` to `None`, which disables the compare-and-swap.
  - The forwarder's success-path switch and `failover_switch_provider` (`services/proxy.rs:2419-2440`) compare against
    the device-level current provider (`crate::settings::get_effective_current_provider`, `settings.rs:1263`: local
    settings first, DB fallback). After a multi-device sync the two can differ. A reset can then move the user from a
    higher-priority provider down to the restored one, or skip a recovery that is due, and a manual switch that lands
    between the read and the switch is overwritten.
  - It also loads every provider (`get_all_providers`, `:386-390`) only to read one name.
  - The command is not reachable from today's UI (`useResetCircuitBreaker` in `src/lib/query/failover.ts:36` has no
    importer). It becomes reachable with PROXYCORE-27, so this must land first.
- **Proposed solution**:
  - Add `pub(crate) async fn recovery_switch_target(db: &Database, app_type: &str, restored_id: &str) -> Result<Option<RecoverySwitch>, String>`
    with `struct RecoverySwitch { expected_current: String, provider_name: String }`. It:
    - returns `None` unless `get_proxy_config_for_app(app_type)` has `enabled && auto_failover_enabled`;
    - reads the current provider with `get_effective_current_provider(db, &AppType::from_str(app_type)?)`;
    - compares queue `sort_index` values exactly as today (switch only when the restored one is strictly smaller);
    - reads the name with `get_provider_by_id` (fallback: the id).
  - The command keeps steps 1-2 (DB health reset, in-memory breaker reset), then, if `proxy_service.is_running()`,
    calls the helper and passes `target.expected_current` to `try_switch`.
- **Acceptance criteria**:
  - With queue A(0), B(1), C(2): DB current C, local current A, reset B → no switch. DB current A, local current C,
    reset B → switch with `expected_current == "C"`.
  - Auto-failover off or takeover disabled → `None`.
  - `reset_circuit_breaker` no longer passes `""` to `try_switch` and no longer calls `get_all_providers`.
- **Test plan**: A new `#[cfg(test)] mod tests` in `commands/proxy.rs` with `#[serial]` + `proxy::test_support::TempHome`
  tests for the helper: `recovery_uses_effective_current_not_db_flag`, `recovery_skips_when_current_has_higher_priority`,
  `recovery_none_when_auto_failover_off`. The existing `failover_switch_superseded_by_newer_switch_is_noop`
  (`services/proxy.rs:5707`) still passes. Run `cargo test --lib -- commands::proxy services::proxy`.
- **Risks / compat**: None; command name and signature are unchanged.
- **Depends on**: none
- **Prior review notes**: Source: B01 implementation follow-up 7, verified at 83f6c07. The stale-CAS no-op itself is
  already covered by the existing failover_switch test.
- **Review notes**:
  - Skeptic 2 corrected the claim that "the router uses the device-level current": with failover on, the router ignores
    the current provider and uses queue order. The real inconsistency is with `failover_switch_provider` and the
    forwarder's CAS, which still justifies the fix. I reworded the Problem.
  - The helper reads `get_proxy_config_for_app`, which is `async`, so I made the helper `async` (the earlier sync
    signature could not implement `recovery_none_when_auto_failover_off`).
  - Pitfall: `get_effective_current_provider` clears a stale local id as a side effect (it writes settings), so tests
    must use `TempHome` and `#[serial]`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-28"></a>

### FU-28: Stop a stale HalfOpen permit from releasing the next HalfOpen cycle's probe slot (generation-tag the counter)
- **Origin**: follow-up FU-28
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/circuit_breaker.rs`
- **Problem**:
  - `transition_to_half_open` resets the probe counter on every Open→HalfOpen transition:
    `self.half_open_requests.store(0, Ordering::SeqCst)` (`circuit_breaker.rs:422-432`).
  - `HalfOpenPermit` (`:106-136`) holds only the shared `Arc<AtomicU32>`, and `release_counter` (`:145-160`) decrements
    whichever cycle is current. `allow_half_open_probe` (`:396-410`) admits a probe while the counter is below 1.
  - A non-probe failure can move HalfOpen→Open while a probe is in flight: single-provider lists bypass the breaker
    (`forwarder.rs:578`) but still record results, and requests admitted while Closed record when they finish. Probes
    can outlive `timeout_seconds` (non-streaming waits up to 600 s).
  - Sequence: P1 in flight → a failure opens → timeout → HalfOpen resets the counter → P2 takes the slot → P1 releases
    (counter 0) → P3 is admitted as a second concurrent probe. This breaks the one-probe invariant PROXYCORE-01 relies
    on.
- **Proposed solution**: Pack a cycle generation (high 32 bits) and the probe count (low 32 bits) into one `AtomicU64`.
  `transition_to_half_open` bumps the generation and zeroes the count in one store. `allow_half_open_probe` takes a
  slot with a CAS loop and stores the generation in the permit. Release CASes only while the generation matches and is
  a no-op otherwise. RAII and release-once semantics stay.
- **Acceptance criteria**:
  - New test on `half_open_breaker()` (`:534-543`): P1 = allow (permit) → `record_failure(None)` opens → allow moves to
    HalfOpen (timeout 0) and returns P2 with a permit → drop P1 → the next allow is denied → drop P2 → the next allow is
    admitted. It fails on 8e8ebd9.
  - All existing circuit_breaker tests pass unchanged.
- **Test plan**: `circuit_breaker.rs`: `stale_permit_does_not_release_next_cycle_slot`. Run
  `cargo test --lib -- proxy::circuit_breaker`.
- **Risks / compat**: Internal only; `CircuitBreakerStats` is unchanged.
- **Depends on**: none
- **Prior review notes**: Source: B01 implementation follow-up 1 (pre-existing issue outside PROXYCORE-01's design),
  verified at 83f6c07.
- **Review notes**:
  - Skeptic 2 walked the test against today's code and confirmed it fails as claimed. Likelihood is low (the probe must
    outlive `timeout_seconds`), so P3.
  - Implementer notes: the generation tag fixes the slot counter only. A stale P1's `record_success`/`record_failure`
    still counts toward the new cycle's state. That is real provider data; do not try to "fix" it. The CAS design also
    removes a theoretical wrap of the u32 when `fetch_add`/`fetch_sub` race `store(0)`.
- **Verdict**: ACCEPT

---

<a id="fu-29"></a>

### FU-29: Replace the proxy-area copies of test helpers with test_support (TempHome, MockUpstream, install_rustls_provider)
- **Origin**: follow-up FU-29
- **Type**: test
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/forwarder.rs`, `src-tauri/src/services/proxy.rs`, `src-tauri/src/proxy/provider_router.rs`
- **Problem**:
  - Copies of shared helpers: in `forwarder.rs`, `struct TempHome` (`:3511`, identical to `test_support.rs:442-481`),
    `install_rustls_provider` (`:3561`), `spawn_silent_upstream` (`:3567`), `read_http_request` (`:3586`) and
    `spawn_stalling_upstream` (`:3611`); in `services/proxy.rs`, `struct TempHome` (`:3253`, without
    `reload_settings`); in `provider_router.rs`, `struct TempHome` (`:288`).
  - `proxy/test_support.rs` already provides `MockAction::Stall`/`CloseAfterRead` (`:157-163`), `MockResponse::chunk`,
    `body` and `hold_open` (`:225-244`), `install_rustls_provider` (`:433`), `TempHome` (`:442-481`) and `poll_until`
    (`:625`).
  - HOME-isolation guards and two mock-upstream implementations must be kept in sync by hand, and new tests copy the
    nearest helper.
- **Proposed solution**:
  - Forwarder tests:
    - delete the local `TempHome` and `install_rustls_provider` and import them from `test_support`;
    - `spawn_silent_upstream` → `MockUpstream::start(vec![MockAction::Stall])`. Where a test asserts the connection was
      accepted, use `poll_until(.., || upstream.request_count() >= 1)` instead of an immediate check;
    - `spawn_stalling_upstream` has 7 uses (`forwarder.rs:4125, 4149, 4187, 4235, 4259, 4445, 4477`). Map uses that send
      a complete `Content-Length` body and then hold the socket (for example `error_body_is_size_capped`,
      `small_error_body_is_kept_verbatim`) to `MockResponse::new(status).header(..).body(full).hold_open()`, and only the
      truncated-body cases to `.chunk(Duration::ZERO, partial).hold_open()`;
    - delete `read_http_request`.
  - Replace the `TempHome` copies in `services/proxy.rs` and `provider_router.rs` with `test_support::TempHome`, and drop
    the now-redundant explicit `reload_settings()` calls that directly follow `TempHome::new()` (42 of 42 in
    `services/proxy.rs`).
  - Keep every test's assertions unchanged. TempHome copies in other areas (`app_config.rs`,
    `services/provider/mod.rs`) are out of scope.
- **Acceptance criteria**:
  - `grep -rn "struct TempHome" src-tauri/src/proxy src-tauri/src/services/proxy.rs` matches only
    `proxy/test_support.rs`.
  - `forwarder.rs` no longer defines `spawn_silent_upstream`, `spawn_stalling_upstream`, `read_http_request` or
    `install_rustls_provider`.
  - `cargo test --lib -- proxy:: services::proxy` passes with the same set of test names.
- **Test plan**: No new tests. Compare `cargo test --lib -- proxy:: services::proxy -- --list` before and after.
- **Risks / compat**: Test-only.
- **Depends on**: none
- **Prior review notes**: Source: B21 implementation follow-up 2, verified at 83f6c07.
- **Review notes**:
  - Skeptic 2 confirmed the copies and found two gaps: the solution bullets forgot the forwarder `TempHome`, and the
    mapping of `spawn_stalling_upstream` covered only the truncated-body case. I added both, plus `poll_until` for the
    accepted-connection assertions (`MockUpstream::request_count()` counts fully read requests, while the old helper
    counted accepted sockets).
  - Skeptic 1 is right that PROXYCORE-32 does not need this ticket (different files). Landing it first is still
    convenient.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-08"></a>

### PROXYCORE-08: Strip hop-by-hop and Connection-nominated request headers before forwarding upstream
- **Origin**: backlog PROXYCORE-08
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/forwarder.rs`, `src-tauri/src/proxy/response_processor.rs`, `src-tauri/src/proxy/e2e_tests.rs`
- **Problem**:
  - The unconditional skip list in the `forward()` header loop (`forwarder.rs:1771-1801`) drops `content-length`,
    `transfer-encoding`, `x-forwarded-host|port|proto`, `forwarded`, CDN and trace headers. It does not drop the RFC 9110
    §7.6.1 hop-by-hop set (`connection`, `keep-alive`, `proxy-connection`, `te`, `trailer`, `upgrade`,
    `proxy-authorization`) or headers nominated in `Connection:`. It also keeps `x-forwarded-for`/`x-real-ip`, although
    their `x-forwarded-*` siblings are dropped.
  - The "default: passthrough" arm (`forwarder.rs:1920`) appends them to `ordered_headers`, and `build_raw_request`
    (`hyper_client.rs:696-760`) writes every header still in the map. On the raw path a client `Upgrade: h2c` or
    `Connection: close` therefore reaches the upstream verbatim.
  - The rest of the code already treats these names as special: overrides are blocked by
    `is_protected_local_proxy_override_header` (`forwarder.rs:3292-3315`), and the response side strips them through
    `HOP_BY_HOP_RESPONSE_HEADERS` / `strip_hop_by_hop_response_headers` (`response_processor.rs:36-68`).
  - Impact is protocol hygiene: the raw path opens a new connection per request, and reqwest/hyper manage their own
    framing.
- **Proposed solution**:
  - In `response_processor.rs`, extract the Connection-token parsing at `:49-57` into
    `pub(crate) fn connection_listed_header_names(headers: &HeaderMap) -> Vec<HeaderName>` and reuse it in
    `strip_hop_by_hop_response_headers`.
  - In `forwarder.rs`, add `fn is_hop_by_hop_request_header(name: &str, nominated: &[HeaderName]) -> bool`: true for
    `connection, keep-alive, proxy-connection, te, trailer, upgrade, proxy-authorization` or any nominated name. Compute
    `nominated` once before the loop and filter out `host`, `authorization`, `x-api-key`, `x-goog-api-key` (the
    forwarder replaces those itself, so a client cannot use `Connection: x-api-key` to suppress the injected key).
  - Add the check right after the unconditional skip list, and add `x-forwarded-for` and `x-real-ip` to that list.
  - If PROXYCORE-31 has landed, put the check inside `build_upstream_headers` and add its cases to 31's table test.
- **Acceptance criteria**:
  - The upstream request never contains `Connection`, `Keep-Alive`, `Proxy-Connection`, `TE`, `Trailer`, `Upgrade`,
    `Proxy-Authorization`, `X-Forwarded-For`, `X-Real-IP`, or a header nominated by `Connection` (other than the
    protected names).
  - Header order, header case and auth replacement are otherwise unchanged; the existing forwarder and e2e tests pass.
- **Test plan**:
  - Pure tests in `forwarder.rs`: `is_hop_by_hop_request_header_covers_rfc_list`, `nominated_tokens_never_strip_auth_or_host`.
    In `response_processor.rs`: `connection_listed_header_names_parses_tokens` (comma lists, whitespace, case,
    invalid tokens ignored).
  - `e2e_tests.rs`: `e2e_strips_hop_by_hop_request_headers`. Use `MockUpstream::respond(MockResponse::json(200, ..))` and
    `send_raw_http` with `Connection: close, X-Foo`, `X-Foo: 1`, `Keep-Alive: 5`, `TE: trailers`, `Upgrade: h2c`,
    `X-Forwarded-For: 10.0.0.1`, `X-Keep: 1`. Assert through `upstream.requests()[0].header(..)` that only `X-Keep`
    survives.
  - `cargo test --lib -- proxy::forwarder proxy::response_processor proxy::e2e_tests`
- **Risks / compat**: Low. No supported CLI depends on these headers reaching the upstream. The raw path frames its own
  request, and `MockResponse` closes after each response, so dropping the client's `Connection` header is safe.
- **Depends on**: none (soft: after PROXYCORE-31)
- **Prior review notes**: The "Proxy-Authorization credential leak" framing was refuted (CLIs address cc-switch as an
  origin), hence P3. `trailer` and the auth/host protection for nominated tokens were added in review. The raw path
  emits names from `OriginalHeaderCases` only while they are still in the map, so removing a header from
  `ordered_headers` is enough.
- **Review notes**:
  - Skeptic 1 confirmed the ticket: hygiene only, low risk. The existing e2e test sends `Connection: close` but asserts
    nothing about it, so nothing breaks.
  - I corrected the skip-list line range (`:1771-1801`) and kept the plan unchanged.
  - Pitfall: compare names case-insensitively (`HeaderName` is lowercase already; tokens from `Connection` must be
    parsed with `HeaderName::from_bytes` after trimming, and invalid tokens skipped).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-09"></a>

### PROXYCORE-09: Remove the unused update_proxy_config command and its non-transactional restart path
- **Origin**: backlog PROXYCORE-09
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/commands/proxy.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/services/proxy.rs`, `src-tauri/src/proxy/server.rs`, `src/hooks/useProxyConfig.ts` (delete), `src/lib/api/proxy.ts`
- **Problem**:
  - `ProxyService::update_config` (`services/proxy.rs:3079-3168`) persists the new config, stops the server and
    re-binds. A bind failure leaves the proxy stopped with the new config persisted. It holds `self.server.write()`
    across `stop()` and calls `server.apply_runtime_config(&new_config)` (`:3164`).
  - The path is dead. Its only caller is the `update_proxy_config` command (`commands/proxy.rs:79-84`, registered at
    `lib.rs:1437`). The only frontend callers are `src/hooks/useProxyConfig.ts:14-27` (`invoke("update_proxy_config", …)`
    at `:27`) and `proxyApi.updateProxyConfig` (`src/lib/api/proxy.ts:70-72`); neither is imported or called anywhere,
    and no test or msw handler references them.
  - `ProxyServer::apply_runtime_config` (`server.rs:427`) has no other caller. PROXYCORE-15 added its own narrow
    `set_runtime_enable_logging` (`server.rs:422`).
  - The private `takeover_live_config_best_effort` (`services/proxy.rs:1646`) is called only from `update_config`
    (`:3137-3152`).
  - The shipped UI edits address/port only while the proxy is stopped and saves through the DB-only
    `update_global_proxy_config`. The dead path is an untested trap that a future UI change could wire up.
- **Proposed solution**:
  - Delete the `update_proxy_config` command and its `lib.rs` registration, `ProxyService::update_config`,
    `ProxyService::takeover_live_config_best_effort`, and `ProxyServer::apply_runtime_config`.
  - Delete `src/hooks/useProxyConfig.ts` and `proxyApi.updateProxyConfig`.
  - Keep: the DAO `Database::update_proxy_config` (`database/dao/proxy.rs:459`, 10+ live callers),
    `get_proxy_config`/`proxyApi.getProxyConfig`, `update_proxy_config_for_app`, `update_global_proxy_config`,
    `CircuitBreaker::update_config`, and the i18n keys `proxy.settings.toast.saved/saveFailed` (still used by
    `src/lib/query/proxy.ts`).
- **Acceptance criteria**:
  - `grep -rn '"update_proxy_config"\|commands::update_proxy_config\|updateProxyConfig\b\|useProxyConfig\|apply_runtime_config\|takeover_live_config_best_effort' src tests src-tauri/src`
    returns nothing.
  - `services/proxy.rs` no longer defines `pub async fn update_config(&self, config: &ProxyConfig)`.
  - `update_proxy_config_for_app`/`updateProxyConfigForApp` and the DAO `update_proxy_config` remain.
  - `pnpm typecheck`, `pnpm test:unit`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass.
- **Test plan**: Deletion only. Run `pnpm typecheck && pnpm test:unit`, then from `src-tauri/`
  `cargo clippy --all-targets -- -D warnings && cargo test --lib -- services::proxy proxy::`.
- **Risks / compat**: The removed IPC command has no callers. No persisted data changes. The callees of
  `takeover_live_config_best_effort` (`build_proxy_urls`, `apply_claude_takeover_fields_with_policy`,
  `require_current_provider_for_app`, `write_codex_takeover_live_for_provider`) all have other callers.
- **Depends on**: none. Batch with FU-22 (FEARCH), which deletes other dead proxy IPC commands in the same files.
- **Prior review notes**: The original "every taken-over CLI loses connectivity" impact was refuted (unreachable from
  the shipped UI). The transactional rewrite was rejected in favour of deletion. Do not touch
  `update_global_proxy_config`.
- **Review notes**:
  - Skeptic 1 showed the original AC grep (`grep -rnw "update_proxy_config…"`) could never pass because of the kept DAO
    method, and that deleting `update_config` leaves `takeover_live_config_best_effort` dead, which fails clippy
    `-D warnings`. I narrowed the grep, added that function to the deletion list, and excluded
    `CircuitBreaker::update_config` (`circuit_breaker.rs:210`) from the acceptance check, since a plain
    `fn update_config` grep would match it.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-10"></a>

### PROXYCORE-10: Serialize ProxyService::start so concurrent starts cannot double-bind
- **Origin**: backlog PROXYCORE-10
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/services/proxy.rs`
- **Problem**:
  - `start()` is check-then-act. It checks `if let Some(server) = self.server.read().await.as_ref()`
    (`services/proxy.rs:544`), creates and binds (`:555-560`), persists the ephemeral port (`:561-567`), and only then
    assigns `*self.server.write().await = Some(server)` (`:570`).
  - `set_takeover_for_app` holds only a per-app lock (`:735`) before `if !self.is_running().await { self.start().await?; }`
    (`:738-740`). Two concurrent `start()`s happen when two takeover toggles for different apps land together, when a
    toggle lands while `restore_proxy_state_on_startup` (`lib.rs:1763-1796`) is still restoring, or with a toggle plus
    `start_proxy_server` (`commands/proxy.rs:16`).
  - Fixed port (production): the second bind fails with "address in use" and that app's toggle shows an error. Port 0
    (tests, hand-edited DB): the two starters bind different ports, and interleaved persists can leave the DB port
    pointing at the server that was overwritten.
- **Proposed solution**: In `start()`, take `let mut guard = self.server.write().await;` before the "already running"
  check. If it is `Some`, return its info. Otherwise create, bind, persist and set `*guard = Some(server)` while still
  holding the guard. `ProxyServer::start` and `persist_ephemeral_listen_port_if_needed` (`:576`) never touch
  `self.server`, so this cannot deadlock.
- **Acceptance criteria**:
  - Two concurrent `start()` calls produce exactly one running server, and both return the same port.
  - The DB-persisted port equals `get_status().port`.
- **Test plan**:
  - `services/proxy.rs` test `concurrent_start_yields_single_server`, using the fixture of the existing start tests
    (`use_ephemeral_proxy_port`, `TempHome`, `#[serial]`). Park both starters deterministically:
    ```rust
    let guard = svc.server.write().await;
    let (a, b, _) = tokio::join!(svc.start(), svc.start(), async {
        tokio::task::yield_now().await; drop(guard);
    });
    // a, b Ok; a.port == b.port; db listen_port == status port; svc.stop()
    ```
    This fails on today's code (both starters see `None` and bind different ports).
  - `cargo test --lib -- services::proxy::tests::concurrent_start`
- **Risks / compat**: `is_running()`/`get_status()` readers wait for the bind (milliseconds).
- **Depends on**: none
- **Prior review notes**: There is no orphaned accept loop (dropping the old `Some(server)` drops its shutdown
  sender). The original `join!(start(), start())` test would pass on old code, hence the lock-parking test. P3: the
  window is milliseconds.
- **Review notes**:
  - Skeptic 1 confirmed the race and the test design, and found the earlier "UI + tray" premise obsolete: `tray.rs` now
    only reads `is_running` (`:625`). I replaced it with the real triggers (two toggles, a toggle during startup
    restore, or a toggle plus `start_proxy_server`).
  - Pitfall: do not call `self.is_running()` or `self.get_status()` while holding the write guard (tokio `RwLock` is
    not reentrant; that would deadlock). Use the guarded value directly.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-13"></a>

### PROXYCORE-13: Cut per-key and per-message copies in upstream body preparation (filter, canonicalize, Copilot merge)
- **Origin**: backlog PROXYCORE-13
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/body_filter.rs`, `src-tauri/src/proxy/json_canonical.rs`, `src-tauri/src/proxy/copilot_optimizer.rs`
- **Problem**:
  - `prepare_upstream_request_body` = `canonicalize_value(filter_private_params_with_whitelist(request_body, &[]))`
    (`forwarder.rs:3341-3343`) runs once per attempt (`:1464`) and again when body overrides apply (`:1472`).
  - The filter pushes `key.clone()` into a `path: Vec<String>` for every retained key (`body_filter.rs:94`), although
    only `path.last()` is ever read (`:82`). That is one `String` allocation per key of the whole conversation.
  - `canonicalize_value` collects every map into a `Vec`, sorts it and re-inserts into a new map
    (`json_canonical.rs:6-21`): one map reallocation per object.
  - `copilot_optimizer::merge_tool_results` phase 2 deep-clones the whole `messages` array
    (`copilot_optimizer.rs:233`, `Some(messages) => messages.clone()`), then clones each kept message (`:259`) and each
    tool-result content item (`:247`) again, before assigning the result back.
  - Leaves are moved in the first two cases, so the cost is modest; the Copilot merge is a real double deep copy for
    Copilot users.
- **Proposed solution**:
  - **Filter (no algorithm change)**: replace `path: &mut Vec<String>` with `parent_key: Option<&str>` in
    `filter_recursive_with_whitelist`. For each retained `(key, val)`, recurse with `Some(key.as_str())` and then move
    `key` into the output tuple. Arrays pass their own `parent_key` through unchanged (objects inside an array under
    `"properties"` still count as schema-name maps). Keep the by-value structure, the `removed_keys` debug log and the
    whitelist handling.
  - **Canonicalize**: replace the body of `canonicalize_value` with `let mut v = value; v.sort_all_objects(); v`
    (serde_json 1.0.149 with `preserve_order` sorts `IndexMap` keys recursively; keys are unique, so the result equals
    the old stable sort).
  - **Copilot merge phase 2**: `std::mem::take` the `messages` array out of `body` (restore it unchanged on the
    `len() <= 1` early return), iterate with `into_iter()`/`peekable()`, and move messages and content items instead of
    cloning. Keep the current output: every run of tool-result-only messages, including a run of length 1, is rebuilt as
    `{"role":"user","content":[..]}`.
- **Acceptance criteria**:
  - Output is byte-identical to the current implementation for the existing fixtures and the new equivalence cases.
  - The filter allocates no key `String` for retained keys; `merge_tool_results` performs no `messages.clone()` and no
    per-message or per-content-item `.clone()`.
- **Test plan**:
  - `body_filter.rs`: `filter_keeps_schema_name_maps_under_arrays` (array of objects under `properties` with
    `_`-prefixed keys kept; `_private` at the top level removed) plus the existing fixtures unchanged.
  - `json_canonical.rs`: `canonicalize_matches_previous_algorithm` (a private copy of the old sort-and-reinsert in the
    test module; compare serialized output for nested objects, arrays of objects, Unicode keys).
  - `copilot_optimizer.rs`: `merge_tool_results_rebuilds_single_tool_result_message`,
    `merge_tool_results_merges_consecutive_runs`, `merge_tool_results_preserves_non_tool_messages`,
    `merge_tool_results_single_message_body_unchanged`.
  - `cargo test --lib -- proxy::body_filter proxy::json_canonical proxy::copilot_optimizer proxy::forwarder`
- **Risks / compat**: Prompt-cache stability depends on canonical key order; the equivalence test guards it.
- **Depends on**: none
- **Prior review notes**: The original impact was overstated (P3). Use `Value::sort_all_objects()` rather than a new
  recursive function. The early return in `merge_tool_results` must not change singleton output.
- **Review notes**:
  - Skeptic 1 rated it PARTIALLY_CONFIRMED: the allocations are real but small and unmeasured, and the proposed in-place
    filter rewrite (`Map::retain` with a new recursion) carried the most semantic risk for the least gain.
  - I narrowed the ticket from M to S. The in-place filter rewrite is dropped. Instead, the filter keeps its by-value
    structure and only stops cloning keys (the `path` vector becomes a borrowed `parent_key`), which removes the
    allocation with no change to the schema-name-map rule.
  - Pitfall: the borrow of `key` passed as `parent_key` must end before `key` is moved into the output tuple; compute
    the filtered value first, then build the tuple.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-14"></a>

### PROXYCORE-14: Make the passthrough SSE inspector linear and bounded
- **Origin**: backlog PROXYCORE-14
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/sse.rs`, `src-tauri/src/proxy/response_processor.rs`
- **Problem**:
  - `strip_sse_field` allocates twice per call on the hot streaming path:
    `line.strip_prefix(&format!("{field}: ")).or_else(|| line.strip_prefix(&format!("{field}:")))` (`sse.rs:2-5`). It
    runs on every SSE line in the passthrough inspector (`response_processor.rs:750`) and in several converters.
  - `take_sse_block` (`sse.rs:8-23`) rescans the whole buffer from the start for both delimiters on every call. While a
    single large event accumulates (Gemini inline-image events are several MB) in 8–16 KiB chunks, the passthrough
    inspector (`response_processor.rs:743-746`) rescans the growing buffer once per chunk: O(n²/chunk) bytes, hundreds
    of MB to GB scanned for a 5 MB event.
  - The inspection buffer is used whenever a usage collector exists or DEBUG is on (`inspect_sse_events`, `:690-691`)
    and has no bound (`append_utf8_safe` at `:743`). A body without delimiters served with `stream: true` grows until
    the stream ends and duplicates the whole response in memory.
  - At end of stream the `None` arm `break`s (`:785-788`) and `finish()` runs (`:793`) without looking at what is left
    in `buffer`. A relay that ends with a final usage event and no trailing blank line loses that usage record.
- **Proposed solution**:
  - `strip_sse_field`: `line.strip_prefix(field)?.strip_prefix(':').map(|r| r.strip_prefix(' ').unwrap_or(r))` (same
    semantics, no allocation; `"data:  x"` keeps one leading space, `"database: x"` is rejected).
  - Add `pub(crate) fn take_sse_block_from(buffer: &mut String, scan_from: &mut usize) -> Option<String>` in `sse.rs`.
    It searches both delimiters starting at `scan_from.saturating_sub(3)` (clamped to a char boundary; the delimiters
    are ASCII, so stepping back to the previous boundary is enough), returns the earliest block exactly like
    `take_sse_block`, resets `*scan_from = 0` after a block is taken, and sets `*scan_from = buffer.len()` when none is
    found. `take_sse_block` stays unchanged for its other callers. Use the new function in the passthrough inspector
    only.
  - Factor the inspector's per-block processing into a helper. In the `None` arm, flush `utf8_remainder` lossily and,
    when inspecting, process a non-empty `buffer` as a final block, then `finish()`.
  - `const MAX_SSE_INSPECT_BUFFER: usize = 32 * 1024 * 1024`. On overflow, warn once, clear `buffer`, set
    `inspect_overflowed = true` and stop inspecting for the rest of the stream. Bytes still pass through unchanged and
    `finish()` still runs.
  - Do not change delimiters and do not add multi-line `data:` joining.
- **Acceptance criteria**:
  - `take_sse_block_from` returns the same block sequence as `take_sse_block` for every chunking of the test
    transcripts, including a `\r\n\r\n` or `\n\n` delimiter split across chunks.
  - Feeding one 5 MB event in 8 KiB chunks scans O(total bytes) (asserted by a scan counter on the inner helper or by
    checking that `scan_from` advances to `buffer.len()` after each miss).
  - A stream ending with `data: {"type":"message_delta","usage":{..}}` and no blank line delivers that event to the
    collector.
  - Passthrough bytes are unchanged in all cases; the inspection buffer never exceeds ~32 MiB plus one chunk.
  - The existing `sse.rs` test `strip_sse_field_accepts_optional_space` (`:93`) passes unchanged.
- **Test plan**:
  - `sse.rs`: `strip_sse_field_rejects_prefix_collisions` (`"database: x"` with field `"data"` gives `None`),
    `take_sse_block_from_matches_take_sse_block_for_all_splits` (split a short CRLF + LF transcript at every byte offset),
    `take_sse_block_from_resumes_scan_after_miss`.
  - `response_processor.rs`: `passthrough_flushes_trailing_event_without_blank_line`,
    `passthrough_inspect_buffer_overflow_disables_inspection` (parameterise the cap through an inner fn so the test
    does not allocate 32 MiB). Use an `SseUsageCollector` that captures events and `futures::stream::iter` chunks.
  - `cargo test --lib -- proxy::sse proxy::response_processor`
- **Risks / compat**: The flushed trailing event is one the client's own SSE decoder may have discarded (the SSE spec
  drops an unterminated event at EOF); recording its usage reflects what the relay billed. A partially received final
  event fails JSON parsing and is ignored as today.
- **Depends on**: none
- **Prior review notes**: Impact is speculative for conformant upstreams (P3). New delimiters and multi-line joining
  were dropped. The cap is 32 MiB (multi-MB Gemini image events), and overflow stops inspection instead of clearing
  mid-event. `sse.rs` already has its own `strip_sse_field` test, so nothing must move before PROXYCORE-17.
- **Review notes**:
  - Skeptic 1 pointed out that the trailing-event flush is usage accounting for non-conformant relays, not a
    correctness fix, and that the ticket missed the clearest measurable cost: the O(n²) rescan in `take_sse_block`.
    PROXYXFORM's out-of-lane notes ask for the same thing. I added the resumable scan, reframed the flush, and changed
    the type to perf.
  - The new scanner is used only in `response_processor.rs` (this lane). The converters under `proxy/providers/` keep
    `take_sse_block`; adopting the scanner there is a PROXYXFORM follow-up (see Out-of-lane notes).
  - Pitfall: `scan_from` must be reset to 0 after `buffer.drain(..)`, otherwise the next search starts past the new
    data. Keep the per-stream state (`buffer`, `scan_from`, `inspect_overflowed`) inside the `stream!` block.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-23"></a>

### PROXYCORE-23: Close client connections after each response so header case is captured per request, and keep repeated header values
- **Origin**: new
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/server.rs`, `src-tauri/src/proxy/hyper_client.rs`, `src-tauri/src/proxy/test_support.rs`, `src-tauri/src/proxy/e2e_tests.rs`
- **Problem**:
  - `serve_connection` peeks the socket once per TCP connection (`stream.peek(&mut peek_buf)`, `server.rs:474-484`),
    and the `service_fn` closure hands that one capture to every request on the connection
    (`let cases = original_cases.clone();`, `:513`, inserted at `:520`). The http1 builder (`:529-532`) leaves
    keep-alive on, and Node clients such as Claude Code reuse connections.
  - `build_raw_request` (`hyper_client.rs:696-760`) walks the captured names in order and appends names that were not
    captured in lowercase at the end. For the 2nd+ request on a connection, headers absent from the first request lose
    their original case and position, which is the property the raw path exists for. The only e2e header-case test
    sends one request with `Connection: close` (`e2e_tests.rs:30-50`).
  - Separate latent bug in the same function: after emitting one value for a captured name it does
    `emitted.insert(lower_name.clone())` (`:738`), and the "proxy-added" loop skips every name in `emitted`
    (`:745-747`). If the map holds more values for a name than the capture has entries, the extra values are dropped.
  - Real-world impact is small (Claude Code sends nearly the same header set on every request), hence P3.
- **Proposed solution**:
  - `server.rs`: build the connection with `.keep_alive(false)` so each request arrives on its own connection and the
    peek always matches the request being served. hyper 1.8 then sends `connection: close` and closes after the
    response. Add a comment explaining why. Recording the head per request through an IO wrapper was considered and
    rejected: it has to track Content-Length/chunked framing to find the next head.
  - `hyper_client.rs`: in the second loop, for names already partly emitted, write the remaining values (skip the first
    `value_cursor[name]` values) instead of skipping the name.
  - `test_support.rs`: add `pub(crate) async fn send_raw_http_sequence(port, &[&[u8]]) -> Vec<RawHttpResponse>`, which
    sends each request on the current socket and opens a new socket only if the previous response carried
    `connection: close` or the socket reached EOF.
- **Acceptance criteria**:
  - A request sent without `Connection: close` gets a response with `connection: close`, and the proxy closes the
    socket afterwards.
  - A second request, sent after the first completes, with an extra header `x-Second-Case: 1` reaches the upstream with
    its own exact header case and order.
  - `build_raw_request` with `headers` holding two `x-dup` values and a capture holding one emits both values.
- **Test plan**:
  - `hyper_client.rs`: `build_raw_request_keeps_extra_values_for_captured_name`.
  - `e2e_tests.rs`: `e2e_proxy_closes_client_connection_after_response` (raw socket, no `Connection` header; assert the
    response header and EOF), `e2e_second_request_preserves_its_own_header_case` (two `MockResponse::json(200, ..)`
    actions in `MockUpstream::start`; `send_raw_http_sequence`; assert `header_names()` of `requests()[1]`). On today's
    code the helper reuses the open socket and the second assertion fails.
  - `cargo test --lib -- proxy::hyper_client proxy::server proxy::e2e_tests`
- **Risks / compat**: One extra TCP handshake per request from client to proxy (loopback: microseconds; LAN: about
  1 ms). Server-side TIME_WAIT entries at Claude Code request rates (a few per second) are far from exhausting ports on
  any OS. Drain/shutdown logic is unaffected.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the per-connection capture and the latent duplicate-value drop, and that `keep_alive(false)`
    makes hyper 1.8.1 send `connection: close`.
  - Skeptic 1 found that the original AC ("two requests from one client socket") contradicts the fix. Skeptic 2 asked
    for an explicit `connection: close` assertion instead of a helper that silently reconnects. I did both: a separate
    test asserts the close, and the reconnect-on-close helper keeps the case test discriminating on today's code.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-26"></a>

### PROXYCORE-26: Send Retry-After on the 503 returned when every queued provider's breaker is open
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/circuit_breaker.rs`, `src-tauri/src/proxy/provider_router.rs`, `src-tauri/src/proxy/handler_context.rs`, `src-tauri/src/proxy/error.rs`, `src-tauri/src/proxy/error_mapper.rs`, `src-tauri/src/proxy/handlers.rs`
- **Problem**:
  - When every queued breaker is Open, `select_providers` returns `AppError::AllProvidersCircuitOpen`
    (`provider_router.rs:100-104`). `RequestContext::new` maps it to `ProxyError::AllProvidersCircuitOpen`
    (`handler_context.rs:139-141`), and every handler, Claude and Codex alike, propagates it with `?`
    (`handlers.rs:208`, `:750`, `:835`, `:945`). `IntoResponse` renders a bare 503 JSON (`error.rs:173-175`) with no
    `Retry-After`.
  - The router knows when the first breaker becomes probe-able, but clients do not. The Anthropic SDK in Claude Code
    therefore retries the 503 on its short default backoff and can use up its retries while every breaker is still Open,
    then shows a hard failure. With `retry-after` under 60 s it waits for the probe window instead.
- **Proposed solution**:
  - If PROXYCORE-25 has not landed, add `CircuitBreaker::open_remaining(&self) -> Option<Duration>` (5 lines; Some only
    in Open, saturating, no state change).
  - `ProviderRouter::min_open_remaining_for_queue(&self, app_type: &str) -> Option<Duration>`: read the queued ids with
    `db.get_failover_queue(app_type)` (only on this error path), and return the minimum `open_remaining` over the
    breakers of those ids only. Breakers of providers removed from the queue stay in the map and must not shorten the
    hint.
  - Change the variant to `ProxyError::AllProvidersCircuitOpen { retry_after_secs: Option<u64> }` (sites: `error.rs:34`,
    `:173`; `error_mapper.rs:39`, `:83`; `handlers.rs:1713`; `handler_context.rs:140`). `handler_context.rs` fills it
    with the minimum rounded up, at least 1. `AppError` stays unchanged.
  - In `IntoResponse`, add `Retry-After: N` for this variant (reuse `apply_error_response_headers` from PROXYCORE-21 if
    it has landed). Do not change `build_codex_proxy_error_response`: this error never reaches it.
- **Acceptance criteria**:
  - With two queued providers Open (timeouts 30 s and 60 s, tripped just now), the 503 carries `Retry-After` between 1
    and 30.
  - A breaker of a provider that is not in the queue does not affect the value.
  - Other 503s (`NoProvidersConfigured`, `NoAvailableProvider`) and the JSON body are unchanged.
- **Test plan**:
  - `provider_router.rs`: `min_open_remaining_picks_soonest_queued_breaker`, `min_open_remaining_ignores_non_queued_breakers`,
    `min_open_remaining_none_without_open_breakers`.
  - `error.rs`: `all_providers_circuit_open_response_has_retry_after`, `all_providers_circuit_open_without_hint_has_no_retry_after`.
  - `cargo test --lib -- proxy::provider_router proxy::error proxy::circuit_breaker`
- **Risks / compat**: SDKs may cap honoured delays (the Anthropic SDK ignores values of 60 s or more and falls back to
  its own backoff), so behaviour is never worse than today. With the default 60 s breaker timeout, a request right
  after a trip gets 60 (ignored); later ones get smaller values (honoured).
- **Depends on**: none
- **Review notes**:
  - Both skeptics found the Codex part mis-targeted: the error is produced only in `RequestContext::new` and reaches the
    client through `IntoResponse`, never through `build_codex_proxy_error_response` (which needs a ctx, and
    `forward_with_retry` returns `NoAvailableProvider` when all permits are denied, `forwarder.rs:1011-1023`). I
    verified it (the only constructor is `handler_context.rs:140`), removed the Codex builder change and its test, and
    noted that `handlers.rs:1713` is unreachable for this error.
  - Both asked to restrict the minimum to queued providers; done.
  - I removed the hard dependency on PROXYCORE-25 (26 adds `open_remaining` itself when needed). Soft ordering: after
    PROXYCORE-21 (same `IntoResponse`).
  - Value is modest (see Risks), hence P3 and value 2.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-28"></a>

### PROXYCORE-28: Cut per-request SQLite work in provider selection and result recording
- **Origin**: new
- **Type**: perf
- **Priority**: P3
- **Effort**: M
- **Files**: `src-tauri/src/database/dao/failover.rs`, `src-tauri/src/database/dao/providers.rs`, `src-tauri/src/proxy/provider_router.rs`, `src-tauri/src/proxy/handler_context.rs`, `src-tauri/src/proxy/circuit_breaker.rs`
- **Problem**: For every proxied request with auto-failover on:
  - `RequestContext::new` reads `get_proxy_config_for_app` (`handler_context.rs:97-102`), then `select_providers` reads
    it again (`provider_router.rs:45-51`).
  - `select_providers` calls `get_all_providers(app_type)` (`provider_router.rs:55`). That function JSON-parses
    `settings_config` and `meta` for every provider of the app and prepares and runs one extra `provider_endpoints`
    query per provider inside the row loop (`database/dao/providers.rs:72-104`, with `conn.prepare`, not
    `prepare_cached`). Only the queued providers are then used. It also runs `get_failover_queue`
    (`provider_router.rs:58-63`).
  - Every attempt's `record_result` reads `get_proxy_config_for_app` again only for `circuit_failure_threshold`
    (`provider_router.rs:139-142`), although the breaker holds the same value (kept in sync by `update_app_configs`,
    `:212-220`, called from `commands/proxy.rs:131-147` and `:429-446`).
  - All of this runs under the app-wide `lock_conn!` std mutex on a tokio worker: `N + 5` SQL statements plus N
    settings/meta JSON parses per request (N = providers of the app), where 2 statements and Q parses (Q = queued
    providers) suffice.
  - The proxy never reads `meta.custom_endpoints` (no match in `src-tauri/src/proxy/`), and the failover-off branch
    already uses `get_provider_by_id`, which skips endpoints (`provider_router.rs:93`). `get_failover_providers`
    (`failover.rs:52-61`) is unused and orders differently from the queue.
  - The cost is roughly a millisecond per request at typical N; the last phase deferred this item "until there are
    measurements" (`docs/roadmap/next-phase/PROXYCORE.md:632`), so this ticket must produce one.
- **Proposed solution**:
  - Replace `get_failover_providers` with `get_failover_queue_providers(app_type) -> Result<Vec<Provider>, AppError>`:
    - one SELECT `… WHERE app_type = ?1 AND in_failover_queue = 1 ORDER BY COALESCE(sort_index, 999999), id ASC` (the
      exact order of `get_failover_queue`, `failover.rs:28-30`);
    - rows mapped by a shared `fn provider_from_row` extracted from `get_provider_by_id` (`providers.rs:130-175`);
    - no endpoint queries. Doc comment: the returned providers have empty `custom_endpoints` and must never be
      persisted.
  - Split `select_providers` into `select_providers_with(app_type, auto_failover_enabled)`. `RequestContext::new` passes
    `app_config.auto_failover_enabled`; `select_providers` stays as a wrapper for `handlers.rs:152` and tests. The
    failover-off branch is unchanged.
  - `record_result`: read the threshold from the breaker (add `CircuitBreaker::failure_threshold(&self) -> u32`)
    instead of the DB.
  - Measurement: add an `#[ignore]` test `select_providers_timing_30_providers` that times 1,000 selections with 30
    providers (10 queued) and prints the mean; run it before and after and put both numbers in the commit body.
- **Acceptance criteria**:
  - Selected provider order is identical to `get_failover_queue` order, including null `sort_index` and ties.
  - By inspection: the selection path calls neither `get_all_providers` nor `get_failover_queue`, and `record_result`
    does not call `get_proxy_config_for_app`.
  - All `provider_router`, `services::proxy` and `e2e_tests` failover tests pass; the commit body records the
    before/after timing.
- **Test plan**:
  - `failover.rs`: `get_failover_queue_providers_matches_queue_order` (null `sort_index`, equal `sort_index` with id
    tie-break, non-queued excluded, other app excluded).
  - `provider_router.rs`: `select_providers_with_uses_queue_order_and_skips_open_breakers`,
    `record_result_uses_breaker_threshold_for_health`, the `#[ignore]` timing test.
  - `cargo test --lib -- database::dao::failover proxy::provider_router proxy::e2e_tests services::proxy`; then
    `cargo test --lib -- --ignored select_providers_timing` before and after.
- **Risks / compat**: Providers from the new query have empty `custom_endpoints`, as on the failover-off path; the
  proxy does not read them. After a DB restore or sync rewrites `proxy_config` while the proxy runs, DB health follows
  the breaker's threshold until the next config update, which matches what the breaker actually does. No schema change.
- **Depends on**: none
- **Review notes**:
  - Both skeptics verified every fact but downgraded the value: the last phase deferred exactly this work for lack of
    measurements, and the ticket still had none. I lowered it from P2 to P3 and added a required before/after timing.
  - I added the "never persist router-loaded providers" doc note and the threshold-staleness note (skeptics 1 and 2).
  - Coordination: CONFIG-26 adds `get_provider_with_endpoints` to the same `database/dao/providers.rs`. Batch them, or
    let the second one reuse `provider_from_row`. The N+1 inside `get_all_providers` itself stays a DATA-lane note.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-29"></a>

### PROXYCORE-29: Drop redundant deep copies of the request body in the Claude handler and the retry loop
- **Origin**: new
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/proxy/handlers.rs`, `src-tauri/src/proxy/forwarder.rs`
- **Problem**:
  - The Claude handler deep-copies the whole request (the full conversation, often MBs of tool results and base64
    images): `forward_with_retry(…, body.clone(), …)` (`handlers.rs:226-234`). The copy exists only so that
    `handle_claude_transform` can call `extract_anthropic_tool_schema_hints(original_body)` after forwarding
    (`handlers.rs:433`), and the hints are consumed only when `api_format == "gemini_native"` (`:443-449`,
    `:606-612`). The other handlers move `body` (`handlers.rs:764`, `:850`, `:960`, `:1793`).
  - `forward_with_retry_inner` deep-copies again for every provider attempt, even when nothing mutates the copy:
    `let mut provider_body = if optimizer && bedrock { body.clone() + optimize } else { body.clone() }`
    (`forwarder.rs:620-633`).
  - `forward()` then copies once more to apply model mapping (`forwarder.rs:1097`, `:1101`).
  - A Claude request therefore makes 3 full deep copies before the first upstream byte, plus 2 per failover attempt;
    1 per attempt is enough.
- **Proposed solution**:
  - `handlers.rs`: before forwarding, compute
    `let tool_schema_hints = ctx.get_providers().iter().any(|p| get_claude_api_format(p) == "gemini_native").then(|| transform_gemini::extract_anthropic_tool_schema_hints(&body)).filter(|h| !h.is_empty());`.
    `gemini_native` comes only from the static `get_claude_api_format` (Copilot resolves to `openai_*` only,
    `forwarder.rs:2412-2433`), so this is exact. Change `handle_claude_transform` to take
    `tool_schema_hints: Option<AnthropicToolSchemaHints>` instead of `original_body`, and move `body` into
    `forward_with_retry`.
  - `forwarder.rs`: make `provider_body` a `Cow<'_, Value>`:
    - `Cow::Borrowed(&body)` unless the Bedrock optimizer applies (`Cow::Owned` then);
    - the signature and budget rectifiers call `provider_body.to_mut()` before mutating (`:779`, `:875`);
    - the media retry still clones from `&*provider_body` (`:689`), because it needs a modified copy;
    - `forward()` keeps taking `&Value`.
- **Acceptance criteria**:
  - The Claude handler no longer clones `body`.
  - In `forward_with_retry_inner`, `body.clone()` appears only in the Bedrock-optimizer branch.
  - Tool-schema hints are computed only when a selected provider uses `gemini_native`, and Gemini-native transforms
    behave as before. All forwarder, handlers and e2e tests pass.
- **Test plan**:
  - `handlers.rs`: unit-test the extracted helper: `tool_schema_hints_none_without_gemini_native_provider`,
    `tool_schema_hints_computed_for_gemini_native_provider`, `tool_schema_hints_none_for_body_without_tools`.
  - PROXYCORE-32's rectifier and media flow tests guard the `Cow` change.
  - `cargo test --lib -- proxy::handlers proxy::forwarder proxy::e2e_tests`
- **Risks / compat**: Hints are now computed when any selected provider is Gemini-native, even if an earlier
  passthrough provider answers; that matches today's behaviour after a failover. Borrowing the owned `body` across
  awaits in the loop compiles (`&Value` is `Send`).
- **Depends on**: PROXYCORE-32
- **Review notes**:
  - Both skeptics confirmed the three copies and that a `Cow` with `to_mut()` at the two mutation sites is correct.
  - Skeptic 1 found the hints are consumed only for `gemini_native` and asked to gate on that rather than on
    `needs_transform`; skeptic 2 suggested computing them unconditionally. I chose the `gemini_native` gate: it is exact
    (verified in `resolve_claude_api_format`) and avoids any work for the common passthrough and OpenAI-format cases.
  - PROXYCORE-13 (the smaller per-key copies in body preparation) is separate and independent.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxycore-30"></a>

### PROXYCORE-30: Stop following cross-origin redirects on forwarded requests and report upstream redirects as a clear 502
- **Origin**: new
- **Type**: fix
- **Priority**: P3
- **Effort**: M
- **Files**: `src-tauri/src/proxy/http_client.rs`, `src-tauri/src/proxy/forwarder.rs`, `src-tauri/src/proxy/e2e_tests.rs`
- **Problem**:
  - `build_client` (`http_client.rs:216-262`) sets no `.redirect(..)`, so reqwest's default `Policy::limited(10)`
    applies. The forwarder's reqwest path uses that shared client (`super::http_client::get()`, `forwarder.rs:2058`) for
    every upstream except native Claude over the raw path (Codex, Gemini, Copilot, transform-Claude, and any provider
    behind a SOCKS5 proxy).
  - On a cross-host (or cross-port) hop, reqwest 0.12.28 strips only `authorization`, `cookie`, `cookie2`,
    `proxy-authorization` and `www-authenticate` (`reqwest/src/redirect.rs:239-251`). Provider keys sent as `x-api-key`
    or `x-goog-api-key` are re-sent to whatever host the redirect names (for example an accidental
    `api.example.com` → `www.example.com` or a parking page), while `Authorization: Bearer` providers silently lose
    their key and get a confusing 401 from the new host.
  - The raw hyper path follows nothing. An unfollowed 3xx becomes `UpstreamError { status: 30x }` and reaches the client
    as a bare 3xx JSON without `Location`, which SDKs handle poorly.
  - The last phase recorded this as an open design question (`docs/roadmap/next-phase/PROXYCORE.md:630`).
- **Proposed solution**:
  - `fn forwarding_redirect_allowed(prev: &Url, next: &Url) -> bool`: true only when the host is the same (ASCII
    case-insensitive) and either the scheme and `port_or_known_default()` are the same, or it is an upgrade from
    `http` on port 80 to `https` on port 443.
  - `pub(crate) fn forwarding_redirect_policy() -> reqwest::redirect::Policy` with `Policy::custom`: error after 5
    hops; `attempt.follow()` when `forwarding_redirect_allowed(attempt.previous().last(), attempt.url())`; otherwise
    `attempt.stop()`. Same-origin redirects keep today's behaviour for every status (the policy cannot see the method,
    so it does not try to special-case 301/302/303).
  - `build_client(proxy_url, redirect: Policy)`. Keep `GLOBAL_CLIENT` with the default policy for other services. Add a
    `FORWARD_CLIENT` static that `init`, `apply_proxy` (and `update_proxy`, unless PROXYCORE-17 deleted it) rebuild
    together with it, and `pub fn get_for_forwarding() -> Client`. Use it at `forwarder.rs:2058`.
  - In the forwarder's non-2xx branch (`forwarder.rs:2141-2174`), when the status is 3xx (raw or reqwest path), return
    `UpstreamError` with status 502 and a JSON body
    `{"error":{"type":"upstream_redirect","message":"Upstream answered <status> redirecting to <host>; cc-switch does not follow cross-origin redirects. Check the provider base URL."}}`.
    Use the `Location` host only (resolved against the request URL), never the path or query, and `log::warn!` the same
    host. 3xx and 502 are both `Retryable` in `categorize_proxy_error`, so failover behaviour is unchanged.
  - Add a release-note line (in the PR body) for users of relays that redirect across hosts.
- **Acceptance criteria**:
  - A 307 to another port or host is not followed: the second upstream receives no request, and the client gets a 502
    naming the redirect host (not its path or query).
  - A same-origin 308 is followed with method, body and `x-api-key` intact; a same-origin 301 for a GET is followed.
  - Services using `http_client::get()` keep the default policy.
  - `apply_proxy` rebuilds the forwarding client.
- **Test plan**:
  - `http_client.rs` (reqwest client built with `Client::builder().no_proxy().redirect(forwarding_redirect_policy())`
    against `MockUpstream`s):
    - `forwarding_redirect_allowed_rules` (pure table: same origin, other port, other host, http:80→https:443,
      https→http);
    - `forwarding_policy_blocks_cross_origin_307`;
    - `forwarding_policy_follows_same_origin_308_with_body`;
    - `forwarding_policy_follows_same_origin_301_for_get`;
    - `#[serial] apply_proxy_rebuilds_forwarding_client` (a `MockUpstream` acting as an HTTP proxy records the
      absolute-form request line after `apply_proxy(Some(..))`; reset with `apply_proxy(None)` at the end).
  - `e2e_tests.rs`: `e2e_upstream_redirect_becomes_502_with_host_hint` (Claude provider on the raw path; upstream
    answers `307` with `Location: http://elsewhere.invalid/v1/messages?key=secret`; assert 502, `elsewhere.invalid` in
    the message, no `secret`).
  - `cargo test --lib -- proxy::http_client proxy::forwarder proxy::e2e_tests`
- **Risks / compat**: A relay that 307s across hosts with `x-api-key`/`x-goog-api-key` auth worked before and now fails
  over or returns the 502 hint; that is the intended trade-off and needs the release note. Same-origin redirects behave
  as before. A second client means a second connection pool (negligible).
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 rated it PARTIALLY_CONFIRMED: the mechanics are right, but the "security" framing is weak (the relay
    already holds the key), and the proposed 307/308-only policy broke working setups (same-origin 301 http→https for
    `GET /models`). Skeptic 2 found the http→https rule contradicted the same-port rule, and placed the rebuild test in
    `http_client.rs` with `#[serial]`.
  - I changed the type to fix, narrowed the policy to "stop only cross-origin hops" (same-origin keeps reqwest's
    default), defined the http:80→https:443 upgrade explicitly, and replaced the bare 3xx with a 502 plus host hint, as
    skeptic 1 suggested.
  - Ordering: after PROXYCORE-21 (same non-2xx branch; the synthesized 502 must carry no passthrough headers) and in
    coordination with PROXYCORE-17 (`update_proxy`).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-08"></a>

### FU-08: Unquote legacy Gemini env values in the proxy adapter, and make the Gemini .env editor parse and serialize like dotenv
- **Origin**: follow-up FU-08
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/gemini.rs, src/utils/dotenv.ts (new),
  src/components/providers/forms/hooks/useGeminiConfigState.ts, tests/utils/dotenv.test.ts (new)
- **Problem**:
  - Backend: `GeminiAdapter::extract_key_raw` (`gemini.rs:124-150`) only trims `env.GEMINI_API_KEY`;
    `extract_base_url` (`:163-170`) uses `env.GOOGLE_GEMINI_BASE_URL` as stored (only trims a trailing `/`) and
    returns `Ok("")` for an empty value; `provider_type` (`:49-60`) checks the raw key for `ya29.` / `{`.
    `gemini_config.rs:42 unquote_legacy_env_value` exists (CONFIG-13) and is used by `provider.rs:172-179` and
    `services/provider/mod.rs:3834-3852`, but the proxy adapter never calls it, and no migration unquotes old rows. A
    quoted `"AIza…"` key is sent as `x-goog-api-key: "AIza…"` (401), a quoted `"ya29.…"` token is not detected as
    OAuth, and a quoted base URL builds `"https://…"/v1beta/...`. This hits failover to non-current Gemini providers
    and any provider edited during takeover.
  - Frontend: `useGeminiConfigState.ts:57-74 envStringToObj` splits each line at the first `=` and trims. It keeps
    wrapping quotes, keeps `export ` in the key and keeps ` # comment` tails. `envObjToString` (`:26-55`) writes
    `${key}=${value}` raw, so newlines and `#` do not round-trip. It is used on submit (`ProviderForm.tsx:992`) and by
    useGeminiCommonConfig (`:259`, `:313`, `:349`, `:390`, `:424`, `:476`, `:497`).
- **Proposed solution**:
  1. Backend: in `extract_key_raw` and `extract_base_url`, apply
     `crate::gemini_config::unquote_legacy_env_value(v.trim()).trim()` to the env values before the
     `ya29.`/JSON detection and before the trailing-`/` trim; treat an empty result as missing (fall through to the
     next source, as the key path already does).
  2. Frontend: add pure `parseDotenv(text): Record<string,string>` and `serializeDotenv(entries, priorityKeys)` in
     `src/utils/dotenv.ts`, mirroring `gemini_config.rs`:
     - parse with the **same** dotenv v16 line regex as `DOTENV_LINE` (`gemini_config.rs:29-33`), applied with the
       `gm` flags to the whole text after stripping a leading BOM and normalizing `\r\n`/`\r` to `\n`. That gives
       the optional `export `, keys `[A-Za-z0-9_.-]+`, the `=` or `: ` separator, `'…'` / `"…"` / `` `…` `` values
       (multi-line allowed; `"…"` expands only `\n`/`\r`), unquoted values cut at the **first `#`** (with or without
       a preceding space) and trimmed, and the last duplicate winning;
     - serialize each value with the same rule as `serialize_env_value` (`gemini_config.rs:96-115`): plain when there
       is no `#`/CR/LF, no surrounding whitespace and no leading quote; else `'…'`, else `"…"` (escaping `\n`/`\r`),
       else `` `…` ``, else `'…'`.
     Use them inside `envStringToObj` / `envObjToString`, keeping the priority-key ordering.
- **Acceptance criteria**:
  - Backend: env `GEMINI_API_KEY="AIza-k"` → header `x-goog-api-key: AIza-k`; `'ya29.t'` →
    `ProviderType::GeminiCli` with `Authorization: Bearer ya29.t`; `GOOGLE_GEMINI_BASE_URL="https://g.example/"` →
    `https://g.example`; an empty base URL in env falls through to `base_url`; unquoted values and the existing
    gemini.rs tests are unchanged.
  - Frontend: `envStringToObj` returns `sk-1` for `GEMINI_API_KEY="sk-1"`, `K=v` for `export K=v`, `abc` for both
    `K=abc # c` and `K=abc#def`, `a # b` for `K='a # b'`, `colon` for `K: colon`; dotted/dashed keys are kept; the TS
    parser matches **every** case of Rust `parse_env_file_dotenv_cases` (`gemini_config.rs:547-580`);
    `parse(serialize(m)) == m` for values with spaces, `#`, quotes and newlines.
- **Test plan**: `gemini.rs`: `quoted_env_api_key_is_unquoted`, `quoted_oauth_token_is_detected`,
  `quoted_base_url_is_unquoted`, `empty_env_base_url_falls_through`. `tests/utils/dotenv.test.ts`: a table copied
  verbatim from the Rust cases, plus round-trip tests and a priority-key ordering test. Run
  `cargo test --lib -- proxy::providers::gemini`, `pnpm test:unit -- dotenv`, `pnpm typecheck`.
- **Risks / compat**: Values that intentionally start and end with matching quotes lose them (the same rule the .env
  writer already applies). Stored data is not rewritten; the next save from the form stores unquoted values, which the
  backend writer re-quotes when needed. No new UI strings (no i18n change).
- **Depends on**: none
- **Prior review notes**: Top-level `apiKey`/`base_url` fallbacks do not come from .env text, so unquoting them is
  optional. Deep-link and terminal-env quoting are out of scope. The frontend half is FEARCH-adjacent; keep both
  halves in one ticket because they share the dotenv rules and fixtures.
- **Review notes**: Skeptic 2 confirmed it (0.8) with one required correction, now applied: dotenv (and the Rust
  parser) cut an unquoted value at the **first `#`**, not at the first ` #` (`("K=abc#def","K","abc")` at
  `gemini_config.rs:551`). As originally written, the TS parser would have failed its own "matches every Rust case"
  criterion. Also added: the `K: v` separator and multi-line quoted values (both follow from reusing the exact regex),
  and the empty-base-URL fall-through. Implementer: copy the regex from `DOTENV_LINE` (it is valid JS); do not
  hand-write a line splitter, because multi-line quoted values need whole-text matching. No other ticket in this plan
  edits `useGeminiConfigState.ts`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-07"></a>

### PROXYXFORM-07: Preserve typed tool-output content items (text/images) on the Codex Responses→Chat path
- **Origin**: backlog PROXYXFORM-07
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/transform_codex_chat.rs
- **Problem**:
  - Codex sends `function_call_output.output` as an array of content items for image-producing tools
    (`view_image`, MCP image results). The Chat conversion stringifies it (`transform_codex_chat.rs:627-645`):
    `Some(v) => canonical_json_string(v)`. Base64 `input_image` data URLs therefore end up as huge text inside a
    `role:"tool"` message.
  - The `custom_tool_call_output | tool_search_output` branch (`:646-660`) serializes the **whole item**
    (`let output = canonical_json_string(item);`), so `type`/`call_id` noise and any typed `output` array end up in
    the tool text. The Codex→Anthropic path already reads the `output` field and parses typed arrays (test
    `test_structured_tool_output_preserves_text_and_image_blocks`, `transform_codex_anthropic.rs:2497`).
  - Media prevention runs **after** this transform (`forwarder.rs:1370-1373` transform; `:1458-1460`
    `apply_media_prevention` for Codex/GrokBuild → `:262-279`). The sanitizer cannot see base64 inside a tool
    string, so these images also bypass the user's text-only-model protection.
- **Proposed solution**:
  - Add `fn typed_tool_output_parts(output: &Value) -> Option<(String, Vec<Value>)>`. It accepts **only** non-empty
    arrays whose elements are all objects with `type` in {`input_text`, `output_text`, `input_image`, `input_file`}.
    It returns the joined text of the text items (or `[see attached media]` when there is none) and the image/file
    items converted with the same rules `responses_content_to_chat_content` (`:975-1060`) applies to the user role.
  - `function_call_output`: string → unchanged path; typed array → helper; any other value → unchanged
    (`canonical_json_string`).
  - `custom_tool_call_output | tool_search_output`: if the item has an `output` field, use it like
    `function_call_output` (string → `canonicalize_json_string_if_parseable`, typed array → helper, other value →
    `canonical_json_string(output)`). Keep today's whole-item serialization **only** when there is no `output` field
    (this is the normal `tool_search_output` shape, which carries `tools`, see the test near `:2113`).
  - Collect media in a new `pending_tool_media: Vec<Value>`. Flush it as one
    `{"role":"user","content":[{"type":"text","text":"[attachments from tool outputs]"}, …image_url parts]}` message
    when the contiguous run of output items ends: before any item that is not an output item, and at end of input
    before the final `flush_pending_tool_calls` (`:748-765`) / `attach_pending_reasoning_to_previous_assistant`. The
    flush must not touch `pending_reasoning` or `last_assistant_index`.
  - No `TOOL_RESULT_ERROR_MARKER` detection (Codex clients never emit it).
- **Acceptance criteria**:
  - No `;base64,` substring appears in any `role:"tool"` content for typed image outputs.
  - Tool messages stay contiguous; the images appear in the following `user` message as `image_url` parts.
  - `custom_tool_call_output` with a string `output` produces exactly that string as tool content (no
    `call_id`/`type`).
  - `tool_search_output` without an `output` field produces byte-identical tool content to today.
  - `responses_request_to_chat_keeps_multiple_tool_calls_adjacent_to_outputs` (`:2870`, expects
    `"[\"main.rs\",\"lib.rs\"]"`) passes unmodified.
  - `reasoning_content` attachment for a later `reasoning → function_call` group is unchanged.
- **Test plan**: in `transform_codex_chat.rs` tests add `function_call_output_text_items_become_plain_text`,
  `function_call_output_image_is_moved_after_tool_group`,
  `parallel_outputs_keep_tool_messages_contiguous_before_moved_images`,
  `moved_images_do_not_disturb_following_reasoning_and_tool_call`,
  `mixed_string_array_output_still_uses_canonical_json`, `custom_tool_call_output_uses_output_field`,
  `tool_search_output_without_output_field_is_unchanged`. Run
  `cargo test --lib -- proxy::providers::transform_codex_chat::`.
- **Risks / compat**: Images now become Chat `image_url` parts, which the post-transform sanitizer handles
  (`media_sanitizer.rs:329`), and the reactive media retry also covers Codex (`forwarder.rs` test
  `media_retry_should_trigger("Codex", …)` near `:5375`). A text-only upstream that neither the heuristic nor the
  user's settings catch may now return an image error instead of receiving a huge string; that error triggers the
  media retry when `request_media_fallback` is on. The custom-tool text shape changes once, which invalidates
  prompt-cache prefixes for sessions in progress.
- **Depends on**: none
- **Prior review notes**: Only typed content-item arrays are special-cased because a Chat-side plain-string array test
  must stay green. Media prevention runs after this transform, which makes the fix more valuable. Dead error-marker
  detection was removed; a reasoning-bookkeeping test is required (reason for effort M).
- **Review notes**: Both skeptics confirmed the bug (0.8). Changes made: (1) an explicit acceptance criterion and
  test that `tool_search_output` (no `output` field) is unchanged, because the whole-item fallback is load-bearing
  there; (2) the `output` handling of the custom branch now spells out every value shape; (3) the Risks bullet now
  states that the Codex path is covered by both media prevention and the media retry. Implementer: do not change the
  plain-string array path or the canonical JSON of non-typed arrays. Prompt-cache prefixes depend on them.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-10"></a>

### PROXYXFORM-10: Normalize tool definitions and tool_choice for Chat / Responses / Gemini conversions
- **Origin**: backlog PROXYXFORM-10
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/transform.rs, src-tauri/src/proxy/providers/transform_responses.rs,
  src-tauri/src/proxy/providers/transform_gemini.rs
- **Problem**:
  - All three Anthropic→X converters filter out only `BatchTool` and turn every other tool into a function
    (`transform.rs:296-316`, `transform_responses.rs:244-262`, `transform_gemini.rs:83-103`). Anthropic
    server/versioned tools (e.g. `{"type":"web_search_20250305","name":"web_search"}`) become empty-schema fake
    functions that the model can "call" but nothing executes. That Claude Code's WebSearch sub-request carries such a
    tool is an assumption; no fixture in the repo confirms it.
  - Chat and Responses serialize `"description": null` when it is absent (`transform.rs:306`,
    `transform_responses.rs:253`); Gemini already writes `""` (`gemini_schema.rs:224`).
  - `tool_choice` / `toolConfig` is forwarded even when no tools survive (`transform.rs:318-320`,
    `transform_responses.rs:266-268`, `transform_gemini.rs:105-107`). The Codex→Chat path already guards this
    (`transform_codex_chat.rs:323-336`).
  - `tool_choice.disable_parallel_tool_use:true` is ignored on Chat and Responses, while the reverse direction maps it
    (`transform_codex_anthropic.rs:428`).
- **Proposed solution**:
  - Add `pub(crate) fn is_convertible_client_tool(tool: &Value) -> bool` in transform.rs. It returns `false` for
    `BatchTool` and for an empty or missing `name`; `true` when `type` is absent or `"custom"`; `true` for any other
    `type` that carries an object `input_schema`; otherwise `false` (server/versioned tools such as `web_search_*`,
    `bash_*`, `text_editor_*`, `computer_*`, `code_execution_*`). Log dropped tool types once per request at `debug`.
  - Chat and Responses emit `description` only when it is a string.
  - If no tools survive, omit `tool_choice` (Chat/Responses) and skip `map_tool_choice` entirely for Gemini. If
    `tool_choice` forces a dropped tool name, omit it as well.
  - Chat and Responses map `disable_parallel_tool_use == true` to `parallel_tool_calls:false`, only when tools are
    present. The Codex OAuth defaults (`transform_responses.rs:314-324`: `tools: []`, `parallel_tool_calls:false`)
    stay.
  - Native `web_search` mapping for Responses upstreams is out of scope.
- **Acceptance criteria**:
  - Typed server tools never appear as functions or function declarations; typed tools with an `input_schema` are
    kept; untyped and `custom` tools are unchanged.
  - No `"description": null` appears.
  - `tool_choice` / `toolConfig` is never sent without tools; a forced choice of a dropped tool is omitted.
  - `parallel_tool_calls:false` is emitted when requested and tools exist; Codex OAuth defaults still appear.
- **Test plan**:
  - `transform.rs`: `server_tools_are_not_converted_to_functions`, `typed_tool_with_input_schema_is_kept`,
    `tool_choice_dropped_when_no_tools_survive`, `forced_tool_choice_for_dropped_tool_is_omitted`,
    `disable_parallel_tool_use_sets_parallel_tool_calls_false`, `missing_description_is_omitted`.
  - `transform_responses.rs`: the same six plus `codex_oauth_defaults_still_injected_without_tools`. **Update**
    `test_anthropic_to_responses_tool_choice_any_to_required` (`:1052`) and
    `test_anthropic_to_responses_tool_choice_tool_to_function` (`:1065`) to include a `get_weather` tool.
  - `transform_gemini.rs`: `server_tools_are_not_function_declarations`, `tool_config_dropped_without_tools`,
    `unknown_tool_choice_without_tools_does_not_fail`.
  - Run `cargo test --lib -- proxy::providers::transform`.
- **Risks / compat**: A request whose only tool was a server tool now has no tools, so the model answers in text
  instead of emitting an unexecutable call. Typed client tools without a schema are dropped (they were already broken
  as schema-less functions). Document both in a code comment at `is_convertible_client_tool`.
- **Depends on**: none
- **Prior review notes**: The Gemini null-description claim was removed; the WebSearch payload is an assumption; the
  two Responses tests that send `tool_choice` without tools must be updated; skip Gemini `map_tool_choice` without
  tools; add a Codex OAuth regression assertion; keep typed tools that carry `input_schema` (conservative allow-rule).
- **Review notes**: Both skeptics confirmed it (0.75). Skeptic 1 points out that the WebSearch failure mode changes
  from "model calls a fake function" to "model answers without searching", which may hallucinate. Both outcomes are
  degraded, and the new one is protocol-valid. Write that in the comment. A system hint is out of scope. The Chat
  `tool_choice` tests near `transform.rs:2923-2934` include a tool and stay green. Implementer: the
  `parallel_tool_calls` mapping must stay inside the "tools present" branch, because strict Chat upstreams reject it
  without tools. Land before FU-34, which edits neighbouring lines in the same two converters.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-27"></a>

### PROXYXFORM-27: Surface Gemini thought summaries as Anthropic thinking blocks
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/transform_gemini.rs, src-tauri/src/proxy/providers/streaming_gemini.rs
- **Problem**:
  - Gemini returns thought summaries as parts with `"thought": true` when `thinkingConfig.includeThoughts` is set, but
    the proxy never requests them, and both converters discard thought parts: non-stream `transform_gemini.rs:208-211`
    (`if part.get("thought")… == Some(true) { continue; }`), stream `extract_visible_text` (`streaming_gemini.rs:100-106`).
    Claude Code users on Gemini see no thinking progress during long reasoning phases, while the Responses path
    already maps reasoning summaries to thinking blocks (`streaming_responses.rs:1024`, `:1103`) and the Chat path
    emits thinking blocks (without a `signature` field, `streaming.rs:498`, `transform.rs:839`).
- **Proposed solution**:
  - When PROXYXFORM-26's `gemini_thinking_config` returns a config, also set `includeThoughts: true` in it (not when it
    returns `None`, and not when PROXYXFORM-26's override rule removed it).
  - Non-stream: when thought parts with non-empty text exist, emit `{"type":"thinking","thinking":&lt;joined thought
    text>}` as the **first** content block (no `signature` field, matching the Chat path).
  - Stream: track `accumulated_thought` separately, with the same cumulative/incremental detection as visible text
    (`:461-468`). Within one chunk, process thought parts before visible text and tool calls. On the first thought
    delta, open a thinking block at the next content index and emit `thinking_delta`s. Close it before the first
    text block opens (and before tool_use blocks are emitted at the end). A thought that arrives **after** a text block
    has opened is dropped with a `debug` log (the contract checker forbids reopening a block, and Claude Code shows
    thinking before the answer).
  - Thought text never enters `accumulated_text`, the shadow text, or PROXYXFORM-21's visible-text comparison.
  - Signatures: the stream keeps today's `extract_text_thought_signature` (`:146-157`), which already captures a
    signature carried by a thought part; add a test for it. In the non-stream shadow, strip `thought:true` parts
    **unless** they carry a `thoughtSignature` (those are kept as-is, as Gemini requires signed parts to be returned
    unchanged), so replay size does not grow with unsigned summaries.
  - Thinking blocks from history keep being dropped on the way back (`transform_gemini.rs:767`).
- **Acceptance criteria**: a stream with thought parts then text emits a thinking block (index 0) and then a text
  block (index 1), and passes `assert_anthropic_sse_contract`; thought then tool call closes thinking before the
  tool_use block; a thought after text started is not emitted and the contract passes; non-stream returns a thinking
  block first; visible text and shadow text exclude thoughts; a signed thought part's signature survives in the shadow
  on both paths; without thinking requested, the request and output are byte-identical to today.
- **Test plan**: transform_gemini.rs `thought_parts_become_thinking_block`, `include_thoughts_set_only_with_thinking_config`,
  `non_stream_shadow_drops_unsigned_thought_parts`, `non_stream_shadow_keeps_signed_thought_part`;
  streaming_gemini.rs `thought_stream_emits_thinking_block_before_text`, `thought_then_tool_call_closes_thinking_first`,
  `late_thought_after_text_is_dropped`, `cumulative_thought_chunks_are_not_duplicated`,
  `thought_part_signature_reaches_shadow`. Run
  `cargo test --lib -- proxy::providers::transform_gemini proxy::providers::streaming_gemini`.
- **Risks / compat**: Thinking blocks carry no signature. On the Gemini path that is fine (history thinking is
  dropped). If the session later fails over to an Anthropic upstream, the thinking rectifier strips invalid-signature
  blocks on retry **only when it is enabled** (`thinking_rectifier.rs`, `enabled && request_thinking_signature`);
  this is the same exposure the Chat path already has. Summaries add some output tokens (Gemini bills thoughts
  already).
- **Depends on**: PROXYXFORM-26
- **Review notes**: Skeptic 1 rated it PARTIALLY_CONFIRMED (0.65), skeptic 2 CONFIRMED (0.7). Specified the gaps both
  raised: late thoughts are dropped (one rule, tested); thoughts are processed before text within a chunk; signed
  thought parts are kept in the non-stream shadow; the stream signature capture is pinned by a test; the block shape
  matches the Chat path (no `signature` field); the rectifier caveat is stated. Implementer: coordinate with
  PROXYXFORM-21 (visible-text comparison must ignore thinking blocks and thought parts) and PROXYXFORM-12 (notice
  text), which land earlier in the same files.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-32"></a>

### FU-32: Move the Codex Chat→Responses inline &lt;think> handling onto InlineThinkSplitter
- **Origin**: follow-up FU-32
- **Type**: fix
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/streaming_codex_chat.rs, src-tauri/src/proxy/providers/codex_chat_common.rs
- **Problem**:
  - `streaming_codex_chat.rs:40-53` defines its own `InlineThinkMode`/`InlineThinkState`. In Reasoning mode
    `push_content_delta` (`:175-204`) only appends to a buffer, and `drain_complete_inline_think` (`:206-224`) emits
    nothing until `split_leading_think_block` finds `</think>`. A long R1-style reasoning phase therefore emits no
    Responses events at all.
  - The answer separator is stripped only inside that buffer. A `\n\n` arriving in the next chunk goes through the
    Text arm (`:177-181`) as visible text, while non-stream (`transform_codex_chat.rs:1391-1407`, via
    `split_leading_think_block` `codex_chat_common.rs:261-288`) strips it, so stream and non-stream differ.
  - `codex_chat_common.rs:328-420 InlineThinkSplitter` (push/finish/`disable_if_undecided` `:339`, `AfterClose` phase
    that strips the separator across chunks) already streams reasoning incrementally; streaming.rs uses it.
- **Proposed solution**: replace `InlineThinkState` and `leading_think_prefix_decision` with `InlineThinkSplitter`.
  Reasoning segments → `push_reasoning_delta`; Text segments → `finalize_reasoning` then `push_text_delta`; call
  `finish()` at the existing boundaries (tool_calls, finalize). Unlike streaming.rs, do **not** call
  `disable_if_undecided` when a reasoning field is present (Codex strips a leading `<think>` in that case on both
  paths). Remove helpers that become dead.
- **Acceptance criteria**: `converts_inline_think_chat_sse_to_reasoning_without_leaking_tags` unchanged; chunks
  `<think>a`, `b</think>`, `\n\nanswer` → a reasoning delta before `</think>` arrives and output text exactly "answer";
  for the PROXYXFORM-15 splitter table, the concatenated Codex reasoning/text equal `split_leading_think_block`'s
  output; reasoning_content followed by `<think>…</think>` content leaks no tag; content without a leading `<think>` is
  byte-identical.
- **Test plan**: streaming_codex_chat.rs tests `inline_think_streams_reasoning_before_close_tag`,
  `inline_think_separator_in_next_chunk_is_stripped`, `inline_think_matches_non_stream_split_table`,
  `reasoning_field_plus_inline_think_leaks_no_tag`. Run `cargo test --lib -- proxy::providers::streaming_codex_chat`.
- **Risks / compat**: Event ordering changes (reasoning deltas arrive earlier); Responses consumers already accept
  incremental reasoning deltas.
- **Depends on**: FU-07 (same driver file; serialize)
- **Prior review notes**: PROXYXFORM-15 specified the splitter as a drop-in but deferred this migration; keep Codex's
  "strip leading think even with a reasoning field" behaviour.
- **Review notes**: Skeptic 2 confirmed it (0.8). Nothing to change; line references verified. Implementer: rebase on
  FU-07's loop changes (EOF sentinel, `break` after `[DONE]`) and make sure `finish()` also runs on the EOF path.
- **Verdict**: ACCEPT

---

<a id="fu-30"></a>

### FU-30: Use the forwarder's Codex base_url resolver for chat-vs-responses, prompt-cache and reasoning routing
- **Origin**: follow-up FU-30
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/codex.rs
- **Problem**:
  - Three routing sites read the URL with `extract_codex_base_url_from_toml` (`codex.rs:563-567` →
    `codex_config::extract_codex_base_url`, active table then top-level only): `codex_provider_uses_chat_completions`
    (`:28-74`), `should_send_codex_chat_prompt_cache_key` (`:90-130`) and `infer_codex_chat_reasoning_config`
    (`:336-458`, TOML read at `:351-356`). `extract_codex_wire_api_from_toml` (`:534-551`) has no single-table fallback
    either.
  - The forwarder's URL comes from `extract_base_url` (`:720-765`): `grok_config::extract_base_url` first (`:752`),
    then `resolve_codex_toml_base_url` (`:589-617`), which adds the single-table fallback (no `model_provider`) and the
    invalid-TOML line scanner (`scan_codex_base_url_lines` `:621-637`). The doc comment (`:569-588`) wrongly claims
    that routing uses "the same resolver".
  - With a hand-written or imported config (one `[model_providers.X]` table and no `model_provider`, or invalid TOML)
    and no `apiFormat` meta, traffic goes to one URL while routing treats the provider as Responses, never sends
    `prompt_cache_key`, and misses the aggregator reasoning inference.
- **Proposed solution**:
  - Add `fn resolve_codex_config_toml_base_url(config_text: &str) -> Option<String>` = `grok_config::extract_base_url`
    then `resolve_codex_toml_base_url`, i.e. exactly the TOML part of `extract_base_url`. Use it in `extract_base_url`
    and in the three routing sites (which then also see a single table and invalid TOML).
  - Give `extract_codex_wire_api_from_toml` the same table selection: active table → top-level → the only
    `[model_providers.*]` table when `model_provider` is absent. Invalid TOML → `None` (the line scanner is base_url
    only; routing then falls back to the URL heuristic).
  - Correct the doc comment.
- **Acceptance criteria**: single table + no `model_provider` + `wire_api="chat"` →
  `codex_provider_uses_chat_completions` true and `extract_base_url` returns that URL; a single table at
  `https://api.openai.com/v1` → `should_send_codex_chat_prompt_cache_key` true; invalid TOML with
  `base_url = "https://x/v1/chat/completions"` → routing chat and the same forwarder URL; `model_provider` naming a
  missing table → no URL anywhere and the ConfigError is unchanged; the existing codex.rs tests pass.
- **Test plan**: codex.rs tests `single_table_without_model_provider_routes_to_chat`,
  `single_table_openai_sends_prompt_cache_key`, `invalid_toml_routing_matches_forwarder_url`,
  `missing_named_table_finds_no_url`, `routing_url_equals_forwarder_url_table` (a table of configs asserting that the
  routing URL equals `extract_base_url`). Run `cargo test --lib -- proxy::providers::codex::`.
- **Risks / compat**: Only configs that reach the fallback steps change behaviour, and they now match the actual
  target.
- **Depends on**: none
- **Prior review notes**: `meta.apiFormat` is checked first for chat routing and is set by the UI/presets; cc-switch
  templates always write `model_provider`, so impact is limited to hand-written or imported configs (P3).
- **Review notes**: Skeptic 2 confirmed it (0.8). Change: the forwarder's TOML resolution tries
  `grok_config::extract_base_url` **before** the Codex resolver (`:752`), so the shared resolver includes that step;
  otherwise parity is not exact. Added a parity table test. Note that Codex CLI itself uses the built-in `openai`
  provider when `model_provider` is absent, so the single-table rule is a cc-switch convention. The ticket aligns
  routing with what the forwarder already does and does not change the forwarder.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-31"></a>

### FU-31: Close blocks opened after the first finish_reason before emitting the deferred message_delta (Chat→Anthropic stream)
- **Origin**: follow-up FU-31
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/streaming.rs
- **Problem**:
  - `handle_chunk` keeps processing reasoning, content and tool-call deltas after the first finish_reason
    (`streaming.rs:670-681`). Blocks are closed only at the first finish_reason (`:685-718` →
    `close_blocks_for_finish` `:483-490`).
  - `handle_done` (`:259-291`) and `handle_eof` (`:292-341`) then emit the cached `message_delta` + `message_stop`
    without closing blocks opened later, and the cached stop_reason was promoted before any late tool block started.
  - `close_tool_blocks` (`:442-457`) drains `open_tool_block_indices` but leaves the per-call `anthropic_index`
    state, so a late argument delta for a closed tool call emits `input_json_delta` against a stopped index
    (`handle_tool_call_delta`, `:785-880`).
  - Upstreams that repeat finish_reason chunks with content break Anthropic SSE contract rules 3/4.
- **Proposed solution**: in `handle_done`/`handle_eof`, before the pending `message_delta`, run `flush_inline_think`
  and `close_blocks_for_finish` again; if `has_started_tool_block`, re-promote the cached stop_reason via
  `promote_end_turn_for_tool_use`. Drop (with `log::warn!`) argument deltas aimed at an already-closed tool block. Do
  not change the first-finish_reason behaviour.
- **Acceptance criteria**: text, `finish_reason:"stop"`, a chunk with content "more", `[DONE]` → "more" delivered,
  all blocks closed before message_delta, contract passes; text, stop, then a tool_call delta (id, name, args),
  `[DONE]` → tool block closed before message_delta and stop_reason `tool_use`; tool call, `tool_calls`, then another
  args delta for the same index → no delta after that block's stop; the same sequences ending at EOF behave the same;
  `test_duplicate_finish_reason_emits_only_one_message_delta` and the usage-after-finish tests are unchanged.
- **Test plan**: streaming.rs tests `content_after_finish_reason_is_closed_before_message_delta`,
  `tool_call_after_finish_reason_promotes_tool_use`, `args_delta_after_tool_block_closed_is_dropped`,
  `late_blocks_closed_at_eof_without_done`, each ending with `assert_anthropic_sse_contract`. Run
  `cargo test --lib -- proxy::providers::streaming::`.
- **Risks / compat**: Edge case only; no upstream has been observed doing this yet.
- **Depends on**: none
- **Prior review notes**: B22 deferred "tool deltas after finish_reason"; keep the first-finish handling unchanged.
- **Review notes**: Skeptic 2 confirmed every code fact (0.8); the fix is local. No changes besides corrected line
  ranges. Order inside streaming.rs: after FU-06, before PROXYXFORM-31.
- **Verdict**: ACCEPT

---

<a id="fu-33"></a>

### FU-33: Flush held-back Read tool arguments when response.completed arrives before the tool's done events (Responses→Anthropic)
- **Origin**: follow-up FU-33
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/streaming_responses.rs
- **Problem**:
  - Read arguments are buffered in `tool_args_by_index` and the delta is skipped (`streaming_responses.rs:883-891`,
    `continue`). They are emitted only at `response.function_call_arguments.done` (`:910-990`) or
    `response.output_item.done` (`:1346-1387`).
  - The `response.completed`/`incomplete` arm (`:1184-1280`) closes dangling blocks (`:1241-1255`) without flushing
    `tool_args_by_index`, and never reads `response.output[].arguments`. A gateway that skips per-item done events
    therefore sends a Read `tool_use` with input `{}`, and Claude Code's Read fails with a missing `file_path`.
- **Proposed solution**: in the completed/incomplete arm, before closing dangling blocks, for every open Read index
  choose the arguments: first `arguments` of the matching `function_call` in `response.output` (matched by item id,
  then call id), else the buffered args. Emit them only if they parse as a JSON object: pass them through
  `sanitize_anthropic_tool_use_input_json("Read", …)` and emit one `input_json_delta`, then close. If neither source
  parses (typical for a truncated `response.incomplete`), emit no delta and `log::warn!`, because a partial JSON delta
  would make the client fail to parse the tool input. Apply the same `response.output` fallback to open non-Read tool
  blocks that received no deltas (`tool_had_delta`).
- **Acceptance criteria**: Read deltas then `response.completed` with no done events → one `input_json_delta` with
  the sanitized args before `content_block_stop`, and the contract checker passes; a Read call whose args exist only
  in `response.output` → args emitted; `response.incomplete` with partial Read args → no delta, the block is closed,
  stop_reason unchanged; existing Read sanitizing and Responses tests unchanged.
- **Test plan**: streaming_responses.rs tests `read_args_flushed_on_completed_without_done_events`,
  `read_args_taken_from_response_output_on_completed`, `partial_read_args_on_incomplete_emit_no_delta`,
  `non_read_tool_without_deltas_uses_response_output_args`. Run
  `cargo test --lib -- proxy::providers::streaming_responses`.
- **Risks / compat**: Only affects nonconforming gateways.
- **Depends on**: none
- **Prior review notes**: Listed in backlog "Deferred items" as a minor observation; not a duplicate.
- **Review notes**: Skeptic 2 confirmed it (0.8) and asked what happens on `response.incomplete`. Now specified:
  emit only complete JSON objects; prefer `response.output` (authoritative) over the buffer. Land before PROXYXFORM-30
  and PROXYXFORM-14 (same file).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-34"></a>

### FU-34: Drop non-default temperature/top_p for OpenAI reasoning models on Chat Completions and Responses upstreams
- **Origin**: follow-up FU-34
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/transform.rs, src-tauri/src/proxy/providers/transform_codex_chat.rs,
  src-tauri/src/proxy/providers/transform_responses.rs
- **Problem**:
  - `transform.rs:266-273` already switches to `max_completion_tokens` for the o-series/GPT-5 family
    (`uses_max_completion_tokens` `:160-162` = `supports_reasoning_effort` `:140-147`), but `:276-281` copy
    `temperature`/`top_p` unconditionally. `transform_codex_chat.rs:303-307` (`for key in ["temperature", "top_p",
    "stream"]`) and `transform_responses.rs:223-228` do the same. Only the Codex OAuth branch strips them
    (`transform_responses.rs:314-318`).
  - OpenAI rejects non-default sampling params for the o-series and for gpt-5 (original family) with 400 ("Only the
    default (1) value is supported"), and for GPT-5.1+ when a reasoning effort other than `none` is set. Failover
    cannot help because every attempt sends the same body. No forwarder rectifier strips them. The realistic trigger
    is a client side request (e.g. a temperature-0 helper call) mapped to such a model; Codex CLI never sends sampling
    params.
- **Proposed solution**: add `pub(crate) fn rejects_sampling_params(model: &str, outbound_effort: Option<&str>) -> bool`
  in transform.rs:
  - lowercase the model; vendor-prefixed names (containing `/`) and names containing `-chat` → `false`;
  - o-series (`is_openai_o_series`) → `true`;
  - `gpt-5` exactly or `gpt-5-…` (gpt-5, gpt-5-mini, gpt-5-nano, gpt-5-codex, gpt-5-pro) → `true`;
  - any other `supports_reasoning_effort` model (gpt-5.1+, gpt-6…) → `true` only when `outbound_effort` is `Some`
    and not `"none"`;
  - otherwise `false`.
  In `anthropic_to_openai`, the Codex Responses→Chat transform and `anthropic_to_responses` (non-OAuth), compute the
  outbound effort from what the converter wrote (`reasoning_effort` / `reasoning.effort`), then omit
  `temperature`/`top_p` when the helper returns true and the value is not exactly `1`; log at debug.
- **Acceptance criteria**: `gpt-5`, `gpt-5-mini`, `o3` with temperature 0.2 → no temperature; `gpt-5.1` with
  temperature 0.2 and thinking enabled (effort sent) → no temperature; `gpt-5.1` with temperature 0.2 and no thinking
  → temperature kept; temperature 1 is always kept; `gpt-5-chat-latest`, `gpt-4o`, `deepseek-chat`, `openai/gpt-5`
  keep both; top_p behaves the same on all three paths; the max_completion_tokens and Codex OAuth stripping tests
  pass.
- **Test plan**: transform.rs `rejects_sampling_params_table`, `reasoning_model_drops_non_default_temperature`,
  `gpt51_without_reasoning_keeps_temperature`, `chat_variant_keeps_temperature`; transform_codex_chat.rs
  `codex_chat_drops_top_p_for_o3`; transform_responses.rs `responses_drops_temperature_for_gpt5`. **Update**
  `test_non_codex_keeps_temperature_and_top_p` (`transform_responses.rs:2035-2050`), which uses model `gpt-5-codex`,
  to a non-reasoning model (e.g. `gpt-4.1`). Run `cargo test --lib -- proxy::providers::transform`.
- **Risks / compat**: Users who relied on sampling params with these models were already getting 400s. Requests to
  GPT-5.1+ without reasoning keep their sampling params.
- **Depends on**: none
- **Prior review notes**: PROXYXFORM-11 listed this as out of scope. GPT-5.1+ accepts sampling params at effort
  `none`. An existing Responses test uses `gpt-5-codex` and must be updated.
- **Review notes**: Skeptic 2 rated it PARTIALLY_CONFIRMED (0.65). The original rule ("strip unless effort is
  explicitly none") would have stripped values that GPT-5.1+ accepts when no effort is sent (its default is `none`).
  The rule is now model-family based: always strip for o-series and the original gpt-5 family, and for GPT-5.1+ only
  when an effort other than `none` is actually sent. The trigger remains unverified (P3). Implementer: decide after
  the converter has written its reasoning field, so the check sees the outbound effort. Land after PROXYXFORM-10
  (neighbouring lines in the same converters).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-14"></a>

### PROXYXFORM-14: Share one Anthropic SSE serializer across the three Anthropic-output converters and remove the inline format! sites
- **Origin**: backlog PROXYXFORM-14
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/anthropic_sse.rs (new), src-tauri/src/proxy/providers/mod.rs,
  src-tauri/src/proxy/providers/streaming.rs, src-tauri/src/proxy/providers/streaming_responses.rs,
  src-tauri/src/proxy/providers/streaming_gemini.rs
- **Problem**:
  - Three private copies of the same Anthropic SSE serializer pair exist: `streaming.rs:62-80`
    (`anthropic_sse_event`, `anthropic_error_event(error_type, message)`), `streaming_responses.rs:27-61`
    (`anthropic_sse`, `anthropic_error_sse(message, error_type)`; note the **reversed argument order**) and
    `streaming_gemini.rs:296-314` (`encode_sse`, `encode_anthropic_error(error_type, message)`). All produce
    `"event: {name}\ndata: {json}\n\n"`.
  - streaming.rs and streaming_gemini.rs already route every emission through their helper (0 inline sites), but
    streaming_responses.rs still has **35** inline `format!("event: …\ndata: {}\n\n", …)` sites in non-test code
    (e.g. `:751-752`, `:798-799`), each 3-5 lines of boilerplate.
- **Proposed solution**:
  - **Step 0 (own commit)**: add raw-byte snapshot tests for streaming_responses.rs. Run two transcripts (text + tool
    call; reasoning summary + text) and assert the exact output string, with synthesized `toolu_ccs_*` ids normalized.
    They must pass before and after.
  - Add `anthropic_sse.rs` with `pub(crate) fn sse_event(name: &str, payload: &Value) -> Bytes` and
    `pub(crate) fn error_event(error_type: &str, message: &str) -> Bytes` (same bytes as today: the error payload is
    `{"type":"error","error":{"type":…,"message":…}}` in that key order).
  - Delete the three private pairs and call the shared functions. In streaming_responses.rs, swap the arguments at
    every `anthropic_error_sse(message, error_type)` call site.
  - Replace the 35 inline sites in streaming_responses.rs with `sse_event(name, &payload)`.
  - If FU-06 has landed, move `message_json_to_events` into `anthropic_sse.rs` unchanged (otherwise leave it).
  - No per-event typed builders (`message_start`, `text_block_start`, …): they are design work beyond the existing
    duplication.
- **Acceptance criteria**: zero `format!("event: ` in non-test code of the three converters; the three private helper
  pairs are gone; all existing tests, the Step 0 snapshots and every `assert_anthropic_sse_contract` check pass
  unchanged; byte-exact unit tests for both builders.
- **Test plan**: `anthropic_sse.rs`: `sse_event_bytes`, `error_event_bytes`. Step 0 snapshots in
  streaming_responses.rs: `responses_stream_text_tool_snapshot`, `responses_stream_reasoning_snapshot`. Run
  `cargo test --lib -- proxy::providers::` and `cargo clippy --all-targets -- -D warnings`.
- **Risks / compat**: Pure refactor with a large textual conflict surface in three converters. Land it after every
  other ticket that edits them, and never in parallel with one. The argument-order swap is the only real trap; the
  snapshot tests catch it.
- **Depends on**: FU-06, FU-07, FU-31, FU-33, PROXYXFORM-12, PROXYXFORM-16, PROXYXFORM-22, PROXYXFORM-27,
  PROXYXFORM-30, PROXYXFORM-31
- **Prior review notes**: Value is boilerplate reduction and readability only (P3). Snapshot tests are Step 0; key
  order must be preserved (`serde_json` `preserve_order`, `src-tauri/Cargo.toml:27`); the dependency list covers
  every ticket that touches these files.
- **Review notes**: Skeptic 1 rated it PARTIALLY_CONFIRMED (0.7). The counts are right (35 / 0 / 0), but the original
  M-sized typed-builder API went beyond the actual duplication. Narrowed to S: one shared serializer pair, the 35
  inline sites, and an optional move of `message_json_to_events`. Correction: streaming_responses.rs's error helper
  takes `(message, error_type)` while the other two take `(error_type, message)`. Implementer: take care at those call
  sites. Do not change any payload content or key order. Do not start until every listed dependency has merged.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-16"></a>

### PROXYXFORM-16: Remove redundant deep clones from the Gemini shadow-store and chunk paths
- **Origin**: backlog PROXYXFORM-16
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/gemini_shadow.rs, src-tauri/src/proxy/providers/transform_gemini.rs,
  src-tauri/src/proxy/providers/streaming_gemini.rs
- **Problem**:
  - `get_session` (`gemini_shadow.rs:190-205`, every Gemini request) deep-clones every stored turn (up to 64 per
    session, each holding full assistant `parts`) under the **write** lock via `snapshot_session` (`:256-264`,
    `turns: session.turns.iter().cloned().collect()`). A Write-tool turn can be tens of KB, so hundreds of KB are copied
    per request under the global lock.
  - `record_assistant_turn` (`:138-163`) builds a second full snapshot that both production callers discard
    (`transform_gemini.rs:268-273`, `streaming_gemini.rs:621-626`).
  - Per stream chunk the parts are cloned and rectified twice: `streaming_gemini.rs:454-455`
    (`let mut rectified_parts = parts.clone(); rectify_tool_call_parts(…)`) and again inside `extract_tool_calls`
    (`:113-114`, `parts.to_vec()` + rectify).
  - The non-streaming path clones `parts` twice (`transform_gemini.rs:167-175`: `.cloned()` then `parts.clone()`).
- **Proposed solution**:
  - Store turns as `Arc<GeminiAssistantTurn>`; `GeminiShadowSessionSnapshot.turns` becomes `Vec<Arc<…>>`. Update the
    `&[GeminiAssistantTurn]` consumers in transform_gemini.rs (they deref through the `Arc`).
  - `record_assistant_turn` returns `()`; tests read state back with `get_session` / `latest_assistant_content`.
  - Rename `extract_tool_calls` to `tool_calls_from_rectified_parts` and remove its internal clone + rectify (the
    caller passes already rectified parts).
  - On the non-streaming path, take `parts` by value once (`.cloned()` of the array only) and rectify that vector
    instead of cloning it again. Keep the existing `RwLock` strategy (`get_session` still takes the write lock for the
    LRU touch; with `Arc` the critical section is a refcount bump per turn).
- **Acceptance criteria**: no deep `turns.iter().cloned()` of owned turns on the request path;
  `record_assistant_turn` allocates no snapshot; `tool_calls_from_rectified_parts` does not call
  `rectify_tool_call_parts`; all shadow and Gemini tests pass.
- **Test plan**: update the gemini_shadow tests that use `record_assistant_turn`'s return value (near
  `gemini_shadow.rs:299`); add `shadow_snapshot_shares_turn_allocation` (`Arc::ptr_eq` across two `get_session`
  snapshots). Run
  `cargo test --lib -- proxy::providers::gemini_shadow proxy::providers::transform_gemini proxy::providers::streaming_gemini`.
- **Risks / compat**: In-memory only; the internal snapshot type changes.
- **Depends on**: PROXYXFORM-12, PROXYXFORM-21, PROXYXFORM-22 (same files; serialize edits)
- **Prior review notes**: Impact is modest (P3). The read-lock-then-upgrade idea was dropped (`std::sync::RwLock`
  cannot upgrade; unnecessary with `Arc`). A "rectification runs once" test was dropped because rectification is
  idempotent; the structural criterion replaces it.
- **Review notes**: Both skeptics confirmed it (0.75). Both also suggested fixing the shadow-session eviction bug
  (generated session ids recorded into the 200-entry LRU). That fix is a correctness bug, not a perf item, so it was
  folded into PROXYXFORM-21 instead of here. Implementer: rebase on PROXYXFORM-21, which changes how
  `convert_messages_to_contents` indexes shadow turns (full slice, not tail window). Keep the index semantics.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-17"></a>

### PROXYXFORM-17: Harden OAuth token stores: reuse the hardened atomic writer, serialize saves, redact secret Debug output
- **Origin**: backlog PROXYXFORM-17
- **Type**: security
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/copilot_auth.rs, src-tauri/src/proxy/providers/codex_oauth_auth.rs,
  src-tauri/src/proxy/providers/auth.rs, src-tauri/src/proxy/providers/gemini.rs
- **Problem**:
  - `write_store_atomic` is duplicated in `copilot_auth.rs:1245-1299` and `codex_oauth_auth.rs:783-837`. Each does
    `flush()` only (no `sync_all`), leaks the `*.tmp.<ts>` file when `write_all`/`rename` fails, and on Windows
    deletes the target before the rename (a window with no token file). The hardened shared writer exists:
    `config::atomic_write_with_options` (`config.rs:420`) with `OWNER_ONLY_FILE` (`config.rs:324-327`,
    `mode: FileMode::Force(0o600), durable: true`).
  - `save_to_disk` (`codex_oauth_auth.rs:863-884`, `copilot_auth.rs:1483-1503`) clones the accounts under a read
    lock, awaits `resolve_default_account_id()`, then writes, with no save serialization. Codex rotates refresh tokens
    (`codex_oauth_auth.rs:536-545`), so overlapping saves can persist an older (revoked) refresh token.
  - Secret-bearing structs derive `Debug`: `AuthInfo` (`auth.rs:8-16`), `OAuthCredentials` (`gemini.rs:17-24`),
    `GitHubDeviceCodeResponse`, `GitHubOAuthResponse`, `CopilotToken`, `CopilotTokenResponse`, `GitHubAccountData`
    (`copilot_auth.rs:271-376`), `DeviceCodeResponse`, `DevicePollSuccess`, `OAuthTokenResponse`,
    `CachedAccessToken`, `PendingDeviceCode`, `CodexAccountData` (`codex_oauth_auth.rs:104-182`). The store structs
    (`CopilotAuthStore` `copilot_auth.rs:393`, `CodexOAuthStore` `codex_oauth_auth.rs:213`) derive `Debug` too and are
    covered transitively. No current log prints them; this is defensive hardening.
- **Proposed solution**:
  - Delete both `write_store_atomic` copies; call `crate::config::atomic_write_with_options(&path, bytes,
    crate::config::OWNER_ONLY_FILE)` and map its error into `CopilotAuthError` / `CodexOAuthError`. `Force(0o600)`
    already tightens an existing looser file; remove Copilot's separate post-rename chmod.
  - Add `save_lock: tokio::sync::Mutex<()>` to each manager. `save_to_disk` acquires it **first**, then clones the
    accounts, resolves the default and writes, all inside the lock (extract `async fn snapshot_store_locked(&self)` so
    the ordering is visible in one place).
  - Replace derived `Debug` with manual impls printing `<redacted>` for token/code/verifier/secret fields; keep
    non-secret fields (login, account id, expiry) visible.
  - Out of scope: deduplicating `get_refresh_lock`, `sorted_accounts`; no new `token_store.rs`.
- **Acceptance criteria**: no `write_store_atomic` remains; on unix the token files are 0600 after every save, also
  when the existing file was 0644; `save_to_disk` takes `save_lock` before reading `accounts`; N concurrent
  mutate-then-save tasks leave a file equal to the final in-memory state; `format!("{:?}", x)` contains no secret
  substring for any listed struct; on-disk JSON is unchanged.
- **Test plan**: `codex_oauth_auth.rs`: `store_written_with_0600_mode` (cfg unix), `existing_0644_store_is_tightened_to_0600`
  (cfg unix), `concurrent_saves_leave_final_state_on_disk` (spawn 8 tasks that each add/update an account and call
  `save_to_disk`, join, then compare the parsed file with the in-memory state); `copilot_auth.rs`: the two 0600
  tests and the concurrent-save test; `auth.rs`, `gemini.rs`, `copilot_auth.rs`, `codex_oauth_auth.rs`:
  `debug_output_redacts_secrets`. Run
  `cargo test --lib -- proxy::providers::codex_oauth_auth proxy::providers::copilot_auth proxy::providers::auth proxy::providers::gemini`.
- **Risks / compat**: File format unchanged; `durable: true` adds a little latency to rare saves. Tests run as root in
  CI, so failure injection must not rely on permission denial.
- **Depends on**: none (CONFIG-07 landed)
- **Prior review notes**: Do not create a third writer; reuse CONFIG-07's. The save race is effectively Codex-only and
  low-probability; no current log leaks secrets (P3). Use the existing `OWNER_ONLY_FILE` instead of a post-write
  chmod.
- **Review notes**: Both skeptics confirmed it (0.75). Test-plan fixes: the 0600 tests already pass on today's code (the
  tmp file is created 0600 and renamed), so they are regression guards, not proof. The real deltas (fsync, tmp
  cleanup, the Windows window) live in the shared writer, which `config.rs` already tests. The concurrency test was
  redesigned to be deterministic once the lock covers snapshot + write: the last task to take the lock snapshots
  after every other task's mutation. It cannot reliably fail on today's code; accept that. Implementer: the lock must
  be taken before `self.accounts.read()`, otherwise the test is meaningless. Do not hold the `accounts` read guard
  across the `.await` on `resolve_default_account_id()`; clone first, as today. A SHELL ticket edits the outer
  `RwLock` usage around the same managers; there is no code overlap, but rebase carefully.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-25"></a>

### PROXYXFORM-25: Skip JSON parsing of delta events in the Codex chat-history SSE recorder
- **Origin**: new
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/codex_chat_history.rs
- **Problem**:
  - `record_responses_sse_stream` (`codex_chat_history.rs:367-390`) wraps every streaming Codex Chat→Responses response
    (`handlers.rs:1033-1036`) and calls `inspect_sse_block` (`:393-440`) for **every** event. That function copies each
    `data:` line (`data_parts.push(data.to_string())`), joins them, and runs `serde_json::from_str::<Value>` on the
    whole payload, but only `/response/id`, `response.output_item.done` and `response.completed` are used. A typical
    answer emits one `response.output_text.delta` per token (hundreds to thousands of events), each fully parsed into a
    `Value` tree and dropped: one small parse per token, a few ms of CPU per long answer.
  - The stream it inspects is produced by cc-switch itself and always carries an `event:` line
    (`codex_responses_sse.rs:19-25`, `"event: {event}\ndata: …"`).
- **Proposed solution**:
  - Read the `event:` field first (`strip_sse_field(line, "event")`). If it is present and not one of
    `response.created`, `response.in_progress`, `response.output_item.done`, `response.completed`, return before
    collecting data or parsing. Without an `event:` line, keep today's behaviour.
  - Extract `fn should_inspect_responses_event(event: Option<&str>) -> bool` for unit testing.
- **Acceptance criteria**: `should_inspect_responses_event` returns true for the four lifecycle/item events and for
  `None`, and false for `response.output_text.delta`, `response.function_call_arguments.delta`,
  `response.reasoning_summary_text.delta` and other deltas; for a recorded stream with many delta events, the cached
  history (call items keyed by response id, and the response) equals what today's code caches.
- **Test plan**: codex_chat_history.rs tests `should_inspect_only_lifecycle_and_item_done_events`,
  `recorder_still_caches_calls_and_response_with_delta_events_skipped` (stream with many `output_text.delta` events,
  assert the cached items and response id), `recorder_without_event_lines_still_parses`. Run
  `cargo test --lib -- proxy::providers::codex_chat_history`.
- **Risks / compat**: None for cc-switch-generated streams; event-less streams keep the old path.
- **Depends on**: none
- **Review notes**: Both skeptics confirmed it (0.7); it is real but small (P3). Changed: "JSON parses drop to ≤3 +
  items" was not observable without a counter, so the acceptance criteria now rest on the predicate table and on
  cache equality. A cleaner long-term design (the converter hands finished items to the store directly, no re-parse)
  is out of scope.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-28"></a>

### PROXYXFORM-28: Map Responses text.format json_schema to Chat response_format for OpenAI-family upstream models on the Codex→Chat path
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/transform_codex_chat.rs
- **Problem**:
  - `responses_to_chat_completions_with_reasoning` (`transform_codex_chat.rs:260-345`) copies model, messages, token
    limits, sampling, reasoning, tools and `EXTRA_CHAT_PASSTHROUGH_FIELDS` (`:23-38`, which only passes a Chat-style
    `response_format` through). The Responses `text` object is never read, so `codex exec --output-schema …` (which
    sends `text.format = {type:"json_schema", name, schema, strict}`) loses its structured-output contract on
    `openai_chat` providers and the model answers free-form.
  - The transform runs after `apply_codex_chat_upstream_model` (`forwarder.rs:1367-1370`), so `body["model"]` is the
    upstream model.
- **Proposed solution**:
  - Add `fn chat_response_format_from_responses_text(text: &Value) -> Option<Value>`: `{type:"json_schema", name,
    schema, strict?, description?}` → `{"type":"json_schema","json_schema":{name, schema, strict?, description?}}`;
    every other `format` type → `None`.
  - Set `result["response_format"]` only when (a) the client did not already send a Chat-style `response_format`, and
    (b) the upstream model is an OpenAI-family model known to support `json_schema`: lowercased model starts with
    `gpt-4o`, `gpt-4.1` or `supports_reasoning_effort(model)` (GPT-5 family and o-series), with no vendor prefix.
    Otherwise leave the request unchanged and `log::debug!` that the schema was not forwarded.
  - Out of scope: `json_object` mapping, `text.verbosity` (Codex sends it by default for GPT-5, and relays that expose
    `gpt-5*` names but reject `verbosity` would 400 on every request), schema injection into the prompt for other
    upstreams, and the Codex→Anthropic path.
- **Acceptance criteria**: a Responses request with `text.format` json_schema and model `gpt-5` or `gpt-4o` yields the
  Chat `response_format` above (name/schema/strict preserved); the same request with `deepseek-chat`, `kimi-k2` or
  `openai/gpt-5` gets no `response_format`; `text.format` type `text` → none; an explicit `response_format` wins;
  `text.verbosity` is never forwarded; existing Codex chat tests are unchanged.
- **Test plan**: transform_codex_chat.rs tests `text_format_json_schema_maps_to_response_format_for_openai_models`,
  `text_format_not_forwarded_for_non_openai_models`, `text_format_text_is_ignored`,
  `explicit_response_format_is_not_overridden`, `verbosity_is_not_forwarded`. Run
  `cargo test --lib -- proxy::providers::transform_codex_chat`.
- **Risks / compat**: Requests to non-OpenAI upstream models are byte-identical to today. An OpenAI-compatible relay
  that serves GPT models but rejects `json_schema` would now return a 400 for `--output-schema` runs only.
- **Depends on**: none
- **Review notes**: Both skeptics rated it PARTIALLY_CONFIRMED (0.7). Skeptic 2: the typical upstreams on this path
  (DeepSeek, Kimi, GLM, MiniMax) reject `json_schema` or accept only `json_object`, so unconditional mapping would turn
  completing runs into hard failures. Skeptic 1: `text.verbosity` is sent by default for GPT-5 and `supports_reasoning_effort`
  also matches the o-series, which reject `verbosity`. Narrowed accordingly: json_schema only, gated to OpenAI-family
  upstream models; verbosity and json_object were dropped. Priority lowered to P3 (a niche flag).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-30"></a>

### PROXYXFORM-30: Sanitize tool-call ids on the Responses→Anthropic paths like the Chat path
- **Origin**: new
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/transform_responses.rs, src-tauri/src/proxy/providers/streaming_responses.rs,
  src-tauri/src/proxy/providers/transform.rs
- **Problem**:
  - The last phase added `anthropic_safe_tool_id` / `upstream_tool_id` (`transform.rs:50-75`): Chat tool ids become
    valid Anthropic ids (`^[a-zA-Z0-9_-]+$`; empty → `toolu_ccs_<uuid>`; others → reversible `ccsx_` base64url) and are
    decoded on the way back. They are used only on the Chat path (`streaming.rs`, `transform.rs`). The Responses paths
    use raw ids:
    - stream `response.output_item.added`: `"id": call_id` with `call_id = item.call_id.unwrap_or("")`
      (`streaming_responses.rs:757`, `:794`), with **no** `item.id` fallback;
    - stream `response.function_call_arguments.delta` late start: `call_id → item_id → ""` (`:866-870`); the two start
      sites therefore use different fallbacks;
    - non-stream `responses_to_anthropic`: `"id": call_id` (`transform_responses.rs:772`, `:803`, `:818`);
    - request side: `tool_use.id` / `tool_result.tool_use_id` sent raw as `call_id` (`transform_responses.rs:636-668`).
  - A Responses-compatible gateway in front of a Chat model (e.g. Kimi's `functions.Read:0`) produces a `tool_use` id
    that Claude Code echoes back. After failover to an Anthropic upstream the request fails with 400, and an empty id
    cannot be correlated at all. OpenAI and Codex OAuth ids (`call_…`, `fc_…`) already conform.
- **Proposed solution**:
  - Both stream start sites compute `raw = call_id → item.id / item_id → ""` (one shared helper) and emit
    `anthropic_safe_tool_id(raw)`. Each index's start event is emitted once, so a synthesized id for an empty raw id is
    naturally stable; no per-stream map is needed (the encoding is deterministic for non-empty ids).
  - Non-stream: apply the same helper and `anthropic_safe_tool_id` at the three emission points.
  - Request side: apply `upstream_tool_id` to `function_call.call_id` and `function_call_output.call_id`, so a gateway
    receives back exactly the id it produced (symmetric with the Chat path). Update the comment at `transform.rs:45-49`,
    which currently says encoded ids reach Responses upstreams unchanged.
- **Acceptance criteria**: valid ids (`call_abc`, `fc_1`) are byte-identical everywhere; `functions.Read:0` →
  `ccsx_…` in the Anthropic output and back to `functions.Read:0` in the next Responses request (both `function_call`
  and `function_call_output`); an `output_item.added` without `call_id` uses `item.id`; with no id at all, one
  `toolu_ccs_*` id per tool block; all existing Responses tests pass.
- **Test plan**: streaming_responses.rs `non_conforming_call_id_is_encoded`, `missing_call_id_falls_back_to_item_id`,
  `empty_ids_get_one_synthesized_id_per_block`; transform_responses.rs `responses_to_anthropic_encodes_invalid_call_id`,
  `encoded_tool_id_is_decoded_for_responses_input`. Run
  `cargo test --lib -- proxy::providers::transform_responses proxy::providers::streaming_responses`.
- **Risks / compat**: Normal OpenAI ids are unchanged, so prompt caches are unaffected. A `ccsx_` id created by the
  Chat path is now decoded when a session fails over to a Responses upstream; pairing stays consistent because both
  `call_id`s get the same transform.
- **Depends on**: none
- **Review notes**: Skeptic 1 rated it PARTIALLY_CONFIRMED (0.65), skeptic 2 CONFIRMED (0.75). Corrections:
  `response.output_item.done` has no tool "late start" (`:1323-1388` only emits deltas and stops for open indices);
  the second start site is the arguments-delta branch. The per-stream id map was removed as unnecessary, and the two
  inconsistent stream fallbacks are unified. Input-side decoding is kept for symmetry with the Chat path; it changes
  behaviour that PROXYXFORM-08 documented, so the comment must be updated. Land after FU-33 (same file).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-31"></a>

### PROXYXFORM-31: Share the Chat finish_reason mapper and add Chat stream/non-stream parity tests
- **Origin**: new
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/transform.rs, src-tauri/src/proxy/providers/streaming.rs,
  src-tauri/src/proxy/providers/anthropic_sse_contract.rs
- **Problem**:
  - The Chat→Anthropic finish_reason table exists twice: `streaming.rs:944-958 map_stop_reason` and the inline `match`
    in `openai_to_anthropic` (`transform.rs:975-988`). They are identical today (a repo-wide grep finds only these two),
    but the Gemini pair drifted in exactly this way (PROXYXFORM-12), and nothing tests that the stream and non-stream
    converters agree.
  - Risk: a future edit to one copy (e.g. mapping `content_filter` to `refusal`) silently produces different
    `stop_reason`s for the same upstream answer depending on whether the client streamed. There is no stream-vs-JSON
    comparison for content, reasoning, tool ids or usage either.
- **Proposed solution**:
  - Add `pub(crate) fn map_chat_finish_reason(reason: &str) -> &'static str` in transform.rs (with the unknown-value
    warning) and use it in both places; tool-use promotion stays at the call sites.
  - Add a test-only `fold_anthropic_sse(raw: &str) -> Value` in anthropic_sse_contract.rs that rebuilds the final
    message: content blocks with concatenated deltas, parsed tool input, stop_reason, and usage merged from
    `message_start.usage` and `message_delta.usage`.
  - Table-driven parity test that feeds the same upstream answer as a Chat JSON body to `openai_to_anthropic` and as an
    equivalent SSE stream to `create_anthropic_sse_stream`, then compares the folded message, with synthesized
    `toolu_ccs_*` ids normalized.
- **Acceptance criteria**: only one Chat finish_reason table remains; parity cases pass for: text + `stop`;
  `tool_calls`; tool_calls with `stop` (promotion); `length`; `content_filter`; an unknown reason; `reasoning_content`
  + text; Kimi-style id `functions.Bash:0`; usage with cached tokens. Cases that differ by design are excluded and
  listed in a comment: a missing finish_reason (stream ends as `max_tokens`/`stream_truncated`, non-stream as
  `None`/`tool_use`), and leading `<think>` handling if the two paths differ by design.
- **Test plan**: streaming.rs test `chat_stream_and_json_conversions_agree` (the table above); transform.rs
  `map_chat_finish_reason_table`; anthropic_sse_contract.rs `fold_rebuilds_text_tool_and_usage`. Run
  `cargo test --lib -- proxy::providers::streaming proxy::providers::transform proxy::providers::anthropic_sse_contract`.
- **Risks / compat**: Pure refactor plus tests. A parity failure found while writing the table is fixed in this ticket
  only if it is a one-liner; otherwise the case is marked `#[ignore = "follow-up: …"]` and recorded as a follow-up.
- **Depends on**: none (land after FU-06 and FU-31 in streaming.rs)
- **Review notes**: Both skeptics confirmed it (0.8). Changes: effort raised to M (fold helper plus a nine-case table);
  by-design asymmetries are explicitly excluded; the fold helper must merge usage from `message_start` and
  `message_delta`. Implementer: the `content_filter → end_turn` mapping is deliberate (test near `transform.rs:2267`);
  keep it.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-32"></a>

### PROXYXFORM-32: Add chunk-boundary invariance tests for every streaming converter
- **Origin**: new
- **Type**: test
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/proxy/providers/streaming.rs, src-tauri/src/proxy/providers/streaming_responses.rs,
  src-tauri/src/proxy/providers/streaming_gemini.rs, src-tauri/src/proxy/providers/streaming_codex_chat.rs,
  src-tauri/src/proxy/providers/streaming_codex_anthropic.rs, src-tauri/src/proxy/providers/anthropic_sse_contract.rs
- **Problem**:
  - The shared framing helpers (`append_utf8_safe`, `take_sse_block`) are already unit-tested for CRLF, LF and
    multi-byte splits (`sse.rs:93-330`). The split-sensitive code that is **not** covered is converter-local: the
    JSON-body sniffers (`streaming_responses.rs:395-425` checks the buffer on every chunk;
    `streaming_codex_anthropic.rs:579-582`/`:689` `json_document_candidate`; FU-06 adds two more), the EOF sentinel and
    flush paths, and the Gemini cumulative-vs-delta text heuristic (`streaming_gemini.rs:461-468`).
  - Converter-level byte-split tests exist only for streaming.rs (`:1154`), streaming_responses.rs (`:2388`) and
    streaming_gemini.rs (`:825`); `streaming_codex_chat.rs` and `streaming_codex_anthropic.rs` have none. (Note:
    `streaming.rs:2366` splits content between SSE deltas, not network bytes.)
  - Risk: a sniffer that decides on a partial first chunk, or an EOF path that drops a final event, ships unnoticed
    because tests feed whole events.
- **Proposed solution**:
  - Add a test-only helper in anthropic_sse_contract.rs (or a sibling `#[cfg(test)]` module):
    `assert_split_invariant(transcript: &[u8], run: impl Fn(Vec<Bytes>) -> String)`. It runs the transcript as one
    chunk, then split at **every single** byte offset; for transcripts of at most 128 bytes it also runs every pair of
    offsets. The output must be identical after normalizing synthesized ids (`toolu_ccs_*`, `gemini_synth_*`; the
    Codex converters' ids are deterministic).
  - For each converter, 2-3 short transcripts that target the converter-local logic: CRLF-delimited events; a stream
    starting with a `:` comment line; a JSON body whose first chunk is whitespace only (Responses, Codex-Anthropic,
    and Chat/Gemini after FU-06); a final event without a trailing blank line (after FU-07 for Codex Chat); CJK text;
    a tool call with streamed arguments; reasoning + text. Anthropic-output converters also run
    `assert_anthropic_sse_contract`.
- **Acceptance criteria**: the helper exists in a test-only module; at least 2 transcripts per converter pass for all
  split points; the whole new test set runs in under ~2 s in `cargo test` (single splits on transcripts up to ~400
  bytes, pairs only up to 128 bytes).
- **Test plan**: tests `chat_stream_is_split_invariant`, `responses_stream_is_split_invariant`,
  `gemini_stream_is_split_invariant`, `codex_chat_stream_is_split_invariant`,
  `codex_anthropic_stream_is_split_invariant`, plus JSON-body split cases per converter. Run
  `cargo test --lib -- proxy::providers::`.
- **Risks / compat**: Test-only. If a split case fails because of a real bug, mark it
  `#[ignore = "follow-up: …"]` and record the follow-up rather than widening scope.
- **Depends on**: FU-06, FU-07 (their sniffer and EOF paths are the main targets)
- **Review notes**: Skeptic 1 rated it PARTIALLY_CONFIRMED (0.6), skeptic 2 CONFIRMED (0.7). Changes: the transcripts
  now target converter-local logic, because the shared framing is already tested; the quadratic "every pair of
  offsets" is capped to transcripts of at most 128 bytes so the runtime budget holds; `gemini_synth_*` was added to
  the normalization; the wrong citation (`streaming.rs:2366`) was corrected; the dependency on FU-06/FU-07 is now
  explicit. This is regression insurance with no known failing case (value 2).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="proxyxform-24"></a>

### PROXYXFORM-24: Normalize tool schemas without cloning each subtree (std::mem::take in the recursive normalizers)
- **Origin**: new
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/proxy/providers/gemini_schema.rs, src-tauri/src/proxy/providers/transform.rs
- **Problem**:
  - The recursive normalizers clone each subtree before recursing into it: `gemini_schema.rs:64`, `:69`, `:75`, `:82`
    (`*value = normalize_json_schema(value.clone())` for properties/items/anyOf/oneOf/allOf/prefixItems/not/if/then/
    else/additionalProperties), `to_gemini_schema` (`:185`, `:201`: `property_schema.clone()`, `value.clone()` while
    iterating an owned map), and `transform.rs:773`, `:778` (`*value = clean_schema_inner(value.clone(), false)`). A
    node at depth d is copied d times, so the cost is O(nodes × depth) per tool per request instead of O(nodes).
  - Measured impact is small: real tool schemas are 3-5 levels deep, so this is roughly 3-5 extra copies of the tools
    array (tens to low hundreds of KB, well under 1 ms) per request. The fix is mechanical and risk-free.
- **Proposed solution**:
  - Replace each `*value = f(value.clone())` with `*value = f(std::mem::take(value))` in `normalize_json_schema` and
    `clean_schema_inner`.
  - In `to_gemini_schema`, iterate the owned `properties` / `anyOf` with `into_iter()` (match on `Value::Object(map)` /
    `Value::Array(values)` by value) instead of cloning each element.
  - Do **not** move `tools` out of the request body in the converters (the original proposal): PROXYXFORM-10 reads
    tool names after conversion to validate `tool_choice`, and the remaining single `input_schema` clone per tool is
    O(nodes).
  - Public signatures (`clean_schema(Value) -> Value`, `build_gemini_function_declaration`) stay.
- **Acceptance criteria**: no `.clone()` of a subschema inside `normalize_json_schema`, `to_gemini_schema` and
  `clean_schema_inner` (checked by grep in review); output JSON, including key order, is byte-identical for all
  existing tests and for the new fixture.
- **Test plan**: add `nested_schema_output_is_unchanged` in gemini_schema.rs and transform.rs. Build a depth-8
  object/array/anyOf schema and compare the output with a string fixture **captured from the pre-change code** (commit
  the fixture first, in its own commit). Existing gemini_schema / transform / transform_gemini tests stay unchanged. Run
  `cargo test --lib -- proxy::providers::gemini_schema proxy::providers::transform`.
- **Risks / compat**: Pure refactor; `serde_json` `preserve_order` keeps key order because maps are moved, not
  rebuilt.
- **Depends on**: PROXYXFORM-23 (same file), PROXYXFORM-10 (same converters)
- **Review notes**: Both skeptics rated it PARTIALLY_CONFIRMED (0.6-0.7). The clones are real, but the saving is
  microseconds to under 1 ms, dwarfed by full-body copies (PROXYCORE-29) and model latency. Kept only because the
  narrowed change is about 30 minutes of mechanical work with a byte-identity guard. Narrowed: dropped
  "take tools out of the owned body" (conflicts with PROXYXFORM-10, negligible gain) and the artificial depth-40
  test. The summary table ranks it lowest (value 1); if the batch budget is tight, skip it.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-24"></a>

### CONFIG-24: Remove Hermes provider fields the user deleted in cc-switch instead of re-adding them from config.yaml
- **Origin**: new (from backlog.md "Out-of-lane notes": Hermes `set_provider` re-adds fields; never ticketed)
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/hermes_config.rs, src-tauri/src/services/provider/mod.rs
- **Problem**:
  - `set_provider` (`hermes_config.rs:797-871`) carries over every on-disk key that the payload lacks:
    `for (k, v) in existing_map { new_map.entry(k.clone()).or_insert_with(|| v.clone()); }` (`:846-856`). It even
    removes `model` when there are no models (`:832-842`), and the merge puts it back.
  - The form clears fields by deleting them: `delete config.models` and `delete config.rate_limit_delay`
    (`useHermesFormState.ts:170-191`). The Hermes JSON editor (`ProviderForm.tsx:2403-2420`) lets users delete any key.
  - So clearing models, removing the rate limit, or deleting `api_key` in the JSON editor never reaches `config.yaml`:
    the old values are re-added on every write.
  - The carry-over itself is intentional: it keeps fields added in the Hermes Web UI (`key_env`,
    `request_timeout_seconds`) that cc-switch's DB copy may not have. The test
    `set_provider_preserves_unknown_fields_on_update` (`:1633-1665`) pins this.
- **Proposed solution**: Make removals explicit, derived from what the user actually changed in cc-switch.
  1. In `hermes_config.rs`:
     - Add `pub fn removed_provider_keys(old: &Value, new: &Value) -> Vec<String>`. It runs
       `sanitize_hermes_provider_keys` on copies of both values and returns the top-level keys present in `old` but
       not in `new`, excluding `name`.
     - Add `pub fn set_provider_with_removed_keys(name, config, removed: &[String]) -> Result<HermesWriteOutcome, AppError>`.
       The merge skips keys in `removed`. When `removed` contains `models`, it also skips the derived `model`.
     - `set_provider(name, config)` becomes `set_provider_with_removed_keys(name, config, &[])`, so switch, bulk sync
       and add keep today's carry-over.
  2. In `ProviderService::update`'s additive branch (`mod.rs:2420-2428`), for Hermes compute
     `removed = removed_provider_keys(&existing_provider.settings_config, &provider.settings_config)` and call
     `set_provider_with_removed_keys` instead of `write_live_with_common_config`. This is equivalent today: Hermes has
     no common config (`live.rs:803-807`), and `write_live_snapshot`'s Hermes branch is just `set_provider`
     (`live.rs:1305-1308`).
- **Acceptance criteria**:
  - Disk entry `{name:a, base_url:u, api_key:k, models:{m1:{}}, model:m1, rate_limit_delay:2, request_timeout_seconds:30, key_env:A}`,
    payload `{base_url:u, api_key:k}`, removed `["models","rate_limit_delay"]` → result
    `{name:a, base_url:u, api_key:k, request_timeout_seconds:30, key_env:A}`.
  - Service: editing a live-managed Hermes provider and clearing its models and rate limit removes `models`, `model`
    and `rate_limit_delay` from `config.yaml`.
  - Service: a key that exists only on disk (added outside cc-switch, absent from both the old and the new DB copy)
    survives the edit.
  - `set_provider_preserves_unknown_fields_on_update` passes unchanged; a switch or bulk sync still carries over
    on-disk keys.
- **Test plan**:
  - In `hermes_config.rs` tests, add:
    - `set_provider_with_removed_keys_drops_listed_keys`
    - `removing_models_also_drops_derived_model`
    - `removed_provider_keys_ignores_name_and_camel_case_aliases`
  - In `services/provider/mod.rs` tests (`with_test_home`, `hermes_provider`), add
    `hermes_update_clearing_models_removes_them_from_yaml` and `hermes_update_keeps_keys_added_outside_cc_switch`.
  - Run `cargo test --lib hermes_config` and `cargo test --lib services::provider`.
- **Risks / compat**: Removal happens only on an explicit edit in cc-switch, and only for keys the stored copy had.
  No persisted format changes; the frontend is unchanged.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the re-add bug and rejected the proposed fix. Making `key_env` "managed" breaks
    `set_provider_preserves_unknown_fields_on_update` and contradicts the ticket's own criterion. The form has no
    `key_env` control and never deletes `api_key`. The stated mitigation was false: `current()` returns `""` for
    additive apps (`mod.rs:2223-2227`), so the edit dialog uses the DB copy, not live.
  - A fixed "managed keys" list (skeptic 2's narrowed version) would still delete `models`/`rate_limit_delay` added in
    the Hermes Web UI while cc-switch runs (the startup import `live.rs:2036-2097` only resyncs the DB at the next
    start), on the next switch. Diffing the old and new DB copies in `update` (skeptic 1's alternative) removes only
    what the user removed in cc-switch. Adopted. No frontend change is needed.
  - Dropped the unverifiable claim about Hermes preferring a stale inline key.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-25"></a>

### CONFIG-25: Give the OpenCode writer a process-wide lock, a no-op skip, key-order preservation and pre-change backups
- **Origin**: new (absorbs the OpenCode part of backlog CONFIG-18 and its review note)
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/opencode_config.rs
- **Problem**:
  - Every OpenCode mutation is an unlocked read-modify-write of the whole `opencode.json`: `set_provider`
    (`opencode_config.rs:122-137`), `remove_provider` (`:139-147`), `set_mcp_server` (`:163-176`),
    `remove_mcp_server` (`:177-185`), `add_plugin` (`:187-230`) and `remove_plugins_by_prefixes` (`:232-248`).
  - Writers run on different threads. Provider commands are sync and run on the main thread
    (`commands/provider.rs:38-80`). MCP commands are async on tokio workers (`commands/mcp.rs:172-199` →
    `mcp/opencode.rs:197, 206`). OMO writes plugins (`services/omo.rs:183, 213`). Two overlapping actions can lose one
    update (a provider or an MCP server vanishes). OpenClaw and Hermes have write locks for this
    (`openclaw_config.rs:56-59`, `hermes_config.rs:108-111`); OpenCode does not.
  - `write_opencode_config` (`:104-110`) always rewrites the file and takes no backup. It goes through
    `write_json_file_private`, which sorts every key (`config.rs:256-292`). A no-op mutation (re-syncing an unchanged
    provider during a bulk sync, `live.rs:1321-1353`) still rewrites the user's file, re-sorts it and strips any
    comments (`read_opencode_config` parses JSON5, `:87-103`).
- **Proposed solution**:
  1. Add `fn opencode_write_lock() -> &'static Mutex<()>` (same `OnceLock` pattern as OpenClaw).
  2. Add `pub fn update_opencode_config<T>(f: impl FnOnce(&mut Value) -> Result<T, AppError>) -> Result<T, AppError>`:
     - Take the lock and `read_opencode_config()`. Keep a clone `before`, then apply `f`.
     - If `value == before` (parsed-value comparison), return without touching the file. A missing file is not created.
     - Otherwise, if the file exists and is non-empty, back up its current bytes with CONFIG-18's
       `config::rotate_live_backup("opencode", &["json", "jsonc"], "json", bytes)`, which honours CONFIG-12's batch rule.
     - Write `serde_json::to_string_pretty(&value)` (no key sorting; `serde_json` has `preserve_order`,
       `Cargo.toml:27`) with `write_text_file_private`.
  3. Rewrite the 6 mutators on top of `update_opencode_config` and keep their public signatures. Make
     `write_opencode_config` private or delete it (it has no caller outside this module).
  4. Document the lock order: switch lock (tokio), then `opencode_write_lock`. Never call `update_opencode_config`
     re-entrantly from inside the closure.
- **Acceptance criteria**:
  - Two threads, each adding 50 different MCP servers or providers, end with all 100 entries present.
  - A no-op mutation (re-setting an identical provider, removing an absent id) leaves the file byte-identical with
    the same mtime and creates no backup, including for a file with `//` comments.
  - A changing write creates exactly one backup holding the previous bytes.
  - Key order is preserved across a write, top level (`$schema`, `provider`, `mcp`, `plugin`) and nested.
  - A no-op on a missing `opencode.json` does not create the file.
- **Test plan**:
  - Add a `#[cfg(test)] mod tests` to `opencode_config.rs` with a `with_test_home` helper (temp dir in
    `CC_SWITCH_TEST_HOME`, `#[serial]`, same pattern as `hermes_config.rs:1162-1190`; make sure no OpenCode directory
    override is configured). Add:
    - `concurrent_updates_do_not_lose_entries`
    - `noop_update_does_not_touch_commented_file`
    - `changing_write_backs_up_previous_bytes`
    - `write_preserves_key_order`
    - `noop_on_missing_file_does_not_create_it`
  - The existing OpenCode tests in `services/provider/mod.rs` (`:1464+`) and `tests/mcp_commands.rs` must pass.
  - Run `cargo test --lib opencode_config`, `cargo test --lib services::provider` and `cargo test --test mcp_commands`.
- **Risks / compat**:
  - Comments are still lost on a real change; the backup keeps the original bytes.
  - Backups add files under `~/.cc-switch/backups/opencode/`, rotated with the same retain count.
- **Depends on**: CONFIG-18 (shared rotate helper; CONFIG-12's batch rule comes with it)
- **Review notes**:
  - Both skeptics confirmed the unlocked read-modify-writes and the sorted rewrite.
  - Changed the no-op skip from "serialized bytes equal the file" to "parsed value unchanged by the closure" (both
    skeptics). A byte check would still rewrite and strip comments from a hand-formatted file on every no-op.
  - Do not add a byte comparison here. CONFIG-27 adds one inside `write_text_file_private`, which this writer
    inherits automatically.
  - Skeptic 1 suggested landing the lock and skip without the backup if CONFIG-18 slips. Kept the dependency
    (skeptic 2): a local backup helper would only have to be deleted again. If CONFIG-18 is not in the plan, implement
    this ticket without step 2's backup and say so in the PR.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-18"></a>

### CONFIG-18: Delete dead config code and dead commands, and share OpenClaw/Hermes backup rotation
- **Origin**: backlog CONFIG-18 (the OpenCode backup and unchanged-skip part moved to CONFIG-25)
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/config.rs, src-tauri/src/openclaw_config.rs, src-tauri/src/hermes_config.rs, src-tauri/src/opencode_config.rs, src-tauri/src/gemini_config.rs, src-tauri/src/provider_defaults.rs, src-tauri/src/lib.rs, src-tauri/src/services/provider/live.rs, src-tauri/src/services/provider/mod.rs, src-tauri/src/services/provider/endpoints.rs, src-tauri/src/codex_config.rs, src-tauri/src/commands/config.rs, src-tauri/src/commands/provider.rs, src/lib/api/config.ts, src/lib/api/vscode.ts
- **Problem**:
  - `create_openclaw_backup`/`cleanup_openclaw_backups` (`openclaw_config.rs:430-481`) and
    `create_hermes_backup`/`cleanup_hermes_backups` (`hermes_config.rs:366-416`) are the same code apart from the
    subdirectory, the prefix and the extensions. Their cleanup filters by extension only, so any `*.json5`/`*.yaml`
    file a user drops into the backup directory counts toward the limit and is deleted.
  - Dead code kept alive with `#[allow(dead_code)]`:
    - `provider_defaults.rs` (238 lines; the only reference is `lib.rs:31 mod provider_defaults;`)
    - `LiveSnapshot` (`live.rs:1086-1157`, never constructed; it holds a third sorted Gemini `settings.json` writer)
    - `sanitize_provider_name` and `get_provider_config_path` (`config.rs:223-243`; `tests/provider_service.rs:15-23` has its own copy)
    - `get_codex_provider_paths` and `delete_codex_provider_config` (`codex_config.rs:183-212`)
    - `get_opencode_env_path` (`opencode_config.rs:82-85`)
    - `gemini_config::write_packycode_settings` and `write_google_oauth_settings` (`gemini_config.rs:444-469`), and
      `update_selected_type` (`:419-424`), which only they call
    - the unused `_old_config` read in `write_codex_live_atomic` (`codex_config.rs:231-235`), which reads
      `config.toml` on every Codex write for nothing
  - Dead or no-op commands with no frontend caller (re-checked: only the wrappers reference them):
    - `update_endpoint_last_used` (`commands/provider.rs:758-768` → `ProviderService::update_endpoint_last_used`
      `mod.rs:3504-3511` → `endpoints.rs:71-90`). It sets `endpoint.last_used` and calls `save_provider`, but the update
      branch of `save_provider` never writes `provider_endpoints` (`database/dao/providers.rs:204-241`), so it
      persists nothing. TS wrapper: `src/lib/api/vscode.ts:61-70`.
    - Deprecated `get_claude_common_config_snippet` / `set_claude_common_config_snippet` (`commands/config.rs:244-276`).
      The setter bypasses the legacy migration and the live sync. TS wrappers: `src/lib/api/config.ts:11-24`.
- **Proposed solution**:
  1. Delete the dead items above and any imports or constants they leave unused. Unregister the 3 commands in
     `lib.rs` (`:1283-1284`, `:1361`) and delete their TS wrappers and the `ProviderService` pass-through.
  2. Add `config::rotate_live_backup(label: &'static str, exts: &[&str], ext: &str, source: &[u8]) -> Result<Option<PathBuf>, AppError>`:
     - It returns `Ok(None)` without writing when CONFIG-12's `live_backup_allowed(label)` is false.
     - It writes `~/.cc-switch/backups/<label>/<label>_<YYYYmmdd_HHMMSS>[_N].<ext>` owner-only (same names as today).
     - It prunes with `effective_backup_retain_count()`, counting and deleting only files named `<label>_*` with an
       extension in `exts`.
     - Use it for OpenClaw (`"openclaw"`, `["json5","json"]`, `"json5"`) and Hermes (`"hermes"`, `["yaml","yml"]`,
       `"yaml"`), and remove the per-app `live_backup_allowed` checks added by CONFIG-12.
  3. Add `config::list_live_backups(label, exts) -> Result<Vec<LiveBackupEntry { filename, size, modified_ms }>, AppError>`,
     using the same filter, sorted newest first. CONFIG-29 uses it.
- **Acceptance criteria**:
  - The listed items and commands are gone; `grep -rn "allow(dead_code)"` matches none of them.
  - One backup implementation serves OpenClaw and Hermes; backup filenames are unchanged.
  - Cleanup no longer deletes unrelated files in the backup directory.
  - `pnpm typecheck` and `cargo clippy --all-targets -- -D warnings` are clean.
- **Test plan**:
  - In `config.rs` tests, add:
    - `rotate_live_backup_keeps_retain_count`
    - `rotate_live_backup_ignores_other_prefixes_and_extensions`
    - `rotate_live_backup_adds_counter_on_same_second`
    - `rotate_live_backup_respects_batch`
    - `list_live_backups_sorts_newest_first`
  - The existing OpenClaw and Hermes backup tests must pass unchanged.
  - Run `cargo test --lib`, `cargo clippy --all-targets -- -D warnings`, `pnpm typecheck` and `pnpm test:unit`.
- **Risks / compat**:
  - Removing commands is safe only because no caller exists. Re-grep `src/` and `tests/` before deleting.
  - The stricter cleanup filter means a user's own `foo.json5` in the backup directory is no longer deleted. That is intended.
  - `ConfigService` is not touched here (CONFIG-28).
- **Depends on**: CONFIG-12
- **Prior review notes**:
  - All dead-code claims were confirmed. Removing `ConfigService` is CONFIG-28.
  - An OpenCode backup must only come with an unchanged check, or every MCP toggle evicts meaningful backups; that is CONFIG-25.
- **Review notes**:
  - Both skeptics confirmed every claim. Added skeptic 1's dead Gemini writers (this also removes CONFIG-32's
    phantom third writer) and the `ProviderService::update_endpoint_last_used` pass-through.
  - Changed `rotate_live_backup` to return `Option` so the batch rule lives in one place.
  - Pitfall: removing the `_old_config` read changes one error path (an unreadable `config.toml` no longer fails
    before the write). That is acceptable; mention it in the PR.
  - Pitfall: `LiveBackupEntry` is serialized to the frontend by CONFIG-29; use `#[serde(rename_all = "camelCase")]`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-12"></a>

### FU-12: Accept JSONC/BOM ~/.gemini/settings.json in live read, default import and Gemini MCP sync
- **Origin**: follow-up FU-12
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/gemini_config.rs, src-tauri/src/services/provider/live.rs, src-tauri/src/gemini_mcp.rs
- **Problem**:
  - Gemini CLI strips comments from `settings.json` before parsing, but three cc-switch readers use strict
    `serde_json` with no BOM or comment handling:
    - `read_live_settings` (Gemini branch) calls `read_json_file(&settings_path)?` (`live.rs:1553-1559`).
    - `import_default_config` duplicates the same block (`live.rs:1695-1701`).
    - `gemini_mcp::read_json_value` (`gemini_mcp.rs:14-21`) serves both `read_mcp_servers_map` (`:44`) and the
      read-modify-write in `set_mcp_servers_map` (`:81`).
  - Effects of a strict-read failure:
    - The switch-away backfill is skipped without notice (`mod.rs:2780`, `if let Ok(live_config) = read_live_settings(..)`).
    - The startup snippet auto-extract skips Gemini (`lib.rs:1811-1816`).
    - The startup default import fails, logged only at debug level (`lib.rs:592-595`), so the first switch overwrites
      `.env` with no provider holding the user's key.
    - Every MCP sync to Gemini fails with a JSON error.
  - `read_gemini_settings_value` (`gemini_config.rs:285-326`) already handles a BOM, an empty file (`Ok(None)`) and
    JSON5, but always backs the file up on the JSON5 path. Its only production caller is `write_gemini_live`
    (`live.rs:1823`).
- **Proposed solution**:
  1. Split `read_gemini_settings_value` into `fn parse_gemini_settings(path, bytes) -> Result<(Option<Value>, bool /*used_json5*/), AppError>`
     plus two wrappers:
     - `read_gemini_settings_value_readonly(path)`: never backs up.
     - `read_gemini_settings_value(path)`: backs up when JSON5 was needed, as today.
  2. Use the read-only wrapper in `read_live_settings`, `import_default_config` and `gemini_mcp::read_mcp_servers_map`
     (`Ok(None)` maps to an empty map). Use the backup wrapper in `gemini_mcp::set_mcp_servers_map` (`Ok(None)` maps
     to `{}`), because the rewrite drops comments.
  3. Extract one `fn read_gemini_live_parts(missing_env_error: AppError) -> Result<Value, AppError>` returning
     `{env, config}`, shared by `read_live_settings` and `import_default_config`. Each caller keeps its own error key
     (`gemini.env.missing` / `gemini.live.missing`).
- **Acceptance criteria**:
  - Primary fixture: `.env` present and `settings.json` = `\u{feff}{\n  // comment\n  "mcpServers": {}\n}`.
    - `import_default_config(Gemini)` returns `Ok(true)`, and the provider's `config` equals the parsed object.
    - `read_live_settings(Gemini)` succeeds and creates no backup file.
    - Syncing one MCP server to Gemini succeeds and leaves exactly one `settings.json.cc-switch-bak-*` containing
      the original bytes.
  - Secondary fixture with a trailing comma is also accepted.
  - An unparseable file still returns `Err` and stays byte-identical.
- **Test plan**:
  - In `gemini_config.rs` tests, add `readonly_reader_accepts_jsonc_without_backup` and `readonly_reader_rejects_garbage`.
  - In `services/provider/mod.rs` tests (`with_test_home`), add `gemini_import_default_accepts_jsonc_settings` and
    `gemini_read_live_settings_accepts_bom_and_comments`.
  - In `gemini_mcp.rs` tests, add `set_mcp_servers_map_accepts_jsonc_and_backs_up_once`.
  - Run `cargo test --lib gemini`.
- **Risks / compat**:
  - The read-only paths now succeed where they failed. That is intended.
  - SYNC-13 also rewrites `gemini_mcp.rs`. Whichever lands second keeps the tolerant read and the backup-before-rewrite.
- **Depends on**: none
- **Prior review notes**:
  - Keep the error on unparseable content; never treat garbage as `{}`.
  - `gemini_mcp` is owned by this ticket (CONFIG-01 kept it out of scope).
- **Review notes**:
  - Both skeptics confirmed all three strict readers. Gemini CLI does not accept trailing commas, so the primary
    fixture is now comments-only (plus BOM); the trailing comma case is secondary.
  - Made the empty-file mapping explicit and kept the two existing error keys (no frontend consumes either).
  - Pitfall: the read-only path must not call `backup_gemini_settings_bytes`. Only `set_mcp_servers_map` and
    `write_gemini_live` back up.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-13"></a>

### FU-13: Keep MCP headers stored under http_headers when exporting HTTP/SSE servers
- **Origin**: follow-up FU-13
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/mcp/codex.rs, src-tauri/src/mcp/mod.rs, src-tauri/src/services/mcp.rs, src-tauri/tests/mcp_commands.rs
- **Problem**:
  - In `json_server_to_toml_table`, the http/sse `core_fields` are `["type", "url", "http_headers", "headers"]`
    (`mcp/codex.rs:587-591`), so the generic pass (`:672-693`) never writes `http_headers`. The typed branch reads
    only `spec.get("headers")` (`:655-668`).
  - Grok Build reuses this function and only renames the table it produces (`mcp/grokbuild.rs:26-35`), so it loses
    the headers too.
  - `McpService::upsert_server` validates and stores the spec unchanged (`services/mcp.rs:22-33`). Deep links
    (`deeplink/mcp.rs:190`) and both MCP commands go through it.
  - So a server whose headers sit under Codex's own key `http_headers` (typed in the MCP JSON editor or sent by a
    `resource=mcp` deep link) is exported with no headers. The Authorization header is dropped silently and the
    server answers 401. Claude, Gemini and OpenCode exports also ignore `http_headers`.
- **Proposed solution**:
  1. Add `pub(crate) fn normalize_http_headers(spec: &Value) -> Cow<'_, Value>` in `mcp/mod.rs`. For `type` `http`
     or `sse` with an `http_headers` object, it returns a copy with `http_headers` merged into `headers` (`headers`
     wins on duplicate keys) and `http_headers` removed. Otherwise it returns the input unchanged.
  2. Apply it in `McpService::upsert_server` before validation and save, so new rows are stored normalized.
  3. Apply it in `McpService::sync_server_to_app_no_config` (`services/mcp.rs:118`), the entry that both single-server
     and bulk projection reach, so rows already stored with `http_headers` export correctly to every app without a migration.
  4. In the Codex typed http/sse branch, also read `http_headers` (merged, `headers` wins) so direct callers of
     `json_server_to_toml_table` are safe. Write the `http_headers` table once.
- **Acceptance criteria**:
  - `json_server_to_toml_table({type:"http", url:"https://x", http_headers:{A:"b"}})` has `http_headers.A == "b"`,
    and the key appears once. With both keys present, `headers` wins and one table is written.
  - Grok Build exports `headers = {A="b"}` for the same spec.
  - Upsert stores `headers: {A:"b"}` and no `http_headers`.
  - A row stored before the fix with only `http_headers` projects its headers to Claude (`~/.claude.json`) and Codex.
  - Existing tests such as `http_export_does_not_duplicate_headers` pass unchanged.
- **Test plan**:
  - In `mcp/codex.rs` tests, add `http_headers_only_spec_exports_headers` and `headers_win_over_http_headers_on_conflict`.
  - In `mcp/grokbuild.rs` tests, add `grok_export_keeps_http_headers_spec`.
  - In `mcp/mod.rs` tests, add `normalize_http_headers_merges_and_ignores_stdio`.
  - In `tests/mcp_commands.rs`, add `upsert_normalizes_http_headers_into_headers` and
    `stored_http_headers_row_projects_headers_to_claude`.
  - Run `cargo test --lib mcp` and `cargo test --test mcp_commands`.
- **Risks / compat**: The MCP editor shows `headers` instead of `http_headers` after a re-save; the meaning is
  identical. Stdio specs are untouched.
- **Depends on**: none
- **Prior review notes**:
  - The gap predates the last phase (`27ef8d7` already listed `http_headers` in `core_fields`).
  - Filed here because the writer lives in `mcp/codex.rs`; the SYNC lane must not duplicate it.
- **Review notes**:
  - Skeptic 2: "fixed on export without migration" held only for Codex and Grok Build. Added the projection-time
    normalization (step 3) so stored rows reach Claude, Gemini and OpenCode too. It is still S.
  - Coordination: SYNC-13 restructures the projection in `services/mcp.rs`. If it lands first, apply
    `normalize_http_headers` wherever SYNC-13 builds per-app live entries; there must be exactly one call site per
    projection path.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-26"></a>

### CONFIG-26: Load one provider by id instead of every provider in snippet extraction, usage queries and endpoint lookups
- **Origin**: new
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/services/provider/mod.rs, src-tauri/src/services/provider/usage.rs, src-tauri/src/services/provider/endpoints.rs, src-tauri/src/services/provider/live.rs, src-tauri/src/database/dao/providers.rs
- **Problem**:
  - `get_all_providers` runs 1 + N queries (one `provider_endpoints` query per provider inside the row loop,
    `database/dao/providers.rs:75-104`), parses every provider's `settings_config` and `meta`, and holds the DB mutex
    for the whole loop.
  - These call sites use it to look up one known id:
    - `mod.rs:3133` (`extract_common_config_snippet`)
    - `usage.rs:132` (`query_usage`) and `usage.rs:205` (`test_usage_script`)
    - `endpoints.rs:18` (`get_custom_endpoints`)
    - `live.rs:1369`, `live.rs:1402`, `mod.rs:63` and `mod.rs:2914` (the current-provider sync paths; CONFIG-17 rewrites them)
  - The cost per call is a few milliseconds of DB-mutex hold time; it is not user-measurable. The usage auto-refresh
    runs at most once a minute (`src/lib/query/queries.ts:266-270`) and is dominated by its HTTP call. This is a
    cleanup that removes needless work and lock contention, not a user-visible speed-up.
- **Proposed solution**:
  1. Replace `get_all_providers(..).get(id)` with `state.db.get_provider_by_id(id, app)` at `mod.rs:3133`,
     `usage.rs:132` and `usage.rs:205`, and at the four live sync sites unless CONFIG-17 already did it. No live writer
     or usage path reads `meta.custom_endpoints` (only `endpoints.rs` does), and both DAO functions parse rows the same
     way (`unwrap_or(Value::Null)`, `from_json_lenient`).
  2. For `get_custom_endpoints`, add `Database::get_custom_endpoints(app_type, provider_id) -> Result<Vec<CustomEndpoint>, AppError>`.
     It runs only the endpoints query; extract that query from `get_all_providers`'s loop into a private function used
     by both. The service keeps returning `vec![]` when the provider does not exist (check with `provider_exists`)
     and keeps its newest-first sort.
  3. Do not change `get_all_providers` itself (its N+1 is a DATA-lane item). Leave `update_endpoint_last_used`
     (`endpoints.rs:80`) to CONFIG-18, which deletes it.
- **Acceptance criteria**:
  - `grep -n "get_all_providers" src-tauri/src/services/provider/usage.rs src-tauri/src/services/provider/endpoints.rs`
    finds nothing once CONFIG-18 has landed, and `extract_common_config_snippet` no longer calls it.
  - Behaviour is unchanged; the existing usage, endpoint, extract and sync tests pass.
- **Test plan**:
  - In the DAO tests (`database/dao/providers.rs` or the existing database test module), add
    `get_custom_endpoints_returns_only_that_providers_endpoints` (two providers with endpoints each; order as before).
  - In `services/provider/mod.rs` tests, add `get_custom_endpoints_returns_sorted_endpoints_for_one_provider`
    (behavioural: 20 other providers present, unknown id → empty).
  - Run `cargo test --lib providers`, `cargo test --lib services::provider` and `cargo test --test provider_service`.
- **Risks / compat**: None for data. Merge risk only: PROXYCORE-28 extracts `provider_from_row` in the same DAO file,
  and CONFIG-17 edits the same live lines.
- **Depends on**: CONFIG-17 (same lines; schedule with or after PROXYCORE-28, which edits the same DAO file)
- **Review notes**:
  - Both skeptics: the mechanics are correct but the perf claim was overstated. Retyped as a P3 refactor with an
    honest problem statement.
  - "Both DAO paths share the row mapper" was false (two copies with identical behaviour). PROXYCORE-28 extracts a
    shared `provider_from_row`; reuse it if it has landed.
  - Replaced `get_provider_with_endpoints` with a narrower endpoints-only DAO query. Removed the
    "uses_single_lookup" test name, which no test could observe.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-27"></a>

### CONFIG-27: Skip byte-identical rewrites of credential-bearing live files and the Codex model catalog
- **Origin**: new
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/config.rs, src-tauri/src/codex_config.rs
- **Problem**:
  - `write_json_file_private` and `write_text_file_private` (`config.rs:332-341`) always take the full
    `atomic_write_with_options` path (`:420-445` → `write_via_temp_file` `:604-700`): temp file, write, `sync_all`,
    chmod, rename, and a directory fsync on unix. There is no unchanged check.
  - They write `~/.claude/settings.json` (`live.rs:1165`), Codex `auth.json`/`config.toml` (`codex_config.rs:247, 250, 322`),
    Grok (`grok_config.rs:357`), the MCP projections into Codex and Grok (`mcp/codex.rs:361, 415, 460`,
    `mcp/grokbuild.rs:155, 180`), OpenCode, and the takeover writers (`services/proxy.rs:2136, 2856, 3002-3016`).
  - Common no-op rewrites: editing only the name or notes of the current provider rewrites live and re-projects MCP
    (`mod.rs:2484-2503`); a restore rewrites every file; the Codex catalog `cc-switch-model-catalog.json` is
    rewritten with `write_json_file` on every Codex live write (`codex_config.rs:1151`).
  - Each no-op costs two fsyncs (`F_FULLFSYNC` on macOS) and changes the mtime and inode, which makes the owning CLI
    or any file watcher reload.
- **Proposed solution**:
  1. In `config.rs`, add `fn existing_content_equals(path: &Path, data: &[u8]) -> bool`. It resolves the final
     symlink exactly as `atomic_write_with_options` does (`resolve_final_symlink`), compares `metadata.len()` first,
     then the bytes; any I/O error returns `false`.
  2. Add `pub fn atomic_write_if_changed(path, data, opts) -> Result<bool, AppError>`. It returns `Ok(false)` without
     writing when the content is equal and `opts.mode` is not `FileMode::Force(_)` (Force callers expect the chmod).
  3. Use it inside `write_json_file_private` and `write_text_file_private` (public signatures stay
     `Result<(), AppError>`). For the catalog, add `pub fn write_json_file_if_changed(path, data) -> Result<bool, AppError>`
     (sorted, default options, as `write_json_file` today) and use it at `codex_config.rs:1151`.
- **Acceptance criteria**:
  - Writing identical bytes twice through `write_json_file_private` leaves the mtime unchanged, and on unix the inode too.
  - Different bytes still replace the file atomically.
  - `OWNER_ONLY_FILE` (Force) writes still chmod an existing 0644 file to 0600 when the content is equal.
  - A symlinked live file with identical target content is not rewritten, and the link is kept.
  - `write_codex_live_atomic_rolls_back_auth_when_config_write_fails` passes.
- **Test plan**:
  - In `config.rs` tests, add:
    - `private_write_skips_identical_content` (inode check under `#[cfg(unix)]`; mtime check everywhere)
    - `private_write_replaces_changed_content`
    - `force_mode_write_still_fixes_permissions_when_unchanged` (`#[cfg(unix)]`)
    - `skip_check_follows_symlink_target` (`#[cfg(unix)]`)
  - Run `cargo test --lib config::`, `cargo test --lib codex_config` and `cargo test --test import_export_sync`.
- **Risks / compat**: A file whose mode the user loosened stays loose on a no-op write; that is the existing
  `NewFile` contract. The Codex auth rollback stays correct: a skipped auth write followed by a failing config write
  "restores" identical bytes. No code relies on these files' mtimes (grep of `.modified()`).
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed it. Lowered to P3: the no-op triggers are user-initiated and infrequent; the main win is
    avoiding mtime/inode churn for the owning CLI. Corrected `write_via_temp_file` to `:604`. Gated the inode and
    chmod asserts with `cfg(unix)`.
  - This is the single byte-level skip. CONFIG-25 adds a separate parsed-value skip for OpenCode only; do not add a
    third mechanism.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-28"></a>

### CONFIG-28: Retire the test-only ConfigService and port its sync tests to ProviderService::sync_current_to_live
- **Origin**: new (deferred part of backlog CONFIG-18's review notes)
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/services/config.rs, src-tauri/src/services/mod.rs, src-tauri/src/lib.rs, src-tauri/tests/import_export_sync.rs
- **Problem**:
  - `ConfigService` (`services/config.rs`, 267 lines) is a second live writer working on the legacy `MultiAppConfig`
    (`sync_current_providers_to_live` `:87-93`; `sync_claude_live`/`sync_codex_live`/`sync_gemini_live` `:146-260`;
    `create_backup` and its cleanup `:17-85`).
  - No production code calls it. It is only re-exported (`services/mod.rs:34`, `lib.rs:65`) and used by
    `tests/import_export_sync.rs`: 7 sync tests (`:17, :73, :147, :214, :536, :1018, :1068`) and 3 backup tests
    (`:919, :934, :964`).
  - These tests exercise a path users never run. It bypasses the common config snippet, the takeover checks and
    `write_live_snapshot`'s sanitizers, and its Codex backfill into `MultiAppConfig` diverges from the real path. The
    real writer's behaviours are already covered in `tests/provider_service.rs` (`:250, :358, :1321, :1778, :1831, :2173-2305`),
    so this is dead-code removal plus a cheap port, not a coverage rescue.
- **Proposed solution**:
  1. Port the 7 sync tests. Build the same `MultiAppConfig`, create the state with
     `support::create_test_state_with_config(&config)` (`tests/support.rs:87-94`, which migrates it into a DB), call
     `ProviderService::sync_current_to_live(&state)`, and keep the live-file assertions.
     - Assertions about `MultiAppConfig` being mutated (for example `:147`'s auth backfill into the config) cannot
       hold on the real path, which never writes the stored provider. Delete them with a comment pointing at
       `tests/provider_service.rs:358`.
     - `sync_codex_provider_missing_auth_returns_error` (`:536-574`) asserts `AppError::Config`. The real path
       aggregates per-app failures into one `AppError::Message` after all apps run. Assert `Err`, that the message
       names the Codex failure, and that no Codex live file was written. If the real path deliberately accepts that
       provider, assert the real behaviour and add a comment.
  2. Delete the 3 `create_backup` tests, `services/config.rs`, `pub use config::ConfigService` (`services/mod.rs:34`)
     and `ConfigService` from the `lib.rs:65` re-export.
  3. Leave the other tests in that file (`write_codex_live_atomic_*`, MCP, SQL import/export) untouched.
- **Acceptance criteria**:
  - `grep -rn ConfigService src-tauri` returns nothing.
  - `tests/import_export_sync.rs` has 7 sync tests calling `ProviderService::sync_current_to_live`, with the same
    live-file assertions except the documented ones.
  - `cargo test --test import_export_sync` and `cargo clippy --all-targets -- -D warnings` pass.
- **Test plan**: Port the tests as above, then run `cargo test --test import_export_sync`, `cargo test --test provider_service`
  and `cargo clippy --all-targets -- -D warnings`.
- **Risks / compat**: Test-only change plus the removal of a public re-export that no binary uses.
  `sync_current_to_live` also projects MCP and skills into the test HOME; the `support` helpers isolate it.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the dead code. The risk framing was overstated, because the named behaviours are already
    covered on the real writer.
  - Skeptic 2's `create_test_state_with_config` makes the port mechanical, so all 7 tests are ported instead of a
    subset. Effort lowered to S.
  - Implementer: do not "fix" the real path to satisfy a ported assertion unless it is a genuine bug. If it is,
    record a follow-up and mark the test `#[ignore = "<reason>"]`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-29"></a>

### CONFIG-29: List and restore OpenClaw and Hermes live-config backups from the app
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/openclaw_config.rs, src-tauri/src/hermes_config.rs, src-tauri/src/services/provider/mod.rs, src-tauri/src/commands/config.rs, src-tauri/src/lib.rs, src/lib/api/config.ts, src/components/providers/LiveConfigBackupsDialog.tsx, src/App.tsx, src/i18n/locales/en.json, src/i18n/locales/zh.json, src/i18n/locales/zh-TW.json, src/i18n/locales/ja.json, tests/components/LiveConfigBackupsDialog.test.tsx
- **Problem**:
  - Every changing write to `openclaw.json` or Hermes `config.yaml` takes a timestamped, owner-only backup:
    `~/.cc-switch/backups/openclaw/openclaw_<ts>.json5` (`openclaw_config.rs:430-449`) and
    `~/.cc-switch/backups/hermes/hermes_<ts>.yaml` (`hermes_config.rs:366-385`). The write outcomes return
    `backup_path`, but no command lists or restores these backups, and no UI shows them.
  - DB backups (`database/backup.rs:749, 785`), skill backups (`services/skill.rs:1561, 1614`) and env backups
    (`services/env_manager.rs:398`) all have restore paths.
  - A user whose OpenClaw or Hermes file was damaged by a bad edit or a bulk restore has to find the hidden
    directory and copy files by hand.
- **Proposed solution**:
  1. Backend, in `openclaw_config.rs` and `hermes_config.rs` (their write locks are private):
     - `pub fn list_backups() -> Result<Vec<LiveBackupEntry>, AppError>` via CONFIG-18's `config::list_live_backups`.
     - `pub fn restore_backup(filename: &str) -> Result<Option<String> /*backup of the replaced file*/, AppError>`:
       - Validate the name with an app-scoped allowlist (`regex` is already a dependency):
         `^openclaw_\d{8}_\d{6}(_\d+)?\.json5?$` or `^hermes_\d{8}_\d{6}(_\d+)?\.ya?ml$`. The file must be a regular
         file in that backup directory (`symlink_metadata`; reject symlinks).
       - Read the bytes and require them to parse (JSON5 object for OpenClaw, YAML mapping for Hermes).
       - Under the module's write lock: if the current file exists and differs, back it up through the normal
         backup path, so a restore can be undone. Then write the bytes atomically with `PRIVATE_NEW_FILE`.
  2. Service: `ProviderService::restore_live_config_backup(state, app: AppType, filename) -> Result<LiveBackupRestoreOutcome { backup_path, reconciled }, AppError>`.
     It restores, then reconciles the DB with `import_openclaw_providers_from_live` / `import_hermes_providers_from_live`
     (as startup does, `lib.rs:710-723`). Other apps return a localized "unsupported" error.
  3. Commands (new names, nothing renamed): `list_live_config_backups(app: String)` and
     `restore_live_config_backup(app: String, filename: String)`, registered in `lib.rs`.
  4. Frontend:
     - Wrappers in `src/lib/api/config.ts`.
     - `LiveConfigBackupsDialog.tsx` lists entries (local time, size), newest first, with a Restore button behind a
       confirm. On success it shows a toast and invalidates `["providers", appId]` and `openclawKeys.liveProviderIds` /
       `hermesKeys.liveProviderIds`.
     - The confirm text says: the file is replaced (the current file is backed up first), and providers that
       cc-switch manages but that are missing from the backup stay in cc-switch and are written back by the next full
       sync or switch.
     - Entry point: one icon button in the OpenClaw and in the Hermes header button groups in `App.tsx` (`:1457-1540`)
       that opens the dialog (dialog state only, no new view).
     - Add every string to en, zh, zh-TW and ja.
- **Acceptance criteria**:
  - With 3 backups present, `list_backups()` returns 3 entries, newest first.
  - Restoring one writes its exact bytes to `openclaw.json` and creates one new backup holding the previous content.
    A provider present only in the restored file appears in the DB afterwards.
  - Restoring `"../x"`, `"hermes_20260101_000000.yaml"` for OpenClaw, an absolute path, a symlink or an unparseable
    backup returns `Err` and leaves the live file byte-identical.
  - Other apps return `Err` (unsupported).
  - The dialog renders entries, asks for confirmation, calls the API and shows the success toast.
- **Test plan**:
  - In `openclaw_config.rs` and `hermes_config.rs` tests, add `list_backups_sorted_newest_first`,
    `restore_backup_roundtrip_and_backs_up_current`, `restore_rejects_traversal_foreign_and_symlink_names` and
    `restore_rejects_unparseable_backup`.
  - In `services/provider/mod.rs` tests (`with_test_home`), add `restore_openclaw_backup_reconciles_db`.
  - In `tests/components/LiveConfigBackupsDialog.test.tsx` (vitest + RTL, `invoke` mocked as in the existing
    component tests), add `lists backups` and `restores after confirm`.
  - Run `cargo test --lib backup`, `pnpm test:unit`, `pnpm typecheck` and `pnpm format:check`.
- **Risks / compat**: Restore replaces a user-owned file, so the pre-restore backup and the confirm are mandatory.
  OpenCode can join later by passing `"opencode"` once CONFIG-25 creates backups (not in scope).
- **Depends on**: CONFIG-18
- **Review notes**:
  - Both skeptics confirmed the gap. It is niche (OpenClaw/Hermes only), hence P3 and value 2.
  - Applied: allowlist instead of blacklist validation (this also covers DATA-23's Windows drive-prefix concern;
    do not depend on DATA-23); restore lives in the owning modules because the locks are private; DB reconcile after
    restore instead of the inverted "not in config until imported" text; concrete entry point instead of
    `App.tsx:1617`, which is the content area.
  - Skeptic 1's "list + open folder" alternative is cheaper but leaves the manual copy. Restore was kept because the
    backend work is small once CONFIG-18 exists. If CONFIG-18 is not in the plan, do not implement this ticket.
  - Keep the `App.tsx` diff to the two buttons and the dialog state (it is a 1700-line conflict hotspot).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="config-32"></a>

### CONFIG-32: Preserve the user's key order in Gemini settings.json by writing it through one order-preserving helper
- **Origin**: new (from backlog.md "Out-of-lane notes": `write_json_file` re-sorts whole user files; the OpenCode half is in CONFIG-25)
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/gemini_config.rs, src-tauri/src/services/provider/live.rs, src-tauri/src/gemini_mcp.rs
- **Problem**:
  - `~/.gemini/settings.json` belongs to Gemini CLI. cc-switch owns only `security.auth.selectedType`, the provider
    `config` keys it merges, and `mcpServers`.
  - `write_gemini_live` writes it with `write_json_file(&settings_path, &settings_value)` (`live.rs:1839`), which
    re-sorts every key alphabetically (`config.rs:256-292`). `gemini_mcp::write_json_value` (`gemini_mcp.rs:23-30`)
    keeps insertion order (`serde_json` `preserve_order`, `Cargo.toml:27`).
  - So every Gemini switch re-sorts the user's whole file. This produces noisy diffs for users who keep dotfiles in
    git, and the JSON5 backup (`gemini_config.rs:300-313`) is the only way to get the original layout back.
- **Proposed solution**:
  1. Add `pub(crate) fn write_gemini_settings(path: &Path, value: &Value) -> Result<(), AppError>` in `gemini_config.rs`:
     create the parent directory, `serde_json::to_string_pretty` (no sorting), `atomic_write` with the default options
     as today.
  2. Use it in `write_gemini_live` and in `gemini_mcp` (replace `write_json_value`).
  3. Do not touch `update_selected_type` and its dead callers; CONFIG-18 deletes them. Leave `write_json_file`'s
     sorting for files cc-switch owns entirely.
- **Acceptance criteria**:
  - With `settings.json` = `{"theme":"x","mcpServers":{},"general":{}}`, a Gemini switch keeps the order
    `theme, mcpServers, general` and appends `security` at the end.
  - An MCP sync followed by a switch leaves the existing keys in the same order.
  - `write_gemini_live` no longer calls `write_json_file`.
- **Test plan**:
  - In `gemini_config.rs` tests, add `write_gemini_settings_preserves_order`.
  - In `services/provider/mod.rs` tests (`with_test_home`), add `gemini_switch_preserves_settings_key_order`.
  - Run `cargo test --lib gemini`.
- **Risks / compat**: The first write after the upgrade keeps whatever order the file has, which may already be
  alphabetical from earlier versions. There is no data change.
- **Depends on**: FU-12 (both edit the Gemini read/write functions; land FU-12 first)
- **Review notes**:
  - Both skeptics confirmed it. Correction: there are two live writers, not three. `update_selected_type` is reachable
    only from two `#[allow(dead_code)]` functions with no callers (`gemini_config.rs:419-469`); CONFIG-18 now deletes
    them, and the dead `LiveSnapshot::Gemini` writer too. "Flips order between MCP syncs and switches" was overstated:
    the real effect is that every switch re-sorts the user's file.
  - Narrowed the acceptance grep to `write_gemini_live`, so this ticket does not depend on CONFIG-18.
  - If SYNC-13 lands first and replaces `gemini_mcp`'s writer, route its writer through `write_gemini_settings`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-14"></a>

### FU-14: Run the Codex bundled-template probe without a console window on Windows and kill its process group on timeout
- **Origin**: follow-up FU-14
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/codex_config.rs, src-tauri/src/process_util.rs, src-tauri/src/lib.rs, src-tauri/src/commands/misc.rs, src-tauri/src/commands/misc/terminal.rs, src-tauri/Cargo.toml
- **Problem**:
  - `run_with_timeout` (`codex_config.rs:718-779`) sets no `creation_flags(CREATE_NO_WINDOW)`. The constant is private
    in `commands/misc.rs:20` (used at `:248`, `:1204`, `:1628`, `:1635`, `:1804` and `misc/terminal.rs:875`).
  - On Windows the probe tries `%APPDATA%\npm\codex.cmd` and siblings (`:916-922`, loop `:944-975`), so the first
    catalog-template load per run can flash one or more console windows from the GUI build.
  - On timeout or a wait error it kills only the direct child (`:742-744`, `:750-751`). On unix the npm wrapper's
    native grandchild survives. When the child exits but a grandchild keeps the pipes open, the drain timeout returns
    `None` (`:760-775`) and the grandchild also survives, which is the case the doc comment (`:712-717`) describes.
  - Impact is small: the probe is memoized (`:980-983`) and bounded by 5 s (`:674`).
- **Proposed solution**:
  1. Move `CREATE_NO_WINDOW` to a new `pub(crate) mod process_util` (`#[cfg(windows)] pub(crate) const CREATE_NO_WINDOW: u32`)
     and use it from `misc.rs`, `terminal.rs` and `run_with_timeout` (`#[cfg(windows)] cmd.creation_flags(...)`).
  2. On unix, call `std::os::unix::process::CommandExt::process_group(0)` before spawning. Add
     `fn kill_process_group(pid: u32)` (`libc::kill(-(pid as i32), libc::SIGKILL)`, errors ignored). Call it before
     `child.wait()` on the timeout and wait-error paths, and before returning `None` on the drain-timeout path.
  3. Add `libc = "0.2"` under a new `[target.'cfg(unix)'.dependencies]` section. It is already in `Cargo.lock`
     (0.2.183) as a transitive dependency, so nothing new is downloaded.
  4. Windows process-tree kill (Job object) stays out of scope.
- **Acceptance criteria**:
  - A unix test runs `sh -c 'while :; do echo x >> "$OUT"; sleep 0.05; done & wait'` with a 500 ms timeout. It returns
    `None` in under 5 s, and `$OUT` stops growing afterwards: its size is unchanged between two reads 300 ms apart,
    taken after a 300 ms settle.
  - A unix test where the child exits at once but a background grandchild holds stdout (drain-timeout path) also
    returns `None`, and the grandchild's output file stops growing.
  - `run_with_timeout_kills_hung_child` and `run_with_timeout_drains_large_output` pass.
  - The `cfg(windows)` branch compiles in the Windows CI job (`ci.yml` matrix includes `windows-latest`).
- **Test plan**:
  - In `codex_config.rs` tests, add `#[cfg(unix)] run_with_timeout_kills_process_group` and
    `#[cfg(unix)] run_with_timeout_kills_group_on_drain_timeout`.
  - Run `cargo test --lib run_with_timeout` and `cargo clippy --all-targets -- -D warnings`.
- **Risks / compat**: `process_group(0)` detaches the probe from the terminal's process group, which is harmless
  for a background probe. A PID cannot be reused while it is still in use as a process group id, so the group kill
  cannot hit an unrelated process.
- **Depends on**: none
- **Prior review notes**: Low impact (once per process, only on a hang) but cheap. Do not duplicate the constant.
- **Review notes**:
  - Skeptic 2 reproduced a blocking flaw in the old acceptance test: after a group SIGKILL the grandchild is
    reparented to PID 1 and stays a zombie when PID 1 does not reap (true in this container and in Docker CI without
    `--init`), and `kill(pid, 0)` succeeds on zombies. Replaced the pid check with a side-effect check that works on
    Linux and macOS.
  - Added the drain-timeout path (skeptic 2).
  - Pitfall: do not use `kill(pid, 0)` or `/proc` existence checks in the tests.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-15"></a>

### DATA-15: Open external OpenCode/Hermes SQLite DBs through one helper with busy_timeout and no CREATE, and stop ignoring Hermes child-delete errors
- **Origin**: backlog DATA-15
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/session_manager/providers/utils.rs, src-tauri/src/session_manager/providers/opencode.rs, src-tauri/src/session_manager/providers/hermes.rs, src-tauri/src/services/session_usage_opencode.rs
- **Problem**:
  - The Codex state-DB reader sets `busy_timeout(Duration::from_secs(2))` (session_manager/providers/codex.rs:134-155)
    because "Codex keeps this DB open and write-locked while running".
  - The OpenCode and Hermes connections have no busy timeout:
    - opencode.rs:102 (scan), :234 (load), :403 (delete, read-write);
    - hermes.rs:60 (scan), :192 (load), :253 (delete, read-write);
    - services/session_usage_opencode.rs:96-98 (usage sync,
      `open_with_flags(db_path, SQLITE_OPEN_READ_ONLY)`).
  - Writers: in WAL mode (OpenCode), a second writer gets `SQLITE_BUSY` immediately when there is no busy handler. A
    delete issued while the CLI holds the write lock therefore fails at once with "database is locked".
  - Readers: mostly fine for OpenCode in WAL mode. Busy reads still happen during recovery or checkpoints, or when
    Hermes runs in rollback mode, and scan swallows such errors into an empty list.
  - The delete paths canonicalize and compare against the expected DB path first (opencode.rs:384-400,
    hermes.rs:235-250), then call `Connection::open`. That would **create** a file if the DB disappeared between the
    check and the open (a check-then-open race; still the wrong flags for an external DB).
  - Hermes ignores a failed child delete: `let _ = tx.execute("DELETE FROM messages WHERE session_id = ?1", [session_id]);`
    (hermes.rs:260). It then deletes the session row and commits, leaving orphan messages.
- **Proposed solution**:
  - Add `pub fn open_external_sqlite(path: &Path, writable: bool) -> rusqlite::Result<Connection>` in
    providers/utils.rs:
    - flags: `SQLITE_OPEN_READ_ONLY` or `SQLITE_OPEN_READ_WRITE` (never `CREATE`), plus `SQLITE_OPEN_NO_MUTEX`;
    - then `busy_timeout(Duration::from_secs(2))`;
    - use it at all seven sites (session_usage_opencode.rs reuses it).
  - Hermes: factor out `fn delete_hermes_session_rows(conn: &Connection, session_id: &str) -> rusqlite::Result<usize>`:
    - if the `messages` table exists (same `sqlite_master` check style as hermes.rs:69-79), delete from it with `?`;
    - then delete from `sessions`.

    `delete_session_sqlite` calls it inside its transaction.
- **Acceptance criteria**:
  - A write through `open_external_sqlite(.., true)` succeeds while another connection holds a write lock that is
    released after 300 ms.
  - Opening a missing path does not create a file.
  - A Hermes DB without a `messages` table can still delete sessions.
  - A failing `messages` delete aborts the transaction and leaves the session row in place.
  - Existing OpenCode, Hermes and session_usage_opencode tests pass.
- **Test plan**:
  - utils.rs (tempfile DB):
    - `open_external_sqlite_waits_for_writer_lock`: a writer runs `BEGIN IMMEDIATE` + insert, and a thread commits
      after 300 ms; a `DELETE` on the helper's RW connection returns `Ok`;
    - `open_external_sqlite_does_not_create_missing_db`.
  - hermes.rs:
    - `delete_rows_tolerates_missing_messages_table`;
    - `delete_rows_propagates_messages_error`: a `BEFORE DELETE` trigger with `RAISE(ABORT)`; assert `Err`, and that
      the session row still exists after rollback.
  - Run `cargo test --lib session_manager services::session_usage_opencode`.
- **Risks / compat**: in the worst case, 2 s of extra latency when the DB is genuinely stuck. Read-only flags are
  unchanged for scan and load.
- **Depends on**: none. DATA-22 builds on the same open sites and lands after it.
- **Prior review notes**:
  - Writer contention is the real value. The "sessions silently disappear" read-side claim was overstated for
    OpenCode (WAL).
  - Guard the propagated Hermes child delete with a table-existence check so schemas without `messages` do not
    regress.
  - Test the pure helper and a factored Hermes function, so no `HERMES_HOME`/settings override is needed.
  - The delete paths already canonicalize before opening, so "creates an empty DB" is only a check-then-open race.
    The helper still must not use CREATE.
- **Review notes**:
  - Skeptic 1 confirmed every claim and the test design: a `BEGIN IMMEDIATE` writer committed from another thread
    works in both journal modes.
  - No changes.
  - Keep `SQLITE_OPEN_URI` off: these paths are plain file paths.
- **Verdict**: ACCEPT

---

<a id="data-28"></a>

### DATA-28: Extract one HTTP helper for balance and coding-plan queries with bounded bodies and truncated error text
- **Origin**: new
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/services/quota_http.rs (new), src-tauri/src/services/mod.rs, src-tauri/src/services/balance.rs, src-tauri/src/services/coding_plan.rs
- **Problem**:
  - balance.rs repeats the same ~35-line block five times: `query_deepseek` :74-110, `query_stepfun` :152-185,
    `query_siliconflow` :210-250, `query_openrouter` :287-320 and `query_novita` :353-386. The block:
    - sends the request and maps a transport error to `Err`;
    - maps 401/403 to `make_auth_error`;
    - for other non-2xx statuses, runs `let body = resp.text().await.unwrap_or_default();
      make_error(format!("API error (HTTP {status}): {body}"))`;
    - reads `resp.bytes()`, where a read error is a transient `Err`;
    - parses with `serde_json::from_slice`, where a parse error is a deterministic `Ok(make_error)`.
  - coding_plan.rs repeats it for Kimi (:133), Zhipu (:352), MiniMax (:448), ZenMux (:526) and Zhipu team (:1247).
    Volcengine (:920-975) has its own variant that **parses the non-2xx body** for the `ResponseMetadata.Error`
    envelope to tell auth errors from soft errors.
  - The transient-vs-deterministic split (comment at balance.rs:99-100) must stay identical in all copies. Drift
    changes retry behaviour in the frontend (`retry: 1`, src/lib/query/queries.ts:271-276).
  - Error bodies are interpolated unbounded into user-visible messages, and `UsageFooter.tsx:121` renders
    `usage.error` with no truncation. An HTML 502 page therefore fills the provider card, which is a real UX bug.
  - Success bodies are read with unbounded `bytes()`. Usage scripts have capped responses at 4 MiB since DATA-09.
  - balance.rs has no tests.
- **Proposed solution**:
  - Add `quota_http::fetch_json(req: reqwest::RequestBuilder) -> Result<FetchOutcome, String>`. `Err` means
    transport or read failure, and is transient.
    ```rust
    enum FetchOutcome {
        Json(Value),
        Auth(StatusCode),
        HttpError { status: StatusCode, body: String },  // body capped at 64 KiB (lossy UTF-8)
        TooLarge,                                        // success body > 1 MiB
        Parse(String),
    }
    impl FetchOutcome { fn error_snippet(body: &str) -> String /* ≤ 500 chars, char-boundary safe, + "…" */ }
    ```
    Read bodies with `resp.chunk()` until the cap. Keep each caller's per-request `.timeout(15s)`, which also covers
    the body read.
  - Migrate the five balance queries and the five Bearer-style coding-plan queries. Each caller maps `FetchOutcome`
    to its own result type, so the messages stay the same apart from truncation:
    `API error (HTTP {status}): {snippet}`.
  - Volcengine keeps its signer and `VolcCall` enum but uses `fetch_json`. On `HttpError` it parses the **capped raw
    `body`** for the envelope exactly as today (:935-950), and truncates only in the final message.
- **Acceptance criteria**:
  - No `resp.text().await.unwrap_or_default()` and no unbounded `resp.bytes()` remain in balance.rs or
    coding_plan.rs.
  - Transport and read failures still return `Err`. 401/403, non-2xx, too-large and parse errors still return
    `Ok(failure)`.
  - Error text is ≤ 500 chars plus an ellipsis. A success body > 1 MiB produces a deterministic "Response too large"
    failure.
  - Volcengine still maps a 400 response carrying an auth-error envelope to the auth result, including when the body
    is longer than 500 chars.
- **Test plan**:
  - Move the loopback helpers (`ensure_no_proxy_for_loopback` coding_plan.rs:1966, `spawn_once_server` :1976,
    `http_response` :1992) to a shared `#[cfg(test)] pub(crate) mod test_http` in `services/`.
  - quota_http.rs tests: `fetch_json_ok`, `fetch_json_auth_error`, `fetch_json_truncates_error_body`,
    `fetch_json_rejects_oversized_body`, `fetch_json_bad_json_is_deterministic`,
    `fetch_json_connection_reset_is_transient`.
  - balance.rs: add `query_deepseek_at(base)` and `query_openrouter_at(base)` variants (precedent:
    `query_zhipu_team_at`, coding_plan.rs:1207), with one loopback test each for a success parse and a long HTML
    error.
  - coding_plan.rs: `volcengine_auth_envelope_in_long_400_body_is_auth`.
  - Run `cargo test --lib services::quota_http services::balance services::coding_plan`.
- **Risks / compat**: message wording changes only by truncation. Keep each provider's parse logic untouched.
- **Depends on**: DATA-14 (same files; ordering only).
- **Review notes**:
  - Both skeptics confirmed the duplication and found a design flaw: a 500-char `snippet` would break Volcengine's
    envelope parsing.
  - Changes:
    - `HttpError` now carries the capped raw body (64 KiB) and truncates only when formatting;
    - added `TooLarge`;
    - corrected the helper line numbers;
    - the balance URL injection is limited to two providers to stay within M.
  - Out of scope: truncating `usage.error` in UsageFooter.tsx (FEUX could add CSS line-clamp later).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-32"></a>

### DATA-32: Run all session-usage syncs through one serialized helper and report partial sync errors in the UI
- **Origin**: new
- **Type**: fix
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/services/session_usage.rs (or new src-tauri/src/services/session_sync.rs), src-tauri/src/commands/usage.rs, src-tauri/src/lib.rs, src/components/usage/DataSourceBar.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/DataSourceBar.test.tsx (new)
- **Problem**:
  - The four-step sync sequence (Claude → Codex → Gemini → OpenCode) is written three times:
    - the lib.rs startup batch (:1112-1137, which also runs the cost backfill first);
    - the lib.rs 60 s loop (:1145-1170);
    - `sync_all_session_usage` (commands/usage.rs:326-374).

    A fifth source would have to be added in three places. The manual path uses `?` on the Claude step, which is dead
    code today: `sync_claude_session_logs` (session_usage.rs:59-105) always returns `Ok`, with per-file errors in
    `result.errors`.
  - Background results are invisible: `run_step` (lib.rs:1883-1887) only logs `Err`, and the per-file problems in
    `result.errors` are dropped entirely.
  - The manual "Sync" button ignores `result.errors`. DataSourceBar.tsx:35-63 reports "Session logs are up to date"
    whenever `imported == 0`, even if every file failed.
  - A manual sync can run at the same time as the background loop on another blocking thread. Both parse the same
    files from the same stored offsets. Imported counts are not inflated, because each write is decided under the DB
    mutex and duplicates are skipped. The cost is duplicated parse work and a stored offset that can briefly
    regress.
- **Proposed solution**:
  - Backend:
    - Add `pub(crate) fn run_all_session_syncs(db: &Database, mode: SyncMode) -> Option<SessionSyncResult>`, where
      `SyncMode::{Wait, SkipIfBusy}`.
      - It takes a process-wide `static SESSION_SYNC_LOCK: Mutex<()>`: `lock()` for `Wait`, `try_lock()` for
        `SkipIfBusy`, which returns `None` and logs at debug when the lock is busy.
      - Recover from poisoning with `PoisonError::into_inner`.
      - It then runs `run_sync_steps(db, &DEFAULT_SESSION_SYNC_STEPS)`.
    - Add `fn run_sync_steps(db, steps: &[(&'static str, fn(&Database) -> Result<SessionSyncResult, AppError>)]) -> SessionSyncResult`.
      It merges the counts. An `Err` from any step becomes `errors.push(format!("{label}: {e}"))` and the remaining
      steps still run. The steps are a parameter so tests can use stubs.
    - Call sites:
      - lib.rs startup: `backfill_missing_usage_costs` stays as its own `run_step`, followed by
        `run_all_session_syncs(db, Wait)`;
      - lib.rs 60 s loop: `run_all_session_syncs(db, SkipIfBusy)`;
      - `sync_all_session_usage`: `Wait`. Its return type is unchanged, so `None` cannot happen there.
      - When the background result has errors, log one warn line with the error count and the first error.
  - Frontend (DataSourceBar `handleSync`):
    - when `result.errors.length > 0`, show `toast.warning(t("usage.sessionSync.partial", { count: result.errors.length, imported: result.imported }))`
      with the first error (≤ 200 chars) as the description, instead of "up to date";
    - keep the imported/up-to-date toasts for error-free results;
    - add the new key in all four locales.
- **Acceptance criteria**:
  - There is exactly one implementation of the sequence: grep finds no `sync_claude_session_logs(`,
    `sync_codex_usage(`, `sync_gemini_usage(` or `sync_opencode_usage(` call in lib.rs or commands/usage.rs.
  - A failing step is reported in `errors` and the later steps still run.
  - While the lock is held, `run_all_session_syncs(db, SkipIfBusy)` returns `None`, and `Wait` blocks until release.
  - A manual sync whose result has errors shows the partial toast, not "up to date".
  - The log names of the startup backfill are unchanged.
- **Test plan**:
  - Rust:
    - `run_sync_steps_collects_errors_and_continues` (stub steps: Ok, Err, Ok);
    - `run_sync_steps_sums_counts`;
    - `run_all_session_syncs_skips_when_busy` (`#[serial]`; hold the static lock in the test).
  - Vitest `tests/components/DataSourceBar.test.tsx` (mock `usageApi`, `sonner`):
    - up-to-date;
    - imported;
    - errors → partial warning toast.
  - Run `cargo test --lib services::session_usage commands::usage`, then
    `pnpm vitest run tests/components/DataSourceBar.test.tsx && pnpm typecheck`.
- **Risks / compat**:
  - The `sync_session_usage` command keeps its name and return shape (`errors` already exists).
  - lib.rs is SHELL-owned; the change there is limited to calling the helper.
  - A manual sync during a long background run now waits instead of duplicating the work.
- **Depends on**: SHELL-28 (ordering only: same lib.rs loops; skip this dependency if SHELL-28 is not scheduled).
- **Review notes**:
  - Both skeptics confirmed the triplication and the misleading toast, and refuted two claims: there is no
    inflated imported count, and the Claude `?` abort is dead code.
  - Changes:
    - The ticket is narrowed. Dropped: the `LAST_SESSION_SYNC` status store, the `get_session_sync_status` command,
      the "last synced" UI and the barrier test.
    - Serialization is kept as a cheap `try_lock` skip for the background tick, because it avoids duplicate parsing
      and offset regression.
    - Type feature → fix, P2 → P3.
  - Note: DataSourceBar returns `null` when there are no sources (:65-67), so the Sync button is hidden on a blank
    install. That is acceptable for this ticket: the startup sync runs regardless.
  - FEUX-21 also edits DataSourceBar (the `usageKeys.dataSources()` key and `invalidateUsageStats`); rebase on it if
    it lands first.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-34"></a>

### DATA-34: Seed model pricing after SQL and cloud imports instead of on every pricing-list fetch
- **Origin**: new
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/commands/usage.rs, src-tauri/src/database/backup.rs, src-tauri/src/database/schema.rs, src-tauri/src/database/dao/model_pricing.rs (test)
- **Problem**:
  - `list_model_pricing` (commands/usage.rs:170-174) calls `db.ensure_model_pricing_seeded()?` on **every**
    `get_model_pricing` call. That runs, under the DB mutex:
    - `seed_model_pricing` (schema.rs:1521-2410): the tombstone load plus 174 `INSERT OR IGNORE`;
    - `repair_current_model_pricing` (:2442-).

    It also logs `已插入 {} 条默认模型定价数据` with `pricing_data.len()` (:2405) at info level on every fetch,
    whether or not anything was inserted.
  - The per-fetch seed exists only to fill in new built-ins after an import ("e.g. after importing an old export",
    comment at :171-173):
    - backup restore already seeds its staged copy (`stage_backup_for_restore`, backup.rs:909);
    - `import_sql_string_inner` (backup.rs:176-241), which file import and WebDAV/S3 download both use, does not.

    Between such an import and the next restart, cost lookups for new built-in models miss unless the user happens
    to open the Pricing panel.
- **Proposed solution**:
  - In `import_sql_string_inner`, call `Self::ensure_model_pricing_seeded_on_conn(&temp_conn)?` right after
    `apply_schema_migrations_on_conn` (same position as in `stage_backup_for_restore`). This is after the authorizer
    has been removed, so tombstones in the imported `settings` table are honoured.
    - `model_pricing` and `settings` are synced tables, not preserved ones, so the order relative to
      `restore_tables` does not matter.
  - Remove the seed call (and its comment) from `list_model_pricing`. Startup seeding remains (database/mod.rs:164).
  - Make `seed_model_pricing` sum the `execute` results and log the number actually inserted: info when > 0, debug
    when 0.
- **Acceptance criteria**:
  - `list_model_pricing` does not re-insert a built-in that was deleted **without** a tombstone (a raw
    `DELETE FROM model_pricing WHERE model_id = …`). This proves no seeding happens on fetch; `total_changes()` would
    not, because ignored inserts do not count as changes.
  - After `import_sql_string` **and** `import_sql_string_for_sync` of an export lacking a built-in model, that model
    is present without calling `get_model_pricing`.
  - A tombstoned built-in stays deleted after import. The existing test (dao/model_pricing.rs:~280-298) drops its
    explicit `ensure_model_pricing_seeded()` call and still passes.
  - The seed log reports the real inserted count.
- **Test plan**:
  - `list_model_pricing_does_not_reseed` (commands/usage.rs tests);
  - `sql_import_seeds_new_builtin_pricing` and `sync_import_seeds_new_builtin_pricing` (backup.rs tests,
    `BackupTestHome`);
  - the adjusted tombstone test in dao/model_pricing.rs.
  - Run `cargo test --lib commands::usage database::backup database::dao::model_pricing -- --test-threads=1`.
- **Risks / compat**: none for persisted data. Any future path that replaces `model_pricing` without seeding would
  get new built-ins only at the next start.
- **Depends on**: none. DATA-08 edits the same function (independent hunks; same batch).
- **Review notes**:
  - Both skeptics confirmed the mechanics and corrected the framing: the per-fetch cost is about 1-3 ms, because
    conflict-ignored inserts dirty no pages, and the pricing query only refetches while its accordion is open. The
    real value is (a) new built-ins missing after SQL or cloud import, and (b) a misleading info log on every fetch.
  - Changes:
    - type perf → fix;
    - the read-only test now deletes a built-in without a tombstone, because the `total_changes()` assertion passes
      today too;
    - the sync import path (`import_sql_string_for_sync`) is covered explicitly.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-15"></a>

### FU-15: Do not re-import pruned history copied into branched or forked Claude sessions (forkedFrom entries)
- **Origin**: follow-up FU-15
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/services/session_usage.rs, src-tauri/src/database/dao/usage_rollup.rs (doc comment only)
- **Problem**:
  - `sync_single_file` (session_usage.rs:261-430) imports every assistant line of a file that has no sync state, and
    it never calls `is_pruned_reimport` (:443). Only Gemini (session_usage_gemini.rs:194) and OpenCode
    (session_usage_opencode.rs:226, `filter_pruned_reimports`) use the DATA-04 guard.
  - Claude CLI `/branch` and `--fork-session` copy the history into a new JSONL. The installed CLI 2.1.337 builds each
    copied line as `{...j, sessionId:q, parentUuid, isSidechain:false, forkedFrom:{sessionId, messageUuid}}`, which
    keeps the original `message.id`, usage and timestamp.
  - `request_id` is `session:` + the message id, so copies within retention dedupe. Once `rollup_and_prune` has
    deleted the original detail row (`USAGE_DETAIL_RETAIN_DAYS = 30`, dao/usage_rollup.rs:13), the copy is inserted
    again and later added to `usage_daily_rollups` a second time. The inflation is permanent.
- **Proposed solution**:
  1. Use the per-pass `cutoff` that DATA-12 introduces and passes into `sync_single_file`. If DATA-12 has not landed,
     add exactly that plumbing: computed once per `sync_claude_session_logs` pass, not per line.
  2. Skip an assistant line (count it as skipped) when its top-level JSON has an object `forkedFrom` and
     `is_pruned_reimport(parse_session_timestamp(ts), true, cutoff)` is true.
  3. Lines without `forkedFrom`, and first imports of ordinary files, keep their behaviour.
  4. Document the trade-off next to `is_pruned_reimport`:
     - if the fork's original file was never synced, copied messages older than the cutoff are under-counted;
     - old CLI versions that copied history without `forkedFrom` are not covered.
- **Acceptance criteria** (new tests in session_usage.rs):
  - A new file with a `forkedFrom` assistant line dated before the cutoff, and no existing row, imports 0 rows.
  - A `forkedFrom` line inside the window whose original row exists adds no row and leaves totals unchanged.
  - Lines without `forkedFrom` in the same file are imported.
  - An ordinary new file with lines older than the cutoff is still fully imported.
  - After `rollup_and_prune`, `usage_daily_rollups` for the copied day is unchanged by the fork file.
- **Test plan**: add `test_forked_pruned_history_not_reimported`, `test_forked_recent_copy_dedupes`,
  `test_fork_file_new_lines_imported`, `test_plain_old_file_still_imported` and `test_fork_does_not_inflate_rollups`.
  Run `cargo test --lib services::session_usage`.
- **Risks / compat**: forks of never-synced originals may be under-counted (documented). No schema change.
- **Depends on**: DATA-12 (cutoff plumbing; same function).
- **Prior review notes**: P3, because the trigger is narrow (it needs a conversation spanning the 30-day cutoff or a
  raised `cleanupPeriodDays`), but the damage is permanent. Not a duplicate of DATA-12, which only covers rescans of
  truncated files.
- **Review notes**:
  - Skeptic 2 verified the `forkedFrom` copy in the installed CLI source.
  - Only change: the cutoff is shared with DATA-12, not computed twice.
  - Side effect worth knowing for DATA-29: forked copies inside the window dedupe to the original session's rows.
- **Verdict**: ACCEPT

---

<a id="fu-17"></a>

### FU-17: Show the real JS exception text for usage-script errors instead of 'Exception generated by QuickJS'
- **Origin**: follow-up FU-17
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/usage_script.rs
- **Problem**:
  - usage_script.rs formats the `rquickjs::Error` with `{e}` at :139-145 (`config_parse_failed`), :204-210
    (`config_reparse_failed`), :222-228 (`response_parse_failed`) and :231-237 (`extractor_exec_failed`).
  - For thrown JS exceptions (syntax errors, TypeErrors, the 64 MiB OOM InternalError) this is `Error::Exception`.
    Its Display is the fixed text "Exception generated by QuickJS" (rquickjs-core 0.8.1 result.rs:378; 0.11 result.rs:381).
  - Script authors therefore only see "Failed to execute extractor: Exception generated by QuickJS".
  - The test `js_error_before_deadline_keeps_its_own_key` (:879) throws `new Error("boom")` but checks only the key.
- **Proposed solution**:
  1. In `eval_request_config` and `run_extractor`, convert JS errors with `CatchResultExt::catch(&ctx)` /
     `CaughtError::from_error(&ctx, e)`, which exist in both 0.8.1 and 0.11. Do this **inside the same `ctx.with`
     closure, immediately**, before any other JS call; otherwise the pending exception is lost.
  2. Put the exception text (name + message, capped at 300 chars on a char boundary using `char_indices`, plus `…`)
     into both the zh and en texts.
  3. Keep the keys. Apply `map_js_error` **after** the conversion, so that interrupts still report
     `usage_script.js_timeout`.
- **Acceptance criteria**:
  - `throw new Error("boom")` → `usage_script.extractor_exec_failed` with en text containing "boom".
  - Extractor `function(r){ return r.a.b; }` → text containing "TypeError".
  - `eval_request_config("this is not javascript (")` → text containing "SyntaxError".
  - The infinite-loop and memory-bomb tests keep their keys.
  - A 10 KB exception message is truncated to ≤ 300 chars plus an ellipsis.
  - A 1,000-character CJK message is truncated without panicking (char boundary).
- **Test plan**: extend the usage_script.rs tests with `extractor_error_includes_js_message`,
  `extractor_type_error_is_reported`, `config_syntax_error_is_reported`, `long_js_message_is_truncated` and
  `long_cjk_js_message_is_truncated_on_char_boundary`. Run `cargo test --lib usage_script`.
- **Risks / compat**: messages may contain script-provided text. It is the user's own script and is only shown
  locally.
- **Depends on**: FU-02 (same code).
- **Prior review notes**: none beyond sequencing with the rquickjs upgrade.
- **Review notes**:
  - Skeptic 2 verified the behaviour in both crate versions.
  - Changes:
    - convert inside the closure, before any other JS call;
    - apply `map_js_error` after the conversion;
    - add a CJK truncation case.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-12"></a>

### DATA-12: Skip already-synced Claude JSONL lines without decoding them, and rescan truncated files safely
- **Origin**: backlog DATA-12
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/services/session_usage.rs
- **Problem**:
  - `sync_single_file` (session_usage.rs:261-430) reopens each changed JSONL from byte 0 and iterates
    `CompleteJsonlLines` (DATA-05). The iterator allocates and UTF-8-decodes every line, including already-synced
    ones: `Some((self.consumed, String::from_utf8_lossy(&self.buf).into_owned()))` (:252-256). The loop then discards
    the line: `if line_offset <= last_offset { continue; }` (:287-290).
  - Active transcripts change every minute and long sessions reach tens of MB, so each 60 s tick re-decodes them in
    full.
  - A file rewritten shorter, or replaced at the same path, is mishandled. The first `min(old_n, new_n)` lines of the
    new content are skipped once, then the offset resets to the new count. This is rare, because Claude transcripts
    are append-only with UUID names.
- **Proposed solution** (no schema change):
  - Add `CompleteJsonlLines::skip_lines(&mut self, n: i64) -> i64`:
    - it uses `read_until(b'\n', &mut self.buf)` with the reused buffer and **no** decoding;
    - it applies exactly the same counting rules as `next()`: a trailing unterminated chunk counts only if it is a
      complete JSON value;
    - a 0-byte read is EOF.

    Call it with `last_offset` before the parse loop and drop the `line_offset <= last_offset` skip.
  - **Reimport cutoff plumbing (owned by this ticket):**
    - compute `let cutoff = session_reimport_cutoff(Local::now())?` (dao/usage_rollup.rs:24) once per
      `sync_claude_session_logs` pass;
    - pass it into `sync_single_file`. FU-15 reuses this value.
  - **Truncation:** if fewer than `last_offset` lines could be skipped, log at info, reopen the file from 0 and rescan
    it. During that rescan, skip every message for which `is_pruned_reimport(created_at, /*has_prior*/ true, cutoff)`
    (session_usage.rs:443) is true, so history older than the rollup cutoff is not re-inserted. `request_id` dedup
    handles rows inside retention.
  - Deferred: a persisted byte offset (v16 migration and seeking).
- **Acceptance criteria**:
  - Import results for all existing fixtures are identical.
  - After syncing N lines and appending 1, only the new line is decoded/parsed and the stored offset is N+1.
  - A file that became shorter than its stored offset is rescanned in the same pass: recent messages are imported,
    messages older than the cutoff are not.
  - `skip_lines` and `next()` agree on line counts for: CRLF lines, an unterminated trailing complete JSON value, and
    an unterminated partial trailing line.
  - No `SCHEMA_VERSION` change.
- **Test plan**: in `services/session_usage.rs`:
  - `test_resume_skips_synced_lines`: 3 lines synced, 1 appended → 1 new row, offset 4.
  - `test_truncated_file_is_rescanned`: sync 5 lines; rewrite the file with 2 different assistant messages and bump
    the mtime with `set_mtime_secs`; sync → both imported, offset 2.
  - `test_truncated_rescan_skips_pruned_history`: the rewritten file contains a message older than the cutoff → not
    inserted.
  - `complete_jsonl_skip_matches_iteration`: a table of byte inputs; after `skip_lines(k)`, `lines_consumed()` equals
    the count after k `next()` calls.
  - Run `cargo test --lib services::session_usage`.
- **Risks / compat**: no persisted-format change. The skip must count exactly what `next()` counts; the table test
  covers this.
- **Depends on**: DATA-06 (same function; sequencing only).
- **Prior review notes**:
  - Narrowed from the original byte-offset design: re-reading from the page cache without allocation removes most of
    the CPU cost at no compat risk.
  - The truncation rescan must use DATA-04's guard so it cannot double-count pruned history.
  - Treat a 0-byte read as EOF in the skip loop.
- **Review notes**:
  - Skeptic 1 confirmed every claim. `current_session_id` is only taken from post-offset lines today, so skipping
    lines without decoding them changes nothing there.
  - Change: this ticket now explicitly owns the Claude cutoff plumbing (computed once per pass and passed in), so
    that only one ticket introduces it. FU-15 reuses it.
  - The gain is CPU only (the sequential page-cache read remains), so it stays P3.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-22"></a>

### DATA-22: Validate session source paths against provider roots before loading messages
- **Origin**: new
- **Type**: security
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/session_manager/mod.rs, src-tauri/src/session_manager/providers/opencode.rs, src-tauri/src/session_manager/providers/hermes.rs, src-tauri/src/session_manager/providers/utils.rs
- **Problem**:
  - `delete_session` validates the webview-supplied `source_path`:
    - it canonicalizes the path and requires it to be inside `provider_roots(provider_id)` (session_manager/mod.rs:117-131,
      `delete_session_with_roots` :144-195);
    - the SQLite deletes compare the canonical DB path with `get_opencode_db_path()` / `get_hermes_db_path()`
      (opencode.rs:384-400, hermes.rs:235-250).
  - `load_messages` does none of that (mod.rs:95-115, command `get_session_messages`, commands/session_manager.rs:14-25):
    `let path = Path::new(source_path); match provider_id { "claude" => claude::load_messages(path), … }`.
    - The SQLite loaders `opencode::load_messages_sqlite` (opencode.rs:230-238) and
      `hermes::load_messages_sqlite` (hermes.rs:188-196) `open_with_flags(&db_path, READ_ONLY)` whatever follows
      `sqlite:`.
    - Grok Build's loader reads `path.parent()/chat_history.jsonl` (grokbuild.rs:55-60).
  - Any script running in the webview can therefore make the backend open and parse arbitrary files and SQLite DBs.
    Impact is limited: only parsed message text is returned, and such a script could already call more dangerous
    commands. This is defense in depth, matching the delete path that the last phase hardened.
- **Proposed solution**:
  - Add `fn load_messages_with_roots(provider_id, source_path: &str, roots: &[PathBuf]) -> Result<Vec<SessionMessage>, String>`.
    `load_messages` computes `provider_roots(provider_id)?` and delegates. This is the same seam pattern as
    `delete_session_with_roots`.
  - Add `fn ensure_source_within_roots(source: &Path, roots: &[PathBuf]) -> Result<(), String>`:
    - reject any `Component::ParentDir`;
    - accept when the path is **lexically** a strict descendant of a root (`source.starts_with(root) && source != root`);
    - otherwise accept when the canonical source is a strict descendant of the canonical root;
    - otherwise return `Err("Session source path is outside provider roots: …")`.

    The lexical branch keeps symlinked project directories under `~/.claude/projects` loading. `collect_jsonl_files`
    (claude.rs:269-287) follows them via `is_dir()`, so they are listed today. Do **not** change
    `delete_session_with_roots`; its canonical check is stricter on purpose.
  - Add `pub(crate) fn validate_expected_sqlite_db(db_path: &Path, expected: &Path) -> Result<PathBuf, String>` in
    providers/utils.rs, using canonical equality with the expected path passed in, since
    `get_opencode_db_path`/`get_hermes_db_path` are private. Use it in the OpenCode and Hermes
    `load_messages_sqlite` and `delete_session_sqlite`, replacing the inline delete checks. The two
    `parse_sqlite_source` formats (`:ses_` vs `#`) stay separate.
- **Acceptance criteria**:
  - Loading `/etc/hosts` for `claude`, a path outside the roots, a `root/../x.jsonl` path, or the root itself returns
    `Err`.
  - A Grok Build summary path outside the roots returns `Err`, so the derived `chat_history.jsonl` is never opened.
  - `load_messages_sqlite("sqlite:/tmp/other.db:ses_x")` returns `Err` when the path is not the expected OpenCode
    DB; the same holds for Hermes with `#`.
  - Sessions returned by `scan_sessions` still load, including a Claude project directory that is a symlink to
    another location (unix), and the existing load tests pass.
- **Test plan**:
  - session_manager/mod.rs tests (tempdir roots via `load_messages_with_roots`; no HOME change):
    - `load_rejects_path_outside_roots`;
    - `load_rejects_parent_dir_components`;
    - `load_rejects_root_itself`;
    - `load_accepts_path_inside_roots`;
    - `#[cfg(unix)] load_accepts_symlinked_project_dir`.
  - utils.rs:
    - `validate_expected_sqlite_db_rejects_other_file`;
    - `validate_expected_sqlite_db_accepts_same_file_via_different_spelling`.
  - Run `cargo test --lib session_manager`.
- **Risks / compat**:
  - A provider whose scan reads sessions outside `provider_roots` would stop loading. Skeptic 1 checked every
    provider (claude `projects/`, codex/grokbuild `session_roots()`, gemini `tmp/`, openclaw `agents/`, opencode
    `storage/`, hermes `sessions/` + `state.db`), and all match.
  - If a mismatch is found during implementation, add a root rather than loosen the check.
- **Depends on**: DATA-15 (same SQLite open sites).
- **Review notes**:
  - Both skeptics confirmed the problem.
  - Changes:
    - Skeptic 2 found a real regression risk: a canonical `starts_with` check would break loading of symlinked
      Claude project dirs that are listed today. The load check is now lexical-or-canonical, and the delete path
      stays canonical.
    - Added the `load_messages_with_roots` seam, because `provider_roots` reads real config dirs.
    - Added the "strict descendant" rule, so Grok Build's `parent()` cannot escape.
    - The SQLite validator takes the expected path as a parameter.
  - Value is low (compromised webview only), so P3.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-24"></a>

### DATA-24: Resolve local day starts in DST gaps instead of falling back to the current time
- **Origin**: new
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/services/usage_stats.rs, src-tauri/src/database/dao/usage_rollup.rs
- **Problem**:
  - `local_day_start_rfc3339` (usage_stats.rs:496-507) maps a local midnight that does not exist to **now**:
    ```rust
    chrono::LocalResult::None => None,
    }).unwrap_or_else(Local::now);
    ```
    This happens on DST-gap days in zones that switch at 00:00, such as America/Santiago, America/Havana,
    Asia/Beirut and Africa/Cairo.
  - The function labels every daily bucket returned by `get_daily_trends` (:1147-1153: `let date =
    local_day_start_rfc3339(current_day); … stat.date = date;`). The trend chart plots `new Date(stat.date)`
    (UsageTrendChart.tsx:81), so on a DST-change day that day's usage is plotted on today's date: two points share
    today's label and the gap day disappears from the axis.
  - `compute_local_midnight_cutoff` (dao/usage_rollup.rs:37-73) already handles the same case ("fall back to one
    hour later"), so the two helpers disagree.
  - This is a carried, unticketed follow-up (docs/roadmap/next-phase/DATA.md:863).
- **Proposed solution**:
  - Add `pub(crate) fn resolve_local_day_start<Tz: TimeZone>(tz: &Tz, day: NaiveDate) -> Option<DateTime<Tz>>` in
    usage_rollup.rs. It tries 00:00, 01:00, 02:00 and 03:00 local in order and returns the first that exists (the
    earliest if ambiguous), or `None`.
  - `compute_local_midnight_cutoff` uses it with `&Local` and keeps its `Err` on `None`.
  - `local_day_start_rfc3339` uses it with `&Local`. The unreachable `None` fallback is
    `Local.from_utc_datetime(&day.and_hms_opt(0,0,0)?)`: deterministic and never `Local::now`.
- **Acceptance criteria**:
  - For a gap day, the resolved start is 01:00 local **on that calendar day**, so every bucket label lies on its own
    day and the labels are strictly increasing.
  - Non-gap and ambiguous behaviour is unchanged; the existing rollup and trends tests pass.
  - `Local::now` is no longer used as a fallback in usage_stats.rs.
- **Test plan**:
  - In usage_rollup.rs tests, add a **test-only unit-struct `TimeZone`** with hard-coded transitions. **Do not add
    chrono-tz.**
    - `TimeZone::from_offset` must be able to construct the zone from an offset alone, which is why it is a unit
      struct with `Offset = FixedOffset`.
    - Example: -04:00 until local 2026-09-06 00:00, where 00:00-01:00 does not exist, then -03:00; plus a fold on
      2026-04-05, where local 00:00-01:00 occurs twice.
  - Tests:
    - `resolve_local_day_start_single`;
    - `resolve_local_day_start_gap_bumps_one_hour` (asserts the date equals the day);
    - `resolve_local_day_start_ambiguous_takes_earliest`.
  - Run `cargo test --lib database::dao::usage_rollup services::usage_stats`.
- **Risks / compat**: none; this is a read path only.
- **Depends on**: none.
- **Review notes**:
  - Both skeptics confirmed the bug.
  - Changes:
    - name the hand-written test zone (chrono-tz is not a dependency) and explain why it is a unit struct;
    - assert the gap label's calendar date;
    - replace the "01:00 fallback" with a bounded search, so `compute_local_midnight_cutoff` and the label share one
      rule.
  - Related to FEUX-32 (the frontend preset DST off-by-one), but not a duplicate.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-25"></a>

### DATA-25: Add a parity test between the insert-time and read-time proxy/session dedup predicates
- **Origin**: new
- **Type**: test
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/services/usage_stats.rs, src-tauri/src/services/session_usage_store.rs
- **Problem**:
  - Session rows are deduped against proxy rows twice, by two hand-written predicates that must agree:
    - at insert time, `should_skip_session_insert` / `has_matching_proxy_usage_log` (usage_stats.rs:352-420, via
      `decide_session_write` in session_usage_store.rs:139-185) decide whether a session row is written at all;
    - at read time, `effective_usage_log_filter` (:297-330) hides session rows that have a matching proxy row in
      every dashboard query and in rollups.
  - They are formulated differently:
    - the session-source list and the cache-creation relaxation are an SQL `IN ('session_log', 'codex_session',
      'gemini_session', 'opencode_session')` / `IN ('codex_session', 'gemini_session', 'opencode_session')` on
      `data_source` at read time;
    - they are `matches!(key.app_type, "codex" | "gemini" | "opencode")` at insert time.

    Every `SessionSource` currently maps app_type and data_source 1:1 (session_usage_store.rs:49-83), so the two are
    **equivalent today**.
  - A future session source added to the writer but not to both hand-written lists would silently make imported usage
    vanish or be double counted. Nothing tests the parity: each side has its own tests (usage_stats.rs:~3214, ~3412;
    session_usage_store.rs:~740-830).
- **Proposed solution**:
  - Add `pub(crate) const ALL_SESSION_SOURCES: &[&SessionSource] = &[&CLAUDE, &CODEX, &GEMINI, &OPENCODE];` in
    session_usage_store.rs.
  - Add a table-driven test that runs every case **for each source in `ALL_SESSION_SOURCES`**:
    - insert a proxy row and a candidate session row (raw INSERT with the source's `app_type`/`data_source`,
      bypassing the insert-time check) into `Database::memory()`;
    - assert `has_matching_proxy_usage_log(candidate key) == hidden_by_effective_filter(candidate)`. The latter runs
      `SELECT COUNT(*) FROM proxy_request_logs l WHERE l.request_id = ? AND NOT ({effective_usage_log_filter("l")})`.
  - Cases:
    - window edges: ±600 s matches and ±601 s does not, because both sides use an inclusive `BETWEEN`;
    - a model case difference;
    - `unknown` on either side;
    - cache_creation 0 vs N;
    - a non-2xx proxy row;
    - a proxy row with NULL `data_source` (legacy; `COALESCE(.., 'proxy')`);
    - a token mismatch per field;
    - a different `app_type`.
  - Add a "keep in sync; see `dedup_predicates_agree`" comment in both predicates.
- **Acceptance criteria**:
  - At least 16 cases per source, all passing. If a real divergence is found, fix it in the same ticket and document
    the case; no allowlisting.
  - Adding a fifth `SessionSource` to `ALL_SESSION_SOURCES` without updating both SQL/`matches!` lists makes the test
    fail.
- **Test plan**: run `dedup_predicates_agree` in the usage_stats.rs tests:
  `cargo test --lib services::usage_stats::tests::dedup_predicates_agree`.
- **Risks / compat**: test-only unless a divergence is found.
- **Depends on**: none.
- **Review notes**:
  - Both skeptics confirmed that the predicates are equivalent today, so the earlier claim that they "already
    differ" was removed. This is a drift guard.
  - Changes:
    - P2 → P3;
    - cases are generated from the `SessionSource` constants, so the drift that matters (a new source) fails
      automatically;
    - the NULL `data_source` case moved to the proxy row.
  - The Claude Desktop `app_type` question in the out-of-lane notes is product behaviour; both sides compare
    `app_type` exactly, so it is invisible to a parity test.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="data-33"></a>

### DATA-33: Show what a database backup contains before restoring it
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/database/backup.rs, src-tauri/src/commands/import_export.rs, src-tauri/src/lib.rs (invoke list), src/lib/api/settings.ts, src/components/settings/BackupListSection.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/BackupListSection.test.tsx
- **Problem**:
  - The backup list shows only filename, size and mtime (`BackupEntry`, backup.rs:111-115, built at :749-781).
  - The restore confirmation (BackupListSection.tsx, `confirmFilename`, :87-110) cannot tell the user which providers
    or MCP servers the backup holds, or whether it is too new for this app.
  - A too-new backup is rejected only after the user confirms (`backup.restore.too_new` inside
    `stage_backup_for_restore`, :884-897).
  - Restoring the wrong backup replaces all current configuration. A safety backup exists but is easy to miss.
- **Proposed solution**:
  - Factor the integrity checks out of `stage_backup_for_restore` (:837-910) into
    `fn check_backup_conn(conn: &Connection) -> Result<i32 /* user_version */, AppError>`. It runs `quick_check`,
    reads `user_version`, and checks that the `providers` table exists, using the same `invalid_source` mapping.
    - Staging calls it on the staged copy and keeps its own `too_new` error.
  - Add `Database::inspect_backup(filename) -> Result<BackupSummary, AppError>`:
    - validate the name with DATA-23's helper (existing-name rules);
    - open the file `READ_ONLY | NO_MUTEX` without CREATE, as staging does (:846-851);
    - call `check_backup_conn`;
    - return counts (each `None` when its table is absent): `providers` grouped by `app_type`, `mcp_servers`,
      `prompts`, `skills`;
    - return `currentInBackup: { app → provider name }` from `is_current = 1` when the column exists;
    - return `schemaVersion` and `newerThanApp = version > SCHEMA_VERSION`.

    Serialize camelCase. Too-new is a flag here, not an error.
  - Add the command `inspect_db_backup(filename)` (async, `spawn_blocking`).
  - Confirm dialog: fetch the summary when it opens and show the counts and "Current in this backup" per app. When
    `newerThanApp`, disable "Restore" and show the too-new explanation. If the inspect call fails, show its error and
    keep "Restore" enabled, because the restore re-validates.
- **Acceptance criteria**:
  - The summary for a fresh test backup matches the inserted rows.
  - A v1 legacy-schema backup returns counts with `None` for absent tables.
  - A non-SQLite file, or a DB without a `providers` table, returns the `backup.restore.invalid_source` error, the
    same one restore gives.
  - A backup with `user_version` > `SCHEMA_VERSION` returns `newerThanApp: true`, and the dialog disables Restore.
  - Inspecting never creates or modifies files: the mtime is unchanged and no `-journal`/`-wal` file appears.
  - New strings `settings.backupManager.summary.*` exist in all four locales. The current-provider label reads
    "Current in this backup", not "will become current".
- **Test plan**:
  - backup.rs tests (with `BackupTestHome`):
    - `inspect_backup_counts_rows`;
    - `inspect_backup_handles_legacy_schema`;
    - `inspect_backup_flags_newer_schema`;
    - `inspect_backup_rejects_invalid_file`;
    - `inspect_backup_rejects_db_without_providers`;
    - `inspect_backup_leaves_file_untouched`.
  - Vitest: the dialog renders the counts; Restore is disabled for `newerThanApp`; an inspect error still allows
    Restore.
  - Run `cargo test --lib database::backup -- --test-threads=1`, then
    `pnpm vitest run tests/components/BackupListSection.test.tsx && pnpm typecheck`.
- **Risks / compat**: additive command. Inspecting a large backup runs only COUNT queries on a read-only connection.
  Backups use the default rollback journal, so a read-only open creates no side files.
- **Depends on**: DATA-23 (helper), DATA-21 (same component and test file).
- **Review notes**:
  - Both skeptics confirmed the gap.
  - Changes:
    - the backup's `is_current` is labelled "Current in this backup". After a restore, the device `settings.json`
      id wins when it exists in the backup (settings.rs:1276-1300), so "will become current" would mislead;
    - a missing `providers` table maps to `invalid_source`, like restore;
    - the staging checks are shared, so the summary and the restore reject the same files;
    - an inspect failure does not block restore;
    - sequenced after DATA-21 and DATA-23.
  - SYNC-17 adds `isAuto` to `BackupEntry` in the same file; rebase on it.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-18"></a>

### FU-18: Make periodic_maintenance_runs_even_when_auto_backup_disabled restore global settings and use a private test home
- **Origin**: follow-up FU-18
- **Type**: test
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/database/backup.rs
- **Problem**:
  - The test (backup.rs:2044-2121, fn at :2046) points `CC_SWITCH_TEST_HOME` at the fixed
    `std::env::temp_dir().join("cc-switch-periodic-maintenance-backup-disabled-test")` and `remove_dir_all`s it.
  - It calls `update_settings(AppSettings { backup_interval_hours: Some(0), ..AppSettings::default() })` and never
    restores the settings.
  - It restores the env var manually only at the end, so an assertion panic skips that.
  - The `BackupTestHome` guard in the same module (:1019-1076) already uses a `TempDir` and restores settings and
    env on drop. It builds its settings from `..old_settings.clone()`, so it would inherit a leaked
    `backup_interval_hours = 0`.
  - Parallel `cargo test` runs in different worktrees share the fixed directory.
- **Proposed solution**:
  - Start the test with `let _env = BackupTestHome::new();`.
  - Apply `update_settings(AppSettings { backup_interval_hours: Some(0), ..get_settings() })`.
  - Delete the hand-made temp dir and the manual env restore.
- **Acceptance criteria**:
  - The test still asserts that old request and stream logs are pruned and rolled up with a 0 h backup interval.
  - `get_settings()` after the guard drops equals the value before the test (assert this in an inner scope).
  - No fixed-name directory is created under the system temp dir.
- **Test plan**: `cargo test --lib database::backup -- --test-threads=1`.
- **Risks / compat**: test-only.
- **Depends on**: none.
- **Prior review notes**: none.
- **Review notes**:
  - Skeptic 2 confirmed the issue.
  - Add a comment that the guard's `backup_retain_count` does not matter here, because no backups are created at
    interval 0.
  - DEVEX-28 deliberately leaves this test to FU-18 and only replaces `TestHomeGuard` (:1142). Do not touch
    `TestHomeGuard` here.
- **Verdict**: ACCEPT

---

<a id="sync-22"></a>

### SYNC-22: Delete MCP servers from live configs before dropping the DB row, and keep the row for apps that failed
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/mcp.rs, src/hooks/useMcp.ts, src-tauri/tests/mcp_commands.rs
- **Problem**:
  - `delete_server` (`services/mcp.rs:62-74`) deletes the DB row first and only then removes the server from the apps:
    ```rust
    state.db.delete_mcp_server(id)?;
    Self::remove_server_from_all_apps(state, id, &server)?;   // :70
    ```
  - `remove_server_from_all_apps` (:160-170) stops at the first app whose live file cannot be updated
    (`Self::remove_server_from_app(state, id, &app)?;`). Apps are visited in `enabled_apps()` order (Claude first).
  - Removal fails, for example, for Claude and Gemini when their JSON file is unparseable (`claude_mcp.rs:327-341`
    `read_mcp_servers_map()?`, `mcp/gemini.rs:132-144`), and for any app on a write or permission error.
  - The UI gets an error, but the row is already gone. The server stays in the failing app's file and in every later app.
  - The UI no longer lists it. `sync_all_enabled` deliberately preserves unknown live entries
    (`tests/mcp_commands.rs:1035`). Only "Import from apps" can re-discover the leftovers from parseable files.
- **Proposed solution**:
  1. In `delete_server`, remove from every enabled app best-effort, collecting `(app, error)` failures, as
     `sync_all_enabled` does (:201-221).
  2. If every removal succeeded, delete the row and return `Ok(true)` (unchanged happy path).
  3. Otherwise:
     - save the row (`state.db.save_mcp_server`) with `apps` reduced to the failed apps (`set_enabled_for(app, false)` for
       the ones that succeeded);
     - return `AppError::localized("mcp.delete_partial_failed", zh, en)` naming each failed app and its error.

     The server stays visible, enabled only where it still exists, and a retry after fixing the file finishes the job.
  4. `useDeleteMcpServer` (`src/hooks/useMcp.ts:53-60`) invalidates `["mcp","all"]` in `onSettled` instead of
     `onSuccess`, as `useImportMcpFromApps` does (:66-75), so the list shows the reduced app set after a partial failure.
- **Acceptance criteria**:
  - Setup: server enabled for Claude and Codex; `~/.claude/` exists; `~/.claude.json` is invalid JSON; the Codex config
    is valid and contains the server. Then `delete_server`:
    - returns `Err` whose message names `claude`;
    - `~/.codex/config.toml` no longer has the id;
    - the DB row still exists with only `claude` enabled.
  - After writing a valid `~/.claude.json` that contains the server, a second `delete_server` returns `Ok(true)`, removes
    the entry and deletes the row.
  - The happy path is unchanged (existing delete tests pass).
- **Test plan**:
  - Add `delete_server_keeps_row_for_apps_that_failed` and `delete_server_retry_after_fix_removes_row` to
    `tests/mcp_commands.rs` (pattern: `import_mcp_from_claude_invalid_json_preserves_state`, :289).
  - Run `cargo test --test mcp_commands`, `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**:
  - The delete command still returns `Result<bool, String>`; only the error text on partial failure changes.
  - After a partial failure the UI keeps showing the server, which is the intended visible state.
  - Tauri commands `delete_mcp_server` (`commands/mcp.rs:181`) and `delete_mcp_server_in_config` (:135) are unchanged.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the ordering bug and found that the proposal's example was wrong. `remove_server_from_codex`
    (`mcp/codex.rs:435-441`) and `remove_server_from_grokbuild` (`mcp/grokbuild.rs:166-172`) log `跳过删除操作` and
    return `Ok(())` on a TOML parse error, so "invalid config.toml → Err naming codex" could never pass.
  - I rewrote the acceptance setup around an invalid `~/.claude.json` (Claude is first, so today Codex is never
    reached), and added the frontend `onSettled` fix from skeptic 1.
  - Out of scope, recorded as follow-ups, not to be fixed here:
    - Codex/Grok removal silently succeeds on an unparseable file, so the row is deleted although the entry remains.
    - `upsert_server` (:22-58) has the same save-first ordering.
  - Use `localized` rather than the bare Chinese `Message` that `sync_all_enabled` uses, so English users get an English
    message (`"{zh} ({en})"`, `error.rs:49`).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-23"></a>

### SYNC-23: Materialise skills imported from apps into every selected app and validate the imported directory name
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/skill.rs, src-tauri/tests/skill_sync.rs
- **Problem**:
  - The import dialog lets the user tick extra apps beyond where a skill was found (`UnifiedSkillsPanel.tsx:742-768`,
    `AppToggleGroup` :824-853).
  - `import_from_apps` (`services/skill.rs:1780-1874`) stores that choice (`let apps = selection.apps;`, :1845-1846) and
    saves the row, but never syncs to those apps. The command (`commands/skill.rs:110-115`) and the hook
    (`useSkills.ts:210-225`) do not sync either; they only update the query cache.
  - So a skill found in `~/.claude/skills` and imported with Codex ticked shows Codex enabled while
    `~/.codex/skills/<dir>` does not exist. It appears only after a later unrelated `sync_to_app` (e.g. the next cloud
    download), and until then the user believes the skill is active in Codex.
  - `selection.directory` comes from the frontend and is used unchecked:
    - `base.join(&dir_name)` (:1812-1813);
    - `ssot_dir.join(&dir_name)` with `copy_dir_recursive` (:1835-1838);
    - `directory: dir_name` saved to the DB (:1861).
    Every other entry point calls `ensure_safe_skill_dir` (:184-202). A name like `../x` or an absolute path would copy
    outside the SSOT.
- **Proposed solution**:
  1. At the top of each loop iteration, run `ensure_safe_skill_dir(&dir_name)`. On error, `warn!` and `continue`.
  2. After saving each skill, for each app in `skill.apps.enabled_apps()`: if the app's skill dir has **no** entry with
     that name (`symlink_metadata` returns `NotFound`, so dangling symlinks count as present), call
     `sync_to_app_dir(&dir_name, &app)`. Log failures with `warn!`; they do not fail the import.
  3. Existing entries are never rewritten, which keeps `import_from_apps_does_not_rewrite_selected_app_directory` and
     `import_from_apps_respects_explicit_app_selection` (`tests/skill_sync.rs:31-121`) valid.
- **Acceptance criteria**:
  - Importing `shared-skill`, found only in `~/.claude/skills`, with `{claude: true, codex: true}` creates
    `~/.codex/skills/shared-skill` (symlink or copy) containing `SKILL.md`. The Claude dir is untouched.
  - A selection with directory `../evil` (and one with an absolute path) imports nothing, saves no row and creates
    nothing outside the SSOT; the other selections in the same call are still imported.
  - Existing tests pass.
- **Test plan**:
  - Add `import_from_apps_materialises_newly_selected_apps` and `import_from_apps_rejects_unsafe_directory` to
    `tests/skill_sync.rs`.
  - Run `cargo test --test skill_sync`.
- **Risks / compat**:
  - Import now writes to newly selected app dirs, which is what the user asked for.
  - SYNC-21's classification rules do not apply here, because only absent entries are created.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed it with matching evidence.
  - The traversal check is defence in depth: the UI only sends names from `scan_unmanaged`, which come from `read_dir`.
  - Related, handled by SYNC-21 (not here): if the user unticks an app where the skill was found, the original real dir
    stays there with the row disabled for that app. Today the next `sync_to_app` deletes it; the SSOT copy keeps the
    content. Under SYNC-21 it is an `OwnedCopy` candidate only if it matches the SSOT; otherwise it is left in place.
  - Implementer note: call `sync_to_app_dir` after `save_skill`, not before, so a failure leaves a consistent row.
- **Verdict**: ACCEPT

---

<a id="sync-24"></a>

### SYNC-24: Refuse to upload a sync snapshot that other devices would reject on download
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/webdav_sync/archive.rs, src-tauri/src/services/sync_protocol.rs
- **Problem**:
  - The restore side enforces limits:
    - `extract_skills_zip` rejects archives with more than `MAX_EXTRACT_ENTRIES = 10_000` entries, directory entries
      included (`webdav_sync/archive.rs:17`, :308-320);
    - it caps extracted bytes at `MAX_SYNC_ARTIFACT_BYTES` (512 MiB, `sync_protocol.rs:35`) (:342-349);
    - downloads check artifact sizes with `validate_artifact_size_limit` (`sync_protocol.rs:403`, called only at
      `webdav_sync.rs:313` and `s3_sync.rs:245`).
  - The upload side checks nothing. `build_local_snapshot` (`sync_protocol.rs:175-233`) zips the whole SSOT (unmanaged
    dirs included; in Unified storage, other tools' trees too) and hashes `db_sql`/`skills_zip` without any limit.
  - So a device whose SSOT holds more than 10 000 entries (e.g. a skill that vendors `node_modules`) or more than 512 MiB
    uploads "successfully". Every other device then fails every download, and auto-sync on the uploading device keeps
    re-publishing the bad snapshot.
- **Proposed solution**:
  1. Add `pub(crate) struct ZipLimits { max_entries: usize, max_uncompressed_bytes: u64 }` with
     `ZipLimits::RESTORE` equal to `MAX_EXTRACT_ENTRIES` / `MAX_SYNC_ARTIFACT_BYTES`.
  2. Factor `zip_dir_to(source: &Path, dest: &Path, limits: ZipLimits)` out of `zip_skills_ssot` (:19-58), so tests can
     zip a temp tree with small limits; `zip_skills_ssot` calls it with `ZipLimits::RESTORE`.
  3. Thread a counter through `zip_dir_recursive` (:354-440). Count every `add_directory` and `start_file` call exactly
     as `archive.len()` counts on restore, and the bytes written. When a limit is exceeded, stop with
     `localized("sync.snapshot_too_large", ..)`; the message names the limit and the top-level skill directory being
     written. Remove the partial file at `dest` on any error.
  4. In `build_local_snapshot`, check `db_sql.len()` and `skills_zip.len()` against `MAX_SYNC_ARTIFACT_BYTES` with an
     **upload-specific** message (e.g. key `sync.snapshot_artifact_too_large`: "skills.zip is larger than the 512 MB
     sync limit; other devices could not download it"). Do not reuse `validate_artifact_size_limit`, whose text says
     "exceeds download limit".
  5. No locale files: `localized` errors reach the UI as `"{zh} ({en})"` (`error.rs:49`).
- **Acceptance criteria**:
  - With limits `{max_entries: 5}`, zipping a tree of 6 files at the root returns `Err` with key
    `sync.snapshot_too_large`, and no file is left at `dest`.
  - At exactly the limit it succeeds (the test counts directory entries: e.g. 4 files plus one subdirectory holding no
    files = 5 entries).
  - A byte limit below the tree size fails the same way.
  - `ZipLimits::RESTORE` equals `MAX_EXTRACT_ENTRIES` / `MAX_SYNC_ARTIFACT_BYTES` (asserted).
  - `upload`/`upload_auto` return the error before any PUT and, for `upload_auto`, before the manifest GET.
    WebDAV's `ensure_remote_directories` (MKCOL/PROPFIND, `webdav_sync.rs:65-68`, :95-97) still runs first; that is
    acceptable.
- **Test plan**:
  - Unit tests in `archive.rs`:
    - `zip_rejects_more_entries_than_restore_allows`
    - `zip_accepts_entries_at_limit`
    - `zip_rejects_uncompressed_bytes_over_limit`
    - `default_zip_limits_match_restore_limits`
  - Unit test in `sync_protocol.rs` for the upload-size message (a pure helper `check_upload_artifact_size(name, size)`
    makes this testable without a 512 MiB fixture).
  - Run `cargo test --lib webdav_sync::archive` and `cargo test --lib sync_protocol`.
- **Risks / compat**:
  - Users with oversized SSOTs now get an upload error instead of silently breaking other devices. The message tells
    them which skill dir to trim.
  - No persisted data or protocol change.
- **Depends on**: SYNC-14
- **Review notes**:
  - Both skeptics confirmed it and corrected two points, which I adopted:
    - "before any network call" is false for WebDAV, because `ensure_remote_directories` runs before
      `build_local_snapshot`; the criterion now says "before any PUT (and the manifest GET)";
    - the locale files were listed although no key is added; removed from Files.
  - Skeptic 1: the reused download-limit message would tell users about a "download" on upload. The upload check now has
    its own message.
  - Same function as SYNC-14 and SYNC-32: land SYNC-14 → SYNC-24 → SYNC-32.
  - If SYNC-26 lands, its `upload_auto` reorder (snapshot before the directory check) makes the error appear before any
    request at all.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-25"></a>

### SYNC-25: Make skill storage migration all-or-nothing and report name conflicts instead of switching anyway
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/skill.rs, src/components/settings/SkillStorageLocationSettings.tsx, src/lib/errors/skillErrorParser.ts, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/SkillStorageLocationSettings.test.tsx (or tests/lib/skillErrorParser.test.ts)
- **Problem**: `migrate_storage` (`services/skill.rs:1479-1559`):
  - counts an existing target as "skipped": `if dst.exists() { result.skipped_count += 1; continue; }` (:1523-1526). In
    Unified mode `~/.agents/skills/<dir>` is often another tool's version of the same skill, so after the switch the DB
    row silently resolves to different content, and the original stays orphaned in the old dir;
  - on a copy failure, records the error but leaves the partial `dst` behind (:1531-1539);
  - switches the setting regardless of errors (`crate::settings::set_skill_storage_location(target)?;` :1544), then
    re-syncs every app to the new SSOT (:1547-1549). A partially copied skill becomes the live version in every app, while
    the complete original sits in the old dir;
  - in the UI, shows `migrationPartial` and still calls `onMigrated(target)`
    (`SkillStorageLocationSettings.tsx:47-61`); the catch shows `String(error)`.
  - There is no test of `migrate_storage`.
- **Proposed solution**:
  1. Factor `fn migrate_storage_with(db, target, rename: impl Fn(&Path, &Path) -> io::Result<()>)`; `migrate_storage`
     passes `fs::rename`. Tests inject a failing rename to force the copy path.
  2. Preflight, before touching anything, for each valid skill whose `src` exists:
     - `dst` absent (`symlink_metadata` NotFound): move it;
     - `dst` is a symlink or a regular file: conflict;
     - `dst` is a dir and identical to `src` **including hidden files** (a new `compute_dir_hash_with_hidden` or a
       parameter on the hash walker; the existing `compute_dir_hash` skips dot-files, :1188-1190): already migrated;
     - otherwise: conflict.
     If there are conflicts, return
     `Err(format_skill_error("SKILL_MIGRATION_CONFLICT", &[("directories", joined)], None))` and change nothing.
  3. Move phase: `rename`, else copy and **keep** `src`. Record each move. On the first failure:
     - remove the partial `dst`;
     - roll back recorded renames (`dst → src`) and remove completed copies (their `src` still exists);
     - rollback never deletes the only copy: if a rename back fails, keep `dst`, log it, and name it in the error;
     - return the error with the setting unchanged.
  4. Commit, in this order: switch the setting (if that fails, roll back as in step 3); then remove the `src` of copied
     and already-migrated skills best-effort (`warn!` on failure); then `sync_to_app` for every app as today.
  5. Invalid DB rows (`ensure_safe_skill_dir` errors) and missing `src` stay non-fatal (`errors`/`skipped_count`), as
     today.
  6. Frontend:
     - map `SKILL_MIGRATION_CONFLICT` → `skills.error.migrationConflict` ("These skills already exist in the target
       folder with different content: {{directories}}. Move or remove them, then try again.") in 4 locales;
     - show it with `formatSkillError` in the catch of `doMigrate`.
- **Acceptance criteria**:
  - A differing same-named dir in the target makes migration fail. The setting is unchanged, and both dirs are
    byte-identical to before.
  - An identical same-named dir (hidden files included) migrates without error and the old copy is removed.
  - Dirs that differ only in a dot-file are a conflict.
  - A forced copy failure (injected rename error plus an unreadable file, or a copy that fails on the second skill)
    leaves no partial `dst`, restores every already-moved skill to `src`, and does not change the setting.
  - A successful migration moves every skill, switches the setting, and app symlinks point to the new SSOT.
  - The UI shows the localized conflict message with the directory names.
- **Test plan**:
  - Lib unit tests in `services/skill.rs` (existing `TestHome` helper :3680 and `#[serial_test::serial]`; integration
    tests cannot see `#[cfg(test)]` hooks):
    - `migrate_storage_aborts_on_conflicting_target`
    - `migrate_storage_accepts_identical_target` (including a hidden file)
    - `migrate_storage_treats_hidden_only_difference_as_conflict`
    - `migrate_storage_rolls_back_on_copy_failure`
    - `migrate_storage_moves_all_and_switches_setting`
  - Vitest: `maps_migration_conflict` (parser) and, if cheap, a component test that the catch renders the mapped text.
  - Run `cargo test --lib services::skill`, `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**:
  - Migration is stricter: users with conflicts must resolve them first, and the message lists the directories. A
    "keep the target version" choice is a possible follow-up.
  - `MigrationResult` keeps its shape. The copy path now keeps `src` until commit, so it briefly needs space for both.
  - FU-41 and SYNC-28 change how the command runs (lock, blocking pool), not its logic.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the problem. Both also found that the planned rollback test needed a `#[cfg(test)]` switch in
    an integration test, which cannot exist there (integration tests link the library built without `cfg(test)`). The
    tests are now lib unit tests and the copy path is forced through an injected rename function.
  - Skeptic 2: `compute_dir_hash` ignores dot-files, so "identical" dirs could differ in `.env` or `.git`, and the commit
    step would then delete `src` with those files. The comparison now includes hidden files.
  - Skeptic 2: rollback must never delete the only copy. Spelled out in step 3.
  - I added the setting-before-cleanup order in the commit step: if the setting cannot be saved, nothing has been
    deleted yet.
  - FU-43's guard test requires `SKILL_MIGRATION_CONFLICT` to be mapped in the same commit.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-30"></a>

### SYNC-30: Warn before updating a skill whose files differ from the installed version
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/services/skill.rs, src/lib/api/skills.ts, src/components/skills/UnifiedSkillsPanel.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/UnifiedSkillsPanel.test.tsx
- **Problem**:
  - `check_updates` compares the remote hash with the **stored** DB hash:
    `let local_hash = match &skill.content_hash { Some(h) => Some(h.clone()), None => { /* compute */ } }`
    (`services/skill.rs:1281-1297`). It never looks at the files actually in the SSOT.
  - `SkillUpdateInfo` (:266-275; TS `skills.ts:95-100`) carries only `id`, `name`, `current_hash`, `remote_hash`.
  - A skill the user edited in place (a common way to customize a prompt-like skill) therefore shows a plain "update"
    badge. Clicking it, or "Update all" (`UnifiedSkillsPanel.tsx:270-290`), replaces the edits with the upstream version.
    The only safety net is a backup whose failure is ignored (`let _ = Self::create_uninstall_backup(&skill);`, :1389)
    and that the user is not told about.
- **Proposed solution**:
  1. Add `pub locally_modified: bool` to `SkillUpdateInfo` (serialize-only struct; camelCase `locallyModified`).
  2. Add a pure helper `fn is_locally_modified(stored: Option<&str>, actual: Option<&str>) -> bool`. It is true only when
     both are `Some` and differ.
  3. Add `fn local_update_state(skill, ssot_dir, remote_hash) -> Option<(bool /*locally_modified*/, ..)>`, used by
     `check_updates`. It computes `actual = compute_dir_hash(ssot_dir.join(&skill.directory)).ok()` per candidate,
     returns `None` (no update reported) when `actual == Some(remote_hash)` (the user already has the upstream content),
     and otherwise the flag.
  4. Backup guarantee: updating must abort when the backup cannot be written. SYNC-16 makes this change (`?` on the
     backup); if SYNC-16 has not landed, make it here.
  5. Frontend:
     - `SkillUpdateInfo.locallyModified?: boolean`;
     - in the skill row, a "Differs from installed version" badge (tooltip: "The files on disk differ from the version
       that was installed or last updated") next to the update button;
     - clicking update on such a skill opens the existing `ConfirmDialog`: "Updating will replace the files of {{name}}
       with the upstream version. A backup is saved under Skill backups; to get the old files back, uninstall the
       skill, then restore the backup.";
     - "Update all" asks once when any of the skills is flagged, listing their names; Cancel updates nothing.
  6. New keys `skills.update.locallyModified`, `skills.update.locallyModifiedHint`, `skills.update.overwriteTitle`,
     `skills.update.overwriteMessage` and `skills.update.overwriteAllMessage` in 4 locales.
- **Acceptance criteria**:
  - `is_locally_modified` truth table: `(None, _)` → false, `(Some(a), Some(a))` → false, `(Some(a), Some(b))` → true,
    `(Some(a), None)` → false.
  - In a test home (no network), a skill whose SSOT file was edited after install yields `locally_modified: true` through
    `local_update_state`; one whose files equal the remote hash yields no update.
  - RTL: with `locallyModified: true`, clicking update shows the dialog; Cancel does not call the mutation; confirm calls
    it once. "Update all" with one flagged skill shows one dialog listing its name.
  - With no flagged skills, both flows are unchanged (no dialog).
- **Test plan**:
  - Rust unit tests in `services/skill.rs`:
    - `is_locally_modified_truth_table`
    - `local_update_state_detects_edited_ssot`
    - `local_update_state_skips_when_actual_equals_remote`
  - Vitest cases in `UnifiedSkillsPanel.test.tsx`:
    - `modified_skill_update_requires_confirmation`
    - `update_all_confirms_when_any_modified`
    - `unmodified_update_has_no_dialog`
  - Run `cargo test --lib services::skill`, `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**:
  - Extra hashing: one directory read per skill with a candidate update, small next to the download.
  - The field is additive; older frontends ignore it.
  - `content_hash` travels with the DB, while the files travel in skills.zip. A skill edited on device A shows as
    differing on device B after sync. This is why the wording says "differs from installed version", not "you edited".
  - Edits to dot-files are not detected (the hash ignores them).
- **Depends on**: none (soft: after SYNC-16 and SYNC-27 if they are scheduled)
- **Review notes**:
  - Both skeptics confirmed it and flagged the same wrong promise: the proposed dialog said the backup "can be restored
    from 'Restore from backup'". But `restore_from_backup` refuses while a skill with that directory is installed
    (`"Skill already exists, please uninstall the current one first"`, :1630-1641), which it always is after an update.
    The text now names the uninstall step.
  - Skeptic 2: a promised backup must not be best-effort. Step 4 makes the update abort when the backup fails.
  - Skeptic 2: cross-device false positives. Wording changed to "differs from installed version".
  - Dropped the unnecessary `#[serde(default)]` (skeptic 1).
  - Ordering: SYNC-27 first if both are scheduled. The "Update all" confirmation then wraps the single batch call.
  - If SYNC-28 landed, the hashing runs inside its blocking closure.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-31"></a>

### SYNC-31: Add an explicit S3 addressing style, fix AWS China endpoints, and keep every working config's URLs unchanged
- **Origin**: new
- **Type**: feature
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/settings.rs, src-tauri/src/services/s3.rs, src-tauri/src/services/s3_sync.rs, src/types.ts, src/components/settings/WebdavSyncSection.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/WebdavSyncSection.test.tsx
- **Problem**:
  - `build_object_url` / `build_bucket_url` (`services/s3.rs:82-106`) hard-code the addressing style:
    - "AWS" (empty endpoint or any endpoint that `contains("amazonaws.com")`, `is_aws_endpoint` :36-38) always becomes
      `https://{bucket}.s3.{region}.amazonaws.com/...`; the endpoint host is ignored;
    - every other endpoint is path-style: `format!("{}://{}/{}/{}", scheme, host, creds.bucket, key)` (:91).
  - Consequences:
    - AWS China (`s3.cn-north-1.amazonaws.com.cn`) matches the `contains` check and is rewritten to the global
      `.amazonaws.com` partition, which fails. (Dual-stack and FIPS hosts are silently replaced by the standard regional
      host; that works, just not dual-stack/FIPS.)
    - Custom endpoints cannot use virtual-hosted requests, which some providers require or recommend. Aliyun OSS's and
      Tencent COS's canonical endpoints are virtual-hosted (OSS rejects path style for newer buckets,
      `SecondLevelDomainForbidden`; confirm against provider docs during implementation).
    - AWS buckets whose names contain dots fail TLS under virtual-hosted style (the wildcard certificate does not match),
      so they cannot be used at all today.
  - `S3SyncSettings` (`settings.rs:186-207`) has no way to choose.
- **Proposed solution**:
  1. Add `enum S3AddressingStyle { #[default] Auto, Path, Virtual }` (serde lowercase) and
     `#[serde(default)] pub addressing_style: S3AddressingStyle` to `S3SyncSettings` and its `Default`. Copy it into
     `S3Credentials` (`creds_for`, `s3_sync.rs:282`) and update the test literals (`s3.rs:820`, :860, :988, :1114,
     :1131). Add `addressingStyle?: "auto" | "path" | "virtual"` to the TS `S3SyncSettings` (`src/types.ts:312-323`).
  2. Add a pure `fn resolve_base(creds) -> (scheme, host, bucket_in_host: bool)`; both URL builders use it.
     - **Auto** (reproduces every URL that works today):
       - empty endpoint, or a host ending in `.amazonaws.com` (or equal to it) → today's
         `https://{bucket}.s3.{region}.amazonaws.com` (the endpoint host stays ignored, so a pasted bucket URL or the
         global `s3.amazonaws.com` keep working);
       - a host ending in `.amazonaws.com.cn` → `https://{bucket}.s3.{region}.amazonaws.com.cn` (the fix);
       - on either AWS partition, a bucket containing `.` → path style on the regional host,
         `https://s3.{region}.amazonaws.com[.cn]/{bucket}/{key}` (virtual style never worked for such buckets);
       - every other endpoint → path style on the given host (today).
     - **Path**: `{scheme}://{host}/{bucket}/{key}` with the literal endpoint host (empty → `s3.{region}.amazonaws.com`).
     - **Virtual**: `{scheme}://{bucket}.{host}/{key}`, same host rule; the scheme is kept (e.g. `http://minio:9000`).
  3. Replace `is_aws_endpoint`'s `contains` with a suffix check on the parsed host.
  4. SigV4 already signs the URL's host (:272-278), so signing follows automatically.
  5. Frontend:
     - an "Addressing style" select (Auto / Path-style / Virtual-hosted) under the endpoint field, with a hint;
     - add `addressingStyle?` to `S3Preset` (`WebdavSyncSection.tsx:105-147`). Selecting the OSS or COS preset sets
       `virtual` (their documented endpoints are virtual-hosted, so this is safe whatever their path-style policy);
       other presets set `auto`. The preset is UI-only state (:276), so saved configs are not touched until the user
       picks a preset or the select;
     - new keys `settings.s3Sync.addressingStyle`, `addressingStyleHint`, `addressingAuto`, `addressingPath`,
       `addressingVirtual` in 4 locales.
- **Acceptance criteria**:
  - URL tests:
    - empty endpoint → unchanged;
    - `s3.cn-north-1.amazonaws.com.cn`, region `cn-north-1` → `https://b.s3.cn-north-1.amazonaws.com.cn/k`;
    - endpoint `s3.amazonaws.com` with region `us-west-2` (Auto) → `https://b.s3.us-west-2.amazonaws.com/k` (unchanged);
    - a pasted bucket URL `https://b.s3.us-east-1.amazonaws.com` (Auto) → unchanged;
    - `minio:9000` Auto → path (unchanged);
    - `oss-cn-hangzhou.aliyuncs.com` Virtual → `https://b.oss-cn-hangzhou.aliyuncs.com/k`;
    - `http://minio:9000` Virtual keeps `http`;
    - AWS bucket `my.bucket` under Auto → `https://s3.us-east-1.amazonaws.com/my.bucket/k`.
  - The signed `host` header equals the URL host in each style.
  - Settings JSON without the field deserializes to Auto. URLs are byte-identical to today for every config, except
    `.amazonaws.com.cn` hosts, dotted AWS bucket names, and hosts that merely contain `amazonaws.com` without ending in
    it (now treated as custom endpoints).
  - The existing test at :665 (matching endpoint and region) passes unchanged.
  - RTL: choosing the OSS preset sets the select to Virtual; saving sends `addressingStyle: "virtual"`.
- **Test plan**:
  - `services/s3.rs` unit tests:
    - `resolve_base_auto_aws_default`
    - `resolve_base_auto_ignores_aws_host_like_today` (global host with another region, pasted bucket URL)
    - `resolve_base_honours_aws_cn_endpoint`
    - `resolve_base_virtual_custom_endpoint`
    - `resolve_base_path_explicit`
    - `resolve_base_dotted_bucket_uses_path`
    - `signed_host_matches_virtual_url`
  - `settings.rs`: `s3_settings_without_addressing_style_default_to_auto`.
  - `tests/components/WebdavSyncSection.test.tsx`: `oss_preset_selects_virtual_addressing`.
  - Run `cargo test --lib s3`, `cargo test --lib settings`, `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**:
  - The settings field is additive (older builds ignore it and use today's rules).
  - Dotted AWS buckets now use path style, which AWS has announced it will deprecate but still serves. This is an
    assumption to re-check; it can only help, since those buckets fail today.
  - Changelog line through FU-40's Unreleased section.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the limitation and found the same backward-compat break in the proposed Auto rule ("keep the
    `.amazonaws.com` host"). Endpoint validation does not restrict the host, and today the host is ignored. So users who
    pasted a bucket URL (`https://mybucket.s3.us-east-1.amazonaws.com`) or the global `s3.amazonaws.com` with another
    region work today and would get `mybucket.mybucket.s3…` or a different host.
  - Auto now changes only `.amazonaws.com.cn` and dotted buckets; the literal host is honoured only in explicit
    Path/Virtual modes. Title changed to say so.
  - Both skeptics: the test at :665 does not need changing (matching region); added the mismatched-region and
    pasted-URL tests instead.
  - Corrected the dual-stack/FIPS claim (replaced, not broken).
  - OSS/COS virtual default kept: their documented endpoints are virtual-hosted, so it is safe regardless of their
    path-style policy (skeptic 2's concern was the unverified "requires").
  - Coordinate with FEUX-33 and FEUX-25, which restructure `WebdavSyncSection.tsx`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-32"></a>

### SYNC-32: Preserve the executable bit of skill files across sync and skill installs
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/webdav_sync/archive.rs, src-tauri/src/services/skill.rs
- **Problem**: skills often ship helper scripts (e.g. `scripts/run.sh`) that the agent may execute directly. The exec
  bit is dropped at every archive boundary:
  - Building `skills.zip`: `SimpleFileOptions::default().compression_method(Deflated).last_modified_time(DateTime::default())`
    (`webdav_sync/archive.rs:33-35`) sets no `unix_permissions`; zip 2.4.2 then records every file as 0644.
  - Restoring `skills.zip`: `fs::File::create(&out_path)` (:342) uses the default mode; `entry.unix_mode()` is ignored.
  - Installing from GitHub archives or a local ZIP: `extract_zip_archive` (`services/skill.rs:2660-2753`) also uses
    `fs::File::create(&outpath)` (:2743), although `git archive` zips record 0755 for executables.
  - `copy_dir_recursive` (`fs::copy`, :2755-2771) keeps modes, so only the archive paths lose them. A skill installed from
    GitHub, or arriving on a second device via sync, then fails with "Permission denied" when its script is run directly.
- **Proposed solution**:
  1. Zipping (unix): per file, read `metadata.permissions().mode()` and set
     `options.unix_permissions(if mode & 0o111 != 0 { 0o755 } else { 0o644 })`. Normalizing keeps the output
     deterministic and drops setuid/setgid/sticky bits. On Windows keep the default.
  2. A pure helper `fn normalized_exec_mode(unix_mode: Option<u32>) -> Option<u32>`: `Some(0o755)` when any exec bit is
     set, else `None`.
  3. Extracting (both `extract_skills_zip` and `extract_zip_archive`): after writing a file on unix, if the helper
     returns `Some(m)`, `fs::set_permissions(path, Permissions::from_mode(m))`. Never apply other bits.
  4. Share the helper and an `apply_exec_bit(path, unix_mode) -> io::Result<()>` (no-op on non-unix) between both
     modules.
- **Acceptance criteria**:
  - Zipping a tree with a 0755 `run.sh` and a 0644 `SKILL.md`, then restoring with `extract_skills_zip`, yields 0755 and
    0644.
  - A GitHub-style zip whose entry has unix mode 0o100755 extracts as 0755 via `extract_zip_archive`.
  - `normalized_exec_mode(Some(0o104755)) == Some(0o755)`, `normalized_exec_mode(Some(0o100644)) == None`,
    `normalized_exec_mode(None) == None`.
  - Zipping the same tree twice gives identical bytes; a tree without executables gives the same bytes as before this
    change.
- **Test plan**:
  - `#[cfg(unix)]` tests:
    - `archive.rs`: `skills_zip_roundtrip_preserves_exec_bit`, `skills_zip_is_deterministic_with_modes`;
    - `skill.rs`: `extract_zip_archive_preserves_exec_bit`.
  - Platform-independent: `exec_mode_helper_truth_table`.
  - Run `cargo test --lib webdav_sync::archive` and `cargo test --lib services::skill`.
- **Risks / compat**:
  - Archives produced on Windows still carry 0644 (documented mixed-OS limitation).
  - `skills.zip` bytes change once for trees with executables, which causes one extra upload.
- **Depends on**: SYNC-14 (and after SYNC-24, same function)
- **Review notes**:
  - Both skeptics confirmed it from the zip 2.4.2 sources.
  - Skeptic 1: the planned `extract_zip_archive_strips_setuid` test cannot be built, because the zip writer masks
    `unix_permissions(mode & 0o777)`. Replaced with a pure-helper truth table that covers the setuid input.
  - Skeptic 2 confirmed that `Some(0o644)` and `None` serialize identically, so archives without executables keep
    identical bytes; added as an acceptance check.
  - Impact depends on whether skills run scripts directly or through an interpreter. P2 kept because the fix is small
    and the failure mode is confusing.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-43"></a>

### FU-43: Map INVALID_SKILL_DIRECTORY to a localized skills error and guard that every backend skill error code is mapped
- **Origin**: follow-up FU-43
- **Type**: i18n
- **Priority**: P3
- **Effort**: S
- **Files**: src/lib/errors/skillErrorParser.ts, src-tauri/src/services/skill.rs, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/lib/skillErrorParser.test.ts
- **Problem**:
  - `services/skill.rs` emits `format_skill_error("INVALID_SKILL_DIRECTORY", ..)` at :907, :918 and :1023 (context key
    `directory`), and at :3093-3097 with a different key: `&[("zip", &zip_path.display().to_string())]`.
  - `getErrorI18nKey` (`src/lib/errors/skillErrorParser.ts:31-46`) has no entry for this code, so it falls back to
    `skills.error.unknownError`. The user sees "Unknown error" with no directory or zip named, through
    `describeSkillError` (`UnifiedSkillsPanel.tsx:139`) and the SkillsPage install.
  - The codes passed to `format_skill_error` today are ARCHIVE_TOO_LARGE, DOWNLOAD_FAILED, DOWNLOAD_TIMEOUT,
    EMPTY_ARCHIVE, INVALID_SKILL_DIRECTORY, NO_SKILLS_IN_ZIP, SKILL_DIRECTORY_CONFLICT, SKILL_DIR_NOT_FOUND and
    SKILL_NOT_FOUND; only INVALID_SKILL_DIRECTORY is unmapped. Nothing stops a new code from ending up the same way
    (SYNC-25 adds one).
- **Proposed solution**:
  - Use the `directory` context key at all four sites; the ZIP site passes the zip path as the value.
  - Add `INVALID_SKILL_DIRECTORY: "skills.error.invalidSkillDirectory"` ("Invalid skill directory: {{directory}}") in all
    4 locales.
  - Export the mapping (e.g. `SKILL_ERROR_I18N_KEYS`) and add a guard test that runs in the node environment
    (`// @vitest-environment node`). It walks every `*.rs` file under `src-tauri/src` with Node `fs`, extracts every code
    with `/format_skill_error\(\s*"([A-Z0-9_]+)"/g` (calls span lines, so `\s*` must match newlines), and asserts that
    each code is a key of the mapping.
- **Acceptance criteria**:
  - `formatSkillError('{"code":"INVALID_SKILL_DIRECTORY","context":{"directory":"../x"},"suggestion":"checkZipContent"}', t)`
    contains `../x` and not the unknown-error text.
  - The ZIP site uses `directory` (checked by grep: no `("zip",` context left in `skill.rs`).
  - The guard test finds at least the nine codes above and fails if any one is removed from the mapping.
  - localeParity and the used-key tests pass.
- **Test plan**:
  - Add to `tests/lib/skillErrorParser.test.ts` (or a sibling `skillErrorCodes.test.ts` that carries the node pragma):
    - `maps_invalid_skill_directory`
    - `every_backend_skill_error_code_is_mapped`
  - Run `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**: the guard reads Rust sources by a path relative to the repo root (resolve it from
  `process.cwd()`, which vitest sets to the root). DEVEX-22 moves DOM-free `tests/lib` files to the node environment;
  both changes are compatible.
- **Depends on**: none
- **Prior review notes**: every other code passed to `format_skill_error` is already mapped (verified again at
  8e8ebd9). This gap predates the last phase.
- **Review notes**:
  - Both skeptics confirmed it. Skeptic 2 suggested scanning all of `src-tauri/src` instead of two fixed files, so a
    call site in another module is caught, and using the node-environment pragma. I adopted both and made the regex
    multi-line safe (several call sites put the code on the next line).
  - SYNC-25 adds `SKILL_MIGRATION_CONFLICT`. Whichever of the two lands second must keep the guard green.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-40"></a>

### FU-40: Add release notes for the auto-sync guard and S3 key changes, and fix the auto-sync description in the user manual
- **Origin**: follow-up FU-40
- **Type**: docs
- **Priority**: P3
- **Effort**: S
- **Files**: CHANGELOG.md, docs/user-manual/en/1-getting-started/1.5-settings.md, docs/user-manual/zh/1-getting-started/1.5-settings.md, docs/user-manual/ja/1-getting-started/1.5-settings.md
- **Problem**:
  - `CHANGELOG.md:8`: the newest section is `## [3.17.0] - 2026-07-13`. There is no Unreleased section and no entry for
    the last phase's behaviour changes:
    - `upload_auto` refuses with `sync.remote_changed` (`webdav_sync.rs:87-120`, `s3_sync.rs:68-98`);
    - S3 keys are now SigV4-encoded (`s3.rs:61-74`, eba893f);
    - `.`/`..` segments are rejected (`settings.rs` `s3.path.dot_segment`);
    - a sync download keeps unmanaged and hidden skills (SYNC-09).
  - The user manual describes auto-sync wrongly. `1.5-settings.md:234` says "Enable automatic synchronization on a
    configurable interval", and :248 says "syncs the database to WebDAV at the configured interval". There is no
    interval setting: uploads are triggered by DB changes with a 1 s debounce and a 10 s maximum wait
    (`webdav_auto_sync.rs:15-16`, :43-56). The page also does not mention the remote-changed stop. zh and ja have the same
    text at the same lines.
- **Proposed solution**:
  - Add `## [Unreleased]` with:
    - (a) Changed: auto-upload checks the cloud copy before it pushes; it stops when another device changed it, and the
      user resolves this with a manual download or upload.
    - (b) Fixed: S3 object keys are encoded per SigV4. Profiles or roots with reserved characters, which previously
      failed with 403 or collided, work after one fresh upload.
    - (c) Changed: `.`/`..` segments in the S3 remote root/profile are rejected; rename them.
    - (d) Fixed: a sync download keeps unmanaged and hidden skills.
  - Rewrite the manual's Auto Sync row and section in en/zh/ja: change-triggered upload (about 1 s after the last change,
    at most 10 s), the remote-changed stop and how to resolve it.
- **Acceptance criteria**:
  - CHANGELOG.md has exactly one `## [Unreleased]` section above `[3.17.0]`, with (a)–(d).
  - The three `1.5-settings.md` files no longer describe a configured interval for auto sync
    (`rg -n -i "interval" docs/user-manual/*/1-getting-started/1.5-settings.md` has no hit in the auto-sync row or
    section).
  - They describe the remote-changed resolution. Docs only.
- **Test plan**: `pnpm format:check` (if prettier covers the changed markdown) and a review of the diff. No code change.
- **Risks / compat**: none. If the release process regenerates the CHANGELOG, the Unreleased entries are input for the
  release author.
- **Depends on**: none
- **Prior review notes**:
  - Correction kept: S3 setups with reserved characters never synced successfully before eba893f, so nothing that
    worked is lost; the affected users only need one fresh upload.
  - Dot-segment configs did work before and must be renamed.
- **Review notes**:
  - Both skeptics confirmed it. Skeptic 2 asked whether (d) is required, because the acceptance list said (a)–(c). It
    is now required. Both asked for the 10 s maximum wait in the manual text; added.
  - CHANGELOG ownership: the repo writes the CHANGELOG at release time (c154d30). This ticket creates the single
    `## [Unreleased]` section. Other tickets of the phase that add release notes (e.g. FEAT-11, SYNC-13, SYNC-31) append
    bullets to it instead of creating a second section; whoever merges second resolves the conflict by merging bullets.
  - The manual does not document S3 at all. Adding an S3 page is out of scope; the CHANGELOG carries (b) and (c).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-41"></a>

### FU-41: Serialize SkillService SSOT mutations (commands, profile apply, tray) with the shared sync lock
- **Origin**: follow-up FU-41
- **Type**: fix
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/commands/skill.rs, src-tauri/src/commands/profile.rs, src-tauri/src/tray.rs, src-tauri/src/services/sync_protocol.rs
- **Problem**:
  - `sync_protocol.rs:122-123` says: "The lock does not cover `SkillService` install/uninstall ... That gap is known and
    not handled here."
  - None of the SSOT-mutating entry points takes `sync_mutex()`:
    - commands/skill.rs `install_skill_unified` :52, `uninstall_skill_unified` :69, `restore_skill_backup` :77,
      `toggle_skill_app` :89, `import_skills_from_apps` :110, `update_skill` :148, `migrate_skill_storage` :162;
    - legacy `install_skill_for_app` :221 and `uninstall_skill_for_app` :275, and `install_skills_from_zip` :328;
    - profile apply → `SkillService::toggle_app` (`services/profile.rs:428`), reached from the `apply_profile` command
      (`commands/profile.rs:166`) **and** from the tray, which calls `ProfileService::apply` directly inside
      `spawn_blocking` (`tray.rs:474-481`).
  - A sync download swaps the SSOT by rename: `preserve_and_backup` (`webdav_sync/archive.rs:224-255`) reads the SSOT
    once (:240-250), then runs `rename(ssot, bak)` (:252-253). An install that lands inside that window is either lost
    (renamed into `bak`, then deleted) or leaves an SSOT holding only the new skill, which a later auto-upload would
    publish. The window is short, which is why this is P3.
- **Proposed solution** (after SYNC-28 has made the skill commands async and moved their work to the blocking pool):
  1. Wrap the service call of each SSOT-mutating skill command in `run_with_sync_lock(...)` (`sync_protocol.rs:137`):
     install (unified and legacy), install_from_zip, uninstall (unified and legacy), update (and SYNC-27's batch update
     if it has landed), restore, import, migrate and toggle.
     - Only the inner commands lock: `install_skill` (:211) delegates to `install_skill_for_app`, and `uninstall_skill`
       (:266) to `uninstall_skill_for_app`; the outer ones must not lock again (the tokio mutex is not re-entrant).
     - `install_skill_for_app` runs `discover_available` over all repos first; take the lock only around
       `service.install(..)`, not around discovery.
     - For install/update, the lock covers the download too; the 60 s timeout bounds the wait.
  2. `apply_profile` (`commands/profile.rs:160-175`) must not run `ProfileService::apply` on an async worker (its comment:
     `ProviderService::switch` uses `block_on`). Make the command `async` and run the apply as
     `run_with_sync_lock(run_blocking(move || ProfileService::apply(..)))`, resolving `AppState` from a cloned
     `AppHandle` inside the closure exactly as the tray does. Event emission and the proxy stop stay after the call.
  3. Tray: in `apply_profile_from_tray`'s blocking closure, take `sync_protocol::sync_mutex().blocking_lock()` before
     `ProfileService::apply` (allowed: a `spawn_blocking` thread is not an async context).
  4. `services/skill.rs` and `services/profile.rs` never lock; only entry points do.
  5. Replace the "known gap" paragraph with what is now covered, and document the residual: read-only paths
    (`scan_unmanaged`, `check_updates`) and `get_ssot_dir`'s `create_dir_all` (`skill.rs:802-815`) still run unlocked.
- **Acceptance criteria**:
  - `#[tokio::test]`: while the test holds `sync_mutex()`, the extracted inner fns of the uninstall and install-from-zip
    commands do not complete (checked with a short `tokio::time::timeout`), and they complete after the guard drops
    (same pattern as `shared_lock_serializes_webdav_and_s3_operations`, `sync_protocol.rs:608`).
  - Every SSOT-mutating skill command, `apply_profile` and the tray apply take the lock exactly once (code review plus
    a grep for `run_with_sync_lock`/`blocking_lock` in the three files).
  - No function in `services/skill.rs` or `services/profile.rs` locks; the doc comment describes the remaining unlocked
    read paths.
  - `cargo clippy --all-targets -- -D warnings` is clean.
- **Test plan**:
  - Add `skill_commands_wait_for_sync_lock` in `commands/skill.rs` tests. Extract a testable inner fn per command
    (taking `Arc<Database>` instead of `State`).
  - Run `cargo test --lib commands::skill`, `cargo test --lib sync_protocol`, `cargo test --test skill_sync` and clippy.
- **Risks / compat**:
  - Command names and arguments are unchanged; sync → async is transparent to `invoke`.
  - A long install or update delays a sync (and vice versa); acceptable.
  - Profile apply now waits for a running sync instead of racing it.
- **Depends on**: SYNC-28
- **Prior review notes**:
  - Only outermost entry points take the lock (see the `sync_mutex` doc, :124-127). Locking inside services would
    deadlock nested calls.
  - Profile apply must lock at its entry points.
- **Review notes**:
  - Skeptic 2 found three gaps, all fixed above: (1) the tray applies profiles without the command (`tray.rs:474-481`);
    (2) the legacy wrappers delegate, so only the inner commands may lock; (3) holding the lock across
    `discover_available` would delay syncs needlessly. Skeptic 2 also asked to document the remaining read-path race
    instead of claiming the gap is closed.
  - I split the "move off the main thread" part out to SYNC-28, which owns it. Tauri 2 runs non-async commands on the
    main thread, so the conversion is a responsiveness fix in its own right. This ticket now only adds the lock and
    depends on SYNC-28.
  - Do not keep `apply_profile` synchronous and call `blocking_lock()` in it: it would freeze the main thread for the
    whole duration of a running sync download.
  - FEAT-11 (Gemini profiles) edits `commands/profile.rs` and `tray.rs`; rebase whichever lands second.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-44"></a>

### FU-44: Fix the deep-link manual's MCP and prompt examples, document the import rules, and test the examples
- **Origin**: follow-up FU-44
- **Type**: docs
- **Priority**: P3
- **Effort**: S
- **Files**: docs/user-manual/en/5-faq/5.3-deeplink.md, docs/user-manual/zh/5-faq/5.3-deeplink.md, docs/user-manual/ja/5-faq/5.3-deeplink.md, src-tauri/src/lib.rs, src-tauri/tests/deeplink_import.rs
- **Problem**:
  - The MCP examples (`5.3-deeplink.md:110` and :234, in all three locales) pass `config` as URL-encoded raw JSON
    `{"command":"uvx",...}` without the `mcpServers` wrapper, plus a `name` the MCP parser ignores. But
    `deeplink/mcp.rs:93-99` base64-decodes `config` (`deeplink/utils.rs:30-80` accepts only base64: standard or URL-safe,
    with or without padding), and :108-114 require an `mcpServers` object.
  - The prompt example (:116) passes `content` as URL-encoded text, while `deeplink/prompt.rs:47` base64-decodes it.
  - The parameter tables (:76 prompt `content`, :83 MCP `config` "JSON format", :84 `enabled`) do not mention base64 or
    the SYNC-07 rule: `enabled=false` stores new servers with every app off (`deeplink/mcp.rs:122`).
  - The provider table lists `configUrl` (:60) as "Remote configuration URL", but import rejects it:
    `"Remote config URL is not yet supported"` (`deeplink/provider.rs:594-598`).
- **Proposed solution**:
  - Replace the examples with URL-safe, unpadded base64 (no `+`, `/` or `=`, so no extra escaping) of
    `{"mcpServers":{"fetch":{"command":"uvx","args":["mcp-server-fetch"]}}}` and of the prompt text, and drop `name` from
    the MCP examples.
  - Document:
    - the `config`/`content` encoding (base64, standard or URL-safe; escape `+`/`/`/`=` if standard base64 is used);
    - the MCP `enabled` rules (false = store only; missing = enable for the listed apps);
    - that invalid ids or specs are reported per server (`failed`).
  - Mark `configUrl` as "not supported yet". Update en, zh and ja.
  - Re-export `import_mcp_from_deeplink` and `import_prompt_from_deeplink` from `lib.rs` next to
    `import_provider_from_deeplink` (:49), so the integration test can call them.
- **Acceptance criteria**:
  - `tests/deeplink_import.rs` reads the en manual with
    `include_str!("../../docs/user-manual/en/5-faq/5.3-deeplink.md")`, extracts every `ccswitch://v1/import?resource=mcp…`
    and `…resource=prompt…` example line, and imports each successfully (test home with `~/.claude/` pre-created, because
    `should_sync_claude_mcp` gates on it). The MCP import creates the `fetch` server.
  - The rows state the encoding, the `enabled` rules and the `configUrl` status in all three languages.
- **Test plan**:
  - Add `manual_mcp_examples_import` and `manual_prompt_example_imports` to `tests/deeplink_import.rs`, using the existing
    `support` helpers (`lock_test_mutex`, `reset_test_fs`, `ensure_test_home`).
  - Run `cargo test --test deeplink_import`.
- **Risks / compat**: docs, a test and two additive re-exports. FEAT-14 refactors the body of
  `import_mcp_from_deeplink` into a shared helper but keeps the function; no conflict.
- **Depends on**: none
- **Prior review notes**:
  - The `name` param is ignored for mcp (`parser.rs` sets `name: None`).
  - Invalid ids or specs are reported in `failed`.
- **Review notes**:
  - Skeptic 2 found the test-plan flaw: `mod deeplink` is private (`lib.rs:13`) and `lib.rs:49` re-exports only the
    provider import, so the integration test could not reach the MCP and prompt importers. I added the re-exports to the
    solution and `lib.rs` to Files.
  - I made the test read the manual itself, so it guards the docs against drifting again, and switched the examples to
    URL-safe base64, which `decode_base64_param` accepts and which needs no percent-escaping.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-45"></a>

### FU-45: Merge the WebDAV and S3 auto-sync workers into one generic worker
- **Origin**: follow-up FU-45
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/services/auto_sync.rs (new), src-tauri/src/services/webdav_auto_sync.rs, src-tauri/src/services/s3_auto_sync.rs, src-tauri/src/services/mod.rs
- **Problem**:
  - `services/webdav_auto_sync.rs` and `s3_auto_sync.rs` are both 286 lines. After normalising the transport names they
    differ in exactly three lines: the import alias (:12) and the two call sites (:120, :127).
  - Both define the same functions at the same lines: `should_trigger_for_table` :43, `auto_sync_wait_duration` :65,
    `persist_auto_sync_error` :82, `emit_auto_sync_status_updated` :88, `run_auto_sync_upload` :106,
    `notify_db_changed` :150, `start_worker` :163, `run_worker_loop` :179, plus the suppression guard (:19-41).
  - Every fix must be made twice; the SYNC-08 review fix 7ba75af was applied to both.
  - **Risk**: the copies drift apart (lock ordering, error persistence, FU-10's payload).
- **Proposed solution**:
  - Add `services/auto_sync.rs` with an `AutoSyncTransport` trait: event name, log tag, settings load and status
    persistence, enabled check, `upload_auto`, and per-transport statics exposed as functions
    (`fn change_tx() -> &'static OnceLock<Sender<String>>`, `fn suppress_depth() -> &'static AtomicUsize`), because a
    generic function cannot own per-instantiation statics.
  - Add one generic `run_worker_loop::<T>`, `start_worker::<T>`, `notify_db_changed::<T>` and the suppression guard.
  - Keep the current public functions as thin wrappers, so `database/mod.rs:96-97`, `lib.rs` and the command-side
    suppression guards (`commands/webdav_sync.rs:129`, `commands/s3_sync.rs:121`) are unchanged.
  - Move the existing worker tests into the shared module and run them for both transports.
- **Acceptance criteria**:
  - The existing auto-sync tests pass and run for both transports.
  - Each transport file shrinks to under ~60 lines once the tests live in the shared module.
  - Suppression stays per transport: a test shows that suppressing WebDAV (a WebDAV download) still lets an S3 change
    signal through (the mirroring behaviour), and vice versa.
  - The emitted event names stay `webdav-sync-status-updated` / `s3-sync-status-updated`.
  - `cargo clippy --all-targets -- -D warnings` is clean.
- **Test plan**:
  - Parameterize the existing tests over both transports via the trait; add `suppression_is_per_transport`.
  - Run `cargo test --lib auto_sync`.
- **Risks / compat**:
  - Pure refactor; no persisted data or event changes.
  - SYNC-33 covers the separate upload orchestration; the two can land in either order.
- **Depends on**: none (land before FU-10 if they share a batch)
- **Prior review notes**:
  - Deferred until SYNC-08 and SYNC-15 had landed, which they now have.
  - Optional: move the command helpers (`persist_sync_error` :14, `require_enabled_*`, `map_sync_result`) into
    `commands/sync_common.rs`.
- **Review notes**:
  - Both skeptics confirmed it with a normalised diff (three differing lines). Skeptic 2's implementation notes are now
    part of the solution: per-transport statics behind trait functions, the mirroring test, and moving the tests so the
    line target is reachable.
  - If FU-10 has landed, its `auto_status_payload` helper moves into the shared worker unchanged; if not, FU-10 then
    edits only the shared worker.
  - Keep the optional command-helper move out unless it stays small; it is not required for acceptance.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-17"></a>

### SYNC-17: Keep user-renamed DB backups out of automatic rotation and mark them in the list
- **Origin**: backlog SYNC-17
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/database/backup.rs, src/lib/api/settings.ts, src/components/settings/BackupListSection.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json
- **Problem**:
  - `cleanup_db_backups(dir, protect)` (`database/backup.rs:532-570`) counts every file with extension `db` (:536-543)
    and deletes the oldest by mtime beyond `effective_backup_retain_count()`.
  - `rename_backup` (:915-975) keeps the `.db` extension (`format!("{name_part}.db")` :954). A backup the user renamed to
    label it (e.g. `before-upgrade.db`) therefore uses up a retention slot and is deleted once it is the oldest.
  - The only producer of `.db` files in `backups/` is `backup_database_file_protecting`:
    `format!("db_backup_{}", Local::now().format("%Y%m%d_%H%M%S"))` (:469), plus a `_N` suffix from
    `create_owner_only_backup_file` (:502-527). Restore safety backups (:813) use the same producer.
  - No UI text promises either behaviour.
- **Proposed solution**:
  1. Split `cleanup_db_backups` into
     `fn cleanup_db_backups_with_retain(dir: &Path, retain: usize, protect: &[&Path]) -> Result<(), AppError>`. The
     existing function reads the setting and delegates.
  2. Only names matching `^db_backup_\d{8}_\d{6}(_\d+)?\.db$` (a small hand-written matcher; no new crate) are counted and
     rotated. Other `.db` files are never auto-deleted.
  3. `BackupEntry` (:109-115) gains `is_auto: bool` (additive; serialized as `isAuto`). In `src/lib/api/settings.ts:347-351`
     add `isAuto?: boolean`.
  4. `BackupListSection`:
     - a hint under the retention selector (around :229): `settings.backupManager.renamedKeptHint` ("Renamed backups are
       kept until you delete them and don't count toward the limit.");
     - a small "Kept" badge (`settings.backupManager.keptBadge`) on rows with `isAuto === false`.

     Both keys in en/zh/zh-TW/ja.
- **Acceptance criteria**:
  - With retain=2, `keep-me.db` and five auto backups with distinct mtimes: after cleanup, `keep-me.db` and the two
    newest auto backups remain.
  - `protect` paths are never deleted.
  - `list_backups` returns `isAuto: false` for `keep-me.db` and `true` for `db_backup_20260101_120000.db` and
    `db_backup_20260101_120000_3.db`.
  - The badge renders only for non-auto rows; the keys exist in all four locales; `pnpm typecheck` passes.
- **Test plan**:
  - Pure tempdir tests in `backup.rs`:
    - `rotation_ignores_renamed_backups`
    - `rotation_respects_protect_list`
    - `auto_backup_name_pattern_matches_suffixed_names`
  - Vitest: extend the existing backup list test (or `tests/components/BackupListSection.test.tsx` if DATA-21/33 created
    it): `renamed_backup_shows_kept_badge`.
  - Run `cargo test --lib database::backup`, `pnpm typecheck` and `pnpm test:unit` (localeParity).
- **Risks / compat**:
  - Renamed backups accumulate until the user deletes them; the hint and badge say so.
  - Renaming a file into the auto pattern makes it rotatable again.
  - `periodic_backup_if_needed` (:383-415) also sees renamed files' mtimes. This is harmless, because rename keeps the
    mtime.
  - The git history is squashed, so it cannot be proven that older releases never wrote other `.db` names into
    `backups/`. Any such file would now be kept forever instead of rotated; the user can delete it from the list.
- **Depends on**: none (DATA-01's `protect` parameter has landed)
- **Prior review notes**:
  - "Users rename to protect" is a product assumption, so this is typed as a feature, with UI text that documents the
    behaviour.
  - Extend DATA-01's `protect` path. Do not add a second rotation function.
- **Review notes**:
  - Skeptic 1 confirmed the behaviour and pointed out that the proposed `isAuto` field was never read by the proposed
    UI. I made it drive a per-row "Kept" badge instead of dropping it. I also added the legacy-name risk.
  - Coordination: DATA-23 adds a filename-validation helper used by `rename_backup`, and DATA-21/DATA-33 edit
    `BackupListSection.tsx` and `list_backups`. Batch this ticket with them (or after them) and rebase on their helpers.
    Do not duplicate the name validation.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-27"></a>

### SYNC-27: Update several skills from the same repo with one archive download
- **Origin**: new
- **Type**: perf
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/services/skill.rs, src-tauri/src/commands/skill.rs, src-tauri/src/lib.rs, src/lib/api/skills.ts, src/hooks/useSkills.ts, src/components/skills/UnifiedSkillsPanel.tsx, tests/components/UnifiedSkillsPanel.test.tsx
- **Problem**:
  - "Update all" (`UnifiedSkillsPanel.tsx:270-290`) calls `updateSkillMutation.mutateAsync(update.id)` once per skill,
    in sequence.
  - Each call to `update_skill` (`services/skill.rs:1317-1440`) downloads and extracts the whole repo archive again
    (`self.download_repo(&repo)` inside a 60 s timeout, :1337-1357).
  - Updating k skills from one collection repo costs k full downloads and extractions.
  - `check_updates` already groups by `(owner, name, branch)` and downloads each repo once (:1207-1222), so the
    update path is the odd one out.
- **Proposed solution**:
  1. Extract `fn apply_update_from_tree(db, skill: &InstalledSkill, repo_root: &Path, repo: &SkillRepo, used_branch: &str) -> Result<InstalledSkill>`
     from `update_skill` (:1358-1440): scan/match, backup, swap, hash, save, sync. `update_skill` calls it.
  2. Extract the grouping key into `fn repo_group_key(skill) -> Option<(String, String, String)>` (with the `None`
     branch → `"main"` default, :1215) and use it in both `check_updates` and the batch.
  3. Add `pub async fn update_skills(&self, db, ids: &[String]) -> Vec<SkillBatchUpdateResult>`:
     - dedupe the ids; unknown ids and skills without a repo get a per-id error;
     - per group, one `download_repo` with the existing 60 s timeout; then `apply_update_from_tree` for each skill;
     - per-skill errors, and a group's download error applied to every id in that group, go into
       `SkillBatchUpdateResult { id, skill: Option<InstalledSkill>, error: Option<String> }` (camelCase serde). The
       error string is the raw `e.to_string()`, so the `format_skill_error` JSON still reaches `describeSkillError`.
     - Test seam: `update_skills_with(db, ids, download: impl Fn(&SkillRepo) -> Fut)`; `update_skills` passes
       `download_repo`.
  4. New async Tauri command `update_skills_batch(ids: Vec<String>)`, registered in `lib.rs`. `update_skill` stays.
  5. Frontend:
     - `skillsApi.updateBatch(ids)` and a `useUpdateSkillsBatch` hook that applies every returned skill to the
       `["skills","installed"]` cache and removes the updated ids from `["skills","updates"]`, as `useUpdateSkill` does
       (`useSkills.ts:310-330`);
     - `handleUpdateAll` makes one call: one success toast with the count, and one error toast per failed skill
       (`${name}: ${describeSkillError(error)}`, as today).
- **Acceptance criteria**:
  - A lib unit test with a pre-extracted fake repo tree (no network) and a counting downloader updates two skills from
    the same repo with one download call; both rows get the new `content_hash`.
  - One failing skill in a group does not stop the others; a failing download marks every id in its group.
  - Grouping matches `check_updates` (a skill with `repo_branch: None` groups with `main`).
  - RTL: "Update all" with 3 updates calls `updateBatch` once with 3 ids and never calls the single update.
- **Test plan**:
  - `services/skill.rs` unit tests (`TestHome`, serial):
    - `apply_update_from_tree_updates_hash_and_files`
    - `update_skills_downloads_each_repo_once`
    - `update_skills_reports_per_skill_errors`
  - `tests/components/UnifiedSkillsPanel.test.tsx`: `update_all_uses_batch_command`.
  - Run `cargo test --lib services::skill`, `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**:
  - The command is additive; the old command stays.
  - Error text per skill is unchanged.
- **Depends on**: SYNC-16 (`DownloadedRepo` guard and swap helper)
- **Review notes**:
  - Both skeptics confirmed it. Value is moderate (only on an explicit "Update all" with several skills from one repo),
    so I lowered P2 to P3.
  - Adopted: an identical grouping key (shared helper), raw error JSON per skill, and the downloader seam budgeted in M.
  - Ordering: SYNC-30 also edits `handleUpdateAll` (adds a confirmation). Land SYNC-27 first; SYNC-30 then adds its
    confirm before the single batch call.
  - If FU-41 has landed, the new command takes the sync lock like `update_skill`; if FU-41 lands later, it must include
    `update_skills_batch` in its list.
  - If SYNC-28 has landed, `apply_update_from_tree` runs inside its blocking helper.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="sync-34"></a>

### SYNC-34: Replace the six copy-pasted MCP import wrappers with one generic path that skips no-op writes
- **Origin**: new
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/services/mcp.rs
- **Problem**:
  - `McpService::import_from_claude/codex/gemini/grokbuild/opencode/hermes` (`services/mcp.rs:299`, :337, :375, :413,
    :439, :477) repeat the same 25–40 lines and differ only in the importer and the flag they set
    (`merged.apps.claude = true;` :316, and so on).
  - Each one calls `state.db.save_mcp_server(&to_save)?` (an `INSERT OR REPLACE`, `database/dao/mcp.rs:72-99`) for
    **every** imported server, even when the existing row already has that app enabled.
  - Every save fires the SQLite update hook (`database/mod.rs:92-101`) → `notify_db_changed("mcp_servers")`. A no-change
    "Import from apps" (`commands/mcp.rs:199-200`) therefore still rewrites N rows and triggers one debounced
    auto-upload. The startup import runs only when the MCP table is empty (`lib.rs:777`), so the cost is limited to the
    manual button.
  - The main cost is maintenance: a seventh app, or a change to the merge rule, has to be copied six times.
- **Proposed solution**:
  1. Add a pure function
     `fn merge_imported(existing: &IndexMap<String, McpServer>, imported: impl IntoIterator<Item = McpServer>, app: &AppType) -> (Vec<McpServer>, usize)`.
     It returns only the rows that change and the count of new servers:
     - new servers;
     - existing rows that gain the `app` flag (only the flag; spec and other fields are not overwritten, as today).
  2. Add `fn import_from_app(state, app: AppType, importer: fn(&mut MultiAppConfig) -> Result<usize, AppError>) -> Result<usize, AppError>`.
     It runs the importer into a temp config (keeping the `count > 0` gate), merges, and saves only the changed rows.
  3. The six public methods become one-line wrappers with unchanged signatures and return values.
     `import_from_all_apps` (:520-551) and the `lib.rs` re-exports are unchanged.
- **Acceptance criteria**:
  - Unit tests of `merge_imported`:
    - a new server is returned and counted;
    - an existing server without the flag is returned with only the flag added (spec unchanged) and not counted;
    - an existing server with the flag is not returned.
  - Running `import_from_claude` twice on an unchanged `~/.claude.json` performs no DB write the second time: SQLite
    `total_changes()` on `db.conn` (`pub(crate)`) is the same before and after the second call.
  - All existing import tests in `tests/mcp_commands.rs` pass.
- **Test plan**:
  - Lib unit tests in `services/mcp.rs` (test home helper, serial):
    - `merge_imported_new_server`
    - `merge_imported_sets_flag_on_existing`
    - `merge_imported_skips_unchanged`
    - `import_twice_does_not_write_rows`
  - Run `cargo test --lib services::mcp` and `cargo test --test mcp_commands`.
- **Risks / compat**:
  - Return values (new-server counts) and merge semantics are unchanged.
  - SHELL-18 (startup imports in `lib.rs`) calls these wrappers; their signatures stay.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the duplication. Both rejected the planned "no write" check: `mcp_servers` has no
    `updated_at`, an identical REPLACE leaves the row equal, and a `#[cfg(test)]` counter is invisible to
    `tests/mcp_commands.rs`. The check now uses `total_changes()` in a lib unit test, so `tests/mcp_commands.rs` left
    Files.
  - Toned down the perf claim (manual button only) and dropped "Grok Build drifted": it only lacks comments and moves
    instead of cloning.
  - `services/mcp.rs` is also edited by SYNC-13 and SYNC-22, in different functions; batch them together or in
    sequence.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="shell-31"></a>

### SHELL-31: Treat a non-directory data-dir override as missing at startup, and validate changed overrides when they are saved
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: M
- **Files**: src-tauri/src/app_store.rs, src-tauri/src/commands/settings.rs, src/hooks/useSettings.ts, src/utils/appConfigDirError.ts (new), src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/hooks/useSettings.test.tsx, tests/utils/appConfigDirError.test.ts (new)
- **Problem**:
  - **Startup crash with a file path.** `lookup_stored_app_config_dir` calls `classify_override(.., |p| p.exists())` (`app_store.rs:121-137`), so an override that points at a regular file counts as `Available`. The session dir is then set to it. The log plugin runs `fs::create_dir_all(<file>/logs)?` (tauri-plugin-log 2.8.0 `src/lib.rs:613-616`), and `app.handle().plugin(...)?` (`lib.rs:350-366`) propagates the error out of `setup`. `builder.build(..).expect("error while running tauri application")` (`lib.rs:1582-1584`) then panics. The app cannot start, and the user never sees SHELL-08's dialog, which offers "Use default".
  - **No validation at save time.** The data-dir field is free text (`DirectorySettings.tsx:59-65`), and `set_app_config_dir_to_store` (`app_store.rs:142-172`) stores any trimmed string. A relative path (`resolve_path_in`, `:181-194`, expands only `~`) resolves against the next launch's cwd (`/` from Finder, the install dir from Explorer). A mistyped path is only reported at the next start, by the "Data Directory Unavailable" dialog.
  - **Constraint.** The stored raw value round-trips through the form, and `saveSettings` calls `setAppConfigDirOverride(sanitizedAppDir ?? null)` on **every** Advanced save (`useSettings.ts:319`). That is deliberate (`app_store.rs:93-96`: keep an override while its drive is unmounted), and `tests/hooks/useSettings.test.tsx:308-343` relies on it. Validation must not block saving an unchanged override.
- **Proposed solution**:
  1. `app_store.rs`: `lookup_stored_app_config_dir` passes `|p| p.is_dir()` (follows symlinks), so a stored file path classifies as `Missing` and the SHELL-08 dialog handles it.
  2. Add a pure `pub(crate) fn validate_app_config_dir_input(raw: &str, home: Option<&Path>, is_dir: impl Fn(&Path) -> bool, exists: impl Fn(&Path) -> bool) -> Result<ValidatedDir, AppConfigDirInputError>`, which runs after `~` expansion via `resolve_path_in`:
     - The path must be absolute (`Relative`).
     - An existing non-directory is rejected (`NotDirectory`).
     - A missing path is accepted only if its parent is a directory (`ValidatedDir { path, create: true }`); otherwise `ParentMissing`.
  3. `commands/settings.rs::set_app_config_dir_override`: read the stored raw value (`read_stored_app_config_dir`). Validate **only if** the new trimmed value is non-empty **and differs** from the stored raw value. When `create` is set, create the leaf dir. On error, return `APP_CONFIG_DIR_INVALID:{code}` (`relative` | `not_directory` | `parent_missing`). An unchanged value, an empty value and None behave exactly as today. Keep `set_app_config_dir_to_store` a pure persister. Put the "changed?" decision in a pure helper as well: `fn needs_validation(new: Option<&str>, stored: Option<&str>) -> bool`.
  4. Frontend:
     - Add `formatAppConfigDirError(t, error): string | null` in `src/utils/appConfigDirError.ts`. It maps the code prefix to `settings.appConfigDirInvalid.{relative,notDirectory,parentMissing}` (4 locales) and returns null for other errors.
     - In `saveSettings`, wrap the existing `setAppConfigDirOverride` call (same position, after `saveMutation`) so that a mapped error shows `toast.error(mapped)` and rethrows. The catch must not also show the generic `settingsSaveFailed` toast for this error, and `setRequiresRestart` must not be set.
     - **Do not reorder** the calls.
- **Acceptance criteria**:
  - A stored override that is a regular file leads to the missing-dir dialog at startup instead of a panic (`classify_override` test with an `is_dir` closure).
  - Saving a **changed** value of `relative/dir`, an existing file or `/no/such/parent/x` fails with the localised reason and stores nothing.
  - Saving a changed `/existing-parent/new` creates the dir and stores it.
  - Re-saving Advanced settings with an **unchanged** stored override that is relative or points at an unmounted drive still succeeds and calls `setAppConfigDirOverride` with the same value. No migration.
  - Partial-failure semantics are unchanged: settings are saved, the override is rejected, and the existing test at `useSettings.test.tsx:577-594` passes unmodified.
- **Test plan**:
  - Rust (`app_store.rs` tests): `validate_rejects_relative_path`, `validate_expands_tilde_then_accepts`, `validate_rejects_existing_file`, `validate_accepts_missing_leaf_with_existing_parent`, `validate_rejects_missing_parent` (closures, no fs), `classify_override_treats_file_as_missing`, and `needs_validation_only_for_changed_non_empty_values`.
  - Vitest:
    - `tests/utils/appConfigDirError.test.ts`: maps the three codes and returns null for unrelated errors.
    - `tests/hooks/useSettings.test.tsx`: `shows localized error when a changed app config dir is invalid` (`setAppConfigDirOverride` rejects with `APP_CONFIG_DIR_INVALID:relative`; assert the localized toast and no restart flag).
    - `unchanged override is still written back` (keep the existing `:308-343` test green).
  - `cargo test --lib app_store`, `cargo test --lib commands::settings`, `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**:
  - The stored value format is unchanged. Existing values, including relative ones, are still read and written back unchanged.
  - Pointing a *new* value at a not-yet-mounted drive is now rejected at save time; the SHELL-08 dialog still handles a previously valid dir that later goes missing.
  - Creating the leaf directory at save time is a new side effect, limited to a parent that already exists.
  - On Windows, `Path::is_absolute` rejects root-relative `\foo` and accepts UNC paths, which is correct.
  - The missing-dir dialog's wording ("unavailable") also fits the file case.
- **Depends on**: none
- **Review notes**:
  - Both skeptics found that the original plan regresses. It validated on every save and moved the call before `saveMutation`, so users with an unmounted-drive or legacy relative override could no longer save any Advanced setting. The reorder also flipped partial-failure semantics and broke `useSettings.test.tsx:577-594`.
  - The editor made the changes listed above: validate only changed values, in the backend command, against the stored raw value; keep the call order; add `needs_validation`.
  - Skeptic 2 showed the file case panics at startup. The `is_dir` change is therefore the most valuable part; land it even if the rest slips.
  - Effort raised to M, and `commands/settings.rs` added to Files.
  - Do not validate in `lookup_stored_app_config_dir` beyond `is_dir`. Do not auto-migrate relative values.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-36"></a>

### FU-36: Queue deep-link parse errors so the error toast survives cold start and lightweight mode, and drop the raw URL from the deeplink-error payload
- **Origin**: follow-up FU-36
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/deeplink/pending.rs, src-tauri/src/lib.rs, src-tauri/src/commands/deeplink.rs, src/lib/api/deeplink.ts, src/components/DeepLinkImportDialog.tsx, tests/components/DeepLinkImportDialog.test.tsx
- **Problem**:
  - On a parse error, `handle_deeplink_url` only emits a fire-and-forget event carrying the raw URL (`lib.rs:137-151`): `{"url": url_str, "error": e.to_string()}`. Nothing is queued. `deeplink/pending.rs` holds only `DeepLinkImportRequest` (`MAX_PENDING = 5`, `push_pending`/`drain_pending` at `:52-61`).
  - Three paths emit before `DeepLinkImportDialog` registers its listener (`DeepLinkImportDialog.tsx:146-152`): the cold-start pickup at the end of setup (`lib.rs:1227-1252`), the lightweight-mode single-instance path (`lib.rs:236-247`) and `on_open_url` (`lib.rs:888-911`). The mount-time drain (`:155-159`) pulls only import requests. The result: a malformed link that starts the app shows the window and nothing else.
  - The listener logs the raw URL (`console.error("Deep link error:", event.payload)`), and the `DeeplinkError` type carries `url` (`:23-26`). SHELL-02 redacted every Rust log line, and links can contain an `apiKey`.
- **Proposed solution**:
  1. `deeplink/pending.rs`: add a second bounded (5), poison-tolerant FIFO of error strings with `push_pending_error` / `drain_pending_errors`, reusing `PendingQueue`.
  2. In the Err arm, push `e.to_string()` before emitting. Parser errors do not embed the full URL. Emit `deeplink-error` with `{ "error": ... }` only.
  3. Add `#[tauri::command] take_pending_deeplink_errors() -> Vec<String>`, register it, and wrap it as `deeplinkApi.takePendingDeeplinkErrors()`.
  4. `DeepLinkImportDialog`: treat `deeplink-error` as a signal only. Drain errors when it fires, and once after both `listen()` calls resolve. Show one `toast.error(t("deeplink.parseError"))` per drained error, log only the error text, and remove `url` from `DeeplinkError`.
- **Acceptance criteria**:
  - Rust: the error queue drains FIFO exactly once and holds at most 5 entries (the oldest is dropped).
  - Vitest: mounting with a queued error shows the parseError toast once. An event plus a mount-time drain for the same error shows exactly one toast.
  - `grep -n '"url": url_str' src-tauri/src/lib.rs` returns nothing.
- **Test plan**:
  - `deeplink/pending.rs` tests: `pending_errors_drain_fifo_once`, `pending_errors_are_bounded`.
  - Extend `tests/components/DeepLinkImportDialog.test.tsx` with `shows queued parse error on mount` and `does not double-toast when event and drain race`.
  - Run `cargo test --lib deeplink`, `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**: The only addition is a new command name. The `deeplink-error` payload loses `url`, and this dialog is its only consumer.
- **Depends on**: none
- **Prior review notes**: This is the SHELL-01 gap on the error path. The error strings from `deeplink/parser.rs` are safe to queue, because they contain no full URL.
- **Review notes**: Skeptic 2 confirmed that the strings from `deeplink/parser.rs:17-45` and `deeplink/utils.rs:10-22` hold only field names, scheme, version and path. Only `ccswitch://` strings reach the parser (`lib.rs:111-113`), so other argv entries cannot fill the queue.
  - Pitfall: the drain is the single source of toasts. The event handler must not toast `event.payload.error` itself, or the race test fails.
  - Make sure `deeplink.parseError` exists in all four locales. Add it if it is missing.
- **Verdict**: ACCEPT

---

<a id="shell-11"></a>

### SHELL-11: Route every tray rebuild through one coalesced, off-async-worker refresh_tray_menu
- **Origin**: backlog SHELL-11
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/tray.rs, src-tauri/src/lib.rs, src-tauri/src/proxy/failover_switch.rs, src-tauri/src/commands/failover.rs
- **Problem**:
  - **Inline copies.** `tray::refresh_tray_menu` (`tray.rs:858-870`) already serves 6 callers: `lightweight.rs:28,53,93`, `tray.rs:470,515` and `commands/profile.rs:92`. Four inline copies of `create_tray_menu` + `tray_by_id` + `set_menu` remain, each with different error handling:
    - `lib.rs:180-200` (`update_tray_menu` command)
    - `tray.rs:561-566` (`handle_provider_click`, `let _ = tray.set_menu(...)`)
    - `proxy/failover_switch.rs:126-132`
    - `commands/failover.rs:174-179`
  - **Blocking work on tokio workers.** `create_tray_menu` runs `futures::executor::block_on` (`tray.rs:625`, `:662`). Tauri 2.10.3's `run_item_main_thread!` blocks on `rx.recv()` for every menu item built off the main thread. The async `update_tray_menu` command and the failover task spawned at `proxy/forwarder.rs:421` call it directly on tokio workers.
  - **Redundant rebuilds.** The frontend calls `providersApi.updateTrayMenu()` after most mutations (10 call sites in `useDragSort.ts`, `useSettings.ts`, `useProviderActions.ts`, `App.tsx`, `lib/query/mutations.ts` and `lib/query/profiles.ts`). It never reads the returned boolean. Bursts rebuild the whole menu several times.
- **Proposed solution**:
  1. In `tray.rs`, add `struct RebuildCoalescer { scheduled: AtomicBool }` with `fn try_schedule(&self) -> bool` (`!swap(true, AcqRel)`) and `fn begin_run(&self)`. `begin_run` does `store(false, Release)` **before** reading state, so a request that arrives mid-rebuild schedules another pass. Add `static TRAY_MENU_REBUILD: RebuildCoalescer`.
  2. `refresh_tray_menu(app)`: if `TRAY_MENU_REBUILD.try_schedule()`, run `tauri::async_runtime::spawn_blocking` → sleep 50 ms → `begin_run()` → `create_tray_menu` (log `Err`) → `tray_by_id(TRAY_ID)` → `set_menu` (log `Err`).
  3. Replace the four inline copies with `crate::tray::refresh_tray_menu(app)`. `update_tray_menu` becomes `refresh_tray_menu(&app); Ok(app.tray_by_id(tray::TRAY_ID).is_some())`; its name, arguments and return type are unchanged.
  4. Rename the existing **label** coalescer `TRAY_REBUILD_SCHEDULED` (`tray.rs:963-978`, used by `schedule_tray_refresh`) to `TRAY_LABEL_UPDATE_SCHEDULED`. Do not reuse it for menu rebuilds.
- **Acceptance criteria**:
  - `grep -rn "set_menu(" src-tauri/src` hits only the `refresh_tray_menu` worker.
  - `grep -rn "create_tray_menu(" src-tauri/src` hits only the definition, the initial tray build in setup (`lib.rs:915`) and the worker.
  - The `update_tray_menu` IPC name, arguments and return type are unchanged.
- **Test plan**: `tray.rs` tests `coalescer_first_request_schedules`, `coalescer_second_request_while_pending_is_merged` and `coalescer_request_after_begin_run_schedules_again`, using local `RebuildCoalescer` instances and no AppHandle. Run `cargo test --lib tray`, `cargo clippy --all-targets -- -D warnings` and `pnpm test:unit`.
- **Risks / compat**:
  - Every rebuild, including the 6 existing `refresh_tray_menu` callers, now happens at least 50 ms later on the blocking pool. None of them depends on the rebuild having finished; the skeptics checked lightweight.rs, profile.rs and tray.rs:470/515.
  - `update_tray_menu` no longer surfaces `set_menu` errors. No caller reads them, and they are logged.
  - After the event loop exits, the main-thread dispatch fails and `rx.recv()` returns `Err`, so a late rebuild returns an error rather than hanging. Log it at debug level.
  - Rebuilding while a macOS menu is open still closes it, as today.
- **Depends on**: none (SHELL-32 and FU-09 edit `tray.rs` too; land SHELL-11 before SHELL-32)
- **Prior review notes**: `refresh_tray_menu` is already the shared helper, so the work is converting the 4 inline copies. Keep the "store(false) before reading state" ordering and a testable coalescer type. Keep the label coalescer separate.
- **Review notes**: Both skeptics confirmed the four inline copies, the blocking `run_item_main_thread!` round trips and the 10 frontend call sites. The editor added the deferral and after-exit risks. Implementer: do not call `create_tray_menu` while holding any `TRAY_SECTION_SUBMENUS` or other tray mutex across the 50 ms sleep. If SHELL-32 lands first, its "rebuild on failure" call becomes `refresh_tray_menu`.
- **Verdict**: ACCEPT

---

<a id="shell-21"></a>

### SHELL-21: Add an Open log folder button to the Log Management panel
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/commands/config.rs, src-tauri/src/lib.rs, src/lib/api/settings.ts, src/components/settings/LogConfigPanel.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/LogConfigPanel.test.tsx (new)
- **Problem**:
  - Logs are written to `<app_config_dir>/logs`: `panic_hook.rs:42-44` (`get_app_config_dir().join("logs")`), used by the log plugin at `lib.rs:338`. That is under a hidden `~/.cc-switch` or a custom data dir (`lib.rs:320` initialises it from the session's data dir).
  - The Log Management panel (`LogConfigPanel.tsx`, keys `settings.advanced.logConfig.*` at `en.json:415-430`) offers only "enabled" and "level".
  - The only folder action, `open_app_config_folder` (`commands/config.rs:228-242`), opens the data root, and only the DB-upgrade recovery screen calls it (`DatabaseUpgrade.tsx:282`). `settingsApi.openAppConfigFolder` (`settings.ts:96-97`) has no caller.
  - Users asked to attach a log to a bug report have to find a hidden, possibly relocated folder by hand.
- **Proposed solution**:
  1. `commands/config.rs`: add `fn ensure_dir(dir: &Path) -> Result<(), String>` (`create_dir_all`, error mapped as `创建目录失败: {e}`). Add `#[tauri::command] pub async fn open_log_folder(handle: AppHandle) -> Result<bool, String>`, which calls `ensure_dir(&crate::panic_hook::get_log_dir())` and then `handle.opener().open_path(...)`, like `open_app_config_folder`. **Leave `open_app_config_folder` unchanged.**
  2. Register `commands::open_log_folder` next to `commands::open_app_config_folder` (`lib.rs:1282`).
  3. Add `settingsApi.openLogFolder(): Promise<void>` next to `openAppConfigFolder` (`settings.ts:96-97`).
  4. `LogConfigPanel`: add an outline button with a `FolderOpen` icon, labelled `t("settings.advanced.logConfig.openFolder")`. It is enabled even when logging is disabled, because old logs and `crash.log` may still be there. On rejection, show `toast.error(t("settings.advanced.logConfig.openFolderFailed"))` and `console.error` the raw error.
  5. Add the two keys in en, zh, zh-TW and ja.
- **Acceptance criteria**:
  - The panel shows the button. Clicking it invokes `open_log_folder`, which creates the folder when missing and opens it.
  - A failure shows the localised error toast, and both keys exist in all four locales.
  - `open_app_config_folder` is byte-for-byte unchanged.
- **Test plan**:
  - Rust (`commands/config.rs` tests): `ensure_dir_creates_nested_dir`, `ensure_dir_is_ok_for_existing_dir`, `ensure_dir_errors_when_path_is_a_file` (tempdir).
  - Vitest `tests/components/LogConfigPanel.test.tsx`: mock `@/lib/api/settings` (`getLogConfig` resolves to defaults). The panel renders `null` while loading, so use `await screen.findByRole(...)`. Cases: `renders open log folder button`, `clicking calls settingsApi.openLogFolder`, `shows error toast when opening fails`.
  - `cargo test --lib commands::config`, `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**: The command is additive, and there is no persisted data. `crash.log` lives one level up (`panic_hook.rs:38`), so this button does not show it. That is acceptable.
- **Depends on**: none
- **Review notes**: Both skeptics found that **FEAT-08** (owner SHELL) proposes the same `open_log_folder` command and button. Editor decision: keep SHELL-21 (S, self-contained, better-specified tests). FEAT-08 must drop its "Open log folder" half and add `Depends on: SHELL-21`; if FEAT-08 is selected whole instead, drop SHELL-21. Skeptic 2 noted that reusing `ensure_dir` in `open_app_config_folder` would change its behaviour for an existing file path, contradicting "unchanged". The editor therefore forbids touching that command. FEUX FU-21 exports `LOG_LEVELS` from the same panel file (trivial merge). Do not add an opener capability; Rust-side `open_path` needs no ACL change.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="shell-22"></a>

### SHELL-22: Re-check for app updates about every 12 hours while the app keeps running
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: src/contexts/UpdateContext.tsx, tests/contexts/UpdateContext.test.tsx (new)
- **Problem**:
  - `UpdateProvider` checks once, 1 s after mount, and never again (`src/contexts/UpdateContext.tsx:118-126`, a single `setTimeout(() => checkUpdate().catch(console.error), 1000)`). CC Switch is a tray app that typically runs for days (`minimize_to_tray_on_close` defaults to true, `settings.rs:537`), so the `UpdateBadge` (`UpdateBadge.tsx:12-14`, which needs `hasUpdate && updateInfo`) never appears for a release published after start.
  - A failed check clears a previously found update: the catch block runs `setHasUpdate(false)` (`UpdateContext.tsx:92-97`), so a transient network error hides the badge.
  - The context has no tests. The dismissed-version keys (`ccswitch:update:dismissedVersion` and the legacy `dismissedUpdateVersion`) are migrated in two copies (`:45-56`, `:73-82`).
- **Proposed solution**:
  1. Export `UPDATE_RECHECK_INTERVAL_MS = 12 * 60 * 60 * 1000`.
  2. Split the body of `checkUpdate` into `runCheck({ background }: { background: boolean })`. `checkUpdate` (public, same signature) calls `runCheck({ background: false })`. Both modes keep the `isCheckingRef` guard and **still toggle `setIsChecking(true/false)`**. Background mode differs only on error: it calls `console.warn`, does not touch `hasUpdate`, `updateInfo` or `error`, and does not throw.
  3. Replace the startup effect with the existing 1 s first check (background mode) plus `setInterval(() => void runCheck({ background: true }), UPDATE_RECHECK_INTERVAL_MS)`. Clear both timers on unmount.
  4. Move the dismissed-key read and legacy migration into one helper, `readDismissedVersion()`, used by both places.
- **Acceptance criteria**:
  - With fake timers, `checkForUpdate` is called at 1 s and again after each 12 h ("approximately": hidden webviews may throttle timers).
  - A failing background check keeps a previously found update (`hasUpdate` stays true) and sets no `error`.
  - A manual `checkUpdate()` keeps today's behaviour: it throws and sets `error`.
  - `isChecking` is true while a background check runs.
  - The legacy dismissed key is migrated exactly as before.
- **Test plan**: `tests/contexts/UpdateContext.test.tsx` (vitest + RTL, `vi.useFakeTimers()`, `vi.mock("@/lib/updater")`):
  - `checks once shortly after mount`
  - `re-checks every 12 hours`
  - `background failure keeps the previously found update`
  - `manual check failure still rejects and sets error`
  - `isChecking is true during a background check`
  - `migrates the legacy dismissed key`
  - `clears timers on unmount`

  Run `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**:
  - Adds one request to the update endpoint every 12 h per running app.
  - In lightweight mode the webview is destroyed, so the interval stops; on remount, the 1 s check runs again.
  - The startup check becomes background-mode, so its error state is no longer set. No component reads `error` (`AboutSection.tsx:241-242`, `UpdateBadge.tsx`), so nothing visible regresses.
  - The localStorage keys are unchanged.
- **Depends on**: none
- **Review notes**: Both skeptics confirmed the problem. Skeptic 1 found that background mode must keep toggling `isChecking`. `AboutSection.tsx:904` disables its button while `isChecking`, and `checkUpdate` returns `false` while a check is running, so a manual click during a silent background check would show a false "already up to date" toast (`AboutSection.tsx:493-496`). The editor made this explicit and added a test for it. `vi.mock("@/lib/updater")` resolves to the same module as the context's relative import. vitest's default include picks up `tests/contexts/`. Do not add a user setting for the interval.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="shell-23"></a>

### SHELL-23: Support more Linux terminals (wezterm, foot, terminator, xterm, x-terminal-emulator), fix the xfce4-terminal flag, and list every supported terminal in the picker
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/commands/misc/terminal.rs, src/components/settings/TerminalSettings.tsx, src/types.ts, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/i18n/dynamicKeys.test.ts
- **Problem**:
  - The backend probes only 8 Linux terminals (`terminal.rs:676-685` and the copy at `:960-969`): gnome-terminal, konsole, xfce4-terminal, mate-terminal, lxterminal, alacritty, kitty and ghostty. Users of WezTerm, foot (common on sway/Wayland setups), Terminator or plain xterm get "未找到可用的终端" unless one of the 8 is also installed. Debian's `x-terminal-emulator` alternative is never tried.
  - The spawn form is `terminal <args> sh <script>`. `xfce4-terminal` is called with `-e`, which takes **one** command string (xfce4-terminal(1): `-e, --command=command`). The remainder-of-command-line flag is `-x, --execute`, so `-e sh <script>` does not pass the script as `sh`'s argument.
  - The picker (`TerminalSettings.tsx:32-45`) lists only 6 options and omits `mate-terminal` and `lxterminal`, which the backend already supports. The comment at `types.ts:439` lists the same 6, and all four locales have only those 6 `settings.terminal.options.linux.*` labels.
- **Proposed solution** (on top of SHELL-27's shared table):
  1. Append to `LINUX_TERMINALS`: `("wezterm", ["start", "--"])`, `("terminator", ["-x"])`, `("xterm", ["-e"])`, `("foot", [])` and last `("x-terminal-emulator", ["-e"])`. Change `xfce4-terminal` to `["-x"]`. The existing order stays first, so users without a preference keep today's choice.
  2. foot is Wayland-only: on X11 it spawns successfully and exits at once, so later candidates would never be tried. Add `fn linux_terminal_candidates_for(preferred: Option<&str>, wayland: bool)`:
     - With `wayland == false`, `foot` is left out of the **fallback** list.
     - A user who explicitly prefers foot still gets it first.
     - `linux_terminal_candidates(preferred)` (signature unchanged, reused by FEAT-12) calls it with `std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())`.
  3. Move `LINUX_TERMINALS` / `MACOS_TERMINALS` / `WINDOWS_TERMINALS` into an exported `src/components/settings/terminalOptions.ts` (or export them from `TerminalSettings.tsx`). Add `mate-terminal`, `lxterminal`, `wezterm`, `foot`, `terminator` and `xterm` with label keys `settings.terminal.options.linux.{mateTerminal,lxterminal,wezterm,foot,terminator,xterm}` (brand names) in all 4 locales. Update the `types.ts` comment.
- **Acceptance criteria**:
  - `linux_terminal_candidates_for(None, true)` ends with `wezterm, terminator, xterm, foot, x-terminal-emulator`. `(None, false)` has no `foot`, and `x-terminal-emulator` is last in both.
  - `(Some("foot"), false)` starts with `("foot", [])`, and `(Some("wezterm"), _)` starts with `("wezterm", ["start", "--"])`.
  - `xfce4-terminal` uses `-x`.
  - On Linux the picker lists 12 options, and every Linux label key exists in all four locales.
- **Test plan**:
  - Rust (`terminal.rs`, `#[cfg(target_os = "linux")]`): `candidates_include_new_terminals_with_their_args`, `x_terminal_emulator_is_the_last_fallback`, `foot_only_in_fallbacks_on_wayland`, `preferred_foot_is_first_even_without_wayland`, `preferred_wezterm_uses_start_separator` and `xfce4_terminal_uses_execute_flag`.
  - Vitest: in `tests/i18n/dynamicKeys.test.ts`, add `every terminal option label exists in every locale`, iterating the exported option arrays with `missingKeys()`. In the same file, assert that the Linux list has 12 entries.
  - `cargo test --lib commands::misc::terminal`, `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**: Stored `preferredTerminal` strings are unchanged, and the new values are additive. The argument conventions are `wezterm start -- prog args`, `foot prog args`, `terminator -x prog args`, `xterm -e prog args`, `xfce4-terminal -x prog args` and Debian policy `x-terminal-emulator -e prog args`. `-x, --execute` is a long-standing, documented xfce4-terminal option. The implementer should confirm it against the xfce4-terminal(1) man page and note the source in the PR.
- **Depends on**: SHELL-27
- **Review notes**:
  - Both skeptics confirmed the gap and the argument conventions. Both raised the foot/X11 problem, so the editor gated foot on `WAYLAND_DISPLAY` through a testable helper, keeping the public signature for FEAT-12.
  - Skeptic 2 noted that "unknown preferred gets `-e`" is reachable only by hand-editing settings; the editor dropped it from the problem.
  - The editor added the xfce4-terminal `-e`→`-x` correction: the same table and the same argument-convention class, verified from xfce4-terminal(1).
  - The editor replaced the Radix-Select vitest with a dynamicKeys check on exported arrays (no jsdom Select interaction).
  - Do not add `x-terminal-emulator` to the picker; it is a fallback only.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="shell-32"></a>

### SHELL-32: Restore the auto-failover flag and the tray check mark when a tray provider switch fails
- **Origin**: new
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/tray.rs
- **Problem**: `handle_provider_click` (`tray.rs:543-584`) disables auto-failover **before** it switches, and returns early when the switch fails:
  ```rust
  let (proxy_enabled, _) = app_state.db.get_proxy_flags_sync(app_type_str);
  app_state.db.set_proxy_flags_sync(app_type_str, proxy_enabled, false)?;
  crate::services::ProviderService::switch(app_state.inner(), app_type.clone(), provider_id)?;
  ```
  - `switch` can fail in several ways (`services/provider/mod.rs:2648-2730`):
    - the provider was deleted in another window (`"供应商 {id} 不存在"`, before any side effect)
    - the hot switch fails
    - a live-config write fails
    - an official provider is blocked during takeover (mostly pre-empted by the menu, but reachable when takeover starts after the menu was built)
  - After such a failure:
    - Auto-failover stays silently disabled for that app.
    - No `proxy-flags-changed` event tells the UI.
    - The tray is not rebuilt, so the clicked `CheckMenuItem`, which muda toggled on click, keeps its check mark for a provider that is not active.
  - `switch_provider_from_tray` (`:526-537`) only logs the error.
- **Proposed solution**:
  1. Extract `fn switch_from_tray_core(state: &AppState, app_type: &AppType, provider_id: &str) -> Result<bool, AppError>`, which returns `proxy_enabled`. It reads `(proxy_enabled, prev_failover)`, sets `(proxy_enabled, false)` and calls `ProviderService::switch`. On `Err` it restores `set_proxy_flags_sync(app_type_str, proxy_enabled, prev_failover)`, logs (not returns) a restore failure, and returns the original error.
  2. `handle_provider_click`: call the core. Rebuild the tray menu on **both** success and failure: via `refresh_tray_menu` once SHELL-11 lands, otherwise with the existing inline rebuild. Emit `proxy-flags-changed` / `provider-switched` only on success, as today.
- **Acceptance criteria**:
  - After a failed tray switch, `get_proxy_flags_sync` returns the pre-click flags.
  - The tray menu is rebuilt after a failed switch, so the check mark reverts.
  - The success path is unchanged: failover is disabled and the events are emitted.
- **Test plan**: `tray.rs` tests with `Database::memory()` + `AppState::new`. The `proxy_config` rows for claude/codex/gemini/grokbuild are seeded by `schema.rs:150-186`.
  - `failed_tray_switch_restores_failover_flag`: set flags `(true, true)` for `claude`, call the core with an unknown id → `Err`, and assert the flags are still `(true, true)`.
  - `failed_tray_switch_keeps_proxy_enabled_flag`: the `(false, true)` case.

  Run `cargo test --lib tray` and clippy.
- **Risks / compat**: No data format change, and the window between disable and restore is as long as today. If `switch` fails after partial side effects (for example, the live write fails after the current id was updated), restoring auto-failover is still the intended outcome, because the manual switch failed.
- **Depends on**: none (land after SHELL-11 if both are selected; FEARCH-28 adds the UI listener for `proxy-flags-changed`, which is complementary)
- **Review notes**: Both skeptics confirmed the problem, that the unknown-id path fails before any side effect, and that the seeded rows make the test meaningful. The editor added the extra failure paths and the partial-side-effect note. Do not change the event payloads, which FEARCH-28 consumes. Do not emit `proxy-flags-changed` on failure: the flags are back to their pre-click values, so the UI is already correct. Surfacing the error to the user is out of scope.
- **Verdict**: ACCEPT

---

<a id="fu-37"></a>

### FU-37: Route Restart now through restart_process and close the Windows-updater deep-link replay gap with a one-shot marker file
- **Origin**: follow-up FU-37
- **Type**: fix
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/commands/settings.rs, src-tauri/src/lib.rs (setup tail only), src-tauri/src/deeplink/cold_start.rs
- **Problem**:
  - **(a)** `restart_app` (`commands/settings.rs:216-233`) runs `crate::cleanup_before_exit(&app).await; app.restart();`. From a worker thread, `AppHandle::restart` goes through `request_exit(RESTART_EXIT_CODE)` and then `process::restart(&env)` with the original argv (tauri 2.10.3 `app.rs:546-570`, `process.rs:73-86`). A `ccswitch://…apiKey=…` link that cold-started the app therefore stays in the new process's command line (`/proc/<pid>/cmdline`). Only `restart_process` (`lib.rs:2255-2261`) strips it, via `strip_deeplink_args` (`cold_start.rs:92-98`). `install_update_and_restart` already uses it on macOS and Linux (`settings.rs:308`). The inherited env marker blocks the replay itself, so (a) is argv hygiene and consistency.
  - **(b)** On Windows, an update (`settings.rs:276-296`) goes through `app.updater_builder()`, which copies `env.args_os` into the `pub(crate)` `current_exe_args` (tauri-plugin-updater 2.10.0 `lib.rs:86-89`); there is no public override. `install_inner` passes them to msiexec as `LAUNCHAPPARGS` (`updater.rs:797-832`). The WiX `LaunchApplication` action (`src-tauri/wix/per-user-main.wxs:39`, `:85`, scheduled after `InstallFinalize` at `:362`) relaunches the app, most likely without the `CC_SWITCH_COLD_DEEPLINK_DONE` env marker. The import dialog for the already-imported link then reopens, and confirming it creates a duplicate provider, MCP server, prompt or skill. `cold_start.rs:28-33` documents this known gap. Release ships MSI only (`release.yml:306-308`).
- **Proposed solution**:
  1. **(a), separate commit**: in `restart_app`, after `save_window_state_before_exit` and `cleanup_before_exit`, call `crate::restart_process(&app)` instead of `app.restart()`. Keep `classify_exit_request` (`lib.rs:2205-2211`) and its restart arm. Update the comment block in `restart_app`. It currently explains the `RESTART_EXIT_CODE` path; the new comment should say that `restart_process` skips `RunEvent::Exit` hooks and list why each needed cleanup is covered.
  2. **(b) write**, Windows only, before `update.install`:
     - If `argv_cold_start_deeplink(&std::env::args_os().collect::<Vec<_>>())` (`cold_start.rs:68-73`) is `Some(url)`, write `<sha256>\n<unix_secs>` (from `cold_start_marker(&url)`) to `crate::config::get_home_dir().join(".cc-switch").join(".cold-deeplink-consumed")`.
     - Write it with `atomic_write`, and ignore errors with a warn log.
     - The path is fixed (not the data-dir override) because the next process reads it before it resolves the data dir.
  3. **(b) read**, in exactly one place, `init_cold_start_marker_from` (`cold_start.rs:108-114`), which already runs first in `run()`:
     - Read and then delete the file (ignore errors).
     - Parse it with the pure `pub(crate) fn persisted_cold_start_marker(content: &str, now_secs: u64) -> Option<String>`: valid if at most 15 minutes old and not dated more than 60 s in the future.
     - Store the result in a second `static PERSISTED_MARKER: OnceLock<Option<String>>`.
  4. Change `should_handle_cold_start(url, inherited_marker)` to `should_handle_cold_start(url, markers: &[Option<&str>])`. It returns `false` if any marker equals the URL hash. Update the setup-tail caller (`lib.rs:1233-1246`) to pass the inherited and the persisted marker.
  5. Update the "Known gaps" doc in `cold_start.rs`.
- **Acceptance criteria**:
  - `grep -rn "app.restart()" src-tauri/src` returns nothing, and `restart_app` goes through `restart_process`.
  - `persisted_cold_start_marker`: a valid, recent file gives the hash; stale, malformed, empty and future-dated (> now + 60 s) contents give None.
  - `should_handle_cold_start` returns false when either marker matches, and true when neither matches or both are None.
  - The marker file is deleted at startup whether or not it applies (helper test).
  - The existing cold_start tests and `restart_does_not_replay_the_consumed_cold_start_deeplink` pass, and Windows CI is green.
- **Test plan**:
  - `cold_start.rs` tests: `persisted_marker_valid_recent`, `persisted_marker_stale`, `persisted_marker_malformed`, `persisted_marker_future_dated`, `should_handle_cold_start_checks_both_markers`.
  - A tempdir test of `fn take_persisted_marker_file(path: &Path, now_secs: u64) -> Option<String>` (read, delete, parse): it deletes the file in every case.
  - Run `cargo test --lib deeplink::cold_start` and clippy.
- **Risks / compat**:
  - (a) skips Tauri's `RunEvent::Exit` hooks on Windows for "Restart now", where this path has not been used before. The required cleanups are covered explicitly:
    - window state: `save_window_state_before_exit`
    - proxy/Live: `cleanup_before_exit`
    - tray icon and single-instance lock: inside `restart_process`
    - store: `set_app_config_dir_to_store` saves explicitly (`app_store.rs:166-169`)
  - The precedent is the macOS/Linux update path.
  - (b): the replay itself cannot be reproduced in CI. Whether the MSI custom action inherits the app's environment is unverified, so the marker file is a belt-and-braces fix that is harmless if the env does survive. The file exists only between a Windows update and the next start, bounded by 15 minutes.
- **Depends on**: none
- **Prior review notes**: (b) is the user-visible part; (a) is mainly consistency. `UpdaterBuilder::new` and `current_exe_args` are `pub(crate)` in 2.10.0, so the argv cannot be overridden; hence the marker file.
- **Review notes**: Skeptic 2 confirmed both parts, with low confidence that (b) is user-visible. The editor resolved the ambiguity in the original proposal, which named two places for the marker read ("setup tail" vs `init_cold_start_marker`). The read now happens only in `init_cold_start_marker_from`, and `should_handle_cold_start` takes both markers. The editor also required (a) as its own commit, with the skipped exit hooks listed in the PR, and stated that MSI is the only Windows bundle. Do not put the URL itself in the file, only the hash. Do not gate the read on `cfg(windows)` (it is cheap), but do gate the write.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-38"></a>

### FU-38: Skip the Linux autostart self-heal in debug builds so tauri dev cannot repoint the user's login entry to target/debug
- **Origin**: follow-up FU-38
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/auto_launch.rs
- **Problem**:
  - `lib.rs:1175-1181` spawns `auto_launch::refresh_linux_autostart_if_stale()` on Linux. The function (`auto_launch.rs:182-209`) rewrites `~/.config/autostart/CC Switch.desktop` to point at the current exe whenever the entry exists and its `Exec=` differs (`enable_auto_launch()?` at the end).
  - It has no `debug_assertions` guard; the only ones in `src-tauri/src` are at `lib.rs:861` and `:878`.
  - A contributor who enabled autostart in the installed release and runs `pnpm tauri dev` (after quitting the release instance, which would otherwise take the single-instance path) gets the login entry repointed to `<repo>/src-tauri/target/debug/cc-switch`. At the next login the debug binary starts and loads the dead devUrl.
- **Proposed solution**: At the top of `refresh_linux_autostart_if_stale`, add `if cfg!(debug_assertions) { log::debug!("skip Linux autostart self-heal in debug build"); return Ok(false); }`. `cfg!` keeps the code compiled, so there are no dead-code warnings. The explicit enable/disable commands are unchanged, so developers can still toggle autostart on purpose.
- **Acceptance criteria**: In debug builds the function returns `Ok(false)` before any filesystem access. Release behaviour and the existing `auto_launch` tests are unchanged, and clippy is clean.
- **Test plan**: Add `#[cfg(all(target_os = "linux", debug_assertions))] #[test] #[serial] refresh_is_skipped_in_debug_builds` in `auto_launch.rs` tests:
  - Copy the `TestHome` guard from `services/env_manager.rs:634-680`. It sets **`HOME`** and `CC_SWITCH_TEST_HOME` to a tempdir and restores both on drop. Use `serial_test::serial`.
  - Write `$HOME/.config/autostart/CC Switch.desktop` with a stale `Exec=/nonexistent/cc-switch`.
  - Call the function, then assert `Ok(false)` and that the file content is byte-identical.

  Run `cargo test --lib auto_launch`.
- **Risks / compat**: None for release builds. The Linux deep-link handler is still re-registered in debug builds (`lib.rs:861-875`); that is intentional, so leave it.
- **Depends on**: none (SHELL-30 edits the same function; trivial merge)
- **Prior review notes**: Flagged by the B12 review (SHELL-04 follow-up 1); still unguarded at 8e8ebd9.
- **Review notes**: Skeptic 2 found two problems with the test plan. `auto_launch.rs` has no "existing test-home pattern" to reuse. And auto-launch uses `dirs::home_dir()`, i.e. `$HOME`, so a test that does not redirect `HOME` passes even without the fix, because CI has no entry. The editor rewrote the test plan around the `env_manager` `TestHome` + `#[serial]` pattern. Without the guard, that test rewrites the tempdir entry and fails, which is the point. Never let the test touch the real `$HOME`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-39"></a>

### FU-39: Fall back to the npm packument only after an HTTP or body failure, not after a transport failure
- **Origin**: follow-up FU-39
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/commands/misc.rs (or commands/misc/tool_versions.rs after SHELL-17)
- **Problem**:
  - `fetch_npm_dist_tags` (`misc.rs:949-967`) always retries with the full packument when `fetch_npm_dist_tags_endpoint` returns None. That function (`:969-986`) folds three different failures into the same `None`: connect, TLS and timeout errors (`.send().await.ok()?`), non-2xx statuses, and bad bodies (`.json().await.ok()?`).
  - Each request has `REGISTRY_TIMEOUT = 10 s` (`:923`), and opencode adds a GitHub request (`:789-797`).
  - `get_single_tool_version_impl` returns the local version only together with the latest, and the About page waits per tool (`AboutSection.tsx:345-355`).
  - On a blackholed or filtered registry, or behind a hanging proxy, each npm card waits 10 s + 10 s (+10 s for opencode) before it shows even the local version. The cost appears only on cache misses (10-minute TTL, `AboutSection.tsx:333-339`).
- **Proposed solution**:
  - `fetch_npm_dist_tags_endpoint` returns `Result<Map<String, Value>, DistTagsFailure>`, where `enum DistTagsFailure { Transport, Unusable }`:
    - **Transport**: any `send()` error (connect, TLS, timeout, redirect), or a body-read error that is not a decode error (`!e.is_decode()`).
    - **Unusable**: a non-2xx status, a body decode error, or a body rejected by `dist_tags_from_endpoint_body`.
  - `fetch_npm_dist_tags` tries the packument only when `should_try_packument(&failure)` is true (`Unusable`).
  - Keep the GitHub fallback for opencode, since a different host may be reachable.
- **Acceptance criteria**:
  - `should_try_packument` is false for `Transport` and true for `Unusable`.
  - The packument request is reachable only from the `Unusable` branch.
  - The `ToolVersion` payload and `REGISTRY_TIMEOUT` are unchanged, and the existing `npm_dist_tags_url`, `dist_tags_from_endpoint_body` and `pick_latest_version` tests pass.
- **Test plan**: `should_try_packument_only_for_unusable`. Also add `classify_endpoint_status_and_body`, a pure `fn classify_endpoint(status_ok: bool, body: Option<Value>) -> Result<Map, DistTagsFailure>` covering non-2xx, a missing or invalid body and a valid map. Run `cargo test --lib commands::misc` and clippy.
- **Risks / compat**: A registry that times out on the endpoint but would answer the packument loses the fallback. That combination is unlikely, because both are on the same host.
- **Depends on**: none (best after SHELL-17; land before SHELL-26)
- **Prior review notes**: The "offline" wording was narrowed to blackholed/filtered networks or slow proxies.
- **Review notes**: Both skeptics confirmed the problem. The editor defined the Transport/Unusable split precisely: TLS and connect errors are Transport, and so are body-read errors other than decode errors. The editor also added a pure classifier so the status and body branches are tested, not only the trivial predicate. Do not change `REGISTRY_TIMEOUT` and do not add retries. SHELL-26 then reuses the new return type; land FU-39 first.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="shell-17"></a>

### SHELL-17: Move tool version reporting (get_tool_versions, semver, registry fetch) into commands/misc/tool_versions.rs
- **Origin**: backlog SHELL-17
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/commands/misc.rs, src-tauri/src/commands/misc/tool_versions.rs (new)
- **Problem**: `commands/misc.rs` is still 4,340 lines (107 `#[test]`, 101 `#[cfg`), even after SHELL-16 moved terminal launching into `misc/terminal.rs`. Tool version reporting is a self-contained, almost cfg-free slice mixed in with probe and lifecycle code:
  - `ToolVersion` (`:108-121`), `get_tool_versions` (`:160-186`), `get_single_tool_version_impl` (`:724-823`)
  - `npm_prerelease_tags` (`:825`), `parse_semver` (`:835`), `compare_semver` (`:858`), `pick_latest_version` (`:893`)
  - `REGISTRY_TIMEOUT` (`:923`), `npm_dist_tags_url` (`:927`), `dist_tags_from_endpoint_body` (`:936`), `fetch_npm_dist_tags` (`:949`), `fetch_npm_dist_tags_endpoint` (`:969`), `fetch_npm_latest_for_tool` (`:988`), `fetch_github_latest_version` (`:999`), `fetch_pypi_latest_version` (`:1023`)
  - tests `test_compare_semver`, `test_pick_latest_version`, `test_pick_latest_version_filters_dirty_prerelease`, `npm_dist_tags_url_encodes_scoped_packages`, `npm_dist_tags_url_unscoped`, `dist_tags_endpoint_body_requires_object_with_latest` and `registry_timeout_is_short` (`:2709-2835`)

  FU-39 and SHELL-26 change exactly these functions. Isolating them first keeps those diffs small.
- **Proposed solution**:
  - Use the SHELL-16 technique: `mod tool_versions;` in `misc.rs` and `use super::*;` in the child. Move the items above verbatim, and move their tests into a `#[cfg(test)] mod tests` in the child.
  - Keep in `misc.rs`: `VALID_TOOLS` (`:122`), `WslShellPreferenceInput`, `tool_env_type_and_wsl_distro` (4 cfg variants), `extract_version`/`VERSION_RE`, `ShellProbe`, `try_get_version*`, `scan_cli_version` and all lifecycle code. They stay visible to the child through `use super::*`.
  - Re-export with a **glob**: `pub use tool_versions::*;` next to `pub use terminal::*;` (`misc.rs:25-28`).
- **Acceptance criteria**:
  - The move is verbatim; only visibility and `use` lines differ.
  - Summed across `misc.rs` and `misc/tool_versions.rs`, the `#[test]` and `#[cfg` counts equal the pre-move counts of `misc.rs` (107 / 101 at 8e8ebd9, adjusted for anything that lands meanwhile).
  - The IPC name `get_tool_versions` and its `generate_handler!` entry (`lib.rs:1489`, `commands::get_tool_versions`) are unchanged.
  - `cargo test`, `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` are clean on Linux.
- **Test plan**: Record `grep -c '#\[test\]'` and `grep -c '#\[cfg'` before and after. Run `cargo test --lib commands::misc` and clippy.
- **Risks / compat**: Low. The moved code has no platform-gated blocks; platform code is reached only through `tool_env_type_and_wsl_distro`, which stays. Land this before FU-39 and SHELL-26, or apply those in the new file.
- **Depends on**: none
- **Prior review notes**: Narrowed earlier to the cleanest S slice. The `probe.rs` and `lifecycle.rs` splits stay deferred.
- **Review notes**: Skeptic 1 found a **compile blocker**. `#[tauri::command]` also generates a hidden `macro_rules! __cmd__get_tool_versions` plus `pub use` (tauri-macros 2.5.5 `command/wrapper.rs:283-305`). `generate_handler![commands::get_tool_versions]` resolves `commands::__cmd__get_tool_versions`, so `pub use tool_versions::get_tool_versions;` alone does not build. The editor replaced it with the glob re-export that SHELL-16 uses; re-exporting both names explicitly also works. `ToolVersion` must stay `pub` (it is part of the command's return type). Private fns in the child are not exported by the glob, which is intended. The CONFIG ticket that moves `CREATE_NO_WINDOW` touches `misc.rs`; rebase if it lands first.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="shell-18"></a>

### SHELL-18: Extract the startup import phase from the setup closure into a tested startup::imports module (table-driven MCP/OMO imports)
- **Origin**: backlog SHELL-18
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: src-tauri/src/lib.rs, src-tauri/src/startup/mod.rs (new), src-tauri/src/startup/imports.rs (new), src-tauri/tests/startup_imports.rs (new), src-tauri/tests/support.rs (only if `.hermes` cleanup is needed)
- **Problem**: The `.setup(|app| { ... })` closure spans `lib.rs:311-1255`, and none of it can be unit-tested. The import phase (`lib.rs:498-856`) is its largest self-contained part, and it is copy-paste heavy:
  - Phase 1:
    - default skill repos (`:502-509`)
    - skills SSOT migration (`:511-551`)
    - live import + official seed (`:553-606`; the first-run snapshot at `:560-564` is used only for one log line)
  - Codex-history `spawn_blocking` (`:608-686`), then the first-run log line (`:689-691`).
  - Phase 2:
    - OpenCode/OpenClaw/Hermes live imports (`:693-726`)
    - two OMO blocks that differ only by variant (`:726-748` STANDARD, `:750-774` SLIM)
    - six near-identical MCP import `match` blocks (`:776-833`)
    - the prompts import loop with an explicit app list (`:835-856`)

  The range holds 18 `log::debug!`, 23 `log::info!` and 21 `log::warn!` calls, and there is no timing data for the phase.
- **Proposed solution**:
  - `startup::imports::import_skills_and_providers(state: &AppState) -> FirstRunSnapshot` covers `lib.rs:502-606`. It returns `FirstRunSnapshot { first_run_already_confirmed, fresh_install_at_startup }` with `fn pending(&self) -> bool { !self.first_run_already_confirmed && self.fresh_install_at_startup }`.
  - `startup::imports::spawn_codex_history_migrations(db: Arc<Database>)` covers `lib.rs:608-686` and is still a spawned blocking task. The tests do not call it.
  - Setup keeps the order: phase 1 → codex spawn → `if snapshot.pending() { log::info!("✓ First-run welcome notice pending") }` → phase 2.
  - `startup::imports::import_live_extras(state: &AppState)` covers `lib.rs:693-856`:
    - the OpenCode/OpenClaw/Hermes imports
    - the OMO imports as one loop over `[(&omo::STANDARD, "omo", "OMO"), (&omo::SLIM, "omo-slim", "OMO Slim")]` (variant, category, label)
    - the MCP imports via `const MCP_IMPORTERS: &[(&str, fn(&AppState) -> Result<usize, AppError>)]`, with labels `"Claude"`, `"Codex"`, `"Gemini"`, `"Grok Build"`, `"OpenCode"` and `"Hermes"` in today's order
    - the prompts import with **today's explicit app list**
  - Format the table rows' messages from the label, e.g. `"✓ Imported {count} MCP server(s) from {label}"`, `"○ No {label} MCP servers found to import"`, `"✗ Failed to import {label} MCP: {e}"`. The same applies to OMO: `"✓ Imported {label} config from local as provider '{}'"`, `"○ No {label} config to import"` and `"✗ Failed to import {label} config from local: {e}"`.
  - Wrap both phases in one `log::info!("startup imports took {} ms", …)`.
  - Make the phase fns `pub`, and re-export them next to the existing `pub use` block (`lib.rs:42-69`) so `src-tauri/tests` can call them. Keep the ordering comments verbatim.
- **Acceptance criteria**:
  - The setup closure shrinks by at least 300 lines, and the step order is identical, including the first-run log after the codex spawn.
  - **Emitted log text is identical.** Non-table log statements keep their literal format strings (grep-compare the old and new sets minus the table rows). The PR description lists, for every table row, the old literal next to the new rendered string, and they must match exactly.
  - Both phases can be called from `src-tauri/tests`.
- **Test plan**: `src-tauri/tests/startup_imports.rs`, using `support.rs` (`ensure_test_home`, `reset_test_fs`, `lock_test_mutex`) and `AppState::new(Arc::new(Database::memory()?))`:
  - `startup_imports_on_empty_home_are_ok`: both phases run without panic, and the skill-repo table is non-empty afterwards.
  - `startup_imports_are_idempotent`: run twice; the provider and MCP counts are unchanged.
  - `first_run_snapshot_reports_fresh_install`: an empty DB with default settings gives `pending() == true`.
  - `startup_imports_import_one_claude_mcp_server`: write a minimal `~/.claude.json` with one `mcpServers` entry into the test home; after phase 2 the MCP table has that server.
  - Run `cargo test --test startup_imports` and `cargo clippy --all-targets -- -D warnings`.
- **Risks / compat**: Step order matters; see the in-code comments. The moved code has no platform-gated blocks; keep it that way. SHELL-28 adds `startup/background.rs`. Whichever ticket lands second adds its `pub mod` line to `startup/mod.rs`.
- **Depends on**: none (coordinate `startup/mod.rs` with SHELL-28)
- **Prior review notes**: Narrowed earlier from a ~900-line rewrite to the import phase. Keep the explicit prompts app list: `AppType::all()` includes `ClaudeDesktop`, whose `prompt_file_path` errors. The codex-history spawn stays outside the tested functions so the test is hermetic.
- **Review notes**:
  - Skeptic 1 found that the original acceptance check (identical sorted **format strings**) contradicts the table-driven design by construction. The editor restated it as identical **rendered text**, gave the exact label tables so the text round-trips, and corrected the info count to 23.
  - The editor also added an MCP-import test so the table is exercised, not just called.
  - Pitfall: the OMO check uses the provider `category` (`"omo"` / `"omo-slim"`), not the label; keep it per row.
  - `reset_test_fs` does not clean `.hermes`. Add it to the list in `support.rs` if a test writes Hermes fixtures.
  - Do not change `AppType::all()` filtering for the live-import loop.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="shell-24"></a>

### SHELL-24: Refuse to open a provider terminal for a provider that only works through local routing, and say why
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: src/App.tsx, src/hooks/useOpenProviderTerminal.ts (new), src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/hooks/useOpenProviderTerminal.test.tsx (new)
- **Problem**:
  - "Open terminal" (Claude only, `App.tsx:1053-1055`) launches `claude` with the provider's own env. `open_provider_terminal` (`commands/misc/terminal.rs:130-162`) writes `env` verbatim (`extract_env_vars_from_config`, `:165-212`) into a `--settings` file, which overrides the live settings, so the terminal never goes through the local routing service, even while routing is running.
  - Providers that need routing therefore cannot work in that terminal. `getProxyRequirement` (`src/utils/proxyRequirement.ts:110-147`) identifies them; for Claude they are:
    - Copilot (no usable token in the env)
    - the `openai_chat`, `openai_responses` and `gemini_native` API formats (`claude` sends Anthropic Messages straight to an endpoint that cannot serve them)
    - full-URL mode (`claude` appends `/v1/messages` to a complete endpoint URL)
  - The user sees only API errors inside the new terminal, after a "Terminal opened" success toast.
  - The switch flow already explains the same condition (`useProviderActions.ts:155-176`, `notifications.proxyRequiredForSwitch` with `PROXY_REASON_MESSAGES`), but `handleOpenTerminal` (`App.tsx:835-860`) does not.
- **Proposed solution**:
  1. Move `handleOpenTerminal` into `useOpenProviderTerminal(activeApp)`, which returns `openTerminal(provider)`. App.tsx uses it.
  2. At the start of `openTerminal`, compute `getProxyRequirement(activeApp, provider)` **regardless of `isProxyRunning`**. When it is non-null:
     - show `toast.warning(t("provider.terminalNeedsRouting", { reason: t(PROXY_REASON_MESSAGES[r].key, { defaultValue: PROXY_REASON_MESSAGES[r].defaultValue }) }))`
     - return without opening the directory picker or calling the backend
  3. Add `provider.terminalNeedsRouting` to all four locales. en: "This provider {{reason}}, so it only works through the routing service. The provider terminal connects directly and cannot use it; switch to this provider with routing on and use your own terminal instead."
- **Acceptance criteria**:
  - Opening a terminal for an `openai_chat`, Copilot or full-URL Claude provider shows the warning with the localised reason. The picker and `providersApi.openTerminal` are not called.
  - The same happens while the routing service is running.
  - A plain Anthropic-format provider (and an official one) opens as today, with no warning.
  - The success and failure toasts are unchanged (`provider.terminalOpened` / `terminalOpenFailed`).
- **Test plan**: `tests/hooks/useOpenProviderTerminal.test.tsx` (mock `settingsApi.pickDirectory`, `providersApi.openTerminal` and `sonner`):
  - `refuses and explains for a provider that needs routing` (`openai_chat`, Copilot, full-URL cases)
  - `refuses even when the routing service is running`
  - `opens for a direct provider without warning`
  - `does nothing when the directory picker is cancelled`
  - `shows failure toast with backend message`

  Run `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**:
  - Frontend-only. A provider whose meta wrongly claims a routing format can no longer open a terminal; the fix is to correct its format. The detection is the same one the ProviderCard "needs routing" badge uses.
  - If FEARCH-18 (App.tsx side-effect hooks) lands first, place the hook with its hooks; behaviour does not conflict.
- **Depends on**: none
- **Review notes**: Both skeptics confirmed that the terminal never goes through the proxy, so these providers practically always fail there. Skeptic 2 noted the warning must ignore `isProxyRunning`; the proxy routes to the *current* provider anyway. Skeptic 1 suggested blocking or a confirm dialog instead of "warn, then show a success toast". The editor chose to refuse with an explanation: it is the honest outcome, stays S, and avoids the contradictory success toast. Do not hide the button. Do not call `getProxyRequirement` with `isProxyRunning` gating. Reuse `PROXY_REASON_MESSAGES`; do not add new reason keys.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="shell-25"></a>

### SHELL-25: Load only the current provider when refreshing tray usage labels
- **Origin**: new
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/tray.rs
- **Problem**: `update_tray_usage_labels` (`tray.rs:822-857`) loads every provider of each tray section just to read the current one:
  ```rust
  let Ok(providers) = app_state.db.get_all_providers(section.app_type.as_str()) else { continue; };
  ...
  let Some(provider) = providers.get(&current_id) else { continue; };
  ```
  - `get_all_providers` (`database/dao/providers.rs:20-108`) parses every provider's `settings_config` and runs one extra `provider_endpoints` query per provider while it holds the connection mutex. Meanwhile `update_tray_usage_labels` holds the `TRAY_SECTION_SUBMENUS` lock.
  - The function runs after every successful usage or subscription query (`schedule_tray_refresh`, called from `commands/provider.rs:414` and `commands/subscription.rs:38`, coalesced per 50 ms).
  - `refresh_all_usage_in_tray` already uses the cheap path (`tray.rs:1040`, `get_provider_by_id`, with a comment about this hot path).
- **Proposed solution**:
  - Resolve `current_id` first (`get_effective_current_provider`, which validates with a cheap `EXISTS`), then load it with `app_state.db.get_provider_by_id(&current_id, section.app_type.as_str())` (`providers.rs:130`, no endpoint query).
  - Extract `fn section_usage_label(app_state: &AppState, section: &TrayAppSection, current_id: &str) -> Option<String>`, which returns `"{header} · {name}{suffix}"`. Keep the `set_text` loop in `update_tray_usage_labels`.
- **Acceptance criteria**:
  - `update_tray_usage_labels` no longer calls `get_all_providers`.
  - Labels are byte-identical to today's for the same state. `format_usage_suffix` (`tray.rs:310-348`) does not read `custom_endpoints`.
- **Test plan**: `tray.rs` tests with `Database::memory()` + `AppState::new(Arc::new(db))`:
  - Save three Claude providers. `section_usage_label(&state, &TRAY_SECTIONS[0], "p2")` returns `Some("Claude · <P2 name>")`; with no usage script there is no suffix.
  - An unknown id returns `None`.

  Run `cargo test --lib tray` and clippy.
- **Risks / compat**: None; this is a read-only path. The N+1 inside `get_all_providers` itself is a DATA backlog note and stays out of scope.
- **Depends on**: none
- **Review notes**: Both skeptics confirmed the N+1 and that the labels stay byte-identical. The absolute cost is small: a few ms of SQLite work and a shorter mutex hold per usage refresh. P3 stays. Use the header label from `TRAY_SECTIONS` exactly as today; build the expected test string from `section.header_label`, not a hard-coded literal, so the test does not depend on the tray language. Pass `current_id` into the helper so the test avoids the global settings read.
- **Verdict**: ACCEPT

---

<a id="shell-26"></a>

### SHELL-26: Fetch the registry version concurrently with the local version probe
- **Origin**: new
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/commands/misc.rs (or commands/misc/tool_versions.rs after SHELL-17)
- **Problem**:
  - `get_single_tool_version_impl` (`misc.rs:724-823`) first awaits the local probe in `spawn_blocking` (`:746-776`). The probe starts a login shell that loads rc/nvm, scans install dirs or calls `wsl.exe`.
  - Only then does it start the registry request (`:783-801`): at least one network round trip, up to 10 s per request (`REGISTRY_TIMEOUT`, `:923`).
  - The network part depends on the local result only in the final `pick_latest_version` choice (`:893-917`), which works on an already-fetched dist-tags map.
  - Each About-page card (fetched per tool in parallel, `AboutSection.tsx:345-355`) therefore waits `T_local + T_remote` instead of `max(T_local, T_remote)` on every cache miss (10-minute TTL).
- **Proposed solution**:
  1. Add `enum RemoteVersion { NpmDistTags(serde_json::Map<String, Value>, &'static [&'static str]), Plain(String) }` and `async fn fetch_remote_version(client, tool) -> Option<RemoteVersion>`:
     - npm tools fetch dist-tags only.
     - opencode fetches dist-tags and falls back to GitHub when **the dist-tags fetch failed, or the map has no string `latest`**. This matches today's fallback on `fetch_npm_latest_for_tool == None`. Put the decision in `fn needs_github_fallback(dist_tags: Option<&Map<String, Value>>) -> bool`.
     - hermes fetches PyPI.
  2. Add a pure `fn resolve_latest_version(remote: Option<RemoteVersion>, local: Option<&str>) -> Option<String>`: `NpmDistTags` → `pick_latest_version`, `Plain(v)` → `Some(v)`.
  3. In `get_single_tool_version_impl`, run `let (probe, remote) = tokio::join!(probe_task, fetch_remote_version(&client, tool));`, then build `ToolVersion` as today.
- **Acceptance criteria**:
  - The local probe and the remote fetch run concurrently (code inspection: one `tokio::join!`).
  - `ToolVersion` output is identical for the same inputs; the prerelease-channel logic and the opencode GitHub fallback are preserved.
- **Test plan**:
  - Unit tests for `resolve_latest_version`, reusing the `pick_latest_version` fixtures: `npm_latest_when_local_not_ahead`, `npm_prerelease_when_local_ahead`, `plain_version_passthrough`, `none_when_remote_missing`.
  - Unit tests for `needs_github_fallback`: `fallback_when_fetch_failed`, `fallback_when_latest_missing_or_not_string`, `no_fallback_with_string_latest`.
  - The existing `pick_latest_version`/`compare_semver` tests stay green.
  - `cargo test --lib commands::misc`, clippy.
- **Risks / compat**: Registry requests also start for tools that are not installed; they did already, since the request ran regardless of the probe result. No payload change.
- **Depends on**: none (best after SHELL-17 and FU-39, which change the same functions)
- **Review notes**: Both skeptics confirmed the serial await. Skeptic 2 caught that the original text covered only the "no string `latest`" fallback; today opencode also falls back when the dist-tags fetch fails. The editor made both cases explicit and testable. The editor removed the unproven "slowest part of the About page" claim: the saving is `min(T_local, T_remote)` per card, on cache misses only. If FU-39 landed first, `fetch_npm_dist_tags` keeps returning `Option`; do not leak `DistTagsFailure` into `RemoteVersion`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="shell-28"></a>

### SHELL-28: Stop the periodic background jobs from bursting missed ticks (e.g. after Windows sleep), using one tested periodic-loop helper
- **Origin**: new
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/lib.rs, src-tauri/src/startup/background.rs (new), src-tauri/src/startup/mod.rs (new or shared with SHELL-18), src-tauri/Cargo.toml (dev-dependency feature)
- **Problem**:
  - Setup spawns two hand-written interval loops that differ only in name, period and body: the daily maintenance timer (`lib.rs:1084-1101`, 24 h, `interval` at `:1088`) and the session-usage sync (`lib.rs:1103-1171`, 60 s, `interval` at `:1140`). Both use `tokio::time::interval` with the default `MissedTickBehavior::Burst`, and there is no `MissedTickBehavior` anywhere in `src-tauri/src`.
  - With `Burst`, missed ticks fire back-to-back. The realistic trigger is system sleep on **Windows**, where the monotonic clock (QPC) keeps counting during suspend. After an 8 h sleep, the 60 s loop runs about 480 session-sync batches (directory scans plus DB writes for Claude/Codex/Gemini/OpenCode) back to back on every wake. Linux (`CLOCK_MONOTONIC`) and macOS do not count suspend. A run longer than the period is unlikely, because periodic syncs are incremental and the heavy initial scan runs before the interval is created.
  - The loops live inside the 950-line setup closure and have no tests. `run_blocking` (`lib.rs:1894-1904`) is tested; the scheduling is not.
- **Proposed solution**:
  1. In `startup/background.rs`:
     - Add `pub(crate) fn periodic_interval(period: Duration) -> tokio::time::Interval`, which sets `MissedTickBehavior::Delay`.
     - Add `pub(crate) async fn run_periodic<F, Fut>(period: Duration, mut job: F)` where `F: FnMut() -> Fut + Send + 'static, Fut: Future<Output = ()> + Send`. It creates `periodic_interval(period)`, skips the immediate first tick, and then runs `job().await` on each tick.
  2. Setup: the two initial runs stay explicit. The loops become `tauri::async_runtime::spawn(run_periodic(DAY, move || run_blocking("Periodic maintenance timer", db.clone(), |db| db.periodic_backup_if_needed())))`, and the same for the session-sync batch. The log names and `run_step` names are unchanged. `run_blocking`/`run_step` stay in `lib.rs`.
  3. Add the dev-dependency `tokio = { version = "1", features = ["test-util"] }` under `[dev-dependencies]`. It only enables paused time; there is no new crate.
- **Acceptance criteria**:
  - `grep -n "tokio::time::interval" src-tauri/src/lib.rs` returns nothing, and both loops go through `run_periodic`.
  - `periodic_interval` uses `MissedTickBehavior::Delay`.
  - The log names and format strings of both jobs are unchanged.
- **Test plan** (`startup/background.rs`; the jobs are plain async closures with an `Arc<AtomicUsize>`, spawned with `tokio::spawn`, **no `spawn_blocking`**):
  - `periodic_interval_uses_delay`: `assert_eq!(i.missed_tick_behavior(), MissedTickBehavior::Delay)`.
  - `#[tokio::test(start_paused = true)] run_periodic_skips_first_tick_and_runs_each_period`: spawn with a 60 s period. After `advance(59s)` the count is 0; after `advance(2s)` it is 1; after `advance(60s)` it is 2. After each `advance`, run `for _ in 0..10 { tokio::task::yield_now().await }`.
  - `#[tokio::test(start_paused = true)] run_periodic_does_not_burst_after_a_long_gap`: after the first run, `advance(10 * period)`. The count increases by exactly 1, where `Burst` would give 10.
  - Existing `run_blocking_*` tests stay in `lib.rs` unchanged.
  - Run `cargo test --lib startup::background` and clippy.
- **Risks / compat**: `Delay` shifts later ticks after a gap instead of catching up, which is intended. The production loops still call `run_blocking`, which uses Tauri's runtime; the tests deliberately do not. SHELL-18 creates `startup/mod.rs` too; whichever ticket lands second adds its `pub mod` line.
- **Depends on**: none (coordinate `startup/mod.rs` with SHELL-18)
- **Review notes**: Both skeptics found the original test plan **unsound**. `run_blocking` uses `tauri::async_runtime::spawn_blocking`, which runs on Tauri's global runtime (tauri 2.10.3 `async_runtime.rs`), not the paused `#[tokio::test]` runtime. tokio inhibits auto-advance only for same-runtime blocking tasks, so tick counts become nondeterministic, and a "real-time timeout" is impossible under paused time. The editor made the loop generic over an async job and tests it with in-task counters. The editor also replaced the weak "long run" motivation with the Windows-suspend burst; Linux and macOS do not count suspend. On that basis the type is now "fix" at P3. Do not move `run_blocking` (that keeps the diff small), and do not use `MissedTickBehavior::Skip` (keep `Delay`).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="shell-30"></a>

### SHELL-30: Make the Linux autostart self-heal rewrite only the Exec= line, so an entry the desktop disabled stays disabled
- **Origin**: new
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src-tauri/src/auto_launch.rs
- **Problem**:
  - When the autostart entry's `Exec=` is stale, `refresh_linux_autostart_if_stale` (`auto_launch.rs:182-209`) calls `enable_auto_launch()?`. The entry goes stale when an AppImage is moved or renamed, or when the quoting changes; deb/rpm paths are stable.
  - auto-launch 0.5.0's Linux `enable()` (`linux.rs:31-52`) recreates the whole file from a fixed template (`[Desktop Entry]`, `Type`, `Version`, `Name`, `Comment`, `Exec={path} `, `StartupNotify`, `Terminal=false`, no trailing newline). It writes with a non-atomic `File::create(..).write(..)`.
  - Desktop tools disable a user autostart entry by editing it in place: gnome-session-properties (Ubuntu "Startup Applications") writes `X-GNOME-Autostart-enabled=false`, and XFCE's Session and Startup writes `Hidden=true`. The self-heal drops those keys, so a user who turned CC Switch's autostart off there gets it silently re-enabled after the next AppImage move. A crash mid-write leaves an empty or partial entry.
- **Proposed solution**:
  1. Add a pure `fn rewrite_desktop_exec(content: &str, exec_value: &str) -> Option<String>`, marked `#[cfg_attr(not(target_os = "linux"), allow(dead_code))]` like its neighbours.
     - It replaces the value of the **first line whose `trim_start()` starts with `Exec=`**, the same rule as `autostart_exec_matches` (`:155-160`).
     - It keeps every other line byte-for-byte (including `Hidden`, `X-GNOME-Autostart-enabled` and comments), the line endings and the presence or absence of a trailing newline.
     - It returns `None` when there is no `Exec=` line.
  2. Split out `#[cfg(target_os = "linux")] fn refresh_autostart_entry(entry_path: &Path, expected: &str) -> Result<bool, AppError>`, which does the read/compare/rewrite on a given path. `refresh_linux_autostart_if_stale` resolves the home and exe and calls it.
     - `Some(new)` → `crate::config::atomic_write(entry_path, new.as_bytes())`.
     - `None` → fall back to `enable_auto_launch()` (today's behaviour).
- **Acceptance criteria**:
  - A stale entry containing `Hidden=true` or `X-GNOME-Autostart-enabled=false` keeps those lines after the refresh; only the `Exec=` value changes.
  - After a rewrite, `autostart_refresh_needed(Some(&new), expected)` is false (no rewrite on every start).
  - An entry without `Exec=` is rewritten as today, and a matching entry is untouched.
- **Test plan**:
  - Platform-independent helper tests: `rewrite_exec_preserves_hidden_and_gnome_keys`, `rewrite_exec_only_first_exec_line`, `rewrite_exec_keeps_trailing_newline`, `rewrite_exec_keeps_missing_trailing_newline` (the auto-launch template), `rewrite_exec_none_without_exec_line`, `rewrite_exec_with_quoted_path` (value from `desktop_exec_quote`) and `refresh_not_needed_after_rewrite`.
  - A Linux tempdir test `refresh_autostart_entry_rewrites_in_place` calls `refresh_autostart_entry` on a tempdir file. No `HOME` mutation is needed.
  - Run `cargo test --lib auto_launch` and clippy.
- **Risks / compat**: The file format is unchanged. `atomic_write` keeps the existing file's mode.
- **Depends on**: none (FU-38 adds a debug guard to the outer function; either order, trivial merge)
- **Review notes**:
  - Both skeptics confirmed the problem and corrected the desktop-tool facts. Recent GNOME Tweaks deletes the entry; the X-GNOME key comes from gnome-session-properties and `Hidden=true` from XFCE (Plasma 6 is unverified). The editor fixed the problem text.
  - Skeptic 1 found that rewriting only inside `[Desktop Entry]` while matching on the first `Exec=` anywhere could cause a rewrite on every start. The editor aligned both on "first `Exec=` anywhere", and added the no-trailing-newline and round-trip tests.
  - The editor split out `refresh_autostart_entry(path, expected)`. With FU-38's guard, the outer function returns early in debug test builds, and the split keeps the rewrite path testable without touching `HOME`.
  - Write `Exec={expected}` without the trailing space auto-launch leaves; matching trims, so this is fine.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-11"></a>

### FEARCH-11: Localize provider-form and common-config JSON validation messages and delete dead schema files
- **Origin**: backlog FEARCH-11
- **Type**: i18n
- **Priority**: P2
- **Effort**: M
- **Files**: src/lib/schemas/provider.ts, src/lib/schemas/common.ts (delete), src/lib/schemas/mcp.ts (delete), src/lib/schemas/settings.ts (delete), src/utils/providerConfigUtils.ts, src/components/providers/forms/hooks/useCommonConfigSnippet.ts, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/lib/providerSchema.test.ts (new), tests/utils/providerConfigUtils.validation.test.ts (new)
- **Problem**:
  - The provider schema hard-codes Chinese (`src/lib/schemas/provider.ts:6-58`):
    `websiteUrl: z.string().url("请输入有效的网址")...`, `settingsConfig: z.string().min(1, "请填写配置内容").superRefine(...)`;
    `parseJsonError` (`:6-36`) builds Chinese strings and rewrites engine text ("意外的", "符号", "预期").
  - All three provider forms use it: `zodResolver(providerSchema)` at `ProviderForm.tsx:367`,
    `GrokBuildProviderForm.tsx:159`, `ClaudeDesktopProviderForm.tsx:345`; messages reach the UI via `<FormMessage>`.
  - `validateJsonConfig` (`src/utils/providerConfigUtils.ts:73-90`) returns `` `${fieldName}必须是 JSON 对象` `` /
    `` `${fieldName}JSON格式错误，请检查语法` `` (default `fieldName = "配置"`); its callers pass Chinese labels
    (`useCommonConfigSnippet.ts:270` "通用配置片段", `:363` "提取的配置", `providerConfigUtils.ts:114`).
    `updateCommonConfigSnippet` returns `"配置 JSON 解析失败，无法应用通用配置"` (`:103`). These show in the Claude
    common-config editor.
  - English and Japanese users get Chinese validation errors. `src/lib/schemas/common.ts`, `mcp.ts` and
    `settings.ts` have no importers in `src/` or `tests/`.
- **Proposed solution**:
  1. Keep the single exported `providerSchema`; make messages lazy with zod 4 `error` callbacks (zod is 4.1.12) that
     read the default i18next instance at validation time (`import i18n from "i18next"`; `src/i18n/index.ts` uses
     the default instance): `websiteUrl` → `providerForm.websiteUrlInvalid`; `.min(1)` →
     `providerForm.fillConfigContent` (exists in all 4 locales); `parseJsonError` →
     `providerForm.configJsonErrorPosition` `{detail, position}`, `…LineColumn` `{line, column}`, `…Detail`
     `{detail}`, or the existing `providerForm.configJsonError`. Drop the Chinese word substitutions.
  2. `validateJsonConfig(value, fieldLabel?)`: messages from `providerForm.jsonMustBeObject` /
     `providerForm.jsonSyntaxError` (`{{field}}`), default label `providerForm.configLabel`; callers pass
     `t("providerForm.commonConfigSnippetLabel")` / `t("providerForm.extractedConfigLabel")`.
     `updateCommonConfigSnippet`'s parse error → `providerForm.commonConfigApplyParseFailed`. Keep today's Chinese
     strings as `defaultValue`s so zh output is unchanged.
  3. Add the new keys to all 4 locales (reuse an existing key when one with the same meaning exists). Delete the
     three dead schema files.
- **Acceptance criteria**:
  - No CJK literal remains in `src/lib/schemas/provider.ts`, `validateJsonConfig` or `updateCommonConfigSnippet`
    outside `defaultValue`s; callers no longer pass Chinese labels.
  - Messages follow the current language without recreating the schema; `src/lib/schemas/` contains only
    `provider.ts`.
  - `tests/i18n/usedKeys.test.ts` and `localeParity.test.ts` pass; `pnpm typecheck`, `pnpm format:check` pass.
- **Test plan**:
  - `tests/lib/providerSchema.test.ts` (new), setup via `i18n.addResourceBundle("en", "translation", {...}, true, true)`
    and `changeLanguage`: `"invalid websiteUrl yields the translated message"`,
    `"empty settingsConfig yields the translated required message"`,
    `"invalid JSON yields a configJsonError* message"` (assert a prefix; engine wording varies),
    `"messages follow a language change without recreating the schema"`.
  - `tests/utils/providerConfigUtils.validation.test.ts` (new): array input → translated "must be object" with the
    passed label; malformed JSON → translated syntax message; `updateCommonConfigSnippet` with malformed config →
    translated parse error.
  - `pnpm vitest run tests/lib tests/utils tests/i18n && pnpm typecheck && pnpm format:check`
- **Risks / compat**: Resolver and schema identity unchanged. `validateJsonConfig`'s second param stays optional.
  FU-01 and FU-03 edit the same two files; land FEARCH-11 after them and rebase.
- **Depends on**: none
- **Prior review notes**: Use zod 4 lazy `error` callbacks rather than a `createProviderSchema(t)` factory (a new
  schema per render would churn `zodResolver`). `z.ZodIssueCode.custom` is deprecated but works; do not churn it.
  Tests run with empty i18n resources (`tests/setupTests.ts`), hence `addResourceBundle`.
- **Review notes**:
  - Skeptic 1 refuted the MCP claim: `McpFormModal.tsx:208,246,286` call a different `validateJsonConfig` from
    `src/components/mcp/useMcpValidation.ts:60-95`, already localized via `t("mcp.error.*")`. I removed the MCP
    modal from Problem and Risks; the ticket does not touch MCP code.
  - Effort stays M because most of the work is four-locale strings plus two test files.
  - Implementer pitfall: in FU-03's draft model, `validateJsonConfig` is called from the Save path instead of every
    keystroke; keep the localized message there.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-23"></a>

### FEARCH-23: Refresh OpenCode/OpenClaw live-id caches after adding or deleting a provider, through one shared invalidation helper
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/lib/query/mutations.ts, src/lib/query/additiveCaches.ts (new), src/App.tsx, src/hooks/useProviderActions.ts, tests/hooks/useAddProviderMutation.test.tsx, tests/hooks/useDeleteProviderMutation.test.tsx (new), tests/hooks/useProviderActions.test.tsx
- **Problem**:
  - Adding an OpenCode/OpenClaw provider writes it to live by default (`add_provider` uses `addToLive.unwrap_or(true)`,
    `commands/provider.rs:44`; `services/provider/mod.rs:2246-2264`; the add dialog never passes `addToLive`), but
    the add mutation's `onSuccess` (`src/lib/query/mutations.ts:84-129`) invalidates only `["providers", appId]`, the
    OMO keys, `openclawKeys.health` and the Hermes caches — not `["opencodeLiveProviderIds"]` or
    `openclawKeys.liveProviderIds`.
  - `ProviderList` derives "in config" from those caches (`ProviderList.tsx:106-139`) and stays mounted under the
    portal-based add panel; the queries do not poll, and TanStack v5 refetches on `visibilitychange` only. So the new
    card's main button offers "Add to config" (`ProviderActions.tsx:104-114`) until the window is hidden and shown.
  - After `addProvider` sets the OpenClaw default model (`useProviderActions.ts:105-110`), only `openclawKeys.health`
    is invalidated, so the "default" badge (`openclawKeys.defaultModel`) is stale too.
  - Delete (`mutations.ts:205-233`) has the same gap (mostly invisible: the card disappears and ProviderForm refetches
    the ids on mount), and the same invalidation set is hand-written with different subsets in the switch `onSuccess`
    (`mutations.ts:271-305`) and App's remove-from-config flow (`App.tsx:677-694`).
- **Proposed solution**:
  - `src/lib/query/additiveCaches.ts`: `invalidateAdditiveLiveState(queryClient, appId)` — opencode:
    `["opencodeLiveProviderIds"]`; openclaw: `openclawKeys.liveProviderIds` + `openclawKeys.health`; hermes:
    `invalidateHermesProviderCaches(queryClient)`; other apps no-op; run with `Promise.all`.
  - Call it from the add, delete and switch `onSuccess` and from App's remove flow, replacing the inline blocks. Keep
    the switch-only `openclawKeys.defaultModel` and the OMO invalidations where they are.
  - In `addProvider`'s OpenClaw post-step, invalidate `openclawKeys.defaultModel` after `setDefaultModel`.
- **Acceptance criteria**:
  - After adding an OpenCode or OpenClaw provider, its live-id query is invalidated and refetches while observed;
    the new card shows the in-config state without a focus/visibility change.
  - After deleting an OpenCode/OpenClaw/Hermes provider, the app's live-id query is invalidated.
  - After an OpenClaw add that sets the default model, `openclawKeys.defaultModel` is invalidated.
  - No inline live-id invalidation blocks remain in `App.tsx` or `mutations.ts`; toasts are unchanged.
- **Test plan**:
  - `tests/hooks/useAddProviderMutation.test.tsx`: `"invalidates opencode live ids after add"`,
    `"invalidates openclaw live ids after add"` (spy on `queryClient.invalidateQueries`).
  - `tests/hooks/useDeleteProviderMutation.test.tsx` (new): one case per additive app.
  - `tests/hooks/useProviderActions.test.tsx`: `"openclaw add with a suggested default invalidates defaultModel"`.
  - `pnpm vitest run tests/hooks && pnpm typecheck`
- **Risks / compat**: Only extra cache invalidations (one cheap IPC each). No backend change. App's remove flow for
  Hermes now also invalidates the Hermes model config (superset, harmless).
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the add gap and refuted the Hermes toast item: a Hermes switch also activates the
    provider (`apply_switch_defaults` sets `model.provider`, `mod.rs:2827-2844`), so "switch successful" is accurate.
    I dropped the Hermes toast change, its criterion and its test, and retitled.
  - Added skeptic 2's `openclawKeys.defaultModel` gap. Delete invalidation kept for consistency, not as a visible fix.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-32"></a>

### FEARCH-32: Extract provider duplication into a tested helper that keeps notes, localizes the copy suffix and handles add failures
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src/App.tsx, src/components/providers/helpers/duplicateProvider.ts (new), src/hooks/useProviderActions.ts, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/duplicateProvider.test.ts (new), tests/hooks/useProviderActions.test.tsx
- **Problem**:
  - `handleDuplicateProvider` (`App.tsx:742-833`) builds the copy inline (`:746-757`: `name`, `settingsConfig`,
    `websiteUrl`, `category`, `sortIndex`, `meta`, `icon`, `iconColor`) but not `notes`, which the card shows in place
    of the URL (`ProviderCard.tsx:104-107`); the copy silently loses the user's notes while copying `meta`.
  - It persists a sort-index shift of later providers (`:806-830`) before `await addProvider(duplicatedProvider)`
    (`:832`). The add is not caught: `addProvider` rethrows from `mutateAsync` (`useProviderActions.ts:84`) after the
    mutation's `onError` toast, and the card drops the promise (`ProviderCard.tsx:552`, `ProviderActions.tsx:301`), so
    a failed add is an unhandled rejection. (The shift itself keeps relative order and only leaves a gap on failure.)
  - The name suffix is hard-coded English: `` `${provider.name} copy` `` (`:749`).
  - The additive-app copy key comes from `ensureQueryData` (`:766-781`), which returns cached live ids even when
    stale, and the key generation (`:724-740`), live-id lookup and shift are untested inside the 1708-line App.
- **Proposed solution**:
  - `duplicateProvider.ts`: pure `buildDuplicateProvider(provider, { appId, existingKeys, name })` (copies `notes`;
    `providerKey` + `addToLive: false` for additive apps via `isAdditiveProviderApp`), `generateUniqueProviderCopyKey`
    (moved), and `computeSortShift(providers, originalId, newSortIndex)`.
  - `useProviderActions.addProvider` returns the created `Provider` (the mutation already resolves with it,
    `mutations.ts:82-83`).
  - App flow: fetch live ids with `queryClient.fetchQuery(...)` (fresh with `staleTime: 0`) instead of
    `ensureQueryData`; build; `try { await addProvider(copy) } catch { return; }` (the mutation already toasted);
    then apply `computeSortShift` on the pre-add snapshot (the original excluded); on shift failure show
    `provider.sortUpdateFailed` and keep the copy.
  - Name via `t("provider.duplicateName", { name, defaultValue: "{{name}} copy" })`, added to all 4 locales.
- **Acceptance criteria**:
  - The duplicate carries `notes`; config and meta are deep clones.
  - A failed add makes no `update_providers_sort_order` call and causes no unhandled rejection.
  - On success the final order equals today's (copy directly after the original).
  - zh/zh-TW/ja get a localized suffix; `tests/i18n` parity and used-key tests pass.
  - App.tsx contains no inline duplicate builder.
- **Test plan**: `tests/components/duplicateProvider.test.ts`: `"copies notes and deep-clones config/meta"`,
  `"additive apps get a unique copy key and addToLive false"`, `"copy key increments past -copy and -copy-2"`,
  `"sort shift excludes the original"`, `"no shift when sortIndex is undefined"`.
  `tests/hooks/useProviderActions.test.tsx`: `"addProvider resolves with the created provider"`.
  `pnpm vitest run tests/components/duplicateProvider.test.ts tests/hooks/useProviderActions.test.tsx tests/integration tests/i18n && pnpm typecheck`
- **Risks / compat**: New duplicates get a localized suffix (existing names unchanged). With add-then-shift the copy
  briefly shares a `sortIndex` with the next provider until the shift lands (a one-frame cosmetic reorder; if the
  shift fails, the `createdAt` tie-break places the copy after it). Copying `notes` is a product choice consistent
  with copying `meta`; call it out in the PR.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed notes loss, the unhandled rejection and the English suffix. Skeptic 2 showed "shifting
    sort order on failure" is not user-visible (relative order is kept), so I retitled around notes, i18n, failure
    handling and testability; add-then-shift stays as the cleaner flow.
  - Changed: skeptic 2 suggested `ensureQueryData({ revalidateIfStale: true })`, but that still returns the stale
    cached value and only refetches in the background; use `fetchQuery` to get fresh live ids before computing the key.
  - Type changed from refactor to fix (three user-visible defects).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-05"></a>

### FEARCH-05: Gate other apps' provider queries and common-config loaders in ProviderForm behind the active appId
- **Origin**: backlog FEARCH-05
- **Type**: perf
- **Priority**: P3
- **Effort**: M
- **Files**: src/lib/query/queries.ts, src/components/providers/forms/ProviderForm.tsx, src/components/providers/forms/hooks/useOpenclawFormState.ts, src/components/providers/forms/hooks/useHermesFormState.ts, src/components/providers/forms/hooks/useOmoModelSource.ts, src/components/providers/forms/hooks/useCodexCommonConfig.ts, src/components/providers/forms/hooks/useGeminiCommonConfig.ts, tests/lib/providersQuery.test.tsx, tests/hooks/useCodexCommonConfig.test.tsx (new), tests/hooks/useGeminiCommonConfig.test.tsx (new)
- **Problem**: Opening the provider form for any app runs other apps' queries and side effects, in add **and** edit
  mode.
  - `UseProvidersQueryOptions` has only `isProxyRunning` (`src/lib/query/queries.ts:53-55`); `useProvidersQuery`
    (`:57-93`) cannot be disabled.
  - Three unconditional calls run on every ProviderForm mount whatever the app: `useOpenclawFormState.ts:62`
    `useProvidersQuery("openclaw")`, `useHermesFormState.ts:81` `useProvidersQuery("hermes")`,
    `useOmoModelSource.ts:48` `useProvidersQuery("opencode")`. With `staleTime: 0` that is 6 extra IPCs
    (`get_providers` + `get_current_provider` per app), each serializing that app's whole provider list.
  - `useCodexCommonConfig` (`ProviderForm.tsx:727`) and `useGeminiCommonConfig` (`:811`) run for every app.
    ProviderForm passes `initialData: appId === "codex" ? initialData : undefined` (`:730`; Gemini `:816`), so for
    every non-Codex form, including **edit** forms of Claude/OpenClaw/…, the hook believes it is in new mode: the
    guard `if (initialData || isLoading || hasInitializedNewMode.current) return;` (`useCodexCommonConfig.ts:254`;
    Gemini `useGeminiCommonConfig.ts:294`) never returns early, and the effect applies the Codex snippet through
    `configApi.updateTomlCommonConfigSnippet` and calls `onConfigChange` on hidden Codex editor state. The loader
    (`:120-169`) can even persist the legacy localStorage snippet (`configApi.setCommonConfigSnippet`, `:141`) from
    a Claude form. Gemini has the same shape (loader `:159-210`, new-mode effect `:293-324`, `onEnvChange` `:318`).
  - Impact is hidden state plus IPC, not data corruption: `buildEditorSettingsConfig` returns `null` for non-Codex/
    Gemini apps (`ProviderForm.tsx:979-997`).
  - The right pattern exists: `useCommonConfigSnippet({ ..., enabled: appId === "claude" })` (`ProviderForm.tsx:707-716`).
- **Proposed solution**:
  1. `UseProvidersQueryOptions.enabled?: boolean`, forwarded as `enabled: options?.enabled ?? true`.
  2. `useOpenclawFormState` / `useHermesFormState` (they already receive `appId`) pass
     `{ enabled: appId === "openclaw" }` / `{ enabled: appId === "hermes" }`.
  3. `useOmoModelSource` gets an `enabled` param; ProviderForm passes `appId === "opencode"` (gates only its
     providers query).
  4. `useCodexCommonConfig` / `useGeminiCommonConfig` get `enabled?: boolean` (default `true`); ProviderForm passes
     `appId === "codex"` / `appId === "gemini"`. When disabled: no snippet load (`isLoading` false), no effect that
     calls `configApi`, `onConfigChange` or `onEnvChange`, same return shape. Mirror `useCommonConfigSnippet`.
  5. Leave `useCopilotAuth()` / `useCodexOauth()` ungated.
- **Acceptance criteria**:
  - `useProvidersQuery(app, { enabled: false })` issues no `get_providers` / `get_current_provider`.
  - `useOpenclawFormState` / `useHermesFormState` with another `appId` issue no `get_providers` for their app.
  - `useCodexCommonConfig({ enabled: false })` and `useGeminiCommonConfig({ enabled: false })` call no `configApi`
    method and never call `onConfigChange` / `onEnvChange`, with and without `initialData`.
  - Existing `tests/components/ProviderForm.*.test.tsx` and hook tests pass unchanged.
- **Test plan**:
  - `tests/lib/providersQuery.test.tsx` (extend, MSW request counter): `"enabled=false issues no get_providers or get_current_provider"`.
  - `tests/hooks/useCodexCommonConfig.test.tsx` (new, `vi.mock("@/lib/api")` for `configApi`):
    `"enabled=false: no snippet load, no TOML call, no onConfigChange"`, `"enabled default: loads snippet"`.
  - `tests/hooks/useGeminiCommonConfig.test.tsx` (new): the same two cases.
  - `pnpm vitest run tests/hooks tests/lib tests/components/ProviderForm && pnpm typecheck`
- **Risks / compat**: Disabled hooks must return stable defaults. `appId` is fixed per form instance, so `enabled`
  never flips. FEARCH-12 (deletes `sortProviders`) and FEARCH-29 (deletes `isProxyRunning`) edit the same hook;
  rebase on separate hunks.
- **Depends on**: none
- **Prior review notes**: Do not gate the auth hooks: `codex_oauth` is a Claude / Claude Desktop preset type and its
  auth state feeds the Claude submit gate (`ProviderForm.tsx:1157-1163`). Gate `useOmoModelSource` by
  `appId === "opencode"`, not by `isOmoCategory`: `existingOpencodeKeys` feeds the regular OpenCode duplicate-key
  check (`ProviderForm.tsx:884-893`). P3 because the cost is invisible IPC work.
- **Review notes**:
  - Skeptic 1 confirmed and showed the issue is wider than "add mode": the Codex/Gemini new-mode effects also run in
    edit forms of every other app. Problem and acceptance updated accordingly.
  - Implementer pitfalls: disabled hooks must return module-level constant defaults (not fresh `[]`/`{}` per
    render) so dependent effects/memos do not loop; keep the `enabled` default `true` so existing callers and tests
    are unaffected.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-06"></a>

### FEARCH-06: Lazy-load secondary views and the provider dialogs to shrink the startup bundle
- **Origin**: backlog FEARCH-06
- **Type**: perf
- **Priority**: P3
- **Effort**: M
- **Files**: src/App.tsx, src/components/skills/SkillsPage.tsx, src/components/skills/skillsHeaderActions.ts (new), src/config/hermesProviderPresets.ts, src/utils/hermesProviderSource.ts (new), src/components/providers/ProviderCard.tsx, tests/integration/App.test.tsx
- **Problem**:
  - No `React.lazy` anywhere in `src`; `vite.config.ts` `build` has only `outDir`/`emptyOutDir`.
  - App (1708 lines) statically imports every page and panel (`src/App.tsx:66-100`): `AddProviderDialog` (66),
    `EditProviderDialog` (67), `SettingsPage` (69, pulls recharts through UsageDashboard), `UsageScriptModal` (75),
    `UnifiedMcpPanel` (76), `PromptPanel` (77), `SkillsPage` (78-82), `UnifiedSkillsPanel` (83), `AgentsPanel` (86),
    `UniversalProviderPanel` (87), `SessionManagerPage` (90), `WorkspaceFilesPanel` (95), `EnvPanel` (96),
    `ToolsPanel` (97), `AgentsDefaultsPanel` (98), `HermesMemoryPanel` (100).
  - The provider dialogs pull in `ProviderForm`, `@codemirror/*` and every preset file (openclaw 65 KB, opencode
    53 KB, codex 47 KB, claude 45 KB, hermes 45 KB, claudeDesktop 34 KB, gemini 13 KB) although the default view is
    the provider list.
  - Two value imports pin code to the entry chunk: App uses `getSkillsPageHeaderActions`, a value export of
    `SkillsPage.tsx:82`; `ProviderCard.tsx:18` imports `isHermesReadOnlyProvider` (used at `:229`) from the 45 KB
    `@/config/hermesProviderPresets`.
- **Proposed solution**:
  1. `lazy(() => import(...).then(m => ({ default: m.X })))` (plain `lazy` for default exports) for SettingsPage,
     UsageScriptModal, UnifiedMcpPanel, PromptPanel, SkillsPage, UnifiedSkillsPanel, AgentsPanel,
     UniversalProviderPanel, SessionManagerPage, WorkspaceFilesPanel, EnvPanel, ToolsPanel, AgentsDefaultsPanel,
     HermesMemoryPanel. Keep eager: ProviderList, AppSwitcher, ProfileSwitcher, proxy toggles, ConfirmDialog,
     DeepLinkImportDialog, FirstRunNoticeDialog, EnvWarningBanner, OpenClawHealthBanner, UpdateBadge.
  2. Put `<Suspense fallback={<ViewSpinner/>}>` inside each view's existing `motion.div` in `renderContent`
     (`App.tsx:925-1060`) so `AnimatePresence` keys and transitions are unchanged.
  3. Lazy-load `AddProviderDialog`/`EditProviderDialog` behind a "mounted once opened" latch (`addMounted` set the
     first time `isAddOpen` becomes true; edit keyed on `editingProvider !== null`), wrapped in
     `<Suspense fallback={null}>`. After the first open they stay mounted as today.
  4. Move `SKILLS_PAGE_HEADER_ACTIONS`, `getSkillsPageHeaderActions` and the `SkillsPageSource` type to
     `src/components/skills/skillsHeaderActions.ts`; re-export from `SkillsPage.tsx`; App imports the new module.
  5. Move `isHermesReadOnlyProvider` and its marker constants to `src/utils/hermesProviderSource.ts`; re-export from
     `hermesProviderPresets.ts`; ProviderCard imports the small module.
  6. No `vite.config.ts` change.
- **Acceptance criteria**:
  - App.tsx has no static value import of the 16 modules in steps 1 and 3; ProviderCard does not import
    `@/config/hermesProviderPresets`.
  - `pnpm build:renderer` emits separate chunks for the lazy views with `@codemirror` and `recharts` outside the
    entry chunk; before/after entry size recorded in the commit body (informational).
  - `tests/integration/App.test.tsx` passes; the only behaviour change is a spinner on first navigation.
- **Test plan**: Update `tests/integration/App.test.tsx` to `await screen.findBy…` after view switches and dialog
  opens; add `"lazy settings view renders after navigation"` and
  `"add-provider dialog mounts on first open and stays mounted"`.
  `pnpm vitest run tests/integration && pnpm typecheck && pnpm build:renderer`
- **Risks / compat**: The four imperative panel refs (`App.tsx:258-261`) are `null` until the chunk loads; check
  every call site, notably `execute(skillsPageRef.current)` at `App.tsx:1420`. Chunks are same-origin scripts, so the
  CSP is unaffected. No persisted data.
- **Depends on**: none
- **Prior review notes**: Do not add `manualChunks`. The Hermes helper move is required or the Hermes presets stay
  in the entry chunk. Use the mount latch, not "mount only while open" (unmounting on close removes the exit
  animation and resets state). Keep scope tight (no lazy ProviderList or header). Wrap Suspense inside the
  `motion.div` to avoid a fallback flash in `AnimatePresence mode="wait"`. P3: Tauri serves local assets, so the gain
  is parse/eval time.
- **Review notes**:
  - Skeptic 1 ran a static import-closure check: after the 16 lazy targets, only `hermesProviderPresets` (via
    `ProviderCard.tsx:18`) remains heavy in the entry closure, so steps 1-5 meet the acceptance criterion.
  - Implementer pitfalls: the panel handle types (`PromptPanelHandle`, …) must be imported with `import type` (also
    relevant to FEARCH-18) or the lazy chunk is pulled back into the entry. `vi.mock` still applies to modules loaded
    with `import()`. FEAT-10's Mod+N only sets `isAddOpen`, which the latch handles.
- **Verdict**: ACCEPT

---

<a id="fearch-12"></a>

### FEARCH-12: Make drag-sort optimistic with rollback and keep one provider comparator
- **Origin**: backlog FEARCH-12
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src/hooks/useDragSort.ts, src/lib/query/queries.ts, src/utils/providerSort.ts (new), tests/hooks/useDragSort.test.tsx, tests/utils/providerSort.test.ts (new)
- **Problem**:
  1. Snap-back: `handleDragEnd` (`src/hooks/useDragSort.ts:53-110`) awaits `providersApi.updateSortOrder` (`:78`)
     and then invalidates (`:79-87`); nothing writes the new order to the cache first, so after the drop the card
     returns to its old slot until IPC + refetch finish.
  2. Two comparators: display order comes from `useDragSort.ts:20-42` (i18n language → `zh-CN`/`zh-TW`/`en-US`,
     `createdAt` compared only when both are set, name tie-break `:40`); `queries.ts:25-47` `sortProviders` uses a
     fixed `"zh-CN"` and `createdAt ?? 0`, applied at `:89`. No consumer depends on `data.providers` order
     (`useOpenClawModelOptions` sorts itself; App only uses key sets), and `Object.fromEntries` re-orders
     integer-like keys anyway.
- **Proposed solution**:
  1. Move the display comparator unchanged to `src/utils/providerSort.ts` as `compareProviders(a, b, locale)` and
     `sortProviderList(providers, locale)`; `useDragSort` uses it.
  2. Delete `sortProviders` from `queries.ts`.
  3. `handleDragEnd`: compute `updates`; `await queryClient.cancelQueries({ queryKey: ["providers", appId] })`;
     snapshot `previous`; if present `setQueryData` with a **new** providers object whose entries carry the new
     `sortIndex`; call the API; on error restore `previous` and show the existing error toast; `finally` invalidate
     `["providers", appId]` and `["failoverQueue", appId]`. Keep the inner try around `updateTrayMenu` and the
     success toast.
- **Acceptance criteria**: Cache reflects the new order before the API resolves; on rejection the cache equals the
  snapshot; no throw and no optimistic write without a seeded cache; `queries.ts` contains no sorting; display order
  for the existing `useDragSort` fixtures unchanged.
- **Test plan**: `tests/hooks/useDragSort.test.tsx` (existing cases at :75, :89, :121, :141 stay):
  `"applies optimistic order before API resolves"` (deferred `updateSortOrder`), `"rolls back cache on failure"`,
  `"works without a seeded cache"`. `tests/utils/providerSort.test.ts`: both/one `sortIndex`, missing/equal
  `createdAt`, per-locale name tie-break, equal `sortIndex`. `tests/lib/providersQuery.test.tsx:59-62` stays green
  (fixture insertion order already matches `sortIndex`).
  `pnpm vitest run tests/hooks/useDragSort.test.tsx tests/utils/providerSort.test.ts tests/lib/providersQuery.test.tsx`
- **Risks / compat**: Visible order unchanged. `sortIndex` persistence unchanged. `queries.ts` is also edited by
  FEARCH-05/FEARCH-29 (separate hunks).
- **Depends on**: none
- **Prior review notes**: `providersApi.updateTrayMenu` is not in the test's `vi.mock("@/lib/api")`; keep the inner
  try. The comparator mismatch is duplication, not a visible bug, so keep the display comparator and delete the
  query-side sort.
- **Review notes**:
  - Skeptic 1 confirmed every claim. Once FEARCH-29 removes the 10 s poll, `cancelQueries` still matters: it
    cancels an in-flight focus/visibility refetch that would otherwise overwrite the optimistic order.
  - Implementer pitfall: build a new object (do not mutate cached providers) so `useDragSort`'s `useMemo` recomputes.
- **Verdict**: ACCEPT

---

<a id="fearch-14"></a>

### FEARCH-14: Extract ProviderForm's provider-meta assembly into a pure tested helper
- **Origin**: backlog FEARCH-14
- **Type**: refactor
- **Priority**: P3
- **Effort**: M
- **Files**: src/components/providers/forms/ProviderForm.tsx, src/components/providers/forms/helpers/buildProviderMeta.ts (new), tests/components/buildProviderMeta.test.ts (new), tests/components/ProviderForm.editorSubmit.test.tsx
- **Problem**:
  - `performSubmit` (`ProviderForm.tsx:1282-1546`, ~265 lines) in a 2557-line component mixes settings assembly,
    provider-key choice (`:1349-1362`), endpoint handling (`:1390-1430`) and a ~100-line meta builder: `baseMeta`
    (`:1432-1433`), `providerType` (`:1436-1437`), the `nextMeta` literal (`:1439-1537`: persisted `apiFormat`,
    `apiKeyField`, `authBinding`, `isFullUrl`, `codexChatReasoning`, `promptCacheRouting`, pricing,
    `localProxyRequestOverrides`, `claudeDesktopMode: undefined`, …) and the `codexFastMode` deletion (`:1539-1541`).
  - `isCopilot`/`isCodexOauth` detection is duplicated (`:1157-1163` and `:1297-1303`).
  - Dead code: `needsClearEndpoints` (`:1406-1407`) sits inside
    `if (!isEditMode && draftCustomEndpoints.length > 0)` (`:1390`), so its `draftCustomEndpoints.length === 0` arm
    is always false.
- **Proposed solution**:
  1. Before moving code, add characterization tests to the render harness
     (`tests/components/ProviderForm.editorSubmit.test.tsx`): submit a Claude custom provider in **add** mode (new
     harness setup; today's harness covers only Codex/Gemini edit mode, `:118-203`) and a Codex `openai_chat`
     provider, and snapshot `onSubmit`'s `meta`.
  2. Extract `buildProviderMeta(input: ProviderMetaInput, deps: { now: () => number }): ProviderMeta | undefined`
     covering the add-mode endpoint merge and partner flags, `baseMeta`/`providerType`, `nextMeta` and the
     `codexFastMode` deletion. `input` is a plain object with exactly today's values. Move code verbatim; only
     replace `Date.now()` with `deps.now()`. Share one `detectAuthProviderKind(...)` for the duplicated
     Copilot/Codex-OAuth checks.
  3. Delete the dead `needsClearEndpoints` arm; keep `mergeProviderMeta(initialData?.meta, customEndpointsToSave)`.
  4. Out of scope: settings-config assembly and provider-key extraction; the random OMO key (`:1351-1354`);
     GrokBuildProviderForm adoption.
- **Acceptance criteria**: `performSubmit` builds `meta` only via `buildProviderMeta`; the characterization tests
  pass before and after the move with identical snapshots; `pnpm typecheck` and existing tests pass.
- **Test plan**: `tests/components/buildProviderMeta.test.ts`: Claude custom (`apiFormat` `openai_chat`,
  `apiKeyField` `ANTHROPIC_API_KEY`) vs official (both undefined); Codex `openai_chat` with `codexChatReasoning` and
  non-`auto` `promptCacheRouting`; Codex `anthropic` `maxOutputTokens` (`""`/`"0"` → undefined, `"4096"` → 4096);
  Copilot → `authBinding` + `githubAccountId`; `codex_oauth` keeps `codexFastMode`, others drop the key; pricing
  on/off and `pricingModelSource: "inherit"` → undefined; `isFullUrl` only when supported and non-official;
  add-mode draft endpoints with injected `now`; partner flags applied only when draft endpoints exist (current
  behaviour); edit mode preserves unknown `initialMeta` keys; `commonConfigEnabled` chosen per app. Plus the
  characterization cases in `tests/components/ProviderForm.editorSubmit.test.tsx`.
  `pnpm vitest run tests/components/buildProviderMeta.test.ts tests/components/ProviderForm.editorSubmit.test.tsx && pnpm typecheck`
- **Risks / compat**: Drift in persisted `meta`; mitigated by the pre-refactor characterization snapshot, a
  verbatim move and a line-by-line review diff. FEARCH-15, FEARCH-24 and FEARCH-27 edit other regions of
  ProviderForm.tsx.
- **Depends on**: none
- **Prior review notes**: Narrowed to the meta builder (highest persisted-data value, fewest moving parts); a full
  `buildProviderPayload` is past M. Keep the random OMO key. FEARCH-02 (former dependency) landed and added
  `buildEditorSettingsConfig` (`:980-997`).
- **Review notes**:
  - Skeptic 1 confirmed all facts and found that the partner flags (`isPartner`, `partnerPromotionKey`) are applied
    only inside the same `draftCustomEndpoints.length > 0` block (`:1413-1425`). A verbatim move must keep that
    coupling (it looks like a latent bug); record it as a follow-up instead of fixing it silently, or the snapshot
    changes.
  - I replaced the "shrinks by at least 90 lines" criterion with the snapshot-equality criterion (line counts are not
    a correctness signal).
  - FEAT-02 (spend limits) adds two meta keys in this assembly; whichever lands second adds them to
    `buildProviderMeta`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-16"></a>

### FEARCH-16: Build Claude preset ids from the unfiltered preset index so hidden presets cannot shift endpoint and category lookups
- **Origin**: backlog FEARCH-16
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src/components/providers/forms/ProviderForm.tsx, src/components/providers/forms/helpers/presetEntries.ts (new), tests/components/presetEntries.test.ts (new), tests/hooks/useProviderCategory.test.tsx (new)
- **Problem**:
  - ProviderForm builds Claude preset ids from the **filtered** list (`ProviderForm.tsx:677-682`:
    `providerPresets.filter((p) => !p.hidden).map((preset, index) => ({ id: \`claude-${index}\`, preset }))`).
  - Two consumers resolve those ids by index into the **unfiltered** array: `AddProviderDialog.tsx:174-187`
    (`presets[parseInt(values.presetId.replace("claude-", ""))]` → endpoint candidates) and
    `useProviderCategory.ts:47-68` (`/^(claude|codex|…)-(\d+)$/` then `providerPresets[index]` → category).
  - `hidden?: boolean` exists (`claudeProviderPresets.ts:69`) and no preset sets it today, so this is latent: the
    first hidden preset would attach the next preset's endpoints and category to every preset after it.
- **Proposed solution**:
  1. `helpers/presetEntries.ts`: `buildClaudePresetEntries(presets)` =
     `presets.map((preset, index) => ({ id: \`claude-${index}\`, preset })).filter((e) => !e.preset.hidden)`.
  2. ProviderForm's `presetEntries` memo uses it for the Claude branch. The consumers already index the unfiltered
     array, so they become correct without changes. Ids of today's presets are unchanged (none is hidden).
- **Acceptance criteria**:
  - With a hidden preset at index 1, the entry for preset 2 has id `claude-2`, and `providerPresets[2]` is that
    preset.
  - For the shipped presets the ids are `claude-0 … claude-(N-1)` in order (unchanged).
  - `useProviderCategory` resolves the category of the preset after a hidden one correctly.
- **Test plan**:
  - `tests/components/presetEntries.test.ts`: `"ids keep the unfiltered index when a preset is hidden"`,
    `"hidden presets are excluded"`, `"ids for the shipped presets are unchanged"`.
  - `tests/hooks/useProviderCategory.test.tsx` (new, `vi.mock("@/config/claudeProviderPresets")` with a hidden
    preset): `"resolves the category of the preset after a hidden one"`.
  - `pnpm vitest run tests/components/presetEntries.test.ts tests/hooks/useProviderCategory.test.tsx && pnpm typecheck`
- **Risks / compat**: Preset ids are not persisted; ids are unchanged while no preset is hidden.
- **Depends on**: none
- **Prior review notes**: Latent only (no hidden preset), hence P3. Keep today's `omo-slim` endpoint-collection
  behaviour untouched.
- **Review notes**:
  - Skeptic 2 showed that a one-line id change fixes every consumer, while the original plan (generic
    `getPresetEntries`/`findPresetById` for seven apps plus extracting the ~200-line `AddProviderDialog.handleSubmit`
    into `buildNewProviderPayload`) was upper-M hygiene with little user value. Narrowed to the S fix.
  - Deferred (not in this ticket): the new-provider payload builder extraction. FEARCH-25 takes over the per-app
    endpoint extraction in `AddProviderDialog.tsx:233-279`.
  - Note: `useProviderCategory`'s regex has no `claude-desktop` alternative; Claude Desktop categories are resolved
    in `ClaudeDesktopProviderForm`. Do not change that here.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-18"></a>

### FEARCH-18: Type App.tsx's panel refs, drag-region styles and migration-result calls
- **Origin**: backlog FEARCH-18
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: src/App.tsx, src/lib/platform.ts, src/components/common/FullScreenPanel.tsx, src/lib/api/settings.ts, tests/integration/App.test.tsx
- **Problem**:
  - Four `useRef<any>(null)` panel refs (`App.tsx:258-261`) although `PromptPanelHandle`, `UnifiedMcpPanelHandle`,
    `SkillsPageHandle` and `UnifiedSkillsPanelHandle` are exported.
  - Eight `as any` style casts (`App.tsx:1098, 1103, 1177, 1183, 1187, 1290, 1309, 1320`) because
    `DRAG_REGION_STYLE` is `Record<string, unknown>` (`src/lib/platform.ts:46`) and `WebkitAppRegion` is not in
    `React.CSSProperties`; `FullScreenPanel.tsx:403,412` cast to `React.CSSProperties` for the same reason.
  - Raw `invoke<boolean>("get_migration_result")` (`App.tsx:528`) and
    `invoke<{ count: number; error?: string } | null>("get_skills_migration_result")` (`:546`) are the only raw
    `invoke` calls left in App (import at `:5`); every other IPC goes through `src/lib/api`.
- **Proposed solution**:
  1. `import type { PromptPanelHandle, … }` and `useRef<PromptPanelHandle>(null)` etc. (type-only imports, so
     FEARCH-06's lazy chunks are not pulled back).
  2. In `src/lib/platform.ts`: `export type TauriDragStyle = React.CSSProperties & { WebkitAppRegion?: "drag" | "no-drag" }`;
     type `DRAG_REGION_STYLE` as `TauriDragStyle`; add `NO_DRAG_REGION_STYLE: TauriDragStyle = { WebkitAppRegion: "no-drag" }`
     and a `dragStyle(extra)` helper if useful. Replace the eight casts in App and the two in FullScreenPanel with
     these constants/spreads.
  3. `settingsApi.getMigrationResult(): Promise<boolean>` and
     `settingsApi.getSkillsMigrationResult(): Promise<{ count: number; error?: string } | null>` (same command
     names); App uses them and drops the `invoke` import.
- **Acceptance criteria**:
  - `grep -nE "useRef<any>|as any|invoke(<|\()" src/App.tsx` returns nothing.
  - No `as React.CSSProperties` cast for drag styles remains in `FullScreenPanel.tsx`.
  - `pnpm typecheck` passes; `tests/integration/App.test.tsx` passes (MSW already mocks both migration commands,
    `tests/msw/handlers.ts:44-45`).
- **Test plan**: No new behaviour; run `pnpm typecheck && pnpm vitest run tests/integration tests/components/FullScreenPanel*`.
- **Risks / compat**: Types only, plus two thin API wrappers with unchanged command names.
- **Depends on**: none
- **Prior review notes**: Handle types are already exported, so typed refs are imports only. Do not add
  `["settings"]` invalidation anywhere (CONFIG-03 fixed the stale-settings overwrite server-side).
- **Review notes**:
  - Skeptic 2 found the original five-part M too broad for the most contended file and that part (e) collides with
    FEUX-21 and DATA-26, which both rewrite `useUsageEventBridge`. Narrowed to the low-conflict typing core (old parts
    c and d, plus typed wrappers from b).
  - Dropped: (e) `useUsageEventBridge` rewrite (owned by FEUX-21/DATA-26; whichever survives should build on
    `useTauriEvent`). Deferred: (a) relocating the remaining App event handlers into a hook (FEARCH-28 already moves
    the `provider-switched` listener; the rest is relocation only) and (b) a `useStartupNotices` hook.
  - Implementer pitfall: do not use `declare module "csstype"` augmentation; `csstype` is not hoisted to the top-level
    `node_modules` under pnpm, so the augmentation may not resolve. Use the typed constants. Object literals with
    `WebkitAppRegion` directly in JSX still fail excess-property checks; spread the typed constants instead.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-25"></a>

### FEARCH-25: Show the configured endpoint on OpenCode/OpenClaw/Hermes cards and let search match additive provider keys
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: src/utils/providerSearch.ts (FEAT-09's module), src/components/providers/ProviderCard.tsx, src/components/providers/ProviderList.tsx, src/components/providers/AddProviderDialog.tsx, tests/utils/providerSearch.test.ts, tests/components/ProviderList.test.tsx
- **Problem** (delta on top of FEAT-09):
  - FEAT-09 (accepted, FEARCH-owned) makes search match the endpoint URL and model ids for every app and moves the
    config part of `ProviderCard.extractApiUrl` into a shared `getProviderEndpoint`, but keeps the card's displayed
    endpoint unchanged by design.
  - `extractApiUrl` (`ProviderCard.tsx:104-133`) only knows `env.ANTHROPIC_BASE_URL`, `env.GOOGLE_GEMINI_BASE_URL`
    and a TOML `base_url` under `settingsConfig.config`. A custom OpenCode (`options.baseURL`), OpenClaw (`baseUrl`)
    or Hermes (top-level `base_url`) provider without notes and website therefore shows `provider.notConfigured`
    ("未配置接口地址", `:180-186`) although it has an endpoint.
  - The per-app extraction already exists inline in `AddProviderDialog.tsx:233-279` (endpoint-candidate collection),
    a third copy of the same rules.
  - Additive providers are identified by their key (the id written into `opencode.json` / OpenClaw / Hermes config and
    used in model refs such as `kimi-coding/kimi-k2`), but search cannot match it (`ProviderList.tsx:286-295`).
- **Proposed solution**:
  - Give FEAT-09's endpoint helper an app-aware signature `getProviderEndpoint(appId, settingsConfig): string | undefined`
    covering claude/claude-desktop (env), codex (`extractCodexBaseUrl`), gemini (env), grokbuild
    (`extractGrokBuildBaseUrl`), opencode (`options.baseURL`), openclaw (`baseUrl`), hermes (`base_url`); defensive
    reads only.
  - `extractApiUrl(provider, appId, fallbackText)` keeps its precedence (notes → website → endpoint) and uses it.
  - `AddProviderDialog`'s config-URL branch (`:233-279`) calls the helper (preset `endpointCandidates` handling
    unchanged).
  - Search fields additionally include `provider.id` **only when** `isAdditiveProviderApp(appId)` (other apps use
    UUID ids, which would make short hex-like terms match unrelated cards).
- **Acceptance criteria**:
  - A custom OpenCode/OpenClaw/Hermes card without notes/website shows its base URL.
  - Cards of the other apps display exactly what they display today (including Grok Build, now via
    `extractGrokBuildBaseUrl`).
  - Searching an additive provider's key finds it; searching a UUID fragment of a Claude provider does not match by id.
  - Endpoint candidates collected on add are unchanged for every app.
- **Test plan**:
  - `tests/utils/providerSearch.test.ts` (FEAT-09's file): `getProviderEndpoint` one case per app plus
    missing/malformed config; `"grokbuild endpoint equals the previous card display"`.
  - `tests/components/ProviderList.test.tsx`: `"additive card shows its base URL when no notes or website"`,
    `"filters additive providers by key"`, `"does not match non-additive providers by id"`.
  - `pnpm vitest run tests/utils/providerSearch.test.ts tests/components/ProviderList.test.tsx && pnpm typecheck`
- **Risks / compat**: Display changes only where the card showed "not configured". No locale change (FEAT-09 owns the
  search hint strings; if the hint should mention keys, update it there in all 4 locales).
- **Depends on**: FEAT-09
- **Review notes**:
  - Both skeptics found the original ticket duplicated FEAT-09 (same search change, same locale keys, same
    extraction). I cut it down to the parts FEAT-09 lacks: endpoint display on additive cards, one shared extractor
    also used by AddProviderDialog, and key matching restricted to additive apps.
  - Skeptic 2: `extractApiUrl` does not receive `appId` today (ProviderCard does); the signature change is part of
    this ticket.
  - FEAT-09's "never matches API keys" test still applies; do not add any key-bearing field.
  - Takes over the AddProviderDialog endpoint-extraction part dropped from FEARCH-16.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fearch-31"></a>

### FEARCH-31: Use one proxy-takeover query and mutation in ProxyPanel and show app display names in proxy toasts
- **Origin**: new
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: src/lib/query/proxy.ts, src/hooks/useProxyStatus.ts, src/components/proxy/ProxyPanel.tsx, src/components/proxy/ProxyToggle.tsx, src/components/proxy/FailoverToggle.tsx, src/lib/query/failover.ts, tests/components/ProxyPanel.listenAddress.test.tsx, tests/components/ProxyPanel.takeover.test.tsx (new), tests/hooks/useProxyStatus.test.tsx, tests/lib/failover.test.tsx
- **Problem**:
  - Two definitions of the `["proxyTakeoverStatus"]` query: `proxyTakeoverStatusQueryOptions`
    (`useProxyStatus.ts:39-42`, no polling, used by App via `useProxyTakeoverStatusQuery`) and
    `useProxyTakeoverStatus` (`src/lib/query/proxy.ts:13-19`, `refetchInterval: 2000`, used by `ProxyPanel.tsx:54`).
    While the proxy panel is open the shared key polls every 2 s even with the proxy stopped. Takeover state is
    `proxy_config.enabled`, written only by commands (`set_takeover_for_app`, `stop_with_restore`) and by the profile
    path, which emits `profile-applied` (invalidated at `App.tsx:404`).
  - Two takeover mutations: `useProxyStatus` (`:186-232`, toasts with a display label and invalidates `proxyStatus`
    + `proxyTakeoverStatus`) and `useSetProxyTakeoverForApp` (`proxy.ts:26-36`, invalidates only
    `proxyTakeoverStatus`). ProxyPanel's handler (`ProxyPanel.tsx:80-104`) toasts the raw id:
    `t("proxy.takeover.enabled", { app: appType })` → "claude routing enabled".
  - The app label is re-derived by five ternary chains (`useProxyStatus.ts:196-208`, `failover.ts:221-228`,
    `FailoverToggle.tsx:36-43`, `ProxyToggle.tsx:35-44`, `ProxyPanel.tsx:306`) although `apps.<id>` i18n keys exist
    for every `AppId` in all four locales.
- **Proposed solution**:
  - Delete `useProxyTakeoverStatus` and `useSetProxyTakeoverForApp` from `src/lib/query/proxy.ts`. ProxyPanel uses
    `useProxyTakeoverStatusQuery()` and `useProxyStatus().setTakeoverForApp`, drops its own toasts (the hook's
    `onSuccess`/`onError` already toast) and keeps a `catch` that only swallows.
  - Replace the five label chains with `t(\`apps.${appType}\`, { defaultValue: appType })`. Do not add a new
    hard-coded name map, and leave AppSwitcher's tab labels (`AppSwitcher.tsx:55-64`, deliberately "Claude Code")
    unchanged.
- **Acceptance criteria**: Exactly one query definition and one mutation for takeover; no `refetchInterval` on
  `["proxyTakeoverStatus"]`; toggling takeover in ProxyPanel shows one toast with "Claude"/"Codex"/… and invalidates
  `["proxyStatus"]`; no app-label ternary chains remain in the five files.
- **Test plan**: `tests/components/ProxyPanel.takeover.test.tsx` (new): `"takeover toggle toasts the display name once"`,
  `"takeover toggle invalidates proxyStatus"`. Update the mocks in `ProxyPanel.listenAddress.test.tsx:42-43`; adjust
  label assertions in `tests/hooks/useProxyStatus.test.tsx` and `tests/lib/failover.test.tsx` if they pin the old
  literals.
  `pnpm vitest run tests/components/ProxyPanel* tests/hooks/useProxyStatus.test.tsx tests/lib/failover.test.tsx tests/i18n && pnpm typecheck`
- **Risks / compat**: Toast text changes from raw ids to display names (intended). `useProxyStatus().isPending`
  aggregates start/stop pending too, so ProxyPanel's switches are also disabled while the server starts or stops
  (acceptable; say so in the PR). Command names unchanged.
- **Depends on**: none
- **Review notes**:
  - Skeptic 1: the last phase explicitly kept the 2 s poll as "harmless" (`docs/roadmap/next-phase/FEARCH.md:348-349`);
    skeptic 2's writer analysis shows it is also unnecessary. This ticket reverses that decision for consolidation,
    not as a bug fix; the user-visible fix is the raw-id toast.
  - Changed: dropped the new `src/config/appDisplayNames.ts` (a fourth hard-coded map) in favour of the existing
    `apps.*` keys; the label fallbacks were unreachable anyway (the toggles render only for claude/codex/gemini/
    grokbuild, `App.tsx:1283-1301`). "Leaves proxyStatus stale" is at most 2 s (it polls while running).
  - Sequence with FU-22 (same `useProxyStatus.ts`).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-22"></a>

### FU-22: Delete the dead is_proxy_running / is_live_takeover_active / get_request_detail IPC surface and its frontend wrappers
- **Origin**: follow-up FU-22
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: src/lib/api/proxy.ts, src/hooks/useProxyStatus.ts, src/lib/api/usage.ts, src/lib/query/usage.ts, tests/components/SettingsDialog.test.tsx, tests/msw/handlers.ts, src-tauri/src/lib.rs, src-tauri/src/commands/proxy.rs, src-tauri/src/commands/usage.rs, src-tauri/src/services/usage_stats.rs, src-tauri/src/services/proxy.rs
- **Problem**: No production callers remain for: `proxyApi.isProxyRunning` / `isLiveTakeoverActive`
  (`src/lib/api/proxy.ts:29-37`); `checkRunning` / `checkTakeoverActive` returned by `useProxyStatus`
  (`src/hooks/useProxyStatus.ts:256-272`, returned at `:297-299`; only referenced by the mock in
  `tests/components/SettingsDialog.test.tsx:32-33`); `useRequestDetail` (`src/lib/query/usage.ts:334-340`);
  `usageApi.getRequestDetail` (`src/lib/api/usage.ts:141-143`). The commands are still registered
  (`src-tauri/src/lib.rs:1447-1448`, `:1470`) and defined at `commands/proxy.rs:265`, `:271` and
  `commands/usage.rs:152`. Their only backend callees then become dead too: `Database::get_request_detail`
  (`services/usage_stats.rs:1566`, an `impl Database` method called as `db.get_request_detail`) and
  `ProxyService::is_takeover_active` (`services/proxy.rs:2141`). MSW handler: `tests/msw/handlers.ts:361`. They
  widen the webview command surface and mislead readers about how proxy status is polled.
- **Proposed solution**: Remove the TS wrappers, hook helpers and their mocks; unregister and delete the three
  commands; delete `Database::get_request_detail` and `ProxyService::is_takeover_active`; keep the DAO-level
  `is_live_takeover_active` / `is_live_takeover_active_sync` (`database/dao/proxy.rs:498,513`, used by
  `services/proxy.rs:902` and the tray) and the `RequestLogDetail` type (still used by other queries); drop the MSW
  handler.
- **Acceptance criteria**:
  `grep -rn "is_proxy_running\|get_request_detail\|checkRunning\|checkTakeoverActive\|useRequestDetail\|isLiveTakeoverActive\|fn is_takeover_active" src tests src-tauri/src/lib.rs src-tauri/src/commands src-tauri/src/services`
  returns nothing (the tray's local variable `is_proxy_running` in `tray.rs` is out of the grep scope);
  `pnpm typecheck`, `pnpm test:unit`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass.
- **Test plan**: No new tests; run `pnpm typecheck && pnpm test:unit` and
  `cd src-tauri && cargo clippy --all-targets -- -D warnings && cargo test`.
- **Risks / compat**: Removing Tauri commands is safe only because no caller exists (grep above). Tauri 2 here has no
  command manifest/capability list to update (`build.rs` is plain `tauri_build::build()`).
- **Depends on**: none
- **Prior review notes**: FEARCH-04 and FEUX-10 removed the last consumers but deliberately left the API layer.
- **Review notes**:
  - Skeptic 2 corrections applied: `get_request_detail` is an `impl Database` method, not `UsageStats`;
    `ProxyService::is_takeover_active` loses its only caller and is deleted too (clippy would not flag it because
    `ProxyService` is publicly re-exported, `lib.rs:61-67`).
  - Batch with PROXYCORE-09 (deletes `update_proxy_config` from the same files) and sequence with FEARCH-31 (same
    `useProxyStatus.ts`).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feux-16"></a>

### FEUX-16: Format dates, numbers and relative times with the app UI language (usage + sessions + footers), and fix Japanese 億
- **Origin**: backlog FEUX-16
- **Type**: i18n
- **Priority**: P2
- **Effort**: M
- **Files**: src/i18n/format.ts (new), src/components/usage/format.ts, src/components/usage/ProviderStatsTable.tsx, src/components/usage/ModelStatsTable.tsx, src/components/usage/UsageHero.tsx, src/components/usage/RequestLogTable.tsx, src/components/sessions/utils.ts, src/components/sessions/SessionItem.tsx, src/components/sessions/SessionMessageItem.tsx, src/components/sessions/SessionManagerPage.tsx, src/components/UsageFooter.tsx, src/components/SubscriptionQuotaFooter.tsx, src/components/CopilotQuotaFooter.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/i18n/format.test.ts (new), tests/components/usageFormat.test.ts, tests/components/sessionUtils.test.ts
- **Problem**:
  - **The OS locale is used instead of the app language.** These call sites format with the WebView's OS locale,
    not the language chosen in Settings:
    - `src/components/sessions/utils.ts:91` `new Date(value).toLocaleString()` and `:109` `toLocaleDateString()`;
    - `ProviderStatsTable.tsx:100,103` and `ModelStatsTable.tsx:97,100` (`stat.requestCount.toLocaleString()`,
      `stat.totalTokens.toLocaleString()`);
    - `UsageHero.tsx:290,292,308`;
    - `usage/format.ts:91,96` (`value.toLocaleString()`).

    Example: an English UI on a German OS shows `6.12.2026, 14:03:00` and `1.234`, while the neighbouring cells
    formatted with `fmtInt(x, locale)` show `1,234`.
  - **One cell mixes two formats.** The tooltip at `RequestLogTable.tsx:278` is
    `` `Raw: ${log.inputTokens.toLocaleString()}` `` (hard-coded English, OS locale), next to
    `fmtInt(freshInput, locale)` at `:282`. The key `usage.rawInputLabel` exists in all four locales but is unused
    here. Its ja value is the Chinese "原始".
  - **Relative time is implemented four times, and none of the copies pluralizes**:
    - the copies are `UsageFooter.tsx:430-450`, `SubscriptionQuotaFooter.tsx:81-94`, `CopilotQuotaFooter.tsx:20-33`
      and `sessions/utils.ts:94-110`;
    - en `usage.daysAgo` = "{{count}} day ago" gives "3 day ago";
    - en `sessionManager.daysAgo` = "{{count}} days ago" gives "1 days ago".
  - **Japanese uses the Chinese digit.** `usage/format.ts:88-91` groups `zh` and `ja` and returns `亿` (Simplified
    Chinese) for Japanese; Japanese uses `億`. The CJK branch also calls `toLocaleString()` without a locale.
- **Proposed solution**:
  - **New module `src/i18n/format.ts`** (React-free except the hook):
    - `toIntlLocale(lang)`: move the body of `getLocaleFromLanguage` here from `usage/format.ts:47-58`.
      `usage/format.ts` keeps re-exporting it under the old name, so existing imports still work.
    - `formatDateTime(value, locale, opts?)`, `formatDate(value, locale, opts?)` and `formatNumber(n, locale, opts?)`.
    - `formatRelativeTime(tsMs, nowMs, locale, { justNowLabel, absoluteAfterDays?, style? })`:
      - under 60 s it returns `justNowLabel`;
      - otherwise minutes, hours or days via `Intl.RelativeTimeFormat(locale, { numeric: "always", style })`;
      - `style` defaults to `"short"`, the closest to today's "5 min ago" and safe for the nowrap footers;
      - when `absoluteAfterDays` is set and `days >= absoluteAfterDays`, it returns `formatDate(tsMs, locale)`.
    - **Formatter cache**: keep the `Intl.*Format` instances in module-level `Map`s, keyed by locale plus
      serialized options. `formatRelativeTime` runs for every visible session row.
    - `useAppLocale()` returns `toIntlLocale(i18n.resolvedLanguage ?? i18n.language)`.
  - **Replace all four relative-time copies.**
    - The footers keep no cutoff, as today.
    - Sessions use `absoluteAfterDays: 7`, as today.
    - `sessions/utils.ts` stays React-free and takes `locale` as a parameter. Its callers pass it: `SessionItem.tsx:109`,
      `SessionManagerPage.tsx:1639` (`formatTimestamp`) and `SessionMessageItem.tsx:88`. Each gets it from
      `useAppLocale()`.
  - **Locale cleanup**:
    - Once `grep -rn "minutesAgo\|hoursAgo\|daysAgo" src` is empty, remove `usage.{minutesAgo,hoursAgo,daysAgo}` and
      `sessionManager.{minutesAgo,hoursAgo,daysAgo}` from all four locales.
    - Keep the `justNow` keys.
    - Change ja `usage.rawInputLabel` to a Japanese term (e.g. "未加工").
  - **`formatTokensShort`**: give `ja` its own branch with `億`/`万`. Pass `zh-CN`/`ja-JP` to `toLocaleString` in the
    CJK branches, and the resolved locale in the default branch.
  - **Raw label**: ``${t("usage.rawInputLabel")}: ${fmtInt(log.inputTokens, locale)}``.
  - **Call sites**: migrate the usage and sessions call sites above. `fmtInt(x, locale)` is fine for integer cells.
- **Acceptance criteria**:
  - `grep -rnE "toLocale(Date|Time)?String\(\)" src/components/usage src/components/sessions src/components/UsageFooter.tsx src/components/SubscriptionQuotaFooter.tsx src/components/CopilotQuotaFooter.tsx --exclude=DataSourceBar.tsx`
    returns nothing.
  - With Node ICU, `formatRelativeTime` gives:
    - en-US short: "1 day ago", "3 days ago", "5 min. ago";
    - zh-CN: "5分钟前";
    - ja-JP: "3 日前".
  - Session times older than 7 days show an absolute date.
  - `formatTokensShort(123456789, "ja", 2) === "1.23 億"`. The existing zh-TW expectations in
    `tests/components/usageFormat.test.ts` still pass.
  - localeParity, usedKeys and `pnpm typecheck` pass after the key removals.
- **Test plan**:
  - New `tests/i18n/format.test.ts`:
    - `"relative time pluralizes per locale"` (en-US, zh-CN, zh-TW, ja-JP; short and long);
    - `"just now under 60s"`;
    - `"absoluteAfterDays switches to a date"`;
    - `"formatDateTime uses requested locale"` (pass `timeZone: "UTC"`);
    - `"formatNumber groups digits per locale"` (en-US `1,234`, de-DE `1.234`);
    - `"reuses cached formatters"`: spy on `Intl.RelativeTimeFormat` and call twice.
  - `tests/components/usageFormat.test.ts`: `"formats Japanese token units with 億/万"`.
  - `tests/components/sessionUtils.test.ts`: **add** (the file has none today) `formatRelativeTime` cases with fixed
    `now`, and a `formatTimestamp` case with an explicit locale.
  - Run `pnpm vitest run tests/i18n/format.test.ts tests/components/usageFormat.test.ts tests/components/sessionUtils.test.ts`,
    then `pnpm test:unit` and `pnpm typecheck`.
- **Risks / compat**:
  - Wording changes slightly: en "5 min ago" becomes "5 min. ago".
  - Node ICU (CI) and WebView ICU may differ in spacing (e.g. zh-TW "5 分鐘前"). Assert exact strings only for Node
    output.
  - `Intl.RelativeTimeFormat` exists in every supported WebView. No persisted data is involved.
- **Depends on**: none
- **Prior review notes**:
  - All call sites, the plural bugs, the ja 亿 bug and the Intl output were verified again at 8e8ebd9; only line numbers
    moved.
  - `absoluteAfterDays` is required; without it, sessions would show "45 days ago".
  - Narrowed to an M core. Still deferred (backlog "Follow-ups surfaced by review" item 4): `BackupListSection.tsx:44`,
    `WebdavSyncSection.tsx:153,939,953`, `UnifiedSkillsPanel.tsx:65` and `SkillCard.tsx:96`. Move them to the new
    helpers in a later S ticket.
  - `RequestDetailPanel.tsx` already uses `fmtInt` with the locale (FEUX-10); leave it.
- **Review notes**:
  - **Both skeptics confirmed** every call site and the Node ICU strings.
  - **Corrections applied**:
    - Removed `DataSourceBar.tsx`: it is dead code, and the acceptance grep now excludes it. Do **not** edit it;
      DATA-32 decides whether it is re-mounted or deleted.
    - `sessionUtils.test.ts` has no relative-time cases today, so the plan says "add", not "update".
  - **Amendments applied**:
    - `style` option, default `"short"`. The footers render `whitespace-nowrap text-[10px]` inline
      (`UsageFooter.tsx:146-153`), and the long style is about 40% wider.
    - Per-locale formatter cache.
    - ja `rawInputLabel` fix.
  - **Implementer**:
    - Effort is at the top of M (about 17 files). If it overruns, ship usage, sessions and the helpers first, and
      leave the three footers plus their `usage.*Ago` keys for a follow-up S ticket. Do not delete keys that are
      still used.
    - Coordinate with FEUX-31: it allowlists the six `*Ago` keys until this ticket removes them.
    - Other tickets edit nearby lines in the same files: FEUX-24 and FEUX-28 (`ProviderStatsTable`, `RequestLogTable`),
      FEUX-22 and FEUX-29 (sessions), and DATA-29 (session page). Rebase onto them; do not re-implement their changes.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feux-24"></a>

### FEUX-24: Show one row per provider and app in the usage provider table (duplicate "default" rows, duplicate React keys)
- **Origin**: new
- **Type**: fix
- **Priority**: P2
- **Effort**: S
- **Files**: src-tauri/src/services/usage_stats.rs, src/types/usage.ts, src/components/usage/ProviderStatsTable.tsx, tests/components/ProviderStatsTable.test.tsx
- **Problem**:
  - **The query groups by app, but the result drops the app.** `get_provider_stats` groups by provider **and**
    app: `GROUP BY l.provider_id, l.app_type` / `GROUP BY provider_id, app_type` (`usage_stats.rs:1266,1278,1280`).
    The DTO has no app field: `ProviderStats { provider_id, provider_name, … }` (`:80-88`; TS `src/types/usage.ts:98-106`).
  - **The same id occurs in several apps.**
    - Provider ids are unique only per app (`PRIMARY KEY (id, app_type)`, `database/schema.rs:47`).
    - The live-config import creates a provider with id and name `"default"` for each app
      (`services/provider/live.rs:1715-1718`).
    - So a user with Claude and Codex gets two rows named "default", with no hint which app each belongs to.
  - **`claude-desktop` stays separate.** The outer `GROUP BY` uses the **raw** `app_type`, so `claude-desktop` rows
    stay apart from `claude`, even under the dashboard's folded "claude" filter (`:1195-1197`). This contradicts the
    comment at `types/usage.ts:170-171`, which says the backend collapses `claude-desktop` in every dashboard query.
  - **Row keys collide.** `ProviderStatsTable.tsx:95` keys rows by `stat.providerId`. Those rows share a React key, so
    React may reuse or drop rows on every refresh.
- **Proposed solution**:
  - **Backend**: add `#[serde(default)] pub app_type: String` to `ProviderStats`, and fill it from column 1 in the row
    mapper (`:1297`, the only constructor). This is an additive JSON field with no schema change. **Do not fold
    `claude-desktop`** in this query: Claude Desktop providers are distinct rows in `providers`, so folding would merge
    different providers that share an id.
  - **TS**: add `appType?: string` to `ProviderStats`. Fix the `types/usage.ts` comment to say that provider stats keep
    `claude-desktop` rows separate.
  - **Table**:
    - key rows by `` `${stat.appType ?? ""}:${stat.providerId}` ``;
    - when a provider name occurs more than once in the result, render the app label next to it with
      ``t(`apps.${appType}`, { defaultValue: appType })``. That family covers every `AppId`, `claude-desktop` included,
      and is guarded by `dynamicKeys.test.ts`.
- **Acceptance criteria**:
  - **Rust**: with logs for `("default","claude")` and `("default","codex")`, `get_provider_stats` returns two rows,
    with `app_type` "claude" and "codex".
  - **Rust**: with `("default","claude")` and `("default","claude-desktop")` under the `"claude"` filter, it returns
    two rows with their raw app types.
  - **Frontend**: two stats with the same `providerId` and name but different `appType` render two rows, each showing
    its app label ("Claude", "Claude Desktop"), and React logs no duplicate-key warning. A unique name shows no app
    label.
- **Test plan**:
  - Rust, next to `test_get_provider_stats_with_time_filter`:
    - `test_get_provider_stats_keeps_same_id_apart_per_app`;
    - `test_get_provider_stats_keeps_claude_desktop_rows_apart_under_claude_filter`.

    Run `cd src-tauri && cargo test --lib usage_stats`.
  - `tests/components/ProviderStatsTable.test.tsx`: `"renders same provider id from two apps as two labelled rows"`,
    with a spy on `console.error` for the key warning. Run `pnpm vitest run tests/components/ProviderStatsTable.test.tsx`.
- **Risks / compat**:
  - Older frontends ignore the extra field.
  - The change touches DATA-owned `usage_stats.rs`: one struct field and one mapper line.
  - FEUX-16 edits the number cells of the same table; rebase onto it.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the ticket.
  - **Changes**:
    - The label family is now `apps.*`, because `usage.appFilter` has no `claude-desktop` key.
    - Added the explicit "do not fold" decision and its reason.
    - Added the `claude-desktop` Rust case.
    - The misleading doc comment is now fixed.
  - Kept P2: the duplicate React keys are a real rendering bug for users with a live-imported "default" provider in
    two apps.
  - The dashboard's provider filter options already dedupe by name (`UsageDashboard.tsx:182-191`); leave them.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feux-18"></a>

### FEUX-18: Add a search filter to the installed Skills and MCP server lists
- **Origin**: backlog FEUX-18
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: src/components/common/ListSearchInput.tsx (new), src/components/common/matchesQuery.ts (new), src/components/skills/UnifiedSkillsPanel.tsx, src/components/mcp/UnifiedMcpPanel.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/matchesQuery.test.ts (new), tests/components/UnifiedSkillsPanel.test.tsx, tests/components/UnifiedMcpPanel.test.tsx (new)
- **Problem**:
  - Both management lists render every entry and offer no way to narrow them: `UnifiedMcpPanel.tsx:171`
    (`serverEntries.map(…)`) and `UnifiedSkillsPanel.tsx:435` (`skills.map(…)`).
  - The discovery page already filters by name and repo (`SkillsPage.tsx:97` `searchQuery`, `:339-351`).
  - Users with dozens of skills or MCP servers must scroll and scan to toggle per-app enablement.
- **Proposed solution**:
  - **`matchesQuery(query, fields: unknown[])`** (pure):
    - case-insensitive;
    - whitespace-separated terms must all match some field;
    - an empty query matches everything;
    - array fields are flattened;
    - non-string values are ignored. `McpServerSpec` is `[key: string]: any`, so a malformed imported config must not
      throw.
  - **Fields matched**:
    - MCP: `id`, `name`, `description`, each `tags` entry, `server.command` and `server.url` (only when
      `typeof === "string"`).
    - Skill: `name`, `description`, `directory`, `` `${repoOwner}/${repoName}` ``.
  - **`ListSearchInput`**:
    - a search icon and an `aria-label`;
    - a clear button named `common.clear`;
    - Escape clears the query. App ignores Escape inside editable targets (`App.tsx:623`).
  - **Placement**:
    - Skills: inside the existing `justify-between` header row (`UnifiedSkillsPanel.tsx:362`), before the action
      buttons.
    - MCP: `AppCountBar` renders bare at `UnifiedMcpPanel.tsx:145`. Wrap it and the input in a new
      `flex items-center justify-between gap-2` row.
  - **Filtering**:
    - `useMemo` filtered arrays;
    - `isLast` uses the **filtered** length (MCP `:179`, Skills `:447`);
    - `AppCountBar` counts stay totals.
  - **Empty result**: show `common.noMatches` ("No matches for “{{query}}”", a new key in all four locales), not the
    "nothing installed" state. The existing `omo…noMatches` key is in a different namespace.
  - The search state is local and not persisted.
- **Acceptance criteria**:
  - Typing filters rows live, clearing restores the full list, and the toggles still work on filtered rows.
  - The last visible row has no trailing border, and an empty result shows the no-match message.
  - A server whose spec has a non-string `command` does not throw while filtering.
- **Test plan**:
  - `tests/components/matchesQuery.test.ts`: multi-term AND, case-insensitivity, undefined and non-string fields,
    array flattening, empty query.
  - `tests/components/UnifiedSkillsPanel.test.tsx`: `"filters installed skills by search query"`.
  - `tests/components/UnifiedMcpPanel.test.tsx` (new; mock `@/hooks/useMcp`): `"filters servers by command and tag"`,
    `"shows no-match state"`, `"Escape clears the query"`.
  - Run `pnpm vitest run tests/components/matchesQuery.test.ts tests/components/UnifiedSkillsPanel.test.tsx tests/components/UnifiedMcpPanel.test.tsx`.
- **Risks / compat**: UI only. FEUX-27, SYNC-27 and SYNC-30 edit the same panels; rebase onto them.
- **Depends on**: none
- **Prior review notes**: confirmed as a feature gap, not a bug. The filtered-`isLast` amendment and the explicit
  `common.noMatches` key are required.
- **Review notes**:
  - Skeptic 1 confirmed the ticket.
  - Applied skeptic 1's amendments: `tags` is a `string[]` (flatten it), `typeof` guards for the any-typed spec, and an
    explicit MCP header row.
  - Do not refactor `SkillsPage`'s own filter in this ticket (scope).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feux-26"></a>

### FEUX-26: Stop the prompt list from flashing "Loading" on every toggle/save and stop unhandled rejections from the prompt switch
- **Origin**: new
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: src/hooks/usePromptActions.ts, src/components/prompts/PromptPanel.tsx, src/components/prompts/PromptListItem.tsx, tests/components/PromptPanel.test.tsx (new)
- **Problem**:
  - **The list flashes on every action.**
    - Prompts are not on TanStack Query. `reload` (`usePromptActions.ts:14-33`) sets `loading` to true on every call.
    - `PromptPanel.tsx:112-115` replaces the whole list with the loading text whenever `loading` is true.
    - `reload` runs after every save, delete, enable, toggle and import (`:38,52,66,116,132`), so each action makes the
      list disappear and reappear.
  - **A failed toggle is an unhandled rejection.** `toggleEnabled` (`:76-125`) re-throws after its rollback and toast
    (`:123`), and `PromptListItem.tsx:34` (`onChange={(newEnabled) => onToggle(id, newEnabled)}`) drops the promise.
    This is the class of bug FEUX-07 fixed for session delete.
  - **The rollback can restore the wrong state.** A second click while a toggle is in flight starts a second
    optimistic update. Its rollback snapshot, taken from the render closure (`const previousPrompts = prompts;`,
    `:79`), may already be the first toggle's optimistic state.
  - **An IPC call and a file read are wasted per action.** Every `reload` also calls
    `promptsApi.getCurrentFileContent(appId)` (`:20-26`) and stores `currentFileContent`, which nothing reads.
- **Proposed solution**:
  - **Loading state**:
    - Replace `loading` with "is the data for the current `appId` loaded?": track `loadedAppId` and set it after a
      successful (or failed) load.
    - Background reloads for the same app stay silent.
    - PromptPanel shows the loading text only while `loadedAppId !== appId`. So a changed `appId` never shows the
      previous app's prompts.
  - **Toggle**:
    - PromptPanel wraps it: `onToggle={(id, on) => void toggleEnabled(id, on).catch(() => {})}`. The hook has already
      shown the toast.
    - Track `pendingToggleId` and pass `disabled` to every `PromptToggle` while a toggle is pending. `PromptToggle`
      already supports `disabled` (`PromptToggle.tsx:6,27`).
    - Take the rollback snapshot from a ref that holds the latest prompts.
  - **File content**: remove the `getCurrentFileContent` call and `currentFileContent` from the hook. Keep the API
    wrapper and the Tauri command.
- **Acceptance criteria**:
  - After the first load, toggling or saving never renders `prompts.loading`.
  - Re-rendering the panel with a different `appId` shows the loading text until that app's prompts arrive, not the
    old list.
  - A rejected `enablePrompt` produces one error toast, the switch rolls back, and no unhandled rejection is reported.
  - While a toggle is pending, the switches are disabled.
  - The prompts panel does not call `getCurrentFileContent`.
- **Test plan**:
  - New `tests/components/PromptPanel.test.tsx` (mock `@/lib/api` `promptsApi`):
    - `"does not flash the loading state on reload"`;
    - `"shows loading again when appId changes"`;
    - `"failed toggle rolls back without an unhandled rejection"`: spy with `process.on("unhandledRejection")` and flush
      microtasks;
    - `"disables switches while a toggle is pending"`.
  - Run `pnpm vitest run tests/components/PromptPanel.test.tsx tests/components/PromptListItem.test.tsx`.
- **Risks / compat**: UI only; the backend command stays registered.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the ticket.
  - **Changes**:
    - Replaced "initial load only" with `loadedAppId` (skeptic 1): `PromptPanel` is not keyed by `appId`
      (`App.tsx:940-945`).
    - Added the ref-based rollback snapshot.
  - **Conflict with FEAT-06 (skeptic 2)**: FEAT-06 planned to read `currentFileContent`.
    - Resolution: this ticket removes the eager load, and FEAT-06's import action calls
      `promptsApi.getCurrentFileContent(appId)` on demand, which also guarantees fresh content.
    - FEAT-06 and FEAT-07 also edit these files; rebase onto them.
  - Keep the frontend disable payload unchanged (`upsertPrompt` with `enabled: false`); the SYNC backfill-on-disable
    path depends on it.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feux-27"></a>

### FEUX-27: Expose per-app enable state and names on the MCP/Skills app toggle buttons
- **Origin**: new
- **Type**: a11y
- **Priority**: P3
- **Effort**: S
- **Files**: src/components/common/AppToggleGroup.tsx, src/components/mcp/UnifiedMcpPanel.tsx, src/components/skills/UnifiedSkillsPanel.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/AppToggleGroup.test.tsx (new)
- **Problem**:
  - **The toggles expose no state and no label.** `AppToggleGroup.tsx:29-37` renders each app as an icon-only
    `<button onClick={() => onToggle(app, !enabled)}>`:
    - there is no `aria-pressed` and no `aria-label`;
    - the state is shown only by opacity (`:33`);
    - the app label lives only in a tooltip (`:39-44`), which is not rendered while closed.
  - **They are the main controls of three lists**: the MCP list (`UnifiedMcpPanel.tsx:287-291`), the installed
    skills list (`UnifiedSkillsPanel.tsx:569-573`) and the skills import dialog (`:827`). That is six toggles per row
    (`SKILLS_APP_IDS`/`MCP_APP_IDS`).
  - **Screen readers get no context.** A screen-reader user hears only the icon's `alt` ("Claude", "Codex", … from
    `BrandIcons.tsx:19,32,45`), with no on/off state and no hint of which server or skill the row belongs to.
  - FEUX-13 named icon-only buttons but did not cover this group.
- **Proposed solution**:
  - **Each button** gets `aria-pressed={!!enabled}` and `aria-label={label}`, the brand label from `APP_ICON_MAP`
    (not translated, as today). Wrap the icon in `<span aria-hidden="true">`.
  - **The container** gets `role="group"` and an optional `ariaLabel` prop.
  - **All three callers** pass `t("common.appToggleGroup", { name })`, "Enabled apps for {{name}}", a new key in all
    four locales. The name is the server name or id for MCP, and the skill name (falling back to its directory) for
    the installed list and the import dialog.
- **Acceptance criteria**:
  - `getByRole("button", { name: "Claude", pressed: true })` finds the Claude toggle of an enabled row; disabled apps
    report `pressed: false`; clicking still calls `onToggle(app, !enabled)`.
  - In the MCP list the group is reachable as `getByRole("group", { name: /fetch/ })`.
  - The visual output is unchanged.
- **Test plan**:
  - New `tests/components/AppToggleGroup.test.tsx`: pressed state, names, group label, a click calls `onToggle`.
  - Run `pnpm vitest run tests/components/AppToggleGroup.test.tsx tests/components/UnifiedSkillsPanel.test.tsx tests/components/a11yNamesPanels.test.tsx`.
- **Risks / compat**:
  - The accessible names stay "Claude" and so on, so the existing name-based queries keep matching.
  - FEUX-18, SYNC-27 and SYNC-30 edit the same panels; rebase onto them.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the ticket.
  - Added two items from the skeptics: the decorative icon (skeptic 1) and the group label for the import-dialog
    caller (skeptic 2).
  - usedKeys and localeParity catch a missing locale entry for the new key.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feux-29"></a>

### FEUX-29: Add "Copy conversation as Markdown" to the session detail pane
- **Origin**: new (supersedes the copy half of FEAT-05)
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: src/components/sessions/utils.ts, src/components/sessions/SessionManagerPage.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/sessionUtils.test.ts, tests/components/SessionManagerPage.test.tsx
- **Problem**:
  - **There is no way to copy a whole conversation.** The session detail pane can copy a single message
    (`SessionManagerPage.tsx:583-591` `handleMessageCopy`) and the resume command (`:593-615`), and `sessionsApi` has
    no export of any kind.
  - Users who want to paste a transcript into an issue, a doc or another model have to copy dozens to hundreds of
    messages one by one.
  - **Everything needed is already loaded**: `messages` from `useSessionMessagesQuery`, the `handleCopy` helper with
    toasts (`:568-581`), and `shouldHideCodexMessageFromToc` (`utils.ts:238-246`) to drop the injected Codex
    boilerplate.
- **Proposed solution**:
  - **Pure helper** in `sessions/utils.ts`:
    `formatSessionMarkdown({ title, meta: Array<[label: string, value: string]>, messages, roleLabel, formatTs, skip? })`
    returns:
    - `# {title}`;
    - a bullet list of the meta (provider label, session id, project dir, last active);
    - `---`;
    - per message: `### {roleLabel(role)}`, plus ` · {formatTs(ts)}` when `ts` is set, a blank line, and the content
      verbatim.

    A doc comment states that message content containing `#` headings or `---` is copied verbatim and can blur the
    transcript's structure.
  - **Codex**: for Codex sessions, pass `skip = (m) => shouldHideCodexMessageFromToc(m.content)`.
  - **Button**:
    - An icon button with an `aria-label` and a tooltip, in the conversation header (`:1818-1845`), next to the find
      button.
    - Put both in one `ml-auto flex` group, so the copy button stays visible while find is open.
    - It is disabled while messages load or when there are none.
    - It calls `handleCopy(markdown, t("sessionManager.conversationCopied"))`.
  - **Arguments**: `roleLabel` uses the existing `getRoleLabel` (`utils.ts:168`), and `formatTs` uses the page's
    timestamp formatter. If FEUX-16 landed first, that is its locale-aware formatter.
  - New keys `sessionManager.copyConversation` and `sessionManager.conversationCopied` in all four locales.
- **Acceptance criteria**:
  - For two messages (a user message with `ts`, an assistant message without), the helper returns the exact expected
    Markdown, including the title and the meta list. The test injects `roleLabel` and `formatTs` stubs, so no locale
    or timezone leaks in.
  - Codex AGENTS.md and `<environment_context>` messages are omitted for Codex sessions only.
  - Clicking the button writes that text with `navigator.clipboard.writeText` and shows the success toast. The button
    is disabled for an empty session.
- **Test plan**:
  - `tests/components/sessionUtils.test.ts`: `"formatSessionMarkdown renders title, meta and messages"` and
    `"skips codex boilerplate when asked"`.
  - `tests/components/SessionManagerPage.test.tsx`: `"copies the conversation as markdown"` (stub
    `navigator.clipboard`).
  - Run both files.
- **Risks / compat**:
  - Very long sessions produce large clipboard payloads, bounded by what is already in memory.
  - FEUX-16, FEUX-22 and DATA-29 edit the same files; rebase onto them.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the ticket.
  - Added: injected stubs in the snapshot test (skeptic 2), the documented Markdown ambiguity (skeptic 1), and the
    button placement relative to the `ml-auto` find button.
  - **FEAT-05 overlap** (both FEAT skeptics):
    - This ticket owns "Copy as Markdown".
    - A "Save as .md" follow-up should reuse `formatSessionMarkdown`, with a backend-owned save dialog, so the webview
      never supplies the write path. It is not part of this ticket.
- **Verdict**: ACCEPT_WITH_CHANGES
- **Notes from merged duplicates** (apply them here):
  - From FEAT-05 (rejected by the FEAT editor as a duplicate of FEUX-29):
    - Without the copy half, all that is left is "Save as Markdown…". As proposed it adds an IPC command that writes
    webview-supplied content to a webview-supplied path. A `.md` allowlist does not protect the agent instruction
    files `~/.claude/CLAUDE.md`, `~/.codex/AGENTS.md` and `~/.gemini/GEMINI.md` (skeptic 2).
    - The gain over "copy, then paste into a file" is small.
    - Deferred. If it is ever revived, write it as an S follow-up to FEUX-29 with a backend-owned dialog:
    `save_session_markdown(default_name, content)` calls `blocking_save_file()` with an md filter and writes only to
    the path the user picked. No `save_file_dialog` change is needed.

---

<a id="feux-31"></a>

### FEUX-31: Use English plural forms for count messages ("1 skill", "Deleted 1 session") and guard new count strings
- **Origin**: new (backlog "Follow-ups surfaced by review" item 7, not ticketed)
- **Type**: i18n
- **Priority**: P3
- **Effort**: S
- **Files**: src/i18n/locales/en.json, tests/i18n/pluralForms.test.ts (new)
- **Problem**:
  - **No count string pluralizes.** 43 en strings interpolate `{{count}}`, and en.json has no `_one`/`_other` key.
    - Many read wrong for 1, e.g. `skills.count` "{{count}} skills", `prompts.count`,
      `sessionManager.batchDeleteSuccess` "Deleted {{count}} sessions", `providerForm.fetchModelsSuccess`,
      `mcp.unifiedPanel.importSuccess`, `env.warning.description`, `health.consecutiveFailures`,
      `deeplink.prompt.length` "{{count}} characters" and `skills.skillssh.installs` "{{count}} installs".
    - Others fall back to "(s)": `mcp.serverCount`, `skills.updatesFound`, `env.confirm.message`,
      `copilot.accountCount`, `codexOauth.accountCount`, `workspace.dailyMemory.matchCount`, …
  - **The plumbing is already in place.**
    - The callers pass `count`.
    - i18next 25.5.2 with v4 JSON and no `compatibilityJSON` would pick `_one`/`_other` through `Intl.PluralRules`.
    - `tests/i18n/localeParity.test.ts:21` already compares plural variants by base key, and
      `tests/i18n/usedKeys.test.ts:88-93` accepts `key_other`.
- **Proposed solution**:
  - **en.json**: replace each noun-bearing count string with `key_one` + `key_other` and drop "(s)". For example,
    `"count_one": "{{count}} skill"`, `"count_other": "{{count}} skills"`.
  - **zh, zh-TW and ja keep their bare keys.** i18next tries `key_other` and then the bare `key` within the same
    language, so they are unchanged.
  - **Leave the count-neutral strings bare** and list them in `COUNT_NEUTRAL_KEYS`:
    - `settings.updateAllTools`, `sessionManager.selectedCount`, `mcp.enabledCount`, `env.actions.deleteSelected`;
    - `skills.updateAll`, `skills.importSelected`, `deeplink.mcp.serverCount`;
    - `usage.multiplePlans` (always ≥ 2);
    - the six `usage/sessionManager.{minutesAgo,hoursAgo,daysAgo}` keys. FEUX-16 deletes those; drop them from the
      list when it does.
  - **New guard `tests/i18n/pluralForms.test.ts`**:
    - every bare en key whose value contains `{{count}}` must be in `COUNT_NEUTRAL_KEYS`;
    - every `_one` key has an `_other` sibling with the same placeholders;
    - each converted key, called with a **numeric** `count` of 1 and 2 on a real i18next instance with the en
      resources, returns its `_one`/`_other` text.
- **Acceptance criteria**:
  - With the real en resources:
    - `t("skills.count", { count: 1 })` = "1 skill" and `{ count: 2 }` = "2 skills";
    - `t("sessionManager.batchDeleteSuccess", { count: 1 })` = "Deleted 1 session".
  - zh output is unchanged: `t("skills.count", { count: 1 })` in zh returns the existing zh text.
  - localeParity, usedKeys and the new guard pass. Adding a bare en `{{count}} things` key fails the guard.
- **Test plan**:
  - New `tests/i18n/pluralForms.test.ts`: create an i18next instance with the real en and zh resources, loaded as
    `dynamicKeys.test.ts` loads them, and run the cases above.
  - Run `pnpm vitest run tests/i18n`.
- **Risks / compat**:
  - Strings only. i18next skips plural handling when `count` is a **string**, and en would then show the raw key,
    because the bare key is gone. No such caller exists today.
  - Rule for implementers: always pass `count` as a number. The guard enforces it for the converted keys.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the ticket, including with a real i18next instance.
  - **Added**:
    - `deeplink.prompt.length`, `skills.skillssh.installs` and `workspace.dailyMemory.matchCount` to the conversions;
    - an explicit neutral list;
    - the numeric-count rule (skeptic 2).
  - DEVEX-29 (duplicate-key and key-order guard) touches the locale files too. Strings-only edits rebase trivially.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-23"></a>

### FU-23: Make the daily-memory delete control a real keyboard-reachable button outside the row button
- **Origin**: follow-up FU-23
- **Type**: a11y
- **Priority**: P3
- **Effort**: S
- **Files**: src/components/workspace/DailyMemoryPanel.tsx, tests/components/a11yNamesPanels.test.tsx, tests/components/DailyMemoryPanel.test.tsx
- **Problem**:
  - **The delete affordance is not a control.** In `DailyMemoryPanel.tsx` it is a `<div onClick>` nested inside the
    row `<button>`: search results `:445-484` (div at `:475-483`) and file list `:501-533` (div at `:524-532`).
    - It has no role, no `tabIndex` and no accessible name.
    - It is revealed only by opacity, on `group-hover`/`group-focus-within`.
  - **Keyboard and screen-reader users cannot delete a file.**
    - `setDeletingFile` is called only from these two divs (`:479,528`, plus resets).
    - The edit view (`:299-340`) has no delete action.
    - Interactive content inside a `<button>` is also invalid HTML.
  - `tests/components/a11yNamesPanels.test.tsx:202-216` only asserts the reveal classes on `row.lastElementChild`.
- **Proposed solution**:
  - Render each row as a container (`div.group`) holding two sibling buttons:
    - the open button (date, size, preview);
    - `<Button variant="ghost" size="icon" aria-label={t("common.delete")}>`, which calls `setDeletingFile`.
  - Keep the reveal through opacity only, never `display:none` or `visibility:hidden`, so the button stays in the tab
    order. Add `focus-visible:opacity-100` to the delete button.
- **Acceptance criteria**:
  - In the file list and in the search results, each row exposes a button named "Delete" (`getByRole`) that is not a
    descendant of the open button.
  - Tab reaches it, and Enter or Space opens the delete ConfirmDialog without opening the file.
  - The updated a11yNamesPanels test fails on the current markup.
- **Test plan**:
  - Rewrite the DailyMemory case in `tests/components/a11yNamesPanels.test.tsx`.
  - Add `"delete button opens confirm without opening the file"` to `tests/components/DailyMemoryPanel.test.tsx`.
  - Run both files.
- **Risks / compat**: the row layout changes slightly (a flex container instead of a full-width button). Keep the same
  classes on the container.
- **Depends on**: none
- **Prior review notes**: left open by both the B24 implementer and the reviewer (FEUX-13 follow-up). Unchanged at
  8e8ebd9.
- **Review notes**:
  - Skeptic 2 confirmed the ticket (0.9).
  - The existing test queries `findByRole("button", { name: /2026-01-02/ })`, `row.lastElementChild` and
    `row.toHaveClass("group")` all change with the new structure. Rewrite them to target the container, as planned.
  - `common.delete` exists in all four locales.
  - DEVEX-30's DOM-validity gate does not flag a `div` inside a `button`, so the two tickets do not interact.
- **Verdict**: ACCEPT

---

<a id="fu-24"></a>

### FU-24: Show deep-link Claude config env keys and values in full instead of truncating them, and localize the Codex labels
- **Origin**: follow-up FU-24
- **Type**: security
- **Priority**: P3
- **Effort**: S
- **Files**: src/components/DeepLinkImportDialog.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/DeepLinkImportDialog.test.tsx
- **Problem**:
  - **The env rows are truncated.** `DeepLinkImportDialog.tsx:589-603` puts `truncate` on both the key cell and the
    value cell of the Claude config env rows (`grid grid-cols-2`), with no title and no way to expand them.
    `src/components/deeplink/display.ts:1-9` states that the dialog must show everything that will be written.
  - **Hidden values are written.**
    - The backend copies the link's whole inline `config.env` block into the provider, with no key denylist
      (`src-tauri/src/deeplink/provider.rs:288-293` `build_claude_settings`, `:344-372` `extract_claude_config_env`).
    - Any web page can trigger a `ccswitch://` link.
    - So a link can write, e.g., `NODE_OPTIONS` or `HTTPS_PROXY` values that the user approves without being able to
      read them. `displayValue` masks only secret-like keys, so these values are shown in clear once they are no
      longer truncated.
  - Gemini env rows (`:652-666`) and Codex auth rows (`:616-629`) use the same CSS but are display-only.
  - The Codex block has hard-coded English labels: `Auth:` (`:614`) and `TOML Config:` (`:636`).
- **Proposed solution**:
  - In the Claude env rows (and in the Gemini/Codex auth rows, for consistency), replace `truncate` with
    `min-w-0 break-all whitespace-pre-wrap`, as `deeplink/McpConfirmation.tsx:18` does.
  - Keep the `displayValue` masking for sensitive keys.
  - Replace `Auth:`/`TOML Config:` with `t("deeplink.codexAuth")`/`t("deeplink.codexTomlConfig")`, new keys in all four
    locales.
  - Leave the 300-character TOML preview as it is; that TOML is not written verbatim.
- **Acceptance criteria**:
  - A 300-character `NODE_OPTIONS` value and a 120-character key appear complete in the DOM text, neither cell has the
    `truncate` class, and `ANTHROPIC_AUTH_TOKEN` stays masked.
  - No hard-coded `Auth:`/`TOML Config:` text remains, and usedKeys and localeParity pass.
  - The existing deep-link dialog tests pass.
- **Test plan**:
  - `tests/components/DeepLinkImportDialog.test.tsx`:
    - `"claude config env rows are not truncated"` (base64 config with a long key and value);
    - `"codex labels are translated"`.
  - Run the file, then `pnpm test:unit`.
- **Risks / compat**: long values make the dialog taller; the dialog body already scrolls.
- **Depends on**: none
- **Prior review notes**:
  - B11 follow-up of the FEUX-05 "written but unseen" class.
  - The Codex TOML preview is intentionally untouched, because `build_codex_settings` rebuilds the config from URL
    params.
- **Review notes**:
  - Skeptic 2 confirmed the ticket.
  - **Known gap, kept out of scope**: URL params override `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_BASE_URL` and the model
    fields after the merge (`provider.rs:298-331`). So an inline env value shown here can differ from what is written.
    A follow-up could mark overridden rows. It is a separate "shown ≠ written" issue; do not add it here.
  - SHELL FU-36 also edits `DeepLinkImportDialog.tsx` (error queueing); rebase onto it.
- **Verdict**: ACCEPT

---

<a id="feux-32"></a>

### FEUX-32: Extract and test the usage date-range helpers, and fix the DST off-by-one in the 7d/14d/30d presets
- **Origin**: new
- **Type**: test
- **Priority**: P3
- **Effort**: S
- **Files**: src/lib/usageRange.ts, src/components/usage/UsageDateRangePicker.tsx, tests/lib/usageRange.test.ts (new), tests/lib/usageRange.dst.test.ts (new)
- **Problem**:
  - **The lookback start is wrong around DST changes.**
    - `resolveUsageRange` drives every usage query's time window, and nothing tests it (`grep -rl usageRange tests`
      is empty).
    - Its lookback start subtracts fixed 24-hour blocks:
      `getStartOfLocalDayDate(nowMs - (dayCount - 1) * DAY_MS)` (`src/lib/usageRange.ts:17-25`). Across a DST change
      that lands on the wrong calendar day.
    - Reproduced with `TZ=Europe/Berlin`:
      - now = Mon 2026-03-30 00:30 → "7d" starts **Mon 03-23** (expected 03-24);
      - now = Sun 2026-10-25 23:30 → "7d" starts **Tue 10-20** (expected 10-19).
    - An hourly sweep over 2026 finds 12 wrong hours per year in each of Europe/Berlin and America/New_York.
  - **The picker helpers are private and untested.** The date-range picker's parsing and formatting helpers
    (`UsageDateRangePicker.tsx:33-104`: `fmtDate`, `fmtTime`, `parseDateInput`, `parseTimeInput`, `setDateKeepTime`,
    `getCalendarDays`) are module-private, although they decide the custom range sent to the backend.
- **Proposed solution**:
  - Compute the lookback with calendar arithmetic:
    `const d = new Date(nowMs); new Date(d.getFullYear(), d.getMonth(), d.getDate() - (dayCount - 1))`.
  - Move the picker helpers into `src/lib/usageRange.ts` as exports and import them in the picker, with no behaviour
    change.
  - `parseDateInput` keeps its current rollover: "2026-02-30" becomes Mar 2. A test name documents this as accepted
    behaviour; rejecting such input is out of scope.
- **Acceptance criteria**:
  - The two DST cases resolve to 03-24 00:00 and 10-19 00:00 local time.
  - For every hour of 2026 in Europe/Berlin and America/New_York, "7d" starts exactly 6 calendar days before
    today's local midnight.
  - The helper tests cover:
    - `today`;
    - `1d` (exactly 86,400 s);
    - `custom` with and without `liveEndTime`;
    - `parseDateInput`/`parseTimeInput` keeping the other half of the value;
    - the rollover case;
    - `getCalendarDays` returning 42 days starting on a Sunday.
- **Test plan**:
  - New `tests/lib/usageRange.test.ts`: preset and helper cases with a fixed `nowMs`.
  - New `tests/lib/usageRange.dst.test.ts`:
    - mark it `// @vitest-environment node`;
    - set `process.env.TZ` at the top of the file, before any import that creates a `Date`;
    - **first assert a guard**: `new Date(2026, 2, 28, 12).getTimezoneOffset() !== new Date(2026, 2, 30, 12).getTimezoneOffset()`,
      so the test cannot pass vacuously under UTC;
    - then run the DST cases and the full-year sweep. Use one file per zone, or re-assign TZ between `describe` blocks
      and repeat the guard.
  - Run `pnpm vitest run tests/lib/usageRange.test.ts tests/lib/usageRange.dst.test.ts`.
- **Risks / compat**:
  - Query keys are unchanged; only the start timestamp in the DST hours moves to the correct midnight.
  - Runtime TZ changes work in vitest's default `forks` pool, but **not** in `worker_threads`. The guard turns a
    future pool change (e.g. through DEVEX-07) into a visible failure.
- **Depends on**: none
- **Review notes**:
  - Both skeptics reproduced the bug in Node. Impact is narrow (P3); the main value is the missing tests.
  - **Added**: the TZ guard assertion (skeptic 1), and an explicit decision on the `parseDateInput` rollover
    (skeptic 2).
  - DATA-24 (backend DST gaps in `local_day_start_rfc3339`) is related but separate.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feux-34"></a>

### FEUX-34: Replace nine copies of the dark-mode MutationObserver with useDarkMode so CodeMirror editors are built once
- **Origin**: new
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: src/components/mcp/McpFormModal.tsx, src/components/openclaw/EnvPanel.tsx, src/components/providers/forms/CommonConfigEditor.tsx, src/components/providers/forms/GeminiCommonConfigModal.tsx, src/components/providers/forms/CodexCommonConfigModal.tsx, src/components/providers/forms/CodexConfigSections.tsx, src/components/providers/forms/GeminiConfigSections.tsx, tests/hooks/darkModeObservers.test.ts (new), tests/components/McpFormModal.test.tsx
- **Problem**:
  - **Nine components still hand-roll the observer.** FEUX-15 introduced `src/hooks/useDarkMode.ts`, which reads
    `document.documentElement.classList.contains("dark")` synchronously in its initial state. These nine editor hosts
    still use their own observer and start from `useState(false)`:
    - `McpFormModal.tsx:123-138`;
    - `openclaw/EnvPanel.tsx:16-29`;
    - `CommonConfigEditor.tsx:39-44`;
    - `GeminiCommonConfigModal.tsx:26-32`;
    - `CodexCommonConfigModal.tsx:32-38`;
    - `CodexConfigSections.tsx:46-51` and `:135-140`;
    - `GeminiConfigSections.tsx:30-35` and `:137-142`.

    `grep -rn "new MutationObserver" src` finds 10 hits; the tenth is `useDarkMode.ts:18`.
  - **Each editor is built twice in dark mode.** `JsonEditor` destroys and recreates its `EditorView` whenever
    `darkMode` changes (effect `JsonEditor.tsx:92-225`, deps `[darkMode, rows, height, language, jsonLinter]`).
    - So in dark mode each of these editors is built twice on open, light and then dark, and can flash the light theme
      for a frame.
    - For example, this happens twice per Codex provider form and on every MCP form open.
- **Proposed solution**:
  - Replace each local `isDarkMode` state and effect with `const isDarkMode = useDarkMode();`.
  - Add a guard test that scans `src/**/*.tsx` and fails if a file other than `src/hooks/useDarkMode.ts` contains both
    `new MutationObserver` **and** `classList.contains("dark")`.
- **Acceptance criteria**:
  - No file other than `useDarkMode.ts` matches both patterns.
  - With `<html class="dark">`, opening the MCP form constructs its config editor once: a counting `JsonEditor` mock
    records one mount, with `darkMode: true`.
- **Test plan**:
  - New `tests/hooks/darkModeObservers.test.ts` (node environment, source scan).
  - `tests/components/McpFormModal.test.tsx`: `"builds the config editor once in dark mode"`. Replace the `JsonEditor`
    mock (`:82-91`) with one that:
    - counts mounts in a `useEffect`;
    - records `darkMode`;
    - does **not** spread `darkMode`/`showValidation` onto the textarea.
  - Run both files, then `pnpm test:unit`.
- **Risks / compat**:
  - The change is mechanical.
  - Five of the files are provider forms (FEARCH lane). Keep each edit to the two-line swap, so FEARCH tickets rebase
    trivially.
  - FU-04 and FEUX-30 also edit `McpFormModal.tsx`.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed the ticket; the impact is small.
  - **Changes**:
    - Narrowed the guard to the dark-mode pattern (both skeptics). A blanket ban on `new MutationObserver` would block
      legitimate future observers.
    - Specified the counting mock.
  - **Coordination with DEVEX-30**: it also changes this `JsonEditor` mock, to stop the unknown-prop warning.
    Whichever lands second keeps both properties: no prop spreading, and mount counting.
  - `CodexConfigSections`/`GeminiConfigSections` render inside `ProviderForm`, which already calls `useDarkMode()`.
    Calling the hook in each section is fine and keeps the swap mechanical.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-21"></a>

### FU-21: Translate the request log's Source column and guard every template-literal i18n key family
- **Origin**: follow-up FU-21
- **Type**: i18n
- **Priority**: P3
- **Effort**: S
- **Files**: src/components/usage/RequestLogTable.tsx, src/types/usage.ts, src/components/settings/LogConfigPanel.tsx, tests/i18n/dynamicKeys.test.ts, tests/components/RequestLogTable.test.tsx
- **Problem**:
  - **The Source column shows raw ids.** `RequestLogTable.tsx:348-350` renders `{log.dataSource || "proxy"}`, i.e.
    raw ids such as `session_log` and `codex_session`, under a translated header.
    - `RequestDetailPanel.tsx:167-169` translates the same id with
      ``t(`usage.dataSource.${id}`, { defaultValue: id })``.
    - The keys exist in all four locales: en `usage.dataSource` = Routing, Session Log, Codex DB, Codex Session,
      Gemini Session, OpenCode Session.
    - The backend produces `proxy` plus four session ids (`src-tauri/src/services/session_usage_store.rs:52,61,70,79`);
      `codex_db` is a legacy id.
  - **Some template-literal key families are unguarded.** These families exist in non-test `src`:
    - `apps.`, `usage.appFilter.`, `usage.dataSource.`;
    - `profiles.switcherTooltip.` (`ProfileSwitcher.tsx:113`) and `profiles.createDescription.` (`:219`);
    - `settings.advanced.logConfig.levels.` (`LogConfigPanel.tsx:82`, `LOG_LEVELS` at `:15`);
    - `providerForm.partnerPromotion.` (`ApiKeySection.tsx:80`, covered by the usedKeys `partnerPromotionKey:` scan).

    `tests/i18n/dynamicKeys.test.ts` guards only `usage.appFilter.*`, `apps.<AppId>` and `PROXY_REASON_MESSAGES`. The
    profile and log-level calls also pass no `defaultValue`.
  - **The preset descriptions escape every guard.** `mcp.presets.${preset.id}.description` is built in a variable
    before `t()` (`McpFormModal.tsx:465`, `config/mcpPresets.ts:97`), so no scan sees it.
  - localeParity only compares the locales with each other. So a key deleted from all four, or a new `ProfileScope`
    member, log level or preset with no keys, passes every test and shows a raw key.
- **Proposed solution**:
  1. Export `KNOWN_DATA_SOURCES = ["proxy","session_log","codex_db","codex_session","gemini_session","opencode_session"] as const`
     from `src/types/usage.ts`, next to `KNOWN_APP_TYPES` (`:179`). In RequestLogTable, render
     ``t(`usage.dataSource.${ds}`, { defaultValue: ds })`` with `ds = log.dataSource || "proxy"`.
  2. Export `LOG_LEVELS` from `LogConfigPanel.tsx`.
  3. In `dynamicKeys.test.ts`, reuse `missingKeys()` for:
     - `usage.dataSource.<KNOWN_DATA_SOURCES>`;
     - `profiles.switcherTooltip.<scope>` and `profiles.createDescription.<scope>`, with a
       `{…} satisfies Record<ProfileScope, true>` map like `APP_IDS` (`ProfileScope` is at `src/lib/api/profiles.ts:9`);
     - `settings.advanced.logConfig.levels.<LOG_LEVELS>`;
     - `mcp.presets.<id>.description` for every `mcpPresets[].id`. `config/mcpPresets.ts` imports only
       `try/catch`-guarded platform helpers. If the node-environment import fails anyway, put this case in a separate
       jsdom test.

     Add a comment that the backend data-source ids live in `session_usage_store.rs`.
  4. Add a meta case:
     - scan non-test `src` for `` (?<![\w.$])(?:t|i18n\.t|i18next\.t)\(\s*`([^`$]*)\$\{ ``;
     - fail if a captured prefix (an empty one included) is not in an explicit `GUARDED_PREFIXES` list;
     - document that keys assembled in a variable before `t(` are not seen by this scan (the reason for the explicit
       preset case).
- **Acceptance criteria**:
  - **Source column**: in en, a row with `dataSource: "session_log"` shows "Session Log", a `proxy` row shows
    "Routing", and an unknown id still renders raw.
  - **Guard failures**: `dynamicKeys.test.ts` fails, naming `<locale>: <key>`, when:
    - `usage.dataSource.codex_session` is deleted from ja alone, or from all four locales;
    - `profiles.switcherTooltip.codex` or `settings.advanced.logConfig.levels.trace` is deleted from all four;
    - `mcp.presets.fetch.description` is deleted from all four.
  - Adding a `ProfileScope` member without updating the test map fails `pnpm typecheck`.
  - Temporarily adding ``t(`foo.bar.${x}`)`` to a component fails the meta case, naming the prefix and the file.
- **Test plan**:
  - Extend `tests/i18n/dynamicKeys.test.ts` with five new cases plus the meta case.
  - Add `"Source column shows translated data source"` to `tests/components/RequestLogTable.test.tsx`. That file's
    `t` mock returns `defaultValue ?? key` and would echo the raw id, so use a local `t` stub that resolves
    `usage.dataSource.*` to a distinct label.
  - Run `pnpm vitest run tests/i18n tests/components/RequestLogTable.test.tsx`, `pnpm typecheck` and
    `pnpm format:check`.
- **Risks / compat**: test-only plus one render change. FEUX-16 and FEUX-28 edit other lines of `RequestLogTable.tsx`;
  rebase onto them.
- **Depends on**: none
- **Prior review notes**:
  - Found by both the FRONTEND and DEVEX triage (B18).
  - Distinct from DEVEX's FU-19, which guards keys held in data maps (`descKey`/`labelKey`), not template literals.
- **Review notes**:
  - Skeptic 2 confirmed the ticket.
  - Removed `DataSourceBar.tsx` from Files and from step 1. It is not rendered anywhere, so deriving its icon map has
    no user effect, and DATA-32 owns that file. Do not edit it.
  - Added the `mcp.presets.<id>.description` case and documented the meta-case limitation (skeptic 2).
  - The only user-visible change is the Source column; "proxy" now reads "Routing", which matches the detail panel.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-25"></a>

### FU-25: Confirm before leaving the Hermes memory view with unsaved MEMORY.md/USER.md drafts
- **Origin**: follow-up FU-25
- **Type**: fix
- **Priority**: P3
- **Effort**: M
- **Files**: src/App.tsx, src/components/hermes/HermesMemoryPanel.tsx, tests/components/HermesMemoryPanel.leaveGuard.test.tsx (new) or tests/integration/App.test.tsx
- **Problem**:
  - **Drafts live only in the panel.** `HermesMemoryPanel.tsx:225-247` keeps `drafts`/`saved` in component state and
    computes `memoryDirty`/`userDirty` only for the tab markers. `App.tsx:948` renders `<HermesMemoryPanel />` with no
    props.
  - **Every way out of the view drops them without a prompt.** Each leave path calls `setCurrentView` directly, which
    unmounts the panel and its drafts:
    - the header back button (`App.tsx:1194-1199`);
    - Escape (`:616-626`; it is skipped only while focus is in an editable target, CodeMirror included);
    - Cmd/Ctrl+, (`:610-613`), which fires **even while typing**, because it is checked before the editable-target
      guard.
  - FEUX-04/FEUX-15 protect tab switches and the full-screen editors only. FEUX-04's Risks call the full-view guard a
    separate feature.
- **Proposed solution**:
  - `HermesMemoryPanel` gets `onDirtyChange?: (dirty: boolean) => void`, called from an effect with
    `memoryDirty || userDirty`.
  - **In App**:
    - add a `viewDirtyRef` keyed by view, and `requestViewChange(next)`;
    - route the back button, Escape and Cmd/Ctrl+, through `requestViewChange`;
    - while the current view's flag is set, it opens a `ConfirmDialog` with `common.unsavedChangesTitle` and
      `common.unsavedChangesMessage`, confirm `common.discardChanges`, cancel `common.keepEditing` (all exist since
      FEUX-15);
    - "Discard" performs the stored navigation and clears the flag.
  - Keep it generic, so other in-page views can register later. No new locale keys.
- **Acceptance criteria**:
  - With a dirty memory or user draft, the back button, Escape (focus outside the editor) and Cmd/Ctrl+, open the
    confirm. "Keep editing" keeps the view and the draft; "Discard" navigates.
  - With no unsaved changes, and after a successful save, navigation is immediate.
  - A test covers the back button, Escape and Cmd/Ctrl+,.
- **Test plan**:
  - Prefer a focused harness test over full App: render App, or a minimal harness around the view switcher, with the
    Hermes memory view, and mock the Hermes memory API.
  - Type into the editor (mocked as a textarea), then click Back:
    - the confirm is visible;
    - "Keep editing" leaves the text in place;
    - "Discard" shows the providers view.
  - Repeat with `fireEvent.keyDown(window, { key: "Escape" })` (focus outside the editor) and with
    `{ key: ",", ctrlKey: true }`.
  - Run `pnpm vitest run` on the file, then `pnpm test:unit`.
- **Risks / compat**:
  - `App.tsx` is a hot spot. Keep the change to one helper plus three call-site swaps, and rebase onto whichever of
    FEARCH-18 or FEARCH-26/FEAT-10 (Mod+digit shortcuts) lands first.
  - While the ConfirmDialog is open, the body overflow lock makes App's Escape handler return early (`:618`), so Escape
    cannot navigate behind the dialog.
- **Depends on**: none
- **Prior review notes**: B19 implementation follow-up 7 (FEUX-04 out of scope). Unchanged at 8e8ebd9.
- **Review notes**:
  - Skeptic 2 confirmed the ticket and corrected it: the header Settings/Update/Usage buttons (`:1246-1272`) and the
    AppSwitcher (`:1430`) are rendered only in the providers view (`:1189`). They are not leave paths from the Hermes
    view, so they were removed from Problem and Acceptance.
  - **Implementer**:
    - Do not route every `setCurrentView` call through the guard; only the three leave paths above.
    - Any new view-changing shortcut added by FEARCH-26 or FEAT-10 must call `requestViewChange`.
  - Value is modest (Hermes users only). M is right because of the App test harness.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-07"></a>

### DEVEX-07: Upgrade vitest to 3.2 so tests use the app's Vite, add coverage, and typecheck the config files
- **Origin**: backlog DEVEX-07
- **Type**: devex
- **Priority**: P2
- **Effort**: M
- **Files**: `package.json`, `pnpm-lock.yaml`, `vitest.config.ts`, `.gitignore`, plus test files affected by vitest 3
  mock semantics
- **Problem**:
  - `package.json:43-44` pins `"vite": "^7.3.0"` but `"vitest": "^2.0.5"`; the lockfile resolves `vitest@2.1.9`
    (`pnpm-lock.yaml:2996`), which brings `vite@5.4.19` (`:2925`) and `vite-node@2.1.9` next to `vite@7.3.0` (`:2956`).
    Tests transform code with a different Vite major than the shipped bundle.
  - `pnpm typecheck` (`package.json:16`, `tsc --noEmit`) never checks `tsconfig.node.json` (only referenced from
    `tsconfig.json:44`); `tsc -p tsconfig.node.json --noEmit` fails with TS2769 in `vitest.config.ts:6`
    (`Plugin<any>` from vite 7.3.0 vs vite 5.4.19).
  - `vitest.config.ts:16-18` configures `coverage.reporter` but no coverage provider is installed, so the documented
    `pnpm test:unit --coverage` (`README.md:517`, ZH/JA/DE equivalents) cannot run.
- **Proposed solution**:
  1. Bump `vitest` to `^3.2` and add `@vitest/coverage-v8` with the **same** range. Do not jump to vitest 4.
  2. After install, if `pnpm why vite` shows more than one `vite@7.x`, run `pnpm dedupe` (or align the app's `vite`
     range to the version vitest resolved) until there is exactly one.
  3. Coverage: `provider: "v8"`, `include: ["src/**/*.{ts,tsx}"]`, `exclude` test files, `src/i18n/locales/**`,
     `src/icons/**`, `src/main.tsx`; keep `reporter: ["text", "lcov"]`; no thresholds. Add
     `"test:coverage": "vitest run --coverage"` and `coverage/` to `.gitignore`.
  4. `"typecheck": "tsc --noEmit && tsc -p tsconfig.node.json --noEmit"`.
  5. Fix tests broken by vitest 3 semantics — mainly `mockReset()` now restoring the original `vi.fn(impl)`.
- **Acceptance criteria**:
  - `pnpm why vite` shows exactly one `vite` version (7.x).
  - `pnpm typecheck` passes, including `vitest.config.ts`.
  - `pnpm test:unit` passes with no fewer tests than before (796 in 117 files at `8e8ebd9`, plus whatever earlier
    batches added — compare against the pre-upgrade run on the same tree).
  - `pnpm test:coverage` and `pnpm test:unit --coverage` both write `coverage/lcov.info`.
- **Test plan**: `pnpm install && pnpm why vite && pnpm typecheck && pnpm test:unit && pnpm test:coverage`.
- **Risks / compat**: 130 reset/restore call sites in 31 test files (115 `mockReset()`), so some fallout is expected; no
  runtime code changes.
- **Depends on**: none
- **Prior review notes**: `@vitejs/plugin-react@4.7.0` already supports vite 7. Needs registry access → serial dependency
  step, not a shared-`node_modules` batch. Stop and report if more than ~25 test files need semantic fixes. Do not change
  `setupTests.ts` behaviour beyond what the upgrade needs.
- **Review notes**:
  - Skeptic 1's amendment adopted: vitest 3.2's `vite` peer range can resolve a newer 7.x patch than 7.3.0, leaving two
    Vite 7 copies and bringing back TS2769 — hence the dedupe step and the "exactly one version" criterion.
  - Ordering: same dependency step as DEVEX-10 and DEVEX-17 (all edit `package.json`/`pnpm-lock.yaml`); run them one after
    another, regenerating the lockfile, never hand-merging. DEVEX-22's per-file docblocks are unaffected by the upgrade.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-10"></a>

### DEVEX-10: Add the pnpm lint (ESLint) gate that CONTRIBUTING already promises
- **Origin**: backlog DEVEX-10
- **Type**: devex
- **Priority**: P2
- **Effort**: M
- **Files**: `package.json`, `pnpm-lock.yaml`, `eslint.config.js` (new), `.github/workflows/ci.yml`, plus any source
  violating error-level rules
- **Problem**:
  - `CONTRIBUTING.md:45` (`| pnpm lint | ESLint check |`), `:60` ("ESLint for linting") and zh `:173`, `:188` document a
    linter that does not exist: no `lint` script, no eslint dependency.
  - The code already carries 3 disable directives (`src/components/settings/AboutSection.tsx:424`
    `react-hooks/exhaustive-deps`; `src/lib/userAgent.ts:14`, `src/lib/requestOverrides.ts:72` `no-control-regex`).
  - Rules-of-hooks violations are runtime bugs tsc cannot catch; CI runs only typecheck, format, unit tests and the
    renderer build (`ci.yml:47-57`).
- **Proposed solution**:
  1. devDependencies `eslint@^9`, `typescript-eslint@^8` (parser only), `eslint-plugin-react-hooks@^5`.
  2. Flat `eslint.config.js` (ESM): global ignores `dist/**`, `src-tauri/**`, `scripts/**`, `coverage/**`,
     `node_modules/**`; one config for `src/**/*.{ts,tsx}` and `tests/**/*.{ts,tsx}` with `tseslint.parser` (JSX) and
     `plugins: { "react-hooks": reactHooks }`; rules `react-hooks/rules-of-hooks: "error"`,
     `react-hooks/exhaustive-deps: "warn"`, `no-debugger`, `no-control-regex`, `no-dupe-keys`, `no-unreachable`:
     `"error"`. No `recommended` presets, no type-aware rules.
  3. `"lint": "eslint src tests"` and a `pnpm lint` step in the CI frontend job after typecheck (warnings do not fail).
  4. Fix error-level violations by renaming helpers to `useX`/PascalCase or restructuring; no new disable comments.
- **Acceptance criteria**:
  - `pnpm lint` exits 0; a temporary conditional `useState` makes it exit non-zero.
  - It does not lint `dist/`, `src-tauri/target/**` or `scripts/`; CI runs it.
- **Test plan**: `pnpm install && pnpm lint`; temporary rules-of-hooks violation → failure; `pnpm typecheck && pnpm test:unit`.
- **Risks / compat**: 3 new devDependencies; unknown number of existing violations (lowercase test helpers are the likely
  hits).
- **Depends on**: none
- **Prior review notes**: global ignores plus explicit `src tests` paths keep generated files out. Pin ESLint 9
  (react-hooks plugin 5 does not declare ESLint 10); do not use plugin v6/v7 or its `recommended` config. Stop and report
  above ~20 error sites. CONTRIBUTING needs no edit once this lands.
- **Review notes**:
  - Skeptic 1 confirmed: `renderHook(() => useX())` callbacks are not flagged; unused-disable directives are warnings in
    ESLint 9, so they do not fail CI; the version set is compatible with TS 5.9.
  - Serial dependency step together with DEVEX-07 and DEVEX-17. If DEVEX-09 has not landed yet, it picks up
    `eslint.config.js` through its `*.{js,…}` root glob.
- **Verdict**: ACCEPT

---

<a id="devex-11"></a>

### DEVEX-11: Generate the updater latest.json with a tested script and fail the release on missing updater artifacts
- **Origin**: backlog DEVEX-11
- **Type**: devex
- **Priority**: P2
- **Effort**: M
- **Files**: `scripts/release/build-latest-json.mjs` (new), `tests/scripts/buildLatestJson.test.ts` (new),
  `.github/workflows/release.yml`
- **Problem**:
  - Every installed client polls `src-tauri/tauri.conf.json:62-66` → `releases/latest/download/latest.json`. That manifest
    is assembled by ~75 lines of untested bash `echo` (`release.yml:695-771`). A platform is added only if both its URL and
    `.sig` were found (`:739-766`); a missing platform is **silently omitted**. Its `*.tar.gz` case (`:717`) treats any
    tarball as the macOS artifact.
  - The per-leg asset steps only warn when updater artifacts are missing: Windows x64 MSI `:512` and its `.sig` `:507`
    (`Write-Warning`; ARM64 already throws at `:505`, `:510`); Linux AppImage `:569` and `.sig` `:566` (`echo`); macOS
    `.sig` `:352` (`… || echo ".sig for macOS not found yet"`).
  - Realistic trigger: a green build whose bundle path or file name changed (e.g. a Tauri CLI upgrade) publishes a
    manifest that drops one platform's users from auto-update. Failed legs cannot publish (`publish-release` has
    `needs: release`, `:628`), and the Tauri CLI fails without a private key when `createUpdaterArtifacts` is on.
  - `gh release download "$TAG" --dir dl` (`:693`) downloads every installer just to read the `.sig` files.
- **Proposed solution**:
  1. `scripts/release/build-latest-json.mjs` (Node ≥ 18, no dependencies). CLI:
     `--dir &lt;dir> --tag vX.Y.Z --repo owner/name --out &lt;file> [--require &lt;comma list>] [--pub-date &lt;iso>]
     [--notes &lt;text> | --notes-file &lt;path>]`.
     - Map asset names exactly, arm64 before x64: `*-macOS.tar.gz` → `darwin-aarch64` and `darwin-x86_64`;
       `*-Windows-arm64.msi` → `windows-aarch64`; `*-Windows.msi` → `windows-x86_64`;
       `*-Linux-arm64.AppImage|.appimage` → `linux-aarch64`; `*-Linux-x86_64.AppImage|.appimage` → `linux-x86_64`.
     - Ignore any other `.sig` with a note on stderr; trim signatures; reject empty ones.
     - Output `{ version, notes, pub_date, platforms: { <key>: { signature, url } } }` via `JSON.stringify(obj, null, 2)`;
       `version` = tag without `v`; `notes` default `"Release <tag>"` (`--notes-file` content is trimmed; DEVEX-26 uses it);
       `url` = `https://github.com/<repo>/releases/download/<tag>/<file>`; `pub_date` = UTC ISO without milliseconds.
     - Default `--require` is all six keys; exit 1 listing the missing platforms.
  2. `assemble-latest-json` job: add `actions/checkout@v6` with `persist-credentials: false` as the **first** step;
     download with `gh release download "$TAG" --dir dl --repo "$GITHUB_REPOSITORY" --pattern '*.sig'`; replace the bash
     generator with `node scripts/release/build-latest-json.mjs --dir dl --tag "$TAG" --repo "$REPO" --out latest.json`
     and print the result.
  3. Make updater artifacts mandatory upstream: Windows x64 missing MSI or `.sig` → `throw`; Linux missing AppImage or
     `.sig` → `exit 1`; macOS missing `.tar.gz.sig` → `exit 1`. Portable zip, `.deb`, `.rpm` stay optional.
- **Acceptance criteria**:
  - Output parses as JSON and has the same keys and nesting as the old manifest.
  - A missing required platform exits non-zero naming it.
  - `release.yml` parses as YAML, no longer contains the `echo '{'` generator, and downloads only `*.sig`.
- **Test plan**: `tests/scripts/buildLatestJson.test.ts` (`// @vitest-environment node`; temp dir via `fs.mkdtempSync`
  with fake sigs named like real assets; run via `execFileSync(process.execPath, [script, …])`). Cases: "maps all six
  platform keys with correct URLs", "darwin keys share the universal tarball", "fails listing windows-x86_64 when its sig
  is absent", "ignores stray sigs such as foo.deb.sig", "rejects an empty signature and trims whitespace", "--require
  override allows partial output", "deterministic output with --pub-date", "--notes is written verbatim", "--notes-file
  is read and trimmed". Run `pnpm vitest run tests/scripts`.
- **Risks / compat**: stricter checks can block a release that would have shipped an incomplete manifest (intended).
  A failing assemble job leaves a prerelease without `latest.json`, which is harmless (`/releases/latest` ignores
  prereleases); re-run the job.
- **Depends on**: none
- **Prior review notes**: problem framed as defensive hardening (failed legs cannot publish; release is a prerelease until
  promoted). Test via `execFileSync`; do not import the `.mjs` from TypeScript (`allowJs` is off). Release behaviour
  cannot run here; script tests and YAML parse are the gate.
- **Review notes**:
  - Skeptic 1 confirmed every cited line. Changes: `--notes-file` added so DEVEX-26 needs no shell quoting; the new
    checkout uses `persist-credentials: false` (this job holds a `contents: write` token) and must be the **first** step
    — `actions/checkout` empties a non-git workspace, so placing it after the download would delete `dl/`.
  - Do not touch `package.json` Prettier globs here; DEVEX-09 (last) picks up `scripts/**/*.mjs`.
  - `release.yml` editors land in this order: DEVEX-13 → DEVEX-06 → DEVEX-11 → FU-20 → DEVEX-24 → DEVEX-26 → DEVEX-31.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-23"></a>

### DEVEX-23: Build the Rust integration tests as one test binary with a per-run test home (land last)
- **Origin**: new
- **Type**: perf
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/tests/*.rs` → `src-tauri/tests/integration/{main.rs,support.rs,<suite>.rs}`; `CONTRIBUTING.md`
  (one line in the test section)
- **Problem**:
  - Every top-level file in `src-tauri/tests/` is its own test crate, so `cargo test` compiles and links **13** binaries
    against the full `cc_switch_lib` + Tauri graph: 12 suites plus `support.rs` itself (included via `mod support;` by
    11 suites **and** built standalone with zero tests).
  - Debug binaries in the shared target dir: 110–157 MB each (`provider_service` 156.9 MB … `app_type_parse` 110.4 MB,
    `support` 19.9 MB), ≈ 1.53 GB of link output and 13 link steps per test build, on each of the 3 CI OSes.
  - No parallelism is lost: cargo runs test binaries sequentially, and every stateful test serializes on
    `support::lock_test_mutex()` (all suites except the pure `app_type_parse.rs`).
  - `tests/support.rs:10-13` uses a fixed `std::env::temp_dir().join("cc-switch-test-home")` and `remove_dir_all`s it on
    first use, so two concurrent `cargo test` runs sharing `/tmp` wipe each other's test home.
- **Proposed solution**:
  - Land **after every other ticket that touches `src-tauri/tests/`**. At landing time, list `src-tauri/tests/*.rs` again
    and move every suite there, including ones added this phase (e.g. SHELL-18's `startup_imports.rs`).
  - `git mv` the suites and `support.rs` into `src-tauri/tests/integration/`; add `integration/main.rs` with `mod support;`
    plus one `mod <suite>;` per suite. In each suite replace `mod support;` with `use crate::support;` (existing
    `use support::{…}` lines keep working). No `[[test]]` section (cargo discovers `tests/<dir>/main.rs`).
  - Test home per run, inside the target dir: `PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("cc-switch-test-home-{}", std::process::id()))`
    (removed and recreated on first use as today); best-effort remove sibling `cc-switch-test-home-*` dirs whose mtime is
    older than 24 h, ignoring errors.
  - CONTRIBUTING: "Integration suites live in `src-tauri/tests/integration/` (one module per suite); run one with
    `cargo test --test integration <suite>::`."
- **Acceptance criteria**:
  - `ls src-tauri/tests` shows only `integration/`; `cargo test --test integration -- --list` lists exactly the tests the
    old binaries listed (same names, prefixed by module; record the per-binary sums from before the move in the commit).
  - A fresh test build produces one integration binary (no `support-*`, `provider_service-*` … binaries).
  - `cargo clippy --all-targets -- -D warnings` and the full `cargo test` pass.
- **Test plan**: `cargo-slot test --manifest-path src-tauri/Cargo.toml --tests -- --list` before (sum per binary) and
  `--test integration -- --list` after; then the full gates.
- **Risks / compat**: suites now share one process. Verified safe at `8e8ebd9`: every non-pure test takes the mutex,
  `app_type_parse` accepts either locale, no suite sets env vars outside `support.rs`, none uses inner `#![…]` attributes
  or the write-once lib statics. If a suite fails only when combined, fix that suite's reset rather than reverting.
  History follows with `git log --follow`.
- **Depends on**: CONFIG-15, CONFIG-17, CONFIG-21, CONFIG-22, CONFIG-26, CONFIG-27, CONFIG-28, CONFIG-31, FU-13, FEARCH-21,
  FEAT-06, FEAT-11, SHELL-18, SYNC-13, SYNC-16, SYNC-21, SYNC-22, SYNC-23, SYNC-25, SYNC-28, SYNC-34, FU-41, FU-44 (all
  cite `src-tauri/tests/<suite>.rs` or `cargo test --test <suite>`; whichever of them are selected must land first)
- **Review notes**:
  - Both skeptics confirmed the binary inventory and the safety of one process. Changes: (1) scheduling — ~40 references
    in 23 other-area tickets use the old paths/`--test` names, so this ticket goes in the **final** batch and sweeps new
    suites; (2) the per-PID `/tmp` dir from the proposal would leak one dir per run → `CARGO_TARGET_TMPDIR` (set by cargo for
    integration tests on all platforms; removed by `cargo clean`) plus a 24 h prune; (3) CONTRIBUTING note added.
  - Implementer: do not add a crate for the temp dir; keep `#[allow(dead_code)]` on support helpers if clippy needs it.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-14"></a>

### DEVEX-14: Make unmocked Tauri commands fail loudly in tests and mock the remaining Tauri modules
- **Origin**: backlog DEVEX-14
- **Type**: test
- **Priority**: P3
- **Effort**: M
- **Files**: `tests/msw/handlers.ts`, `tests/msw/tauriMocks.ts`, `tests/msw/unmocked.ts` (new), `tests/setupTests.ts`,
  `tests/msw/harness.test.ts` (new), `tests/components/ProviderCard.routingBadge.test.tsx`, plus tests that turn out to
  hit unmocked commands
- **Problem**:
  - `tests/msw/tauriMocks.ts:7-30` routes every `invoke(cmd)` to `fetch("http://tauri.local/" + cmd)`; `handlers.ts` has
    60 handlers and no catch-all; `setupTests.ts:11` uses `onUnhandledRequest: "warn"`. An unmocked command does a real
    DNS lookup that fails, the rejection is swallowed by TanStack Query or a `try/catch`, and the test passes while
    exercising an error path.
  - The full run at `8e8ebd9` (author's measurement) logs 24 MSW "unhandled request" warnings from
    `get_installed_skills` (SettingsDialog tests), `list_profiles` (`tests/integration/App.test.tsx`) and
    `copilot_get_usage` (`ProviderCard.routingBadge.test.tsx`) — none of the three has a handler — plus a late
    `get_current_provider` query hitting real DNS.
  - `@tauri-apps/api/window` is not mocked: `getCurrentWindow()` (`App.tsx:462`, `:492`) throws in jsdom (16 stack traces
    in the App integration test). `@tauri-apps/api/app` (`AboutSection.tsx:28`, `lib/updater.ts:1`), `plugin-dialog`
    (`main.tsx:15`) and `plugin-process` (`main.tsx:16`, `DatabaseUpgrade.tsx:5`) are unmocked; only `api/core`,
    `api/event`, `api/path` are (`tauriMocks.ts:7,46,62`).
  - The event-listener map (`tauriMocks.ts:32`) is never cleared.
- **Proposed solution**:
  1. Handlers for `get_installed_skills` (→ `[]`) and `list_profiles` (empty `ProfilesResponse`, `src/lib/api/profiles.ts:52`);
     mock `copilot_get_usage` in the routing-badge test (or a default handler).
  2. `tests/msw/unmocked.ts`: `recordUnmockedTauriCommand(cmd)` / `takeUnmockedTauriCommands()`. Append a final catch-all
     `http.post(\`${TAURI_ENDPOINT}/:command\`, …)` that records the command, logs
     `console.error("[test] unmocked Tauri command: <cmd>")` and returns
     `HttpResponse.text("[test] unmocked Tauri command: <cmd>", { status: 501 })`. `server.use()` overrides are prepended
     and still win.
  3. `setupTests.ts`: `onUnhandledRequest: "error"`; at the **end** of `afterEach` (after `cleanup()`, state reset,
     `server.resetHandlers()`, `vi.clearAllMocks()`) call `resetTauriEventListeners()` (new export) and throw if
     `takeUnmockedTauriCommands()` is non-empty, listing the commands.
  4. Default `vi.mock`s in `tauriMocks.ts`: `@tauri-apps/api/window` (`getCurrentWindow()` stub: async no-op
     `minimize`/`toggleMaximize`/`close`/`setDecorations`, `isMaximized → false`, `onResized → unlisten`),
     `@tauri-apps/plugin-process` (`exit`, `relaunch` as `vi.fn()`), `@tauri-apps/plugin-dialog` (`message`,
     `ask → false`, `confirm → false`, `open → null`, `save → null`), `@tauri-apps/api/app` (`getVersion → "0.0.0-test"`).
     Test-file `vi.mock`s still override them.
- **Acceptance criteria**:
  - `pnpm test:unit` passes with zero MSW "unhandled request" warnings and no `getCurrentWindow` stack traces.
  - Invoking an unknown command in a test fails that test with a message naming the command.
- **Test plan**: `tests/msw/harness.test.ts`: "unmocked invoke rejects with the command name" (call
  `takeUnmockedTauriCommands()` inside the test so `afterEach` stays green), "server.use override beats the catch-all",
  "event listeners are reset between tests" (two sequential `it`s). Then `pnpm test:unit`.
- **Risks / compat**: other areas' new tests that trigger unmocked commands fail after merge (intended; add handlers).
  Mocking `getVersion` can change what `AboutSection` renders; run the whole suite.
- **Depends on**: none (land after DEVEX-21 and after the other areas' component-test batches)
- **Prior review notes**: a bare 501 catch-all would make failures quieter; hence recording + `console.error` + the
  `afterEach` assertion, which must run **last** so a throw does not skip cleanup. Async work that outlives a test may be
  attributed to the next test in the same file; fix with a handler, not by weakening the check.
- **Review notes**:
  - Skeptic 2 confirmed all facts (counts not re-measured). Effort raised to **M**: this phase adds many component tests
    that will hit unmocked commands, and they all have to be fixed when this lands.
  - `onUnhandledRequest: "error"` also catches real HTTP (e.g. `ModelsDevPickerDialog.tsx:164` fetches models.dev); any
    test that renders it must mock that host — covered by the zero-warning criterion.
  - Coordinate with DEVEX-30's end-of-`afterEach` check: both run after cleanup; collect both failure messages and throw
    once. DEVEX-21 deletes the 5 stale handlers in the same file and ignores parameterized routes like `/:command`.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-16"></a>

### DEVEX-16: Fix contributor-facing drift in docs, the labeler, issue and PR templates, and stale config
- **Origin**: backlog DEVEX-16
- **Type**: docs
- **Priority**: P3
- **Effort**: S
- **Files**: `CONTRIBUTING.md`; `README.md`, `README_ZH.md`, `README_JA.md`, `README_DE.md` (Development Guide and Project
  Structure sections only); `.github/labeler.yml`; `.github/ISSUE_TEMPLATE/{bug_report,feature_request,question}.yml`;
  `.github/pull_request_template.md`; `.github/workflows/stale.yml`; `flatpak/README.md`
- **Problem** (re-checked at `8e8ebd9`):
  - i18n: `CONTRIBUTING.md:15` "English, Chinese, and Japanese"; `:113-118` (zh `:241-246`) "three languages" and
    `src/locales/{en,zh,ja}/translation.json` — real files are `src/i18n/locales/{en,zh,zh-TW,ja}.json`. README trees
    (`README.md`/`_JA`/`_DE:553`, `_ZH:556`) show `├── locales/` directly under `src/`.
  - Rust: `CONTRIBUTING.md:24` / `:152` and `README*.md:444` (ZH `:447`) "Rust 1.85+"; the toolchain is pinned to 1.95 in
    `rust-toolchain.toml` and rustup installs it automatically.
  - `README*.md:496` (ZH `:499`) `cargo test --features test-hooks`: the feature only toggles `doc(hidden)`
    (`commands/provider.rs:93,140`, `commands/proxy.rs:157,185,214`); the command is plain `cargo test`.
  - `CONTRIBUTING.md:62` / `:190` "Command names must use camelCase": commands are snake_case; only argument keys are
    camelCase (2 of 284 commands are legacy camelCase: `queryProviderUsage`, `testUsageScript`).
  - `CONTRIBUTING.md:67-70` "Run all checks" lacks `--all-targets -- -D warnings`; PR checklists (`CONTRIBUTING.md:80-83`,
    zh `:208-211`, `.github/pull_request_template.md:22-25`) omit `pnpm test:unit`, `cargo fmt --check`, `cargo test`.
  - `.github/labeler.yml:26` `"src/locales/**"` matches nothing (the `i18n` label never applies); `:8` `"index.html"`
    matches nothing at the root (the file is `src/index.html`, covered by `src/**`).
  - "Related App" dropdowns (`bug_report.yml:49-55`, `feature_request.yml:28-34`, `question.yml:28-34`) lack Claude
    Desktop, Grok Build and Hermes (`src/lib/api/types.ts:2-10`).
  - `stale.yml:40-41`: `exempt-issue-created-after` is not an `actions/stale` input and its comment claims a
    reaction-based exemption that does not exist.
  - `flatpak/README.md:3` says the manifest is used "via CI or local builds"; no workflow builds a flatpak.
- **Proposed solution**: four languages and real locale paths ("add every key to all four files"); README trees
  `├── i18n/` + `│   └── locales/`; "Rust: rustup installs the pinned toolchain from `rust-toolchain.toml`
  automatically"; plain `cargo test`; "Command names are snake_case; argument keys passed from the frontend are camelCase.
  Do not add new camelCase command names."; "Run all checks" and both PR checklists mirror CI (`pnpm typecheck`,
  `pnpm format:check`, `pnpm test:unit`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`);
  labeler `src/i18n/locales/**`, drop `index.html`; add the 3 apps before the final "Other / 其他" (bug) or
  "General / 通用" (feature/question) option; delete the invalid stale input and its comment; flatpak "local builds".
- **Acceptance criteria**:
  - `grep -rnE "src/locales|Rust 1\.85|three languages|三种语言|English, Chinese, and Japanese|features test-hooks|must use camelCase|命令名必须使用 camelCase" CONTRIBUTING.md README*.md .github`
    returns nothing; `grep -n "^│   ├── locales/" README*.md` returns nothing.
  - All `.github/**/*.yml` parse as YAML; every labeler glob matches an existing path.
  - Marketing and sponsor sections are untouched (diff stays inside the listed sections).
- **Test plan**: the two greps; `python3 -c "import yaml,glob;[yaml.safe_load(open(f)) for f in glob.glob('.github/**/*.yml',recursive=True)]"`;
  `ls src/i18n/locales`.
- **Risks / compat**: docs and repo metadata only.
- **Depends on**: none
- **Prior review notes**: leave the `pnpm lint` row, the "ESLint for linting" line and the README `--coverage` examples
  untouched — DEVEX-10 and DEVEX-07 make them true; if either is dropped from the plan, remove those lines in a follow-up.
- **Review notes**:
  - Skeptic 2 re-checked every item at `8e8ebd9`. No change to the solution: the toolchain wording (no version number)
    stays true whatever DEVEX-06 sets as `rust-version`.
  - DEVEX-27 adds `id:`s to `bug_report.yml` (trivial textual conflict; keep both). If DEVEX-23 has landed, also say in
    CONTRIBUTING's test section that integration suites live in `src-tauri/tests/integration/` (otherwise DEVEX-23 adds it).
- **Verdict**: ACCEPT

---

<a id="devex-29"></a>

### DEVEX-29: Guard locale files against duplicate keys and key-order drift (and reorder zh-TW's codexConfig window)
- **Origin**: new
- **Type**: test
- **Priority**: P3
- **Effort**: S
- **Files**: `tests/i18n/localeStructure.test.ts` (new), `src/i18n/locales/zh-TW.json`
- **Problem**:
  - The four locale files (3039–3040 lines) are the busiest merge hot spot: most UI tickets edit all four. `JSON.parse`
    silently keeps the **last** of two duplicate keys, so a duplicate created by a clean git merge or by re-adding an
    existing key drops a translation without failure: `localeParity.test.ts:42` and `usedKeys.test.ts:53` flatten via
    `JSON.parse`, and `tsc` with `resolveJsonModule` does not flag duplicates either (skeptic 1's probe). A
    duplicate-aware parse finds 0 duplicates today.
  - Key order: en, zh, ja have 2645 flattened keys in identical order; zh-TW has 2646 (extra sponsor key
    `providerForm.partnerPromotion.aicoding`, `zh-TW.json:1064`) and diverges at flattened index 1164
    (`codexConfig.upstreamFormatLabel` vs `codexConfig.modelNamePlaceholder`): a shuffled window of `codexConfig.*` keys
    (positions 1164–1208; ~13 keys displaced by LCS, e.g. `modelNamePlaceholder`, `contextWindow1M`,
    `autoCompactLimit*`, `upstreamModelName*`, `modelMetadataAdvanced*`, `catalog*`). This breaks the "insert next to
    the same key in every locale" convention side-by-side review relies on.
- **Proposed solution**:
  1. `tests/i18n/localeStructure.test.ts` (`// @vitest-environment node`) with a small JSON object-key scanner (strings with
     escapes, nesting, line tracking) reporting `"<locale>: <path>: duplicate key <k> (lines a, b)"`.
  2. Second case: for zh, zh-TW, ja, the flattened key sequence restricted to keys also present in en equals en's sequence
     restricted to keys present in that locale (so en-only plural `_one` keys and sponsor keys under
     `providerForm.partnerPromotion.` never fail it); report the first divergence with the en neighbours to insert next to.
  3. Reorder zh-TW's `codexConfig` window to en's order (values unchanged).
- **Acceptance criteria**:
  - Both cases pass after the reorder; zh-TW's diff is a pure move: same line count and identical sorted flattened
    `key=value` set before/after (check with a throwaway script, not committed).
  - Duplicating any key in any locale, or swapping two adjacent keys in ja, fails the test naming locale and path.
- **Test plan**: `pnpm vitest run tests/i18n` plus the two negative edits (reverted); `pnpm format:check`.
- **Risks / compat**: adds an ordering rule contributors must follow (the message says where to insert); locale content
  unchanged. Separate file so FU-19 / FEUX FU-21 edits to the other i18n tests do not conflict.
- **Depends on**: none
- **Review notes**:
  - Both skeptics confirmed (0 duplicates; zh/ja exact; zh-TW extra sponsor key). Corrected the zh-TW description (a
    shuffled window, ~13 displaced keys, not one 45-key block); the fix is unchanged. Made the order comparison symmetric
    so en-only keys (FEUX note on `_one` plurals) do not fail it.
  - Land **early** in the phase, before the i18n-heavy batches, so their agents see the rule; integrators fix order
    failures by moving keys, never by weakening the test.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-30"></a>

### DEVEX-30: Fail tests on React DOM-validity warnings and fix the switch nested in the pricing header button
- **Origin**: new
- **Type**: test
- **Priority**: P3
- **Effort**: S
- **Files**: `tests/setupTests.ts`, `tests/components/McpFormModal.test.tsx`,
  `src/components/providers/forms/ProviderAdvancedConfig.tsx`, `tests/components/ProviderAdvancedConfig.test.tsx` (new)
- **Problem**:
  - React DOM-validity warnings are only printed. The author's full run at `8e8ebd9` logs `validateDOMNesting(...):
    &lt;button> cannot appear as a descendant of &lt;button>` (from `ProviderForm.liveSettingsConfig.test.tsx` and
    `ProviderForm.editorSubmit.test.tsx`) and "React does not recognize the `darkMode` / `showValidation` prop on a DOM
    element" (from `McpFormModal.test.tsx`).
  - The first is a real a11y bug: `ProviderAdvancedConfig.tsx:45-86` renders the pricing header as a `<button>` that
    contains the `Label` and the Radix `<Switch>` (itself `<button role="switch">`, `:71-77`); nested interactive content
    is invalid HTML and gives screen readers one control whose name swallows the switch. Clicks are kept apart only by
    `onClick={(e) => e.stopPropagation()}` on a wrapper `div` (`:59-62`).
  - The second is test noise: the `JsonEditor` mock spreads every prop onto a `<textarea>` (`McpFormModal.test.tsx:82-91`).
  - React 18.3.1 passes the format string as the first `console.error` argument (`"Warning: " + format`,
    `react-dom.development.js:60-88`), e.g. ``Warning: Received `%s` for a non-boolean attribute `%s`.`` (`:3765-3767`).
- **Proposed solution**:
  1. `setupTests.ts`: wrap `console.error` once, idempotently (mark the wrapper; do not use `vi.spyOn`, so
     `vi.clearAllMocks`/`restoreAllMocks` do not remove it), and record calls whose first argument is a string matching
     ``/^(?:Warning: )?(?:validateDOMNesting|In HTML, |React does not recognize the|Invalid DOM property|Unknown event handler property|Received `%s` for a non-boolean attribute)/``
     (the optional prefix and `In HTML, ` keep it working after a React 19 upgrade). At the end of `afterEach` (after
     cleanup), throw with the formatted messages if any were recorded, noting that React reports each warning once per
     test file. Tests that replace `console.error` themselves (e.g. `useDragSort.test.tsx:11`) are unaffected.
  2. `ProviderAdvancedConfig.tsx`: header becomes a `div` row with a `<button type="button" aria-expanded aria-controls>`
     for icon/title/chevron and the `Label` + `Switch` as siblings (no `stopPropagation`); behaviour unchanged (turning the
     switch on still opens the section).
  3. `McpFormModal.test.tsx`: drop `darkMode`/`showValidation` in the `JsonEditor` mock instead of spreading them.
- **Acceptance criteria**:
  - `pnpm test:unit` passes with zero recorded DOM-validity warnings.
  - Temporarily nesting a `<button>` in a rendered component fails that test with the React message.
  - New RTL test: the header exposes a collapse button with `aria-expanded` and a separate `getByRole("switch")`; turning
    the switch on calls `onPricingConfigChange` with `enabled: true` and sets `aria-expanded="true"`; clicking the header
    button toggles `aria-expanded` without calling `onPricingConfigChange`. Assert via `aria-expanded`, not visibility
    (collapsed content stays in the DOM with `max-h-0 opacity-0`).
- **Test plan**: `tests/components/ProviderAdvancedConfig.test.tsx` (cases above), the negative check, `pnpm test:unit`.
- **Risks / compat**: other areas' new component tests must be free of these warnings after merge (intended). The
  component edit is FEUX-lane markup only.
- **Depends on**: none (land before FEAT-02, which adds a "Spend limits" collapsible next to this header and must use the
  fixed header pattern)
- **Review notes**:
  - Skeptic 2 showed the original regex alternative ``Received `(true|false)` `` could never match (React passes the
    format string) → `%s`. Added: idempotent wrapper, React 19 forms, per-file dedupe note, `aria-expanded` assertions.
  - Coordinate with DEVEX-14's end-of-`afterEach` check: both after cleanup; collect both messages and throw once.
  - Tell FEAT-02's implementer to copy the fixed header pattern; if FEAT-02 lands first with a nested header, this
    ticket fixes that header too.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-19"></a>

### FU-19: Extend the usedKeys guard to i18n keys held in data
- **Origin**: follow-up FU-19
- **Type**: test
- **Priority**: P3
- **Effort**: S
- **Files**: `tests/i18n/usedKeys.test.ts`
- **Problem**:
  - `tests/i18n/usedKeys.test.ts:23-26` scans only literal `t()`/`i18n.t()` calls (`T_CALL_RE`), `labelKey:`
    (`LABEL_KEY_RE`) and `partnerPromotionKey:`. Dotted key literals held in data are invisible, e.g.
    `src/types/omo.ts:30-31` (`descKey: "omo.agentDesc.sisyphus"`, `tooltipKey`),
    `src/components/settings/AppVisibilitySettings.tsx:21` (`nameKey: "apps.claudeCode"`),
    `src/components/settings/WebdavSyncSection.tsx:57,59` (`label`/`hint`), `src/components/SubscriptionQuotaFooter.tsx`
    (`TIER_I18N_KEYS`), `src/components/workspace/WorkspaceFilesPanel.tsx:31-40` (`descKey`), preset `nameKey`s in
    `src/config/*ProviderPresets.ts`, `src/lib/errors/skillErrorParser.ts`.
  - The proposed scan finds 2731 literals whose first segment is a top-level `en.json` key, 0 unresolved today.
  - Consumers call `t()` on these keys without `defaultValue` (e.g. `ProviderForm.tsx:1701` and five more copies
    `name: preset.nameKey ? t(preset.nameKey) : preset.name`), so a typo or a key renamed in all four locales shows the
    raw key in the UI — and a preset `nameKey` typo prefills the provider name with it. `localeParity` only compares
    locales with each other; `tests/setupTests.ts` loads empty resources.
- **Proposed solution**: a third case in `usedKeys.test.ts`: collect every quoted literal matching
  `/(["'])([a-zA-Z][\w-]*(?:\.[\w-]+)+)\1/` in non-test `src/**/*.{ts,tsx}` whose first segment is a top-level `en.json`
  key; assert each is a string leaf (or has `_other`) via the existing `isStringLeaf`; report misses as `file:line key` in
  one assertion; sanity floor (> 2000 literals); explicit, commented allowlist for non-key literals that happen to start
  with a namespace (e.g. `"settings.json"`; empty today). Do not use a generic `/\w+Key:/` pattern.
- **Acceptance criteria**:
  - The new case passes at HEAD.
  - Each temporary edit fails it naming `file:line`: `omo.agentDesc.sisyphus` → `…sisyphusX` (`omo.ts:30`); a renamed
    `settings.webdavSync.presets.jianguoyun` (`WebdavSyncSection.tsx:57`); a renamed `subscription.fiveHour`
    (`SubscriptionQuotaFooter.tsx`); deleting `apps.claudeCode` from all four locales (`AppVisibilitySettings.tsx:21`).
  - `pnpm test:unit`, `pnpm typecheck`, `pnpm format:check` pass.
- **Test plan**: `pnpm vitest run tests/i18n/usedKeys.test.ts` plus the four negative edits, reverted.
- **Risks / compat**: test-only; literals in comments are scanned too (a stale key in a comment fails — fix the comment
  or allowlist with a reason).
- **Depends on**: none
- **Prior review notes**: keep the existing `T_CALL_RE` case (it also catches keys under a new namespace) and keep the
  flatten helper inline.
- **Review notes**:
  - Skeptic 2 re-ran the regex: 2731 literals, 0 unresolved. Its line correction (":1700") is wrong — the expression is at
    `ProviderForm.tsx:1701`. No overlap with DEVEX-29 (separate file) or FEUX FU-21.
  - Many tickets this phase add i18n keys; this guard catches data-held keys they forget in a locale rename, so land it
    early.
- **Verdict**: ACCEPT

---

<a id="devex-09"></a>

### DEVEX-09: Extend Prettier to tests, release scripts and root config files
- **Origin**: backlog DEVEX-09
- **Type**: devex
- **Priority**: P3
- **Effort**: S
- **Files**: `package.json`, the test and root config files `prettier --check` reports at landing time (at `8e8ebd9`:
  `tests/components/PricingEditModal.test.tsx`, `tests/components/WebdavSyncSection.test.tsx`,
  `tests/config/mimoTokenPlanPresets.test.ts`, `tests/hooks/useCommonConfigSave.test.tsx`,
  `tests/lib/keepLastGoodUsage.test.ts`, `tests/utils/providerConfigUtils.codex.test.ts`, `vite.config.ts`,
  `tsconfig.node.json`, `components.json`, `postcss.config.cjs`, `tailwind.config.cjs`)
- **Problem**:
  - `package.json:17-18` format and check only `src/**/*.{js,jsx,ts,tsx,css,json}`; the CI gate (`ci.yml:50-51`) never
    sees `tests/**` or the root configs.
  - A read-only `prettier --check "tests/**/*.{ts,tsx}" "*.{ts,cjs,json}"` at `8e8ebd9` reports the 11 files above.
- **Proposed solution**:
  - Both scripts cover `"src/**/*.{js,jsx,ts,tsx,css,json}" "tests/**/*.{ts,tsx}" "*.{js,ts,cjs,json}"`, plus
    `"scripts/**/*.mjs"` **only if** such files exist at landing time (DEVEX-11/24/26 add `scripts/release/*.mjs`).
    Prettier 3 exits 2 when a whole pattern matches nothing, so never add a glob that matches no file.
  - Run `pnpm format` once and commit only formatting changes.
- **Acceptance criteria**:
  - `pnpm format:check` passes and covers `tests/**`, the root configs (incl. `eslint.config.js` if DEVEX-10 landed) and
    any `scripts/**/*.mjs`.
  - The diff touches only `package.json` and files `prettier --check` reported at landing time.
  - `pnpm typecheck` and `pnpm test:unit` pass.
- **Test plan**: `pnpm format && pnpm format:check && pnpm typecheck && pnpm test:unit`.
- **Risks / compat**: a one-time reformat conflicts with open branches editing the same tests — hence it lands last.
- **Depends on**: none (land in the last batch, after every ticket that adds tests, `scripts/release/*.mjs` or
  `eslint.config.js`)
- **Prior review notes**: unmatched-glob exit code 2 reproduced; no `.prettierignore` needed.
- **Review notes**:
  - Skeptic 1 reproduced exactly the 11 files. Changes: root glob gains `js` (covers DEVEX-10's `eslint.config.js`;
    the brace pattern still matches today's `.ts/.json` files, so no exit 2), and DEVEX-09 itself adds the
    `scripts/**/*.mjs` glob when those files exist, so the script tickets need not touch `package.json`.
  - Implementer: re-run `prettier --check` at landing time; the file list above is only the `8e8ebd9` snapshot.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-15"></a>

### DEVEX-15: Restore the main window's base settings (size, centering) in tauri.windows.conf.json
- **Origin**: backlog DEVEX-15
- **Type**: fix
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/tauri.windows.conf.json`, `tests/config/tauriPlatformConfig.test.ts` (new)
- **Problem**:
  - Tauri merges the platform config with JSON Merge Patch (RFC 7396), which replaces arrays wholesale
    (`tauri-utils-2.8.3/src/config/parse.rs:185`, `tauri-build-2.5.6/src/lib.rs:476` → `json_patch::merge`).
  - `tauri.windows.conf.json:4-13` redefines `app.windows` with only `label`, `title: "CC Switch"`,
    `titleBarStyle: "Visible"`, `visible`, `minWidth`, `minHeight`. On Windows the merged main window therefore loses
    `width: 1000`, `height: 650`, `center: true` (and `resizable: true`, `fullscreen: false`, which equal Tauri's
    defaults) from `tauri.conf.json:14-26`, and opens at Tauri's 800×600 default (clamped to `minWidth` 900), not centred.
  - The window-state plugin (`lib.rs:307-308`) masks this once a state file exists; it shows on first launch, after the
    state file is deleted, and when lightweight mode re-creates the window from config (`lightweight.rs:57-69`,
    `WebviewWindowBuilder::from_config`) without saved state.
- **Proposed solution**:
  - Copy **all** base keys of the main window into the Windows override: add `"width": 1000, "height": 650,
    "resizable": true, "fullscreen": false, "center": true`; keep `title` and `titleBarStyle` overrides.
  - `tests/config/tauriPlatformConfig.test.ts` (node env): a ~15-line RFC 7396 merge; merge base + Windows; assert the
    merged `main` window has `width 1000`, `height 650`, `center true`, `minWidth 900`, `minHeight 600`,
    `title "CC Switch"`; and generically that every key of the base main window except `title` and `titleBarStyle`
    keeps its base value after the merge.
- **Acceptance criteria**: the test passes and fails if `width` or `center` is removed from the Windows file; both JSON
  files stay valid.
- **Test plan**: `pnpm vitest run tests/config/tauriPlatformConfig.test.ts` ("windows main window inherits size and
  centering", "windows overrides only title and titleBarStyle").
- **Risks / compat**: config-only; existing users keep their saved window state.
- **Depends on**: none
- **Prior review notes**: `cargo check` is not a gate on Linux (tauri-build reads only the target platform's file); the
  vitest merge test is. The base config's empty `title` on Linux is out of scope.
- **Review notes**:
  - Skeptic 2 found the original test spec inconsistent: the generic assertion would fail because `resizable` and
    `fullscreen` are also dropped. Fixed by copying all base keys (keeps the generic guard meaningful for future keys).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-17"></a>

### DEVEX-17: Remove the broken icon scripts and unused npm dependencies; guard icon metadata with a test
- **Origin**: backlog DEVEX-17
- **Type**: refactor
- **Priority**: P3
- **Effort**: S
- **Files**: delete `scripts/extract-icons.js`, `scripts/filter-icons.js`; edit `package.json`, `pnpm-lock.yaml`,
  `pnpm-workspace.yaml`, `src/icons/extracted/index.ts` (header comment only); new `tests/icons/iconMetadata.test.ts`
- **Problem**:
  - Both scripts are broken: `package.json:5` is `"type": "module"` but they use `require`/`__dirname`
    (`extract-icons.js:1-2,39-40`, `filter-icons.js:1-4`); `filter-icons.js:96` requires a non-existent
    `./generate-icon-index.js`. A fixed `extract-icons.js` would overwrite the hand-maintained
    `src/icons/extracted/index.ts` (`:99`), `metadata.ts` (`:165`) and `README.md` (`:204`), while `index.ts:1-2` still
    claims "Auto-generated … Do not edit manually".
  - Runtime dependencies with zero imports in `src/`, `tests/` or configs: `jsonc-parser`, `@radix-ui/react-visually-hidden`,
    `@tauri-apps/plugin-store` (the Rust plugin is used, the JS binding never), `@lobehub/icons-static-svg` (only the
    broken script).
  - `prettier` is a devDependency but imported at runtime (`src/components/UsageScriptModal.tsx:19-21`).
  - `pnpm-workspace.yaml:4` allow-lists builds for `@tailwindcss/oxide`, which is absent from the lockfile (Tailwind 3.4).
- **Proposed solution**: delete both scripts; remove the 4 unused dependencies and move `prettier` to `dependencies`
  (`pnpm install --lockfile-only`); drop the stale `@tailwindcss/oxide` entry; replace the index header with "Maintained
  by hand: add the asset file and an entry here (and in metadata.ts)"; add `tests/icons/iconMetadata.test.ts` asserting
  every `iconMetadata` key (`@/icons/extracted/metadata`) exists in `icons` or `iconUrls` (`@/icons/extracted`) — 85 keys,
  0 missing today.
- **Acceptance criteria**:
  - `pnpm install --frozen-lockfile` succeeds; `pnpm typecheck`, `pnpm test:unit`, `pnpm build:renderer` pass.
  - `grep -rn "icons-static-svg\|jsonc-parser\|react-visually-hidden\|plugin-store" package.json src` returns nothing.
  - No file under `src/icons/extracted/` is deleted.
- **Test plan**: `pnpm install --lockfile-only`, `pnpm install --frozen-lockfile --offline` if allowed, then
  `pnpm typecheck && pnpm vitest run tests/icons && pnpm build:renderer`.
- **Risks / compat**: bundle unaffected; `@radix-ui/react-visually-hidden` stays as a transitive dependency.
- **Depends on**: none
- **Prior review notes**: only the metadata guard is kept (the original "iconUrls ⊂ iconList" test was tautological).
  Icon files may be partner branding: do **not** delete any. If the batch forbids lockfile changes, do the script/header/
  test parts in the batch and the `package.json`/lockfile edits in the serial dependency step.
- **Review notes**:
  - Skeptic 2 confirmed every fact. Serial dependency step with DEVEX-07 and DEVEX-10 (all three edit `package.json` and
    `pnpm-lock.yaml`). After this, `scripts/` holds only what DEVEX-11/24/26 add.
- **Verdict**: ACCEPT

---

<a id="devex-22"></a>

### DEVEX-22: Run the 42 DOM-free test files in the node environment instead of jsdom
- **Origin**: new
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: the 42 test files listed below (one docblock line each); `README.md` Testing Guide (one sentence)
- **Problem**:
  - `vitest.config.ts:13` sets `environment: "jsdom"` for every file; only 4 files opt out (`tests/i18n/{usedKeys,
    localeParity,dynamicKeys}.test.ts`, `tests/config/versionConsistency.test.ts`). 42 files neither import
    `@testing-library/react` nor touch `document`/`window`/`render`/`renderHook`/`localStorage`/`navigator`:
    `tests/components/{ModelsDevPickerDialog,OmoFormFields.mergeCustomModelsIntoStore,ProviderCardLayout,ProviderForm.codexCatalog,SelectContentScroll,SelectItemIndicator,buildAppSettingsConfig,deeplinkDisplay,listenAddress,openclaw.utils,sessionUtils,usageFormat}.test.ts`,
    `tests/config/{claudeProviderPresets,codexChatProviderPresets,codexTemplates,doubaoSeedPresets,longcatProviderPresets,mimoTokenPlanPresets,opencodeProviderPresets,subrouterProviderPresets,tauriCapabilities,tauriCsp,therouterOpenCodeOpenClawPresets,therouterProviderPresets}.test.ts`,
    `tests/hooks/useImportSkillsFromApps.test.tsx`, `tests/lib/{keepLastGoodUsage,requestOverrides,skillErrorParser,userAgent}.test.ts`,
    `tests/utils/{deepClone,omoConfig,providerCapabilities,providerConfigUtils.codex,providerMetaUtils,proxyRequirement,settingsDirs,textNormalization,usageDisplay}.test.ts`,
    `src/lib/version.test.ts`, `src/utils/{grokBuildConfig,providerConfigUtils,providerIcon}.test.ts`.
  - Author's measurement on the 38 `tests/` files (276 tests): jsdom → wall 13.0 s, user CPU 33.6 s, vitest "environment"
    13.79 s; `--environment node` → wall 8.5 s, user CPU 21.0 s, environment 7 ms, all passing. The saving is mostly
    cumulative environment time across workers; on the parallel full run it is a few seconds of wall time.
- **Proposed solution**:
  - Add `// @vitest-environment node` as the first line of each of the 42 files (recompute the list at landing time with
    the same filter: no environment docblock and no match for
    `@testing-library/react|document\.|window\.|render\(|renderHook|localStorage|navigator\.`). Per-file docblocks, not
    `environmentMatchGlobs` (deprecated in vitest 3, see DEVEX-07).
  - One sentence in the README "Testing Guide": new pure-logic tests should declare the node environment.
- **Acceptance criteria**:
  - The listed files start with the docblock; `pnpm test:unit` passes with the same test count.
  - Running the 42 files alone reports an "environment" time under 1 s (≈ 14 s today).
- **Test plan**: `pnpm vitest run <the 42 files>` before/after (record both summary lines in the commit body), then
  `pnpm test:unit`.
- **Risks / compat**: a file that later starts rendering must drop the docblock (it fails loudly with "document is not
  defined"). `tests/setupGlobals.ts:72` guards its DOM stubs; `setupTests.ts` already works for the 4 node files; no
  module-level `window`/`document`/`navigator` access in `src` (`platform.ts` wraps `navigator` in try/catch).
- **Depends on**: none
- **Review notes**:
  - Skeptic 1 found the 4 `src/` files the original list omitted (editor re-ran the filter: 42; the 4 are pure logic).
    Skeptic 2 verified the 38 and the node-safety of the code under test. Timings were not re-measured by reviewers, so
    the acceptance compares the per-subset "environment" line, not full-suite wall time. P3/S, small but free.
  - Trivial textual overlap with DEVEX-09's reformat of 3 of these files; DEVEX-09 lands last.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-24"></a>

### DEVEX-24: Fail the release when an updater signature does not verify against the embedded public key
- **Origin**: new
- **Type**: security
- **Priority**: P3
- **Effort**: M
- **Files**: `scripts/release/verify-updater-signatures.mjs` (new), `tests/scripts/verifyUpdaterSignatures.test.ts` (new),
  `.github/workflows/release.yml`
- **Problem**:
  - Clients accept an update only if its `.sig` verifies against the minisign public key compiled into the app
    (`tauri.conf.json:63` `plugins.updater.pubkey`; decodes to `untrusted comment: minisign public key: C8028C9A573928E3`
    + a 42-byte `Ed` key). The plugin calls `public_key.verify(data, &signature, true)`
    (`tauri-plugin-updater-2.10.0/src/updater.rs:1447-1457`): key id, Ed25519 over the file (BLAKE2b-512 prehash for `ED`),
    and the global signature over `signature ‖ trusted-comment text` (`minisign-verify-0.2.5/src/lib.rs:255-259`,
    `:277-279`, `:334-372`).
  - The release only **warns** when the signing key does not match that pubkey: Tauri CLI 2.8.1 logs "The updater secret
    key from `TAURI_SIGNING_PRIVATE_KEY` does not match the public key from `plugins > updater > pubkey`…" and continues.
    The key comes from a secret that `release.yml:171-225` re-shapes through three format heuristics. A rotated or
    mis-set secret therefore produces green legs and a `latest.json` that every installed client rejects once the
    maintainer promotes the prerelease (`release.yml:650`; the endpoint serves `/releases/latest`). Recovery needs a
    correctly signed re-release (manual downloads only if the private key is lost).
  - Nothing checks the renamed copies in `release-assets/` against their `.sig` after the per-leg copy steps and the
    artifact transfer to `publish-release`.
- **Proposed solution**:
  1. `scripts/release/verify-updater-signatures.mjs` (Node ≥ 18, no dependencies):
     `--config <tauri.conf.json> --dir <dir>` verifies every `*.sig` in `<dir>` against its sibling (`X.sig` → `X`); fails on
     a `.sig` without artifact and on zero `.sig` files.
     - Pubkey: base64 → text → second line base64 → 42 bytes: 2-byte algorithm `Ed`, 8-byte key id, 32-byte key.
     - `.sig` (Tauri wraps the minisign text in one more base64 layer): base64 → 4 lines: `untrusted comment: …`,
       base64 of 74 bytes (`Ed`|`ED` + key id + 64-byte signature), `trusted comment: <text>`, base64 of 64-byte global
       signature.
     - Compare key ids as raw bytes; print ids in minisign display order (bytes **reversed**, uppercase hex) on mismatch.
       Message = file bytes for `Ed`, streamed `blake2b512(file)` for `ED`. Verify with `crypto.verify(null, msg, key, sig)`
       using an Ed25519 `KeyObject` from JWK `{ kty: "OKP", crv: "Ed25519", x: base64url(rawKey) }`. Global signature over
       `signatureBytes ‖ utf8(trusted comment without the 17-char "trusted comment: " prefix)`.
     - Exit 1 listing every failing file; one OK line per verified file.
  2. `release.yml`, `publish-release` job: add `actions/checkout@v6` with `persist-credentials: false` as the **first**
     step (before "Download built release artifacts"; checkout empties a non-git workspace), then after the download a
     step `node scripts/release/verify-updater-signatures.mjs --config src-tauri/tauri.conf.json --dir release-assets`
     before "Upload Release Assets". One Linux step covers all five legs and the artifact transfer.
- **Acceptance criteria**:
  - Golden vectors from `minisign-verify-0.2.5/src/lib.rs:418-490` (MIT; pubkey `RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3`,
    a legacy `Ed` and a prehashed `ED` signature over the message `test`), wrapped in Tauri's base64 layer, verify.
  - A key-id mismatch, a modified artifact, a modified trusted comment, a `.sig` without artifact and an empty dir each exit
    non-zero naming the file (or the dir).
  - Decoding the real `tauri.conf.json` pubkey yields display key id `C8028C9A573928E3` (raw bytes `E3 28 39 57 9A 8C 02 C8`).
  - `release.yml` runs the verifier in `publish-release` before the upload and parses as YAML.
- **Test plan**: `tests/scripts/verifyUpdaterSignatures.test.ts` (`// @vitest-environment node`, `execFileSync`): "accepts
  the minisign golden Ed and ED vectors", "accepts self-generated ED signatures" (`crypto.generateKeyPairSync("ed25519")`,
  writing minisign-format pubkey/sig files), "rejects a signature from another key (key id)", "rejects a tampered
  artifact", "rejects a tampered trusted comment", "fails on a sig without its artifact", "fails on a dir without sigs",
  "decodes the shipped pubkey key id". `pnpm vitest run tests/scripts`.
- **Risks / compat**: adds seconds (hashing installers once on Linux). A legitimate key rotation now requires updating
  `tauri.conf.json` first — the same invariant clients enforce. Release behaviour itself cannot run here.
- **Depends on**: none (complements DEVEX-11, which makes the `.sig` files mandatory)
- **Review notes**:
  - Skeptic 2 corrected the problem statement (the CLI already compares keys but only warns; releases stay prereleases
    until promoted; recovery is a re-release) → priority lowered to P3; the hard gate is still worth having because the
    warning is easy to miss and the failure hits every client at once.
  - Skeptic 1's format pins adopted (trusted-comment prefix, little-endian key id, golden vectors so a symmetric bug in
    a self-signed test cannot pass). Placement changed from five per-leg steps (bash and pwsh) to one step in
    `publish-release`, as skeptic 1 suggested: simpler and it also covers the artifact transfer.
  - Implementer: do not shell out to `minisign`; Node ≥ 18 has `blake2b512` and Ed25519 `KeyObject`s.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-26"></a>

### DEVEX-26: Put the curated release-notes summary into latest.json and link the notes from the GitHub release
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: `scripts/release/release-notes-summary.mjs` (new), `tests/scripts/releaseNotesSummary.test.ts` (new),
  `.github/workflows/release.yml`
- **Problem**:
  - When an update is available, About shows `updateInfo.notes` under "Update available" (`AboutSection.tsx:933-949`,
    `line-clamp-3`; from `src/lib/updater.ts:43`). The manifest's `notes` is always the placeholder `"Release $TAG"`
    (`release.yml:735`), so users see "Release v3.18.0" instead of what changed.
  - Curated notes exist: `docs/release-notes/vX.Y.Z-{en,zh,ja}.md` (24 English files; v3.6.1–v3.17.0 start with
    `# CC Switch vX.Y.Z` followed by a one-paragraph `> …` summary on line 3).
  - The GitHub release body (`release.yml:651-669`) does not link them; the in-app "Release notes" button opens that
    release page (`AboutSection.tsx:429-447`).
  - The notes are usually committed **after** the release commit (v3.17.0: notes `3d176b9` 23:41 vs `c154d30
    chore(release)` 21:24), so they are not in the tag checkout.
- **Proposed solution**:
  1. `scripts/release/release-notes-summary.mjs --version X.Y.Z [--file <path>]`: read the file (missing/empty → print
     `Release vX.Y.Z`, warn on stderr, exit 0); take the first blockquote paragraph after the `# ` title; strip Markdown
     (`**`, `__`, `_x_`, links `[t](u)` → `t`, inline code backticks); collapse whitespace; cap at 600 characters on a
     sentence boundary (hard cut + `…` if none); print it.
  2. `assemble-latest-json` (after DEVEX-11's checkout and before the generator), read the notes from the **default
     branch at job time**, not from the tag:
     `gh api "repos/$REPO/contents/docs/release-notes/${TAG}-en.md?ref=$DEFAULT_BRANCH" -H "Accept: application/vnd.github.raw" > notes-en.md`
     (`DEFAULT_BRANCH: ${{ github.event.repository.default_branch }}`, `GH_TOKEN` as in the other steps); on failure
     print `::warning::docs/release-notes/${TAG}-en.md is not on ${DEFAULT_BRANCH}; latest.json uses the placeholder.
     Commit the notes and re-run this job before promoting the prerelease.` and continue. Then
     `node scripts/release/release-notes-summary.mjs --version "${TAG#v}" --file notes-en.md > notes.txt` and pass
     `--notes-file notes.txt` to DEVEX-11's generator.
  3. Release body: a "Release notes / 更新说明 / リリースノート" line linking
     `https://github.com/${{ github.repository }}/blob/${{ github.event.repository.default_branch }}/docs/release-notes/${{ github.ref_name }}-{en,zh,ja}.md`
     (three links).
- **Acceptance criteria**:
  - For `docs/release-notes/v3.17.0-en.md` the script prints plain text starting "This release brings a long-awaited
    capability" with no `**` or link syntax, ≤ 600 characters; for a missing file it prints `Release v9.9.9` and exits 0.
  - `release.yml` parses as YAML; the assemble job fetches the notes from the default branch, warns when absent, and
    passes `--notes-file`; the body links the three documents on the default branch.
- **Test plan**: `tests/scripts/releaseNotesSummary.test.ts` (node env, `execFileSync`): "extracts and de-markdowns the
  v3.17.0 summary", "caps long summaries at a sentence boundary", "falls back for a missing file", "falls back for a file
  without a blockquote", "ignores blockquotes after the first section" (temp fixtures). `pnpm vitest run tests/scripts`.
- **Risks / compat**: the summary is English only (the manifest has one `notes` field); zh/zh-TW/ja users see an English
  paragraph instead of "Release vX" — accepted as more informative, and the localized notes are one click away via the
  release page. Old clients display the same field; no compatibility issue.
- **Depends on**: DEVEX-11
- **Review notes**:
  - Both skeptics: the tag-checkout source would usually hit the fallback and `blob/<tag>` links would 404, because notes
    land after the release commit. Changed to read from the default branch at job time (re-running the assemble job after
    the notes land refreshes `latest.json`), link `blob/<default branch>`, and surface the reminder as a run annotation
    (there is no release checklist doc to edit). English-only banner text accepted explicitly.
  - Implementer: keep the script pure (file in, text out); the workflow does the fetching. Never fail the release on
    missing notes.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-27"></a>

### DEVEX-27: Turn the About bug-report action into a pre-filled GitHub bug report (one button, merged with FEAT-08)
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: `.github/ISSUE_TEMPLATE/bug_report.yml`, `src/lib/bugReport.ts` (new), `src/components/settings/AboutSection.tsx`,
  `src/i18n/locales/{en,zh,zh-TW,ja}.json`, `tests/lib/bugReport.test.ts` (new),
  `tests/components/AboutSection.reportBug.test.tsx` (new; or FEAT-08's `AboutSection.diagnostics.test.tsx` updated)
- **Problem**:
  - The bug template requires version and OS (`bug_report.yml:21-40`) and tells users to look the version up in Settings,
    but its fields have no `id`, so they cannot be pre-filled; the app has no link to it (no `issues/new` in `src`; About
    offers website, GitHub, release notes and update check, `AboutSection.tsx:865-929`).
  - The app already knows version (`getVersion`, `AboutSection.tsx:399`), portable mode (`isPortable` prop / 
    `settingsApi.isPortable()`, `src/lib/api/settings.ts:68`), platform (`src/lib/platform.ts`) and UI language.
  - FEAT-08 (this phase) adds a "Copy diagnostics" button to the same row for the same purpose. The row
    (`flex items-center gap-2`, no `flex-wrap`) already holds 4 buttons beside the app-name block at a 900 px minimum
    window; two more buttons would overflow.
- **Proposed solution**:
  1. `bug_report.yml`: `id: version` on the version input, `id: os` on the OS dropdown, and a new optional textarea
     `id: environment` ("Environment details / 运行环境（可由应用自动填写）").
  2. `src/lib/bugReport.ts`: pure `buildBugReportUrl({ version, os, portable, language, diagnosticsCopied })` →
     `https://github.com/farion1231/cc-switch/issues/new?template=bug_report.yml&version=…&os=…&environment=…` via
     `URLSearchParams`; `os` only when it is exactly `Windows`, `macOS` or `Linux`; `environment` is a short multi-line
     block (version, OS, portable yes/no, UI language, and — when `diagnosticsCopied` — a line "Diagnostics report copied
     to the clipboard; paste it below."). No paths, provider data or keys; URL < 2000 characters. Omit unknown values.
  3. About, **one** button labelled "Report a bug" (`settings.reportBug` in all four locales):
     - If FEAT-08 has landed: replace its "Copy diagnostics" About button with this one — on click, try FEAT-08's
       diagnostics copy (existing command + clipboard + its toast), then call
       `settingsApi.openExternal(buildBugReportUrl({…, diagnosticsCopied }))`. FEAT-08's "Open log folder" in
       `LogConfigPanel` is unchanged.
     - If FEAT-08 is not in the plan: add the button next to "Release notes" with `diagnosticsCopied: false`.
     - Add `flex-wrap` (and `justify-end` on `sm:`) to the button row so it never overflows at 900 px.
- **Acceptance criteria**:
  - `bug_report.yml` parses as YAML, keeps its required fields, and has the three ids.
  - The builder returns a URL with `template=bug_report.yml`, the encoded `version`, and an `environment` value containing
    version, OS, portable and language — nothing else from app state.
  - Clicking the button calls `openExternal` once with that URL (and, with FEAT-08, the diagnostics copy first; a copy
    failure still opens the form without the "copied" line). The About row contains exactly one bug-report button.
  - `localeParity`/`usedKeys` pass.
- **Test plan**: `tests/lib/bugReport.test.ts` (node env): "builds the bug_report template URL", "encodes the multi-line
  environment and special characters", "omits unknown values and invalid os", "adds the diagnostics line only when
  copied", "stays under 2000 characters". RTL: the button calls the mocked `settingsApi.openExternal` with a URL starting
  with the `issues/new?template=bug_report.yml` prefix (and, with FEAT-08, the diagnostics command first). `pnpm test:unit`,
  YAML parse.
- **Risks / compat**: GitHub documents pre-filling issue-form **text** fields by `id`; dropdown pre-fill is best effort —
  the OS is always in the `environment` textarea. `AboutSection.tsx` is FEUX-owned UI and is also touched by FEAT-08;
  DEVEX-16 edits the same template's app dropdown (trivial conflict).
- **Depends on**: FEAT-08 (only if FEAT-08 is selected; otherwise implement the standalone variant)
- **Review notes**:
  - Both skeptics flagged the overlap with FEAT-08 (same row, same purpose) and the unverified dropdown pre-fill. Changed
    to a single "Report a bug" button that subsumes FEAT-08's About button, a `flex-wrap` row, tests asserting the
    textarea content rather than the dropdown, and an explicit standalone fallback.
  - Implementer: reuse the repository URL already used in `AboutSection.tsx`; do not put the full diagnostics report
    into the URL (length and review concerns) — the clipboard carries it.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-28"></a>

### DEVEX-28: Stop the 8 sync command tests from leaking a fixed CC_SWITCH_TEST_HOME (shared TempHome guard)
- **Origin**: new
- **Type**: test
- **Priority**: P3
- **Effort**: S
- **Files**: `src-tauri/src/test_support.rs` (new, `#[cfg(test)]`), `src-tauri/src/lib.rs` (module declaration),
  `src-tauri/src/proxy/test_support.rs` (re-export), `src-tauri/src/commands/webdav_sync.rs`, `src-tauri/src/commands/s3_sync.rs`
- **Problem**:
  - Eight lib tests use **fixed** directories, delete them, point `CC_SWITCH_TEST_HOME` at them and **never restore it**:
    `commands/webdav_sync.rs:275-279` (`persist_sync_error_updates_status_without_overwriting_credentials`,
    `temp_dir().join("cc-switch-sync-error-status-test")`), `:320`, `:369`, `:394`, and `commands/s3_sync.rs:269`,
    `:315`, `:365`, `:391` (no `remove_var` in either file). Every later test in the lib binary inherits that home
    (`config::get_home_dir`, `config.rs:22-28`, prefers `CC_SWITCH_TEST_HOME`), and two concurrent `cargo test` runs
    sharing `/tmp` delete each other's directories.
  - A correct guard already exists: `proxy/test_support.rs:442-481` `TempHome` (tempfile dir; isolates `HOME`,
    `USERPROFILE`, `CC_SWITCH_TEST_HOME`; reloads settings; restores env on drop), but it is proxy-private
    (`proxy/mod.rs:35-36`, `#[cfg(test)] pub(crate) mod test_support`).
- **Proposed solution**:
  1. New crate-level `#[cfg(test)] pub(crate) mod test_support;` (`src-tauri/src/test_support.rs`) holding `TempHome`
     moved from `proxy/test_support.rs` unchanged (`new()`), plus `TempHome::test_home_only()` that sets only
     `CC_SWITCH_TEST_HOME` (still reloads settings and restores the previous value on drop) and `path()`. Keep
     `pub(crate) use crate::test_support::TempHome;` in `proxy/test_support.rs` so proxy tests and PROXYCORE FU-29 compile
     unchanged.
  2. Convert the 8 sync tests to `let home = TempHome::test_home_only();` (same isolation as today, but private, random and
     restored); keep their `#[serial]` attributes and the explicit `update_settings(AppSettings::default())` calls.
  3. Unit test `test_support::tests::temp_home_restores_previous_values` (`#[serial]`): set a sentinel
     `CC_SWITCH_TEST_HOME`, create and drop a guard (both constructors), assert the sentinel is back; and with the
     variable unset, assert it is unset again.
- **Acceptance criteria**:
  - `grep -n 'temp_dir().join("cc-switch-' src-tauri/src/commands/webdav_sync.rs src-tauri/src/commands/s3_sync.rs` and
    `grep -n 'set_var("CC_SWITCH_TEST_HOME"' src-tauri/src/commands/*.rs` find nothing.
  - `cargo test --lib -- --list` shows the same test names plus the new one; full `cargo test` and
    `cargo clippy --all-targets -- -D warnings` pass.
- **Test plan**: `cargo-slot test --manifest-path src-tauri/Cargo.toml --lib -- commands::webdav_sync commands::s3_sync
  test_support proxy::`, then the full gates.
- **Risks / compat**: test-only. A test that silently relied on the leaked home would now surface; fix it with its own
  guard. Do **not** add `reload_settings()` to `Drop` (after restore it could load the developer's real settings).
- **Depends on**: none (compatible with PROXYCORE FU-29 via the re-export; DATA FU-18 owns `database/backup.rs:2047`)
- **Review notes**:
  - Both skeptics confirmed the leak but found the original M scope wrong: it listed 8 of "9" guards (missing
    `deeplink/tests.rs:14`, so its own acceptance grep would fail) and ignored closure-style helpers (`database/tests.rs`,
    `codex_config.rs`, `gemini_config.rs`, `grok_config.rs`, `hermes_config.rs`, `openclaw_config.rs`), so "one crate-wide
    guard" was not reachable at M. Narrowed to the S core skeptic 2 recommended: hoist the guard, fix the 8 leaking tests,
    leave every other (correctly restoring) guard to its lane.
  - Deferred (not ticketed): migrating `app_config.rs:1024`, `services/provider/mod.rs:138`, `model_pricing.rs:115`,
    `backup.rs:1142`, `skill.rs:3557/3680`, `env_manager.rs:642`, `sync_protocol.rs:1027`, `deeplink/tests.rs:14` to the
    shared guard — they already restore their variables.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="fu-20"></a>

### FU-20: Build only the .app bundle in the macOS release leg (stop building the discarded Tauri DMG)
- **Origin**: follow-up FU-20
- **Type**: perf
- **Priority**: P3
- **Effort**: S
- **Files**: `.github/workflows/release.yml`, `tests/config/releaseWorkflow.test.ts` (new)
- **Problem**:
  - `release.yml:283` runs `pnpm tauri build --target universal-apple-darwin` with no `--bundles`; `tauri.conf.json:38`
    has `"targets": "all"`, so Tauri also builds `bundle/dmg/*.dmg`, which nothing reads: Prepare macOS Assets
    (`:315-388`) collects only `*.tar.gz` and `*.app` from `bundle/macos`; the shipped DMG is built separately with
    `create-dmg` ("Tauri's built-in DMG styling doesn't work on CI"); Notarize and Verify read `release-assets/*.dmg` and
    `bundle/macos`.
  - Windows (`:306`, `:308` `--bundles msi`) and Linux (`:313` `--bundles appimage,deb,rpm`) already restrict bundles.
  - The macOS build sits in a 3-attempt retry loop (`:280-296`), so a failure in Tauri's own DMG step re-runs the whole
    universal build and notarization.
- **Proposed solution**: change `:283` to `pnpm tauri build --target universal-apple-darwin --bundles app`
  (`createUpdaterArtifacts` stays on; the CLI lists `app` among the updater-enabled targets, so `.app.tar.gz` + `.sig`
  are still produced). Leave create-dmg, notarize and verify unchanged. Add `tests/config/releaseWorkflow.test.ts` (node
  env, text read) asserting every `pnpm tauri build` line in `release.yml` carries an explicit `--bundles` list and the
  macOS one is exactly `app`.
- **Acceptance criteria**:
  - The test passes; `release.yml` parses as YAML.
  - Maintainer step (not a container gate): one macOS run shows `bundle/macos` with `.app`, `.app.tar.gz` and `.sig`, no
    `bundle/dmg`, and the three macOS steps green.
- **Test plan**: `pnpm vitest run tests/config/releaseWorkflow.test.ts`; YAML parse.
- **Risks / compat**: cannot be exercised in the container; if a macOS run shows no updater tarball, revert to the bare
  build.
- **Depends on**: none
- **Prior review notes**: not a duplicate of DEVEX-11 (which makes the macOS `.sig` mandatory and replaces the generator);
  coordinate the two `release.yml` edits.
- **Review notes**:
  - Skeptic 2 confirmed the DMG is never read. The editor confirmed in the installed CLI 2.8.1 the bundler message
    "…no updater-enabled targets were built. Please enable one of these targets: app, appimage, msi, nsis", so `app`
    keeps the updater artifact. DEVEX-24/DEVEX-11 may extend `releaseWorkflow.test.ts`; keep its cases independent.
- **Verdict**: ACCEPT

---

<a id="feat-07"></a>

### FEAT-07: Copy a prompt to another app
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: [owner: FEUX] src/components/prompts/PromptListItem.tsx, src/components/prompts/PromptPanel.tsx, src/hooks/usePromptActions.ts, src/config/appConfig.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/components/PromptListItem.test.tsx, tests/hooks/usePromptActions.copy.test.tsx (new)
- **Problem**:
  - Prompts are stored per app, with `PRIMARY KEY (id, app_type)` (`database/schema.rs:82-86`). Seven apps have a
    prompt file (`prompt_files.rs:12-41`).
  - Teams often keep the same project instructions for several agents. Today the only way to reuse one is to open
    it, copy the content, switch app, add a new prompt and paste.
  - `PromptListItem` offers only Edit and Delete (`PromptListItem.tsx:48-71`).
- **Proposed solution**:
  1. Add `PROMPT_APP_IDS` (= `APP_IDS` without `claude-desktop`, which the prompts view maps to `claude` via
     `sharedFeatureApp`, `App.tsx:178-179`) to `src/config/appConfig.tsx`.
  2. Add a "Copy to…" `DropdownMenu` (`src/components/ui/dropdown-menu.tsx`) to `PromptListItem`. It lists
     `PROMPT_APP_IDS` that are visible in `settings.visibleApps` (for `claude`: visible if either Claude entry is
     visible), except the current app.
  3. Add `copyPromptToApp(id, targetApp)` to `usePromptActions`:
     - Load the target's prompts with `promptsApi.getPrompts(targetApp)`.
     - Pick the id with a local pure helper `uniquePromptCopyId(baseId, existingIds)`: `<id>` if free, then
       `<id>-copy`, `<id>-copy-2`, …. Export it for tests. Do not touch `App.tsx`'s
       `generateUniqueProviderCopyKey`.
     - Call `promptsApi.upsertPrompt(targetApp, newId, { ...prompt, id: newId, enabled: false, createdAt: now,
       updatedAt: now })`.
     - Show the toast `prompts.copiedToApp` ("Copied to {{app}}", where the app name comes from `t("apps.<id>")`).
     - On failure, show `prompts.copyToAppFailed`.
  4. The copy is always disabled, so the target's live file never changes (no `enable_prompt` call).
- **Acceptance criteria**:
  - Copying "Project rules" from Claude to Codex creates a disabled Codex prompt with the same name, description and
    content, and makes no `enable_prompt` call.
  - When the id already exists in the target, the copy gets `-copy` / `-copy-N`, and nothing is overwritten.
  - Hidden apps and the current app are not offered.
  - The strings exist in all four locales.
- **Test plan**:
  - Vitest:
    - `tests/hooks/usePromptActions.copy.test.tsx`: `uniquePromptCopyId` (free id, one collision, a chain of
      collisions), `enabled: false`, and no `enable_prompt` call.
    - `tests/components/PromptListItem.test.tsx`: the menu lists only the other visible prompt apps.
  - Run `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**: Frontend only, using existing commands. FEUX-26 and FEAT-06 edit `PromptListItem` /
  `PromptPanel` / `usePromptActions`; land them in the same batch, or rebase.
- **Depends on**: none
- **Review notes**:
  - Both skeptics found that `generateUniqueProviderCopyKey` (`App.tsx:725-740`) never returns the base id, so it is
    not "the same rule".
  - I dropped the shared `src/utils/uniqueId.ts` move to avoid changing provider-duplicate behaviour and to avoid
    churn with FEARCH-18. The prompt helper is local.
  - Value is modest (P3). Schedule it only if there is room after the P2 items.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="feat-10"></a>

### FEAT-10: Add Mod+1…8 app switching and a Mod+N add-provider shortcut on the providers view
- **Origin**: new
- **Type**: feature
- **Priority**: P3
- **Effort**: S
- **Files**: [owner: FEARCH] src/lib/shortcuts.ts (new), src/App.tsx, src/components/AppSwitcher.tsx, src/i18n/locales/{en,zh,zh-TW,ja}.json, tests/lib/shortcuts.test.ts (new), tests/integration/App.test.tsx
- **Problem**:
  - The global key handler supports only Mod+, and Escape (`App.tsx:608-633`). Provider search adds Mod+F
    (`ProviderList.tsx:254-275`).
  - Switching between the app tabs (`AppSwitcher.tsx:21-30` order) needs a mouse click, and the most common action,
    adding a provider, has no shortcut.
- **Proposed solution**:
  1. In `src/lib/shortcuts.ts`, add the pure function `resolveGlobalShortcut(event, ctx: { visibleApps: AppId[];
     currentView: View; modalOpen: boolean }) -> { type: "switchApp"; app: AppId } | { type: "addProvider" } |
     null`:
     - Both shortcuts work only when `currentView === "providers"`, the only view that renders the AppSwitcher
       (`App.tsx:1430-1437`).
     - Mod (`metaKey || ctrlKey`, as the existing handler accepts) plus `event.code` `Digit1`…`Digit8` selects the
       n-th visible app. Using `code` keeps AZERTY and other layouts working.
     - Mod+`KeyN` returns `addProvider`.
     - It returns null when Alt or Shift is held, when `event.repeat` or `defaultPrevented` is set, when the target
       is editable (`isTextEditableTarget`), or when `modalOpen`.
  2. In `App.tsx`, compute `modalOpen` as `document.body.style.overflow === "hidden"` (FullScreenPanel,
     `FullScreenPanel.tsx:207`) `|| document.body.hasAttribute("data-scroll-locked")` (the Radix dialog scroll lock).
     - Call the helper from the existing keydown handler.
     - The handler's effect has `[]` deps, so read `visibleApps` and `currentView` through refs (`currentViewRef`
       already exists).
     - On a result, call `preventDefault()`. `switchApp` persists `cc-switch-last-app` and calls `setActiveApp`.
       `addProvider` calls `setIsAddOpen(true)`.
  3. `AppSwitcher`: export `getVisibleAppOrder(visibleApps)` and a `persistLastApp(app)` helper, and use them in
     `handleSwitch` and in App.tsx so the order and persistence logic exists once.
     - Each tab gets a `title` via `appSwitcher.shortcutHint` ("{{app}} ({{shortcut}})"), with `⌘3` on macOS and
       `Ctrl+3` elsewhere.
- **Acceptance criteria**:
  - On the providers view with all apps visible, Ctrl/⌘+3 switches to Codex and persists it.
  - With some apps hidden, the digits follow the visible order. A digit beyond the visible count does nothing.
  - Ctrl/⌘+N opens the Add Provider dialog.
  - On any other view (prompts, sessions, workspace, Hermes memory, …), neither shortcut does anything.
  - Nothing fires while typing in an input or while a FullScreenPanel or Radix dialog is open.
  - Mod+, Escape and Mod+F are unchanged.
  - The tooltip key exists in all four locales.
- **Test plan**:
  - Vitest, new `tests/lib/shortcuts.test.ts`: digit mapping with hidden apps, an out-of-range digit, an editable
    target, `modalOpen`, Alt and Shift, `repeat`, and both shortcuts on a non-providers view → null.
  - Vitest, `tests/integration/App.test.tsx`: Ctrl+2 on the providers view switches to the second visible app and
    writes `cc-switch-last-app`.
  - Run `pnpm test:unit`, `pnpm typecheck`.
- **Risks / compat**:
  - No backend change.
  - Restricting both shortcuts to the providers view avoids silently changing `activeApp` under app-specific views
    and bypassing view-change guards (FU-25).
- **Depends on**: none
- **Review notes**:
  - Both skeptics found the design flaw. Mod+digit from any view would set `activeApp` while app-specific views
    (`workspace`, `openclaw*`, `hermesMemory`, `App.tsx:947-1001`) keep rendering, and it could bypass FU-25's
    unsaved-draft guard. Both shortcuts are now limited to the providers view.
  - My own finding: the existing `body.style.overflow` check does not detect Radix dialogs. Those use the
    `data-scroll-locked` attribute (react-remove-scroll-bar). I added that to the modal guard.
  - I removed the unverified "Ctrl+N is a WebView2 accelerator" claim. `preventDefault` stays as a harmless default.
  - Value is low (P3).
- **Verdict**: ACCEPT_WITH_CHANGES
- **Notes from merged duplicates** (apply them here):
  - From FEARCH-26 (rejected by the FEARCH editor as a duplicate of FEAT-10):
    - Duplicate of FEAT-10 (accepted, FEARCH-owned, same files), whose design is strictly better: it uses
    `event.code` `Digit1…Digit8` (this ticket's `event.key` + "no Shift" can never fire on AZERTY), ignores editable
    targets (this ticket would switch apps while typing in the search box), restricts shortcuts to the providers view,
    and detects Radix dialogs via `data-scroll-locked`. Skeptic 2 showed this ticket's `body.style.overflow` guard
    misses Radix `ConfirmDialog`, so Mod+2 with a delete confirm open would run the delete against the newly active
    app.
    - Only the `aria-keyshortcuts` idea is not in FEAT-10; FEAT-10's implementer may add it to the tab buttons.

---

## Merged during selection

A cross-area duplicate check ran over all accepted tickets before selection. These tickets were folded into the ticket named; their review notes were appended to it ("Notes from merged duplicates").

| Dropped | Kept | Reason |
|---|---|---|

Pairs that must land together or in order (kept together by the selection):

- FU-16 + FU-35: Kept from the first pass. Both tickets create the same new module, src-tauri/src/ui_language.rs, with the same map_locale_to_ui_language and resolve_ui_language(setting, system_locale, fallback) helpers. Both also turn tray.rs map_locale_to_tray_language into a thin wrapper, and both texts say 'whichever lands first creates it'. Put them in one batch or land them strictly in sequence, so the second ticket extends the module instead of adding a conflicting copy. FU-16 adds pick_localized and passes the fallback "zh". FU-35 adds read_language_from_settings_file and passes "en". Use FU-35's version of map_locale_to_ui_language, which normalizes '_' to '-' and drops .charset/@modifier. FU-16 describes only 'the tray mapping without the fallback'.
- FU-03 + CONFIG-15: Kept from the first pass. Fixed order: FU-03 before or together with CONFIG-15. I checked the code at 8e8ebd9: the Claude snippet editor calls configApi.setCommonConfigSnippet, without awaiting it, on every valid keystroke (useCommonConfigSnippet.ts:270-284). CONFIG-15 makes every such call take the per-app switch lock, backfill live and rewrite live. Without FU-03, every keystroke would do that. FU-03 (save once on Save, Cancel discards) works on its own. CONFIG-15 should not ship without it. Both lanes state this order (the FEARCH cross-ticket ordering, FU-03's Depends on and review notes, and the CONFIG out-of-lane note).
- SYNC-33 + SYNC-26: Kept from the first pass. Fixed order: SYNC-33 first. Both rewrite the upload_auto / put_snapshot path in services/webdav_sync.rs and s3_sync.rs. SYNC-33 moves that path into the shared upload orchestration behind a remote-store trait, with a MemoryStore for tests. SYNC-26's WebDAV directory-check skip and its ETag-guarded skills.zip skip are meant to be written once in that shared code and tested with MemoryStore. Both texts say this ('land before SYNC-26' / 'land it first and implement this once'). Done separately or in reverse order, the skip logic is written twice, once per transport, and then rewritten.
- CONFIG-17 + DATA-21: NEW. Neither ticket mentions the other. Fixed order: CONFIG-17 first, or both in one batch. CONFIG-17 step 5 changes run_post_import_sync(db) to run_post_import_sync(db, locks), passing state.proxy_service.switch_locks(), and updates 'the 3 callers' (import_export.rs:51, s3_sync.rs:130, webdav_sync.rs:138). Its acceptance criterion requires the post-restore sync to run under the switch lock. DATA-21 adds a fourth caller: restore_db_backup becomes restore_and_sync(db, &filename, run_post_import_sync), with a `sync: impl FnOnce(Arc<Database>)` parameter. Today run_post_import_sync builds a fresh AppState::new(db) with its own lock manager (sync_support.rs:10-18), and restore_db_backup does no sync at all (import_export.rs:150-161). Whichever ticket lands second must route the restore sync through the main state's switch locks, for example `move |db| run_post_import_sync(db, locks)`. Otherwise the new post-restore live write races set_takeover_for_app, which is the race CONFIG-17 closes. Both tickets also edit sync_support.rs: DATA-21 adds restore_payload_with_warning next to success_payload_with_warning. DATA-33 depends on DATA-21 and edits import_export.rs too.
- FU-16 + FEAT-06: NEW; the first pass listed this as soft ordering only. If both are selected, land FU-16 (or FU-35) first, or put them in the same batch. FEAT-06 needs the same 'settings.language, else system locale' resolution for its backend prompt labels (services/prompt.rs). Its text says to expose tray::detect_system_tray_language as pub(crate) 'or move it to a shared helper'. It never mentions FU-16/FU-35, which create ui_language.rs and rewrite the same tray.rs:67-94 functions (map_locale_to_tray_language and detect_system_tray_language, checked at 8e8ebd9). Done in parallel, that gives conflicting edits to the same tray.rs lines and a second or third language-resolution helper. FEAT-06 should call ui_language::resolve_ui_language(settings.language.as_deref(), sys_locale::get_locale().as_deref(), "zh"). That is the fallback FU-16 uses: it matches the frontend default and today's detect_system_tray_language. FEAT-06 should not expose or move the tray functions itself.

## Rejected during review

The area design reviewers rejected these candidates (refuted by the skeptics, already fixed, duplicates, or not worth doing).

| Ticket | Area | Reason |
|---|---|---|
| CONFIG-30 | CONFIG | The current provider's live files and the merged snippet are already visible in the edit dialog, and a faithful Codex preview needs a writer refactor (bucket, bearer token, MCP projection) that is L. |
| CONFIG-31 | CONFIG | Capture already works through the current-provider edit dialog; after CONFIG-15/21 little value remains, a drift notice would fire after every /model or plugin install, and the specified scope is L. |
| DATA-26 | DATA | The frontend half duplicates FEUX-21, and the backend throttle adds marginal value once FEUX-21's frontend throttle and DATA-06's per-file notify exist. |
| DATA-31 | DATA | Deferred: rollups already keep monthly totals, and it would change a subtle double-count guard used by several parsers for a P3 feature at the top of M. The corrected revival design is recorded. |
| FEARCH-26 | FEARCH | Duplicate of the accepted FEAT-10, whose design is better: event.code for AZERTY, an editable-target guard, providers-view only, and Radix dialog detection (this ticket's guard would allow a wrong-app delete). |
| FEARCH-30 | FEARCH | The re-render is real but negligible next to the 2557-line form render, ProviderIcon already memoizes, no lag is documented, and the ticket missed two other unstable call sites. |
| FEUX-23 | FEUX | Merged into FEUX-22: the only valid part is a one-line trimmed and deferred highlight fix. The perf part saves about 5 ms at the cost of doubling conversation memory, so it is dropped. |
| DEVEX-25 | DEVEX | GitHub already exposes per-asset SHA-256 digests (UI and API), so only a sha256sum -c convenience file remains, and the proposed Node script, test and checkout are disproportionate to that. |
| FEAT-03 | FEAT | Duplicate of DATA-30, which has the better design (paged writes that release the DB mutex, plugin-dialog save, .csv check); the cost-backfill parity, truncated flag and retention tooltip are handed to DATA-30. Superseded by the merged DATA-30. |
| FEAT-04 | FEAT | FEUX-28 is a superset (same statusClass filter and codes plus keepPreviousData); FEUX-28 should reject unknown classes with InvalidInput and namespace the select values. |
| FEAT-05 | FEAT | Copy-as-Markdown duplicates FEUX-29, which also skips the Codex boilerplate messages. The remaining save half would add a write-anywhere IPC (.md does not protect CLAUDE.md, AGENTS.md or GEMINI.md) for small gain, so it is deferred. |

## Dropped carried items

None. All 102 items carried from the previous backlog (deferred tickets and follow-ups FU-NN) were re-validated against the code at `8e8ebd9`; every one was still open and was kept (some narrowed in place). Those not selected above are in [Deferred tickets](#deferred-tickets).

## Follow-ups found during implementation

These items come from notes that implementers and reviewers left while the 22 batches were built and reviewed, and from out-of-scope or uncertain remarks in the 8 post-merge integration audits (see [STATUS.md](STATUS.md)). Each note was checked against the merged code at `58aa20e` by an area triage, and notes that were already resolved, duplicated a ticket above, were not problems, or were release bookkeeping were dropped. A second reader re-checked every drop and restored any wrongly dropped issue. An independent reviewer then re-checked every kept item. Items found from more than one area were merged. Line numbers refer to `58aa20e`.

**33 items**: priorities P2 4, P3 29; types fix 21, refactor 5, i18n 2, perf 2, test 1, a11y 1, docs 1.

| ID | Area | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [FU-46](#fu-46) | CONFIG | fix | P2 | S | Keep mcpServers out of Gemini provider snapshots and live merges, so switching cannot resurrect deleted MCP servers or wipe unmanaged ones |
| [FU-47](#fu-47) | CONFIG | fix | P3 | S | Keep Claude's legacy internal keys (api_format, openrouter_compat_mode) on switch-away by restoring them in restore_live_settings_for_provider_backfill |
| [FU-48](#fu-48) | CONFIG | fix | P3 | S | Make merge_hermes_spec keep the existing entry's key order, so re-projecting an unchanged Hermes MCP server leaves config.yaml and its backups untouched |
| [FU-49](#fu-49) | CONFIG | fix | P3 | S | Write the first provider added by ProviderService::add under the switch lock, through the takeover-aware writer, then re-project MCP |
| [FU-50](#fu-50) | CONFIG | fix | P3 | M | Run the post-import/restore live sync on the main AppState so takeover-owned live configs are refreshed |
| [FU-51](#fu-51) | CONFIG | fix | P3 | M | Return universal-provider live-refresh failures as data and show a localized 'saved, but live not refreshed' warning instead of an error toast |
| [FU-52](#fu-52) | CONFIG | refactor | P3 | S | Remove ProviderService::sync_current_provider_for_app and sync_current_provider_for_app_to_live, which no production code calls |
| [FU-53](#fu-53) | DATA | fix | P3 | S | Close the v0 upgrade drift: add providers.website_url and mcp_servers.enabled_claude in migrate_v0_to_v1, and delete provider endpoints explicitly |
| [FU-54](#fu-54) | DEVEX | test | P3 | S | Stop SettingsDialog and GrokBuildProviderForm tests from timing out under parallel load |
| [FU-55](#fu-55) | FRONTEND | fix | P2 | M | Give the Codex and Gemini common-config modals the FU-03 draft flow: Extract only fills the draft, Save awaits one IPC, Cancel discards |
| [FU-56](#fu-56) | FRONTEND | fix | P2 | S | Encode '%' in proxy credentials in GlobalProxySettings so passwords such as '%41bc' or '50%off' survive a save and reload |
| [FU-57](#fu-57) | FRONTEND | fix | P3 | S | Route the Add Provider and Usage Script panels' footer Cancel through the unsaved-changes confirm |
| [FU-58](#fu-58) | FRONTEND | fix | P3 | M | Extend the provider-form unsaved-changes guard to meta-only fields, Claude Desktop / Grok Build forms and the universal-tab switch |
| [FU-59](#fu-59) | FRONTEND | a11y | P3 | S | Make the session manager's provider-icon tooltips keyboard-reachable and name the icons with the app label for screen readers |
| [FU-60](#fu-60) | FRONTEND | i18n | P3 | S | Delete the unused top-level circuitBreaker.* locale block left behind by the CircuitBreakerConfigPanel removal |
| [FU-61](#fu-61) | PROXYCORE | fix | P3 | S | Detect SOCKS upstream proxies by their parsed scheme, so 'SOCKS5://' or ' socks5://' URLs do not get an HTTP CONNECT on the raw path |
| [FU-62](#fu-62) | PROXYCORE | fix | P3 | S | Clamp stored 1-59 s streaming idle timeouts at runtime and range-check update_proxy_config_for_app |
| [FU-63](#fu-63) | PROXYCORE | refactor | P3 | S | Delete the test-only usage parser helpers, the unused ApiType enum, and the unreachable RECT-005/RECT-013 rectifier branches |
| [FU-64](#fu-64) | PROXYXFORM | fix | P3 | S | Fail non-stream Codex Chat→Responses responses whose finish_reason is "error" instead of reporting them completed |
| [FU-65](#fu-65) | SHELL | fix | P3 | S | Record a Failed row when a single connectivity check errors, so the card's status dot agrees with 'Check all' |
| [FU-66](#fu-66) | SHELL | refactor | P3 | S | Remove the unused get_auto_launch_status command and the doubled autostart error prefix |
| [FU-67](#fu-67) | SHELL | refactor | P3 | S | Build session resume commands from one shared template table instead of six inline format! strings |
| [FU-68](#fu-68) | SHELL | docs | P3 | S | Remove the user-manual section describing a Claude resume directory picker that does not exist |
| [FU-69](#fu-69) | SYNC | fix | P2 | S | Show the post-download live-sync warning after a WebDAV/S3 download instead of a plain success toast |
| [FU-70](#fu-70) | SYNC | fix | P3 | S | Roll back a fresh repo or ZIP skill install when syncing to the app fails, instead of leaving an enabled DB row |
| [FU-71](#fu-71) | SYNC | fix | P3 | S | Fail the skills.zip build instead of uploading an empty archive when the SSOT root cannot be canonicalized |
| [FU-72](#fu-72) | SYNC | fix | P3 | S | Keep the backend-owned sync status when save_settings receives a stale s3Sync copy |
| [FU-73](#fu-73) | SYNC | fix | P3 | S | Record the skills.zip ETag from the PUT response instead of a later HEAD |
| [FU-74](#fu-74) | SYNC | fix | P3 | S | Serialize DB backup restore and SQL import with the shared sync lock |
| [FU-75](#fu-75) | SYNC | perf | P3 | M | Batch live MCP writes in import_mcp_server_map so a JSON bulk or deep-link import rewrites ~/.claude.json and Gemini settings.json once |
| [FU-76](#fu-76) | SYNC | perf | P3 | S | Invalidate only the settings query after saving WebDAV/S3 settings and after the sync-type switch |
| [FU-77](#fu-77) | SYNC | i18n | P3 | S | Localize env_manager delete and restore errors (only ENV_CONFLICT_STALE is mapped) |
| [FU-78](#fu-78) | SYNC | refactor | P3 | S | Derive the displayed sync remote path and 'supported protocol' text from one frontend constant guarded against the Rust sync constants |

<a id="fu-46"></a>

### FU-46 — Keep mcpServers out of Gemini provider snapshots and live merges, so switching cannot resurrect deleted MCP servers or wipe unmanaged ones

- **Area**: CONFIG
- **Type**: fix · **Priority**: P2 · **Effort**: S

**Problem**

restore_live_settings_for_provider_backfill (services/provider/live.rs:992-1070) strips the MCP projection for Codex and Grok Build only. For Gemini it returns the live settings unchanged (:1013-1014), so the whole settings.json, including `mcpServers`, is stored in the provider's `config`. That happens on switch-away (mod.rs:3884-3894), on snippet save and on the universal sync of the current child (live_edits_backfill_candidate, mod.rs:4205-4236). write_gemini_live (live.rs:1972-1998) then copies every top-level key of that stored `config` over settings.json, so `mcpServers` is replaced wholesale. The re-projection after a switch (McpService::sync_enabled_for_app, mod.rs:3980; services/mcp.rs:239-258) only upserts DB-enabled servers and removes servers that are in the DB but disabled for Gemini. Two failures follow. A server deleted from cc-switch after the snapshot was taken comes back in ~/.gemini/settings.json when the user switches back to that provider. Entries the user added directly in Gemini CLI are lost. The E-FlowCode preset even ships `config.mcpServers: {}` (src/config/geminiProviderPresets.ts:364), which wipes every unmanaged entry on each switch to it. Codex fixed the same resurrection by stripping (comment at live.rs:1034-1036).

**Evidence**

Read restore_live_settings_for_provider_backfill, read_live_settings for Gemini (live.rs:1705-1736, which returns `{env, config: settings.json}`), write_gemini_live (live.rs:1948-2008), McpService::project_servers_to_app and gemini_mcp::apply_mcp_changes (:219-260, which touches only the listed upserts and removals). tests/provider_service.rs:3531-3593 documents the snapshot ('switch-away backfills store all of it, mcpServers included') and seeds a 'stale' server that the test never checks is gone.

**Proposal**

1. In write_gemini_live, skip the `mcpServers` key when merging the provider's `config` into settings.json. MCP belongs to the DB and is projected by McpService. 2. Add a Gemini branch to restore_live_settings_for_provider_backfill that removes `config.mcpServers` from the candidate, as strip_codex_mcp_servers_from_settings and strip_grok_mcp_servers_from_settings do, so new snapshots stop carrying it. 3. Drop `mcpServers: {}` from the E-FlowCode preset. Keep the existing post-write Gemini re-projection. Coordination: FU-47 (Claude internal keys) edits the same restore_live_settings_for_provider_backfill, and deferred CONFIG-32 edits write_gemini_live; land them in sequence.

**Acceptance criteria**

- A Gemini provider whose stored config has mcpServers {"stale": ...} (not in the DB), with settings.json holding an unmanaged entry "mine" and a DB-enabled server: after switching to it, settings.json has no "stale", keeps "mine" and has the enabled server.
- After switch-away, a snippet save, and a universal sync of a current Gemini child, the stored provider config has no `mcpServers`.
- Other `config` keys (general, security, ...) still merge into settings.json as before.
- set_common_config_snippet_reprojects_gemini_mcp_over_stale_snapshot and universal_sync_keeps_gemini_live_env_of_current_child still pass, and `cargo test --test provider_service` is green.

**Source**

C03 implementer; C03 reviewer; C03 merge log

<a id="fu-47"></a>

### FU-47 — Keep Claude's legacy internal keys (api_format, openrouter_compat_mode) on switch-away by restoring them in restore_live_settings_for_provider_backfill

- **Area**: CONFIG
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

The Claude internal keys (CLAUDE_INTERNAL_SETTINGS_KEYS, live.rs:169-174: api_format, apiFormat, openrouter_compat_mode, openrouterCompatMode) are removed from live on every write (sanitize_claude_settings_for_live, live.rs:176-184). The switch-away backfill (mod.rs:3870-3899) saves strip_common_config_from_live_settings(live) as the provider's whole settings_config, and never calls keep_claude_internal_settings (live.rs:191-200). The Claude branch of restore_live_settings_for_provider_backfill (live.rs:997-1001) does not call it either. So a legacy Claude provider whose format exists only as settings_config.api_format = "openai_chat" (or openrouter_compat_mode) loses it on its first switch-away. get_claude_api_format (proxy/providers/claude.rs:46-88) then falls back to "anthropic", and proxied requests to an OpenAI-format upstream are sent in the wrong format. No migration moves these keys into meta.apiFormat. CONFIG-15 protected them only on the snippet path (mod.rs:4231-4233), because that ticket was not allowed to change switch.

**Evidence**

Read switch_normal's backfill (mod.rs:3860-3900), strip_common_config_from_live_settings (live.rs:887-927), restore_live_settings_for_provider_backfill (live.rs:992-1001), live_edits_backfill_candidate (mod.rs:4205-4236, the only keep_claude_internal_settings call at :4232) and the proxy readers (proxy/providers/claude.rs:57-88). grep found no migration of settings_config.api_format in src-tauri/src/database or provider.rs. The snippet-path guard is tested at tests/provider_service.rs:3424.

**Proposal**

Move the keep_claude_internal_settings(&mut settings, &provider.settings_config) call into the Claude branch of restore_live_settings_for_provider_backfill, so switch-away, snippet save and universal sync all keep these keys. Then remove the now-redundant call in live_edits_backfill_candidate (mod.rs:4232), which keeps backfill_candidate_matches_stored from seeing a spurious difference. FU-46 (Gemini mcpServers) edits the same function; land them in sequence.

**Acceptance criteria**

- A current Claude provider stored with api_format "openai_chat" and with unchanged live: after switch-away, its stored settings still contain api_format and get_claude_api_format returns "openai_chat". The same holds for openrouter_compat_mode.
- With an external live edit (e.g. enabledPlugins), the edit is backfilled and the internal keys are kept.
- Live never contains these keys.
- set_common_config_snippet_keeps_claude_internal_fields_on_backfill and the switch tests pass.

**Source**

C03 implementer; C03 merge log

<a id="fu-48"></a>

### FU-48 — Make merge_hermes_spec keep the existing entry's key order, so re-projecting an unchanged Hermes MCP server leaves config.yaml and its backups untouched

- **Area**: CONFIG
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

convert_to_hermes_format appends `enabled: true` last (mcp/hermes.rs:103). merge_hermes_spec (mcp/hermes.rs:209-233) builds its result by copying the HERMES_EXTRA_FIELDS (enabled, timeout, ...) first and then the core fields. So the second projection of an unchanged server turns {command, args, env, enabled} into {enabled, command, args, env}. A hand-written entry gets its extra fields moved to the front on its first sync. write_yaml_section_to_config_locked skips a write only when the bytes are identical (hermes_config.rs:555-567). The reordered section is therefore written, and outside a LiveBackupBatch it also takes a Hermes backup that counts toward the retain limit. bulk_sync_without_changes_creates_no_backup has to run a 'settling' sync first because of this (services/provider/mod.rs:1930-1932).

**Evidence**

Read convert_to_hermes_format, sync_single_server_to_hermes (:176-201) and merge_hermes_spec in mcp/hermes.rs, and write_yaml_section_to_config_locked in hermes_config.rs:544-584. yaml_to_json keeps key order (preserve_order is on). The settle comment in the provider test confirms the reorder.

**Proposal**

Make merge_hermes_spec follow the existing entry's key order. Walk the existing keys: keep extra fields with their existing values, take each core field's value from new_spec, and drop core fields that new_spec no longer has. Then append the new_spec keys that are not present yet, in new_spec order.

**Acceptance criteria**

- Projecting the same server twice leaves config.yaml byte-identical and creates no new Hermes backup.
- An existing entry {command, args, timeout, enabled} keeps that order. Core fields missing from the new spec are dropped and extra fields are preserved.
- The settling second sync can be removed from bulk_sync_without_changes_creates_no_backup and the test still passes.
- The mcp::hermes tests pass.

**Source**

C03 implementer; C03 merge log

<a id="fu-49"></a>

### FU-49 — Write the first provider added by ProviderService::add under the switch lock, through the takeover-aware writer, then re-project MCP

- **Area**: CONFIG
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

In ProviderService::add (services/provider/mod.rs:3348-3395), when a switch-mode app has no current provider, the code reads `db.get_current_provider`, sets the new provider current and calls write_live_with_common_config directly (:3384-3392). Every other live writer for the current provider since CONFIG-17 (update, switch, universal sync, snippet save) does three things: holds the app's switch lock (with_switch_lock, live.rs:1409-1416), writes through the takeover-aware write_current_provider_live_locked (live.rs:1478-1525), and re-projects the app's MCP after a direct write (apply_provider_to_live_if_current, mod.rs:114-139). As a result: (a) the check-then-set of 'no current provider' and the live write can interleave with a takeover toggle, hot switch or failover; (b) if takeover was enabled with no provider (set_takeover_for_app does not require one: sync_live_config_to_provider skips when none is current, proxy.rs:998-1003), adding the first provider overwrites the takeover placeholders with direct credentials while the restore backup stays; (c) the first Codex provider's config.toml is written without the DB-enabled [mcp_servers], which switch re-adds by re-projecting (mod.rs:3972-3982).

**Evidence**

Read add, update, apply_provider_to_live_if_current, write_current_provider_live_locked and switch_normal's MCP re-projection at 58aa20e. The add_provider command (commands/provider.rs:37-47) and the deep-link import (deeplink/provider.rs:113) both reach this path.

**Proposal**

Wrap the switch-mode branch in with_switch_lock(state, &app_type, ...). Inside the lock, re-check that no effective current provider exists, set it current, call write_current_provider_live_locked, and after WroteLive call McpService::sync_enabled_for_app, logging a failure as a warning as switch does. Do not call apply_provider_to_live_if_current inside the lock, because the lock is not reentrant.

**Acceptance criteria**

- With the Claude switch lock held, add() of a first provider does not touch live until the lock is released. Reuse assert_live_write_waits_for_switch_lock (mod.rs:2956).
- With a live backup present (takeover), adding the first provider updates the restore backup and leaves live's placeholders untouched.
- Adding the first Codex provider keeps the DB-enabled MCP servers in config.toml.
- The existing add tests pass.

**Source**

C01 reviewer; C01 merge log

<a id="fu-50"></a>

### FU-50 — Run the post-import/restore live sync on the main AppState so takeover-owned live configs are refreshed

- **Area**: CONFIG
- **Type**: fix · **Priority**: P3 · **Effort**: M

**Problem**

run_post_import_sync (src-tauri/src/commands/sync_support.rs:18-28) runs after a cloud download, a SQL import and a DB restore, and builds a fresh secondary AppState (AppState::new_with_switch_locks, store.rs:20-34). sync_current_providers_live (commands/import_export.rs:67-80) does the same. That secondary state's ProxyService starts with no server (proxy.rs:81-91), so is_running() (proxy.rs:3206-3208) is always false there. When takeover owns live, write_current_provider_live_locked (services/provider/live.rs:1478-1523) updates only the restore backup and skips the 'proxy running' branch (:1500-1520). That branch rewrites Claude's live settings for the new current provider (sync_claude_live_from_provider_while_proxy_active) and refreshes the Codex model catalog. So if the current Claude/Codex provider is restored or downloaded while the proxy runs with takeover, the client keeps the previous provider's live settings (models, catalog) while the proxy routes to the new provider, until the next switch.

**Evidence**

Read sync_support.rs, store.rs, ProxyService::new_with_switch_locks and is_running, and write_current_provider_live_locked. The main state is already reachable from blocking tasks through ManagedAppState/run_blocking_with_state (store.rs:37-67), as commands/settings.rs:105 and commands/config.rs:317 do. AUDIT-SYNC finder 1 recorded 'the secondary AppState's is_running() being false during the post-import sync' as pre-existing.

**Proposal**

Change run_post_import_sync to take the main &AppState, and have the four callers (import_config_from_file, restore_db_backup via restore_and_sync, webdav_sync_download, s3_sync_download) and sync_current_providers_live run it through run_blocking_with_state(ManagedAppState(app), ..). The switch locks are then shared automatically, and new_with_switch_locks can be removed if it has no other non-test user. FU-74 (restore_db_backup and import_config_from_file under the sync lock) edits the same entry points (import_export.rs:44-62, :177-193); land them together or in sequence.

**Acceptance criteria**

Non-test code no longer uses AppState::new_with_switch_locks. A lib test in proxy.rs, in the pattern of codex_sync_current_to_live_during_takeover_* (:4441, :4554), with the proxy started and Claude takeover active, changes the current Claude provider in the DB, runs the post-import sync on that state, and asserts that ~/.claude/settings.json carries the new provider's model fields with the proxy URL. The restore_and_sync tests (database/backup.rs:1694-1760) and the import_export_sync integration tests pass.

**Source**

AUDIT-SYNC finder 1

<a id="fu-51"></a>

### FU-51 — Return universal-provider live-refresh failures as data and show a localized 'saved, but live not refreshed' warning instead of an error toast

- **Area**: CONFIG
- **Type**: fix · **Priority**: P3 · **Effort**: M

**Problem**

Since CONFIG-21, sync_universal_to_apps saves every child and then refreshes live for the current one. If a live refresh fails, it returns `AppError::Message("统一供应商已同步，但刷新 live 配置失败: ...")` (services/provider/mod.rs:5492-5497). sync_universal_provider passes that string to the frontend (commands/provider.rs:856-869).

All five callers of universalProvidersApi.sync treat it as a failure, although the universal provider and its children were stored:
- UniversalProviderPanel shows an error toast titled 'Save failed', 'Save and sync failed', 'Sync failed' or 'Duplicate failed' (handleSave :56-92, handleSaveAndSync :96-124, handleSync :151-170, handleDuplicate :186-216), with the Chinese-only backend text as the description.
- AddProviderDialog (:88-104) shows a generic 'added but sync failed' warning for any sync error, so it cannot say which apps' live configs were not refreshed.

The frontend cannot tell this partial success apart from a real failure without parsing Chinese text. The audit fixer left this undone because it needs a distinct backend result. The fix reviewer also noted that the create-mode reload in handleSave after a failed sync (:89) has no test.

**Evidence**

Read sync_universal_to_apps and sync_universal_child_locked (mod.rs:5453-5550), the sync_universal_provider command, universalProvidersApi.sync (src/lib/api/providers.ts:254-257, returns `Promise<boolean>`), the panel handlers and AddProviderDialog.tsx:88-104 at 58aa20e. tests/components/UniversalProviderPanelReload.test.tsx has 3 cases (:127 save-and-sync in edit mode, :151 failed upsert, :164 duplicate) and none for create-mode handleSave.

**Proposal**

Return the partial outcome as data instead of an error string, following DATA-21's restore_payload_with_warning approach (commands/sync_support.rs:73).
- sync_universal_provider keeps its name and returns e.g. `{ synced: true, liveRefreshFailures: [{ app, error }] }`.
- sync_universal_to_apps returns the per-app failures instead of Err. DB errors still return Err.
- Update universalProvidersApi.sync's type and all five callers: panel handleSave, handleSaveAndSync, handleSync and handleDuplicate, and AddProviderDialog.
- When liveRefreshFailures is non-empty, show a warning toast (new key in en/zh/zh-TW/ja) that says the provider was saved but live could not be refreshed, names the apps, and still reloads and closes the form as on success.
- Real failures (upsert or DB errors) stay error toasts.

**Acceptance criteria**

- A current child whose live write fails produces a warning toast that says the provider was saved and names the app, in the panel's save, save-and-sync, sync and duplicate flows and in AddProviderDialog.
- The text is localized in all 4 locales, and no frontend code parses backend text.
- A failed upsert or a DB error still shows the existing error toast.
- New vitest cases: create-mode handleSave with a live-refresh failure shows the warning and calls getAll again, and the existing reload tests are updated to the new result shape.
- Locale parity and usedKeys tests pass, and the universal_sync_* Rust tests are updated and pass.

**Source**

AUDIT-CONFIG verifier 5; AUDIT-CONFIG fixer; AUDIT-CONFIG fix reviewer

<a id="fu-52"></a>

### FU-52 — Remove ProviderService::sync_current_provider_for_app and sync_current_provider_for_app_to_live, which no production code calls

- **Area**: CONFIG
- **Type**: refactor · **Priority**: P3 · **Effort**: S

**Problem**

ProviderService::sync_current_provider_for_app (services/provider/mod.rs:3992-4001) and the function it wraps, sync_current_provider_for_app_to_live (live.rs:1549-1572), have no production caller left. Production uses sync_current_to_live (live.rs:1612-1660), which goes through the separate private sync_current_provider_for_app_respecting_takeover (live.rs:1574-1597) and re-projects MCP with sync_all_enabled. The dead path differs: it re-projects MCP per app and has no Claude Desktop platform guard. It is still exercised by 11 tests (mod.rs:1652, 1672, 1703, 1729, 1757, 3049; tests/provider_service.rs:1514, 2319, 3088, 3168, 3569), including takeover and lock-wait tests, so they test code users never reach. This is the same pattern CONFIG-28 retires for ConfigService; neither CONFIG-28 nor CONFIG-18 lists these functions.

**Evidence**

grep -rn sync_current_provider_for_app over src-tauri/src finds only the wrapper, its delegate and tests. Read both live.rs functions side by side.

**Proposal**

Delete the wrapper and sync_current_provider_for_app_to_live. Port the tests to ProviderService::sync_current_to_live, or to set_common_config_snippet where they exercise the snippet path. Delete sync_current_provider_for_app_waits_for_switch_lock, because sync_current_to_live_waits_for_switch_lock (mod.rs:3028) covers the same thing. This can land together with deferred CONFIG-28.

**Acceptance criteria**

- grep finds no sync_current_provider_for_app_to_live and no ProviderService::sync_current_provider_for_app.
- The ported tests assert the same outcomes through sync_current_to_live.
- `cargo test --lib services::provider`, `--test provider_service` and clippy -D warnings pass.

**Source**

C03 implementer; C03 merge log

<a id="fu-53"></a>

### FU-53 — Close the v0 upgrade drift: add providers.website_url and mcp_servers.enabled_claude in migrate_v0_to_v1, and delete provider endpoints explicitly

- **Area**: DATA
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

migrate_v0_to_v1 (src-tauri/src/database/schema.rs:540-597) adds the v1 columns for providers (category ... is_current) and for mcp_servers (enabled_codex, enabled_gemini). It never adds providers.website_url or mcp_servers.enabled_claude. create_tables_on_conn uses CREATE TABLE IF NOT EXISTS (schema.rs:29-75), so it never widens an existing table. On a user_version=0 database without those columns, provider and MCP reads fail after the upgrade: get_all_providers and get_provider_by_id select website_url (dao/providers.rs:26, :137), and get_all_mcp_servers selects enabled_claude (dao/mcp.rs:16). DATA-17 pinned both gaps in KNOWN_DRIFT (database/tests.rs:1305-1311). The comment above it requires each entry to have a roadmap follow-up, but backlog.md has none. On the same legacy path, provider_endpoints keeps its v0 definition (LEGACY_SCHEMA_SQL, tests.rs:22-27), which lacks the FOREIGN KEY ... ON DELETE CASCADE that create_tables declares (schema.rs:55-62). delete_provider (dao/providers.rs:283-291) deletes only the providers row, outside any transaction, and relies on that cascade. On such databases the endpoint rows are orphaned, and they reattach if the same (id, app_type) is saved again. schema_snapshot compares columns and indexes only, so the parity test cannot see the missing FK. Scope: the repo's V3_8_SCHEMA_V1_SQL fixture (tests.rs:55-90, a snapshot of tag v3.8.3) already has website_url, enabled_claude and the FK, so shipped schema-v1+ databases are not affected. This is defensive hardening that also pays down allowlist debt, not a user-reported failure.

**Evidence**

Read migrate_v0_to_v1, create_tables_on_conn and the every-startup compat block (schema.rs:383-397), plus the providers and MCP DAOs, delete_provider, save_provider, LEGACY_SCHEMA_SQL and V3_8_SCHEMA_V1_SQL, KNOWN_DRIFT, table_columns (tests.rs:1385-1405, which compares type, notnull, default and pk) and assert_diff_matches_allowlist (tests.rs:1554-1567). assert_diff_matches_allowlist fails on stale entries, so the two v0 drift entries must still be live. grep finds no migration that rebuilds provider_endpoints and no foreign_key_list in the snapshot.

**Proposal**

1) In migrate_v0_to_v1, add `add_column_if_missing(conn, "providers", "website_url", "TEXT")` and `add_column_if_missing(conn, "mcp_servers", "enabled_claude", "BOOLEAN NOT NULL DEFAULT 0")`. The definitions must match create_tables, because the snapshot compares type, notnull and default. Then delete both KNOWN_DRIFT entries. Optionally, repeat the two idempotent calls in the every-startup compat block next to in_failover_queue (schema.rs:391-397). That also heals a database an older build already moved past v0, which migrate_v0_to_v1 never sees again. 2) Make delete_provider open a transaction, run `DELETE FROM provider_endpoints WHERE provider_id = ?1 AND app_type = ?2` and then the providers delete, and commit. This works with or without the FK. 3) Optionally, add pragma_foreign_key_list to schema_snapshot and record the legacy provider_endpoints FK gap as a commented KNOWN_DRIFT entry, since SQLite cannot add an FK with ALTER TABLE.

**Acceptance criteria**

KNOWN_DRIFT no longer lists providers.website_url or mcp_servers.enabled_claude, and `fresh_and_migrated_v0_schemas_match` and `fresh_and_migrated_v1_schemas_match` pass. A new test seeds LEGACY_SCHEMA_SQL with one provider and one MCP server, sets user_version 0 and runs the startup schema steps. Afterwards get_all_providers("claude") and get_all_mcp_servers() succeed and return the seeded rows. A second test on the legacy-upgraded database saves a provider with a custom endpoint, deletes it, saves the same (id, app_type) again without endpoints, and gets back no endpoints. `cargo test --lib database::` passes.

**Source**

C04 implementer follow-up 5; C04 reviewer (REVIEW DATA-17); C04 merge log

<a id="fu-54"></a>

### FU-54 — Stop SettingsDialog and GrokBuildProviderForm tests from timing out under parallel load

- **Area**: DEVEX
- **Type**: test · **Priority**: P3 · **Effort**: S

**Problem**

Two frontend tests failed with timeouts in several independent full-suite runs on a loaded machine, then passed on rerun. The first is tests/integration/SettingsDialog.test.tsx:147-159 'loads default settings from MSW', whose initial `waitFor` at :150-152 uses RTL's default 1000 ms; the other tests in the file open with the same `waitFor(() => getByText("language:zh"))`. The second is tests/components/GrokBuildProviderForm.test.tsx:88-111 'maps Chat Completions presets into Grok api_backend', a multi-step userEvent flow under vitest's default 5 s testTimeout. vitest.config.ts sets no testTimeout, and tests/setupTests.ts does not configure `asyncUtilTimeout`. The suite already handles load elsewhere: App.test.tsx:197-203 and AppOpenCloudSync.test.tsx:185-187 give a `beforeAll` warm-up import of @/App a 60_000 hook timeout. These flakes cost reruns and hide real failures, in CI as well.

**Evidence**

Ran both files with the machine idle at 58aa20e: GrokBuild 'maps Chat Completions presets' took about 1.2 s, and SettingsDialog 'loads default settings' took about 0.45-0.5 s, so a few-fold slowdown crosses the 5 s and 1 s limits. Timeouts were reported in the C12 and C13 implementer runs, the C19 implementer and reviewer runs, the C21 reviewer's first full run (2 SettingsDialog timeouts) and both of the FEUI verifier's full runs; none of these batches changed the code these files test. No backlog ticket covers it (grep for SettingsDialog, GrokBuildProviderForm, testTimeout and asyncUtilTimeout). DEVEX-07 explicitly leaves setupTests behaviour alone.

**Proposal**

Give these heavy flows explicit budgets. Add a per-test timeout (e.g. `}, 20_000)`) to the GrokBuild test and to the SettingsDialog integration tests. Replace the opening `waitFor(...getByText("language:zh"))` in the SettingsDialog tests with `await screen.findByText("language:zh", {}, { timeout: 5000 })`. Optionally set `configure({ asyncUtilTimeout: 3000 })` in tests/setupTests.ts. Do not raise the global testTimeout so far that real hangs go unnoticed.

**Acceptance criteria**

Run `pnpm test:unit` three times while a `cargo test` runs alongside it; SettingsDialog.test.tsx and GrokBuildProviderForm.test.tsx report no timeout in any run. The tests still fail when their assertions are broken (spot-check by changing an expected value). `pnpm typecheck` and `pnpm format:check` pass.

**Source**

C12 implementer 7; C13 implementer 7; C19 implementer 6; C19 reviewer summary; C21 reviewer summary; C15 reviewer summary 2; AUDIT-FEUI verifier 1

<a id="fu-55"></a>

### FU-55 — Give the Codex and Gemini common-config modals the FU-03 draft flow: Extract only fills the draft, Save awaits one IPC, Cancel discards

- **Area**: FRONTEND
- **Type**: fix · **Priority**: P2 · **Effort**: M

**Problem**

FU-03 gave the Claude snippet modal a draft: one awaited save, Cancel discards, and Extract only fills the draft. The Codex and Gemini hooks at 58aa20e still work the old way.

(1) handleExtract stores the extracted snippet in hook state and saves it right away: useCodexCommonConfig.ts:503-535 (`await configApi.setCommonConfigSnippet("codex", extracted)` at :523) and useGeminiCommonConfig.ts:490-525 (:517). The modal draft then resyncs from the new `value` (CodexCommonConfigModal.tsx:50-54, GeminiCommonConfigModal.tsx:44-48). Cancel resets the draft to that same `value` (:56-59 and :50-53), so Extract followed by Cancel discards nothing.

(2) handleCommonConfigSnippetChange does not wait for the save. It sets the snippet state, and swaps the form config when common config is on. It then calls `configApi.setCommonConfigSnippet(...).catch(...)` without await and returns true: Codex :402-410 and :462-472, Gemini :400-408 and :443-452. The Gemini handler is synchronous, and GeminiCommonConfigModal types onSave as `(value) => boolean` (:12) and does not await it (:56). Both modals therefore close before the IPC result is known (CodexCommonConfigModal.tsx:61-65, GeminiCommonConfigModal.tsx:55-59). If the save fails, the hook state and the form config keep a snippet the backend never stored. The error only reaches commonConfigError after the modal has closed.

Since CONFIG-15, every set_common_config_snippet call (commands/config.rs:306-324 → ProviderService::set_common_config_snippet, services/provider/mod.rs:4029) backfills the current provider and rewrites its live config. So an Extract, even one followed by Cancel, has already rewritten config.toml or ~/.gemini/.env.

**Evidence**

Read useCodexCommonConfig.ts:365-535 and useGeminiCommonConfig.ts:377-525 at 58aa20e. Both save on Extract, and the snippet handlers fire setCommonConfigSnippet without await. Read CodexCommonConfigModal.tsx:30-66 (awaits a `boolean | Promise<boolean>`) and GeminiCommonConfigModal.tsx:8-59 (synchronous boolean onSave). Both resync the draft from `value` and close on a truthy return. Wiring is in CodexConfigEditor.tsx:106 and GeminiConfigEditor.tsx:69-75 (onSave={onCommonConfigSnippetChange}, onExtract={onExtract}). tests/components/CommonConfigModalBehavior.test.tsx:188-330 covers 'persists only on Save', 'Cancel discards' and 'extract fills the draft without persisting' for Claude only. The reference pattern is useCommonConfigSnippet.ts saveCommonConfigSnippet (:242-300) plus the isSavingSnippet guard in CommonConfigEditor.tsx:68-93.

**Proposal**

Apply the FU-03 pattern (useCommonConfigSnippet.ts saveCommonConfigSnippet at :242 together with CommonConfigEditor.tsx) to both hooks.
- handleExtract returns the extracted text (or fills the draft) and makes no setCommonConfigSnippet IPC.
- handleCommonConfigSnippetChange becomes async: validate, compute the form swap without applying it, then await one setCommonConfigSnippet. Update the snippet state and apply the form swap only after the save succeeds.
- On failure, set the error, return false and keep the previous snippet state and form config.
- GeminiCommonConfigModal types onSave as `boolean | Promise<boolean>` and awaits it, as the Codex modal does.
- Both modals block a second Save while one is running (a ref guard plus a disabled Save button).

**Acceptance criteria**

- Codex and Gemini: Extract followed by Cancel makes no set_common_config_snippet IPC and leaves the stored snippet and the form config unchanged.
- Save makes exactly one awaited IPC.
- If the save is rejected, the modal stays open and shows the error, and the snippet state and form config keep their previous values. If it succeeds, the modal closes.
- A second Save while one is running makes no second IPC.
- New vitest cases in tests/components/CommonConfigModalBehavior.test.tsx mirror the Claude ones for Codex and Gemini: persists only on Save, Cancel discards, Extract fills the draft only, and a failed save keeps the modal open.
- pnpm typecheck and pnpm test:unit pass.

**Source**

C02 implementer; C02 reviewer; C02 merge log

<a id="fu-56"></a>

### FU-56 — Encode '%' in proxy credentials in GlobalProxySettings so passwords such as '%41bc' or '50%off' survive a save and reload

- **Area**: FRONTEND
- **Type**: fix · **Priority**: P2 · **Effort**: S

**Problem**

mergeAuth (src/components/settings/GlobalProxySettings.tsx:42-70) puts the credentials in through the WHATWG URL setters (:54-56). The comment at :52-53 assumes those setters percent-encode, but the userinfo encode set leaves '%' alone. Two things go wrong. (1) A password typed as '%41bc' is saved as `user:%41bc@`. The backend percent-decodes userinfo (src-tauri/src/proxy/hyper_client.rs:98-110 proxy_basic_auth, the same decoding reqwest uses), so it sends 'Abc' and the proxy rejects a password the user typed correctly. (2) A lone '%' ('50%off') is saved as `user:50%off@`. On reload, extractAuth (:21-39) calls decodeURIComponent (:30-31), which throws URIError. The catch at :36-37 then returns the whole URL, credentials included, as baseUrl. The URL input shows the password in clear text and the username and password fields are empty. The username has the same problem.

**Evidence**

Checked the WHATWG setters with node. `u.password = "50%off"` serializes as `http://user:50%off@127.0.0.1:7890/`, and decodeURIComponent on it throws "URI malformed". `u.password = "%41bc"` serializes as `http://user:%41bc@…` and decodes to "Abc". The backend decoding is pinned by proxy_basic_auth_percent_decodes_userinfo (hyper_client.rs:1278). tests/components/GlobalProxySettings.test.tsx only mocks a credential-free URL and has no credential round-trip case. No backlog ticket covers this (PROXYCORE-04 is about redacting credentials in logs).

**Proposal**

In mergeAuth, escape '%' before calling the setters: `parsed.username = username.trim().replace(/%/g, "%25")` and `parsed.password = password.replace(/%/g, "%25")`. The catch fallback already uses encodeURIComponent and needs no change. In extractAuth, decode each field with a safe helper that tries decodeURIComponent and returns the raw value on URIError. URLs saved by earlier versions then still split into a credential-free base URL plus filled-in fields, and the credential no longer ends up in the URL input. Update the comment at :52-53.

**Acceptance criteria**

(1) Saving password '50%off' or '%41bc' (and a username containing '%') produces a URL whose userinfo percent-decodes to exactly the typed values. (2) Loading that URL again shows the same username and password in their fields and a base URL with no userinfo. (3) A URL saved by an older version, `http://u:50%off@127.0.0.1:7890`, loads with password '50%off' and no credentials in the URL input. (4) New cases are added to tests/components/GlobalProxySettings.test.tsx and the existing cases there still pass.

**Source**

C11 implementer follow-up 2; C11 reviewer summary; C11 merge log

<a id="fu-57"></a>

### FU-57 — Route the Add Provider and Usage Script panels' footer Cancel through the unsaved-changes confirm

- **Area**: FRONTEND
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

FEARCH-27 guarded Back and Escape in the provider panels, but the Add Provider panel's footer Cancel buttons still close it directly. AddProviderDialog.tsx:325-331 (app-specific footer) and :344-350 (universal-tab footer) call `onOpenChange(false)`, so a dirty Add form is discarded without a prompt. The same panel's Back button (FullScreenPanel.tsx:409) and Escape (:346) both go through `requestClose` (:162-172), which opens the discard confirm when `isDirty` is true. FullScreenPanel keeps `requestClose` private and renders the footer as a plain ReactNode (:435-444), so a footer button cannot reach the guard. UsageScriptModal has the same gap: its footer Cancel (:851-857) calls `onClose` directly, although the panel passes `isDirty` (:874).

**Evidence**

Read AddProviderDialog.tsx:319-358 and :362-370: `isDirty={isFormDirty}` is passed, but Cancel bypasses it. In FullScreenPanel.tsx, only the Escape handler (:333-347) and the Back button (:409) use `requestClose` (:162-172), and the props interface (:17-37) exposes no close hook. EditProviderDialog.tsx:226-248 has no Cancel button. Of the other `isDirty` panels (PricingEditModal, WorkspaceFileEditor, DailyMemoryPanel, PromptFormPanel, McpFormModal), none has a footer Cancel. CommonConfigEditor.tsx:348 differs on purpose: under FU-03 its Cancel discards the draft.

**Proposal**

In FullScreenPanel, expose `requestClose` through a small context (e.g. `FullScreenPanelCloseContext`, provided inside the existing PanelAncestryContext.Provider at :358) and export `useFullScreenPanelClose()`. Alternatively, accept `footer` as a render function `({ requestClose }) => ReactNode`. Use it for both Cancel buttons in AddProviderDialog (:325-331, :344-350) and for UsageScriptModal's Cancel (:851-857). Leave the FU-03 snippet modal's Cancel as a deliberate discard. FU-58 (provider-form dirty coverage) touches the same AddProviderDialog guard; either can land first.

**Acceptance criteria**

tests/components/AddProviderDialog.test.tsx: (1) After `onDirtyChange(true)`, clicking footer Cancel shows the `common.unsavedChangesTitle` confirm and does not call `onOpenChange`. 'Keep editing' keeps the panel open; 'Discard' calls `onOpenChange(false)`. (2) With a clean form, Cancel calls `onOpenChange(false)` at once. tests/components/UsageScriptModal.dirty.test.tsx: after changing the script, footer Cancel asks before closing; with the script untouched, it closes without asking. The existing FullScreenPanel, AddProviderDialog and UsageScriptModal tests stay green, and `pnpm typecheck` passes.

**Source**

C13 implementer 4; C13 reviewer summary; C13 reviewer FEARCH-27; C13 merge log

<a id="fu-58"></a>

### FU-58 — Extend the provider-form unsaved-changes guard to meta-only fields, Claude Desktop / Grok Build forms and the universal-tab switch

- **Area**: FRONTEND
- **Type**: fix · **Priority**: P3 · **Effort**: M

**Problem**

The dirty snapshot covers only the react-hook-form fields, the Codex/Gemini/OMO editors and the provider key (ProviderForm.tsx:1721-1753), as the comment at :1725-1726 says. Edits that live only in component state and become meta at submit are not tracked: pricing (`pricingConfig` :301), spend limits (`spendLimits` :314), prompt-cache routing (:545), custom User-Agent (:549), and request header/body overrides (:552, :558). If the user changes only these and presses Back or Escape, the panel closes without a prompt and the edit is lost. The Claude Desktop and Grok Build forms (routed at ProviderForm.tsx:224-229) never call `onDirtyChange`, so their panels are never guarded (AddProviderDialog.tsx:63-64 and EditProviderDialog.tsx:44-45 say 'Not tracked ... yet'). In the Add panel, switching to the universal tab unmounts the app-specific TabsContent (AddProviderDialog.tsx:373-400; Radix Tabs without forceMount). The form's edits are then lost silently, and `useFormDirtyReporter` reports clean on unmount (useFormDirtyReporter.ts:55-61).

**Evidence**

ProviderForm.tsx:1721-1753: the snapshot keys are the form's name/notes/websiteUrl/settingsConfig/icon/iconColor, providerKey and the editors. The meta assembly (`nextMeta`, :1511 onward, e.g. :1540-1590) reads the state that is not covered. `grep -n onDirtyChange` finds nothing in ClaudeDesktopProviderForm.tsx or GrokBuildProviderForm.tsx. Both keep their edits in useState (ClaudeDesktopProviderForm.tsx:260-311, GrokBuildProviderForm.tsx:88-133) as well as a react-hook-form `useForm` (:344 and :158). `grep forceMount` finds nothing in src/components/ui/tabs.tsx or AddProviderDialog.tsx. FEUI audit finder 1 confirmed that meta-only state is excluded; finder 2 listed the universal-tab unmount as pre-existing.

**Proposal**

(1) Add the meta-only state to `dirtySnapshot`: pricingConfig, spendLimits, promptCacheRouting, customUserAgent, localProxyHeadersOverride/BodyOverride, and the other component-state inputs the meta assembly reads (codexChatReasoning, localIsFullUrl, API format/key-field state, selected account ids, codexFastMode, impersonateClaudeCode). Alternatively, snapshot the meta builder's output, which is simpler once deferred FEARCH-14 extracts it. (2) In ClaudeDesktopProviderForm and GrokBuildProviderForm, call `useFormDirtyReporter(snapshot, props.onDirtyChange)` over their useForm values and useState fields, wire `onInteractCapture` to `onPointerDownCapture`/`onKeyDownCapture` on their `<form>`, and call `resetBaseline` after a preset is applied in add mode (as ProviderForm.tsx:1788 does). (3) In AddProviderDialog, when the app form is dirty, either ask with the existing common.unsavedChanges* strings before switching to the universal tab, or keep the app-specific tab mounted while hidden so its edits survive. (4) Remove the 'not covered / not tracked yet' comments.

**Acceptance criteria**

New cases in tests/components/ProviderForm.dirty.test.tsx: changing only the daily spend limit, the custom User-Agent or a request-header override reports dirty, and reverting reports clean. Grok Build and Claude Desktop forms report dirty after a field edit, clean again after the edit is reverted, and clean after a preset is applied in add mode. An AddProviderDialog test checks that with a dirty app form, switching to the universal tab either asks first or keeps the edits on switching back. The existing ProviderForm.dirty, AddProviderDialog, EditProviderDialog, GrokBuildProviderForm and ClaudeDesktopProviderForm tests stay green, and `pnpm typecheck` passes.

**Source**

C13 implementer 2; C13 implementer 4; C13 reviewer summary; C13 reviewer FEARCH-27; C13 merge log; AUDIT-FEUI finder 1; AUDIT-FEUI finder 2

<a id="fu-59"></a>

### FU-59 — Make the session manager's provider-icon tooltips keyboard-reachable and name the icons with the app label for screen readers

- **Area**: FRONTEND
- **Type**: a11y · **Priority**: P3 · **Effort**: S

**Problem**

Two tooltip triggers wrap ProviderIcon in a non-focusable `<TooltipTrigger asChild><span className="shrink-0">`: the session detail header (src/components/sessions/SessionManagerPage.tsx:1619-1634) and each session row (src/components/sessions/SessionItem.tsx:80-92). The app label from getProviderLabel (apps.*: brand names such as 'Codex' and 'Grok Build', identical in every locale) appears only in the tooltip, which keyboard users can never open. ProviderIcon renders the inline SVG inside a span with `title={name}`, where name is the raw providerId (src/components/ProviderIcon.tsx:70-80). The SVG strings carry their own `<title>`, which is the icon's brand, not the app: 'OpenAI' for Codex, 'Grok' for Grok Build, and none for Hermes. Assistive tech therefore announces the wrong or no app name. For a Codex session row, the computed accessible name is 'OpenAI', then the session title, then the relative time. SessionUsageSummary had the same trigger pattern, and the audit fixed it in f1623ad by making the trigger a button (SessionUsageSummary.tsx:50-64). The verifier left these two older triggers as a separate follow-up.

**Evidence**

Read both triggers, ProviderIcon, getProviderLabel (sessions/utils.ts:140-147) and the apps.* keys in en, zh and ja at 58aa20e. The row icon sits inside the row's own `<button>` (SessionItem.tsx:74-113). The detail-header span has no tabIndex, role or aria-label. In src/icons/extracted/index.ts, the openai, claude, gemini, grok, opencode and openclaw SVGs contain `<title>`; hermes does not. I ran jsdom with dom-accessibility-api 0.6.3 on equivalent markup: a button holding a span[title=codex] > `svg > title` 'OpenAI' gets the name 'OpenAI My session title 3 minutes ago'. The verify:USAGE:2 repro showed that Radix TooltipTrigger with asChild cannot make a span focusable. Not covered by FEUX-27 (MCP/Skills toggles) or FU-23 (daily-memory delete).

**Proposal**

Detail header: render the trigger as `<button type="button">` with no onClick. Use the `cursor-default rounded-sm focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring` classes from SessionUsageSummary and `aria-label={getProviderLabel(providerId, t)}`; the aria-label overrides the SVG `<title>`. Session row: the icon is inside the row button and must not become a nested focusable. Give its wrapper span role="img" and aria-label={getProviderLabel(...)}; children of role=img are presentational, so the SVG `<title>` is no longer announced. Alternatively, mark the icon aria-hidden and add an sr-only span with the label. Either way the row button's accessible name starts with the app label.

**Acceptance criteria**

Vitest: in the detail header of a Codex session, pressing Tab focuses the provider trigger, its accessible name is 'Codex', and a tooltip with 'Codex' opens. For a Codex session row, getByRole('button', { name: /^Codex/ }) finds the row button, and its name no longer contains 'OpenAI'. Use Codex, Grok Build or Hermes, not Claude, whose SVG title already matches the label. No interactive element is nested inside the row button. The existing SessionManagerPage, SessionUsageSummary and sessionUtils tests pass.

**Source**

AUDIT-USAGE verifier 2 (verify:USAGE:2 fix_guidance); AUDIT-USAGE fixer

<a id="fu-60"></a>

### FU-60 — Delete the unused top-level circuitBreaker.* locale block left behind by the CircuitBreakerConfigPanel removal

- **Area**: FRONTEND
- **Type**: i18n · **Priority**: P3 · **Effort**: S

**Problem**

FEUX-17 deleted CircuitBreakerConfigPanel, its only consumer, but the top-level `circuitBreaker` block is still in all four locales: en.json:2844, zh.json:2843, zh-TW.json:2844 and ja.json:2843. Each block has 19 top-level entries: title, description, loading, configSaved, saveFailed, validationFailed, saveConfig, instructionsTitle, five field labels, five *Hint strings, and a nested instructions object. Nothing in src reads them, so translators keep maintaining dead strings.

**Evidence**

`grep -rn circuitBreaker src --include=*.ts --include=*.tsx` (excluding locales) finds only `proxy.autoFailover.circuitBreakerSettings` (AutoFailoverConfigPanel.tsx:407, a different key) and the `circuitBreakerStats` query keys (useProxyStatus.ts:170, lib/query/failover.ts:147). A Python check confirmed the same 19 keys in all four locale files. No test references them.

**Proposal**

Remove the top-level `circuitBreaker` object from src/i18n/locales/{en,zh,zh-TW,ja}.json. Leave `proxy.autoFailover.*` (including circuitBreakerSettings) and the failoverApi untouched.

**Acceptance criteria**

No locale file has a top-level `circuitBreaker` key. `grep -rn '"circuitBreaker": {' src/i18n/locales` returns nothing. `pnpm vitest run tests/i18n` (localeParity, usedKeys, dynamicKeys), `pnpm typecheck` and `pnpm format:check` pass.

**Source**

C15 implementer 2; C15 reviewer summary 1; C15 reviewer FEUX-17; C15 merge log; AUDIT-FEUI finder 2; AUDIT-FEUI finder 1

<a id="fu-61"></a>

### FU-61 — Detect SOCKS upstream proxies by their parsed scheme, so 'SOCKS5://' or ' socks5://' URLs do not get an HTTP CONNECT on the raw path

- **Area**: PROXYCORE
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

forwarder.rs:2045-2048 decides `is_socks_proxy` with `u.starts_with("socks5")` on the stored URL string. That string is never normalized. set_global_proxy_url (src-tauri/src/commands/global_proxy.rs:44-60) validates it with build_client, whose url::Url::parse (http_client.rs:182-186) lowercases the scheme and strips leading spaces, and then stores and applies the string exactly as typed. The settings UI returns the typed URL unchanged when no username is set (src/components/settings/GlobalProxySettings.tsx:48). With 'SOCKS5://127.0.0.1:1080' or ' socks5://…', is_socks_proxy is false. Requests that preserve header case (Claude-format providers) then take the raw hyper path. connect_via_proxy (hyper_client.rs:636-674) parses the URL (scheme 'socks5'), opens plain TCP and writes an HTTP CONNECT to the SOCKS server, so every such request fails with ForwardFailed. Apps that go through the pooled reqwest client keep working.

**Evidence**

WHATWG parsing, checked with node: 'SOCKS5://127.0.0.1:1080' and ' socks5://127.0.0.1:1080' both parse with protocol 'socks5:', while `startsWith("socks5")` is false for both. Read the forwarder, http_client, global_proxy command and connect_via_proxy paths at 58aa20e. The C11 reviewer and AUDIT-PXCORE finder 1 dropped this as pre-existing, on the assumption that the UI's URL() lowercases the scheme. That only happens when a username is set (mergeAuth :48-58). No backlog ticket covers it.

**Proposal**

Add `fn is_socks_proxy_url(u: &str) -> bool` that parses with url::Url and checks `matches!(scheme, "socks5" | "socks5h")`, and use it at forwarder.rs:2045-2048. In connect_via_proxy, return a clear `ProxyError::ForwardFailed("unsupported proxy scheme …")` for any scheme other than http or https before connecting, instead of sending CONNECT. Optionally, trim the URL in set_global_proxy_url before storing it.

**Acceptance criteria**

(1) Unit test: is_socks_proxy_url is true for 'SOCKS5://h:1', ' socks5h://h:1' and 'socks5://h:1', and false for 'http://h:1' and 'HTTPS://h:1'. (2) connect_via_proxy('socks5://127.0.0.1:1', …) returns ForwardFailed naming the unsupported scheme. (3) Existing hyper_client and forwarder tests pass.

**Source**

C11 reviewer (REVIEW PROXYCORE-22); AUDIT-PXCORE finder 1 (considered and dropped)

<a id="fu-62"></a>

### FU-62 — Clamp stored 1-59 s streaming idle timeouts at runtime and range-check update_proxy_config_for_app

- **Area**: PROXYCORE
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

FEUX-17 made the UI reject idle timeouts of 1-59 s (failoverValidation.ts:46: 0 or 60-600), but the backend still applies whatever is stored. With auto-failover on, `streaming_timeout_config` (proxy/handler_context.rs:266-280) returns `streaming_idle_timeout` unchanged, and response_processor.rs:700-713 applies it per chunk. Such values can be stored: the pre-v3.19 UI accepted 0-600, and proxy_config rows also arrive through WebDAV/S3 sync (webdav_auto_sync.rs:54, s3_auto_sync.rs:54) and backup restore. A stored value such as 5 or 30 aborts any stream that pauses that long, for example during extended thinking. `update_proxy_config_for_app` (commands/proxy.rs:131-147) also writes any value straight to the DB (database/dao/proxy.rs:275-302); the frontend validator is the only range check.

**Evidence**

Read handler_context.rs:266-280 (no clamp), response_processor.rs:690-716, and commands/proxy.rs:131-147 (no validation before `db.update_proxy_config_for_app`). FEUX-17's Risks say 'A user who stored 1-59 keeps the value'; its Review notes say the runtime clamp 'belongs to PROXYCORE'. backlog.md has no ticket for it (PROXYCORE-09 removes the different, unused update_proxy_config command). The only frontend caller is useUpdateAppProxyConfig (src/lib/query/proxy.ts:91-97), used only by AutoFailoverConfigPanel, which validates all nine fields first, so a backend range check breaks no UI flow. Backend writers (services/proxy.rs, services/provider/mod.rs) call the DAO directly and are unaffected. AppProxyConfig (proxy/types.rs:171-196) stores `circuit_error_rate_threshold` as an f64 fraction (the UI sends percent/100, AutoFailoverConfigPanel.tsx:193). The schema seeds (database/schema.rs:150-185) are all inside the UI ranges.

**Proposal**

(1) Extract a pure `fn streaming_timeouts_for(config: &AppProxyConfig) -> StreamingTimeoutConfig` used by `streaming_timeout_config`. In it, raise a non-zero idle timeout below 60 to 60, using a named const that cites failoverValidation.ts, and keep 0 as 'disabled'. (2) Add a pure `AppProxyConfig::validate_ranges(&self) -> Result<(), String>` (proxy/types.rs) mirroring FAILOVER_FIELD_RANGES (failoverValidation.ts:43-52) in backend units: max_retries 0-10, first byte 1-120, idle 0 or 60-600, non-streaming 60-1200, failure threshold 1-20, success threshold 1-10, circuit timeout 0-300, error rate 0.0-1.0 (a fraction, not percent), min requests 5-100. Error messages name the field. (3) Move the command body into `update_proxy_config_for_app_internal(&AppState, AppProxyConfig)` with a `#[cfg_attr(not(feature = "test-hooks"), doc(hidden))]` test hook, following commands/proxy.rs:149-205. Call `validate_ranges` before any DB write or circuit-breaker update. Comment both range tables so they stay in sync. Do not rewrite stored rows. The e2e harness (proxy/test_support.rs:478,545) writes idle=5 via the DAO as a hang guard, which the clamp turns into 60 s; that is acceptable because no e2e test relies on the idle timeout firing. Deferred PROXYCORE-09 also edits commands/proxy.rs; rebase whichever lands second.

**Acceptance criteria**

Rust unit tests on `streaming_timeouts_for`: with auto-failover on, idle 30 → 60, 0 → 0, 120 → 120; with failover off, both timeouts are 0 as today. `validate_ranges` table tests mirror tests/components/failoverValidation.test.ts: idle 30 and 601 rejected; 0/60/600 accepted; maxRetries 11 rejected; error rate 0.7 accepted and 1.5 rejected; every schema seed row accepted. Through the test hook, a config with idle 30 returns Err and the stored row is unchanged. `cargo clippy --all-targets -- -D warnings` and the full `cargo test` (including proxy::e2e_tests) pass.

**Source**

C15 implementer 6; C15 reviewer summary 3; C15 merge log

<a id="fu-63"></a>

### FU-63 — Delete the test-only usage parser helpers, the unused ApiType enum, and the unreachable RECT-005/RECT-013 rectifier branches

- **Area**: PROXYCORE
- **Type**: refactor · **Priority**: P3 · **Effort**: S

**Problem**

(1) In src-tauri/src/proxy/usage/parser.rs, from_openrouter_response (:232-233), from_codex_response_adjusted (:288-289) and from_codex_stream_events (:320-321) are marked #[allow(dead_code)] and have no production caller. from_openrouter_response is reached only from test_openrouter_response_parsing (:688), from_codex_response_adjusted only from tests (:813-883) and from from_codex_stream_events (:329), and from_codex_stream_events from nothing at all. Production uses from_codex_response_auto and from_codex_stream_events_auto (handler_config.rs:94/:157-158, handlers.rs:1057/:1174/:1338/:1428). These record raw input_tokens, and calculator.rs:80-86 subtracts the cache tokens at cost time. The ApiType enum (:72-80) is used nowhere; its only reference is the `#[allow(unused_imports)] pub use parser::{ApiType, TokenUsage}` re-export in usage/mod.rs:15. from_claude_stream_events (:113) and from_gemini_stream_chunks (:457) still carry #[allow(dead_code)] even though handler_config.rs:67/:125/:139/:166 and handlers.rs:478 call them. (2) In src-tauri/src/proxy/forwarder.rs, rectifier_retried and budget_rectifier_retried are declared per provider (:584-585). They are set (:797, :895) only right before a same-provider retry whose outcome either returns or `continue`s to the next provider (handle_rectifier_retry_failure), and the next provider declares them again. So the 'already retried' branches RECT-005 (:767-776) and RECT-013 (:863-873) can never run. The comment at :796 admits the flag is kept only 'for future extension'. PROXYCORE.md:160 and :208 record both points and defer the deletion to a separate cleanup.

**Evidence**

At 58aa20e, grepped for callers of each parser function and of ApiType. `from_codex_stream_events[^_]` matches only its definition. ApiType appears only at parser.rs:75 and usage/mod.rs:15. Read forward_with_retry_inner's per-provider loop and every retry exit (:740-930). The PROXYCORE-17 Risks note says from_codex_stream_events and from_openrouter_response lost their last non-test caller. The PROXYCORE-32 ticket text and review notes (PROXYCORE.md:160, :208) confirm that RECT-005 and RECT-013 are unreachable. test_codex_response_auto_codex_format (parser.rs:1088-1105) asserts that from_codex_response_auto keeps raw input_tokens. calculator.rs test_cost_calculation_for_cache_inclusive_app covers the cache subtraction.

**Proposal**

In parser.rs, delete from_openrouter_response, from_codex_response_adjusted and from_codex_stream_events. Before removing the adjusted tests, keep the field-extraction coverage they carry: add a from_codex_response (or from_codex_response_auto) case with a top-level `cache_read_input_tokens` that asserts raw input_tokens plus cache_read_tokens. In test_codex_response_parsing_cache_write_tokens_in_details, drop only the `adjusted` half. Do not try to pin subtraction arithmetic in the parser, because that lives in calculator.rs. Delete test_openrouter_response_parsing. Delete the ApiType enum and remove it from the `pub use` in usage/mod.rs:15. Remove the stale #[allow(dead_code)] from from_claude_stream_events and from_gemini_stream_chunks, and update the module doc comment that lists OpenRouter as a separate format. In forwarder.rs, remove rectifier_retried and budget_rectifier_retried, their `let _ = std::mem::replace(..)` lines and the RECT-005/RECT-013 branches. Keep media_rectifier_retried, which media_retry_should_trigger reads, and add a one-line comment that every rectified retry ends the provider attempt (it returns or moves on to the next provider).

**Acceptance criteria**

(1) `grep -n "RECT-005\|RECT-013\|rectifier_retried" src-tauri/src/proxy/forwarder.rs` matches only media_rectifier_retried lines. (2) parser.rs no longer defines from_openrouter_response, from_codex_response_adjusted, from_codex_stream_events or ApiType, usage/mod.rs no longer re-exports ApiType, and no #[allow(dead_code)] remains on a parser function that production code calls. (3) A from_codex_response(_auto) test covers the top-level cache_read_input_tokens field. (4) `cargo clippy --all-targets -- -D warnings` and `cargo test --lib -- proxy::` pass, including the PROXYCORE-32 e2e rectifier tests and the calculator cache tests.

**Source**

C11 implementer follow-ups 5 and 6; REVIEW PROXYCORE-17; C11 merge log

<a id="fu-64"></a>

### FU-64 — Fail non-stream Codex Chat→Responses responses whose finish_reason is "error" instead of reporting them completed

- **Area**: PROXYXFORM
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

chat_completion_to_response_with_context (src-tauri/src/proxy/providers/transform_codex_chat.rs:1312-1363) reads finish_reason at :1331 and sets `status` at :1353 through response_status_from_finish_reason (:1757-1762), which only special-cases "length". OpenRouter-style `finish_reason: "error"`, usually sent with a placeholder `error: {}`, therefore becomes `status: "completed"` with partial or empty output. The Codex non-stream handler (src-tauri/src/proxy/handlers.rs:1135-1163) feeds this converter both JSON bodies and mislabelled SSE bodies. The SSE bodies are first aggregated by chat_sse_to_response_value, which fails only on `event: error` or reportable error fields (:2108-2122), not on finish_reason "error". The streaming path already fails the same answer through chat_stream_error_signal (streaming_codex_chat.rs:795-805, FU-07). So whether a failed upstream generation reaches the client as `response.failed` or as a completed response depends on the stream flag. The Claude-side non-stream converter has the same gap: openai_to_anthropic maps an unknown "error" reason to end_turn with a warning (transform.rs:974-990).

**Evidence**

Read the code at 58aa20e. FU-07's Review notes (docs/roadmap/v3.19/PROXYXFORM.md, FU-07 'Out of scope (follow-up note)') name this exact gap and ask for a separate ticket. The only test, finish_reason_error_fails_response (streaming_codex_chat.rs:1339), covers the stream. No backlog ticket covers it: PROXYXFORM-31 is about the Chat→Anthropic table, and FU-32 is about inline `<think>` handling.

**Proposal**

In chat_completion_to_response_with_context, call `codex_chat_common::chat_stream_error_signal(None, &body)` (codex_chat_common.rs:263-287). It already detects `/choices/0/finish_reason == "error"` and reportable top-level error fields. When it fires, return the response with `status: "failed"` and `error: {message, type}`, taking the type from the type-else-string-code rule of chat_sse_error_type (streaming_codex_chat.rs:850). This matches the payload of the stream's response.failed (failed_event, streaming_codex_chat.rs:681-691). Also map `Some("error") => "failed"` in response_status_from_finish_reason. The stream never reaches finalize with that reason, so the shared function stays safe. Applying the same signal to the Claude non-stream path is optional; if it is left out, record that. If it is done, coordinate with deferred PROXYXFORM-31, which moves the openai_to_anthropic finish_reason match into a shared mapper.

**Acceptance criteria**

(1) The non-stream body `{"choices":[{"message":{"content":"partial"},"finish_reason":"error"}],"error":{}}` converts to `status: "failed"` with error.message `Upstream stream finished with finish_reason "error"`, never "completed". (2) A body with a reportable error message uses that message. (3) A mislabelled SSE body that ends with finish_reason "error" also gives "failed". (4) The stop/length/tool_calls outcomes and all existing transform_codex_chat and handlers tests are unchanged.

**Source**

C10 implementer follow-up 1; C10 reviewer summary; REVIEW FU-07; C10 merge log; AUDIT-PXFORM finder 2 (known follow-up list)

<a id="fu-65"></a>

### FU-65 — Record a Failed row when a single connectivity check errors, so the card's status dot agrees with 'Check all'

- **Area**: SHELL
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

stream_check_provider (src-tauri/src/commands/stream_check.rs:46-75) passes an Err from StreamCheckService::check_with_retry up with `?` (:63-65), before save_stream_check_log (:68-71), so no row is written. stream_check_all_providers turns the same Err into a Failed StreamCheckResult and saves it (:125-146). The Err comes from check_once -> resolve_base_url (services/stream_check.rs:190, :215ff). For example, a Claude provider with no env.ANTHROPIC_BASE_URL, base_url or baseURL makes ClaudeAdapter::extract_base_url fail. Since FEAT-01, the card's status dot comes from get_latest_stream_checks, and useStreamCheck invalidates streamCheckKeys.latest in `finally` (src/hooks/useStreamCheck.ts:80-90). After a failing single check, the user therefore gets an error toast while the dot still shows the previous result, possibly green, for example from before the base URL was removed. The dot turns red only after 'Check all'. FEAT.md:182-184 recorded this as pre-existing behaviour to 'document rather than change'. The new dot is what makes the gap visible.

**Evidence**

Read both commands, check_with_retry/check_once/resolve_base_url, ClaudeAdapter::extract_base_url, the stream_check DAO (get_latest_stream_checks orders by tested_at DESC, id DESC) and the frontend hook and its test at 58aa20e. The batch closure builds a Failed result in unwrap_or_else and then always saves it. The single command saves only on Ok. The existing commands tests cover only run_bounded and helpers, and the crate has no tauri mock runtime to build State in a test.

**Proposal**

Extract a shared `failed_check_result(&AppError) -> StreamCheckResult` from the batch closure. Add a helper that takes &Database plus the provider id, name and app type and the check outcome, and returns `Result<StreamCheckResult, AppError>`. On Ok it saves the result and returns it. On Err it saves failed_check_result(&e) and returns the original error, so the existing error toast is unchanged. Use the helper in stream_check_provider, and in the batch closure if convenient. Skip recording for official providers (category == "official"), matching the batch, which filters them out; the card hides both the button and the dot for them. Do not touch circuit breakers or the failover queue, matching both commands today. No frontend change is needed.

**Acceptance criteria**

A Rust test builds a non-official Claude provider with no base URL. check_with_retry returns Err for it without a network call. Passing that outcome through the new helper on Database::memory() writes exactly one Failed row and returns Err, and get_latest_stream_checks("claude") returns that row with status failed. A second case shows that an official provider's Err writes no row. The batch behaviour and the existing run_bounded and stream_check tests are unchanged. The existing vitest case tests/hooks/useStreamCheck.test.tsx 'refreshes the stored results even when the check errors' still passes; it already covers the frontend refresh.

**Source**

C14 implementer follow-up 6; C14 reviewer (REVIEW FEAT-01); C14 merge log

<a id="fu-66"></a>

### FU-66 — Remove the unused get_auto_launch_status command and the doubled autostart error prefix

- **Area**: SHELL
- **Type**: refactor · **Priority**: P3 · **Effort**: S

**Problem**

(1) get_auto_launch_status (src-tauri/src/commands/settings.rs:868-872) is an async command that calls is_auto_launch_enabled directly on the async worker; on macOS that runs osascript. It is registered at src-tauri/src/lib.rs:1414 and wrapped at src/lib/api/settings.ts:241-243, but nothing in src/ or tests/ calls getAutoLaunchStatus. (2) auto_launch.rs already prefixes its errors ('启用开机自启失败: {e}' at :57, '禁用开机自启失败: {e}' at :67), and settle_auto_launch (commands/settings.rs:370-382) adds the same prefix again. The resulting string reads '启用开机自启失败: 启用开机自启失败: ...'. It reaches the console.error in useSettings.ts:208 and the logs; the toast uses the generic settings.autoLaunchFailed text.

**Evidence**

I grepped for getAutoLaunchStatus and get_auto_launch_status: the only hits are the wrapper and the registration. I read auto_launch.rs:53-78 and commands/settings.rs:355-415. SHELL-29 kept the command's error format on purpose, and its unit test asserts '启用开机自启失败: denied'. Neither CONFIG-18 nor FU-22 lists this command.

**Proposal**

Delete get_auto_launch_status, its lib.rs registration and the settingsApi.getAutoLaunchStatus wrapper. If a caller is wanted later, it must run in spawn_blocking like set_auto_launch. Drop the prefix inside auto_launch::enable_auto_launch/disable_auto_launch (keep the cause), so settle_auto_launch's format stays the single prefix.

**Acceptance criteria**

A grep finds no get_auto_launch_status or getAutoLaunchStatus. The settle_auto_launch tests pass unchanged. Non-test code contains '启用开机自启失败' and '禁用开机自启失败' only once each, in commands/settings.rs. `pnpm typecheck` passes, and `cargo clippy --all-targets -- -D warnings` is clean.

**Source**

C06 implementer 3; C06 implementer 4; C06 merge log

<a id="fu-67"></a>

### FU-67 — Build session resume commands from one shared template table instead of six inline format! strings

- **Area**: SHELL
- **Type**: refactor · **Priority**: P3 · **Effort**: S

**Problem**

Since FEAT-12, `launch_session_terminal` rejects any resume command that is not `<prefix><safe id>` for a prefix in RESUME_COMMAND_PREFIXES (session_manager/terminal/mod.rs:10-16, validated at :24-34 and called at commands/session_manager.rs:56). The commands themselves are still built by separate inline `format!` calls in the providers: claude.rs:251-252, codex.rs:414-415, gemini.rs:172-173, grokbuild.rs:194-195, opencode.rs:152-153 and :477-478. The validator test (terminal/mod.rs:410-430) checks hard-coded copies of the strings, not what the providers produce. If one provider's template changes or a new one is added, every test still passes, but Resume on macOS and Linux (the platforms where the frontend launches a terminal, SessionManagerPage.tsx:596-613) fails with 'Unsupported resume command'. The frontend then only copies the command and shows an error toast (:616-619). Today only a doc comment (:5-9) and a length assertion guard this.

**Evidence**

Read terminal/mod.rs:1-34 and :405-445, and grepped `resume_command: is_safe_session_id` across session_manager/providers/*.rs: 6 sites, 5 prefixes (hermes and openclaw set None). The provider tests (e.g. claude.rs:521-534, grokbuild.rs:231, opencode.rs:831) check the provider's string but never pass it through `validate_resume_command`. `is_safe_session_id` lives in providers/utils.rs:257 and is re-exported at providers/mod.rs:10. session_manager/mod.rs declares `pub mod terminal;` without a cfg gate.

**Proposal**

Add `pub(crate) enum ResumeTool { Claude, Codex, Gemini, Grok, OpenCode }` with `prefix()` and `ALL`, plus `pub(crate) fn build_resume_command(tool, session_id) -> Option<String>`, which returns None unless `is_safe_session_id`. Put them in session_manager/terminal/mod.rs or a non-cfg-gated sibling module. Derive the validator's prefix check from `ResumeTool::ALL`. Replace the six provider `format!` sites with `build_resume_command(ResumeTool::X, &session_id)`.

**Acceptance criteria**

`grep -rnE 'format!\("(claude --resume|codex resume|gemini --resume|grok --resume|opencode -s) ' src-tauri/src/session_manager/providers` returns nothing. A new test iterates `ResumeTool::ALL` and asserts `validate_resume_command(&build_resume_command(t, UUID).unwrap()) == Ok(())`, and that an unsafe id yields None. Existing provider and validator tests pass unchanged. `cargo clippy --all-targets -- -D warnings` passes on Linux, and the macOS/Windows cfg code is untouched.

**Source**

C19 implementer 2; C19 merge log

<a id="fu-68"></a>

### FU-68 — Remove the user-manual section describing a Claude resume directory picker that does not exist

- **Area**: SHELL
- **Type**: docs · **Priority**: P3 · **Effort**: S

**Problem**

All three user manuals have a 'Directory Picker (Claude Terminal Resume)' section claiming that since v3.13.0 resuming a Claude session first opens a directory picker for overriding the project directory: docs/user-manual/en/3-extensions/3.4-sessions.md:97-111, zh/3-extensions/3.4-sessions.md:97-111 (目录选择器) and ja/3-extensions/3.4-sessions.md:97-111 (ディレクトリピッカー). The app has no such picker. `handleResume` (src/components/sessions/SessionManagerPage.tsx:598-621) calls `sessionsApi.launchTerminal({ command, cwd: selectedSession.projectDir })` directly. Users whose project moved are told to use a dialog that never appears. In reality the terminal runs `cd '<dir>' && <resume command>` (session_manager/terminal/mod.rs:365-372; the backend does not check that the directory exists). For a moved directory the terminal opens, the `cd` fails, and the CLI does not start.

**Evidence**

Read SessionManagerPage.tsx:596-621. `grep -rn -i -E 'pickDirectory|selectDirectory|plugin-dialog|DirectoryPicker' src/components/sessions` finds no resume picker, and the en locale's sessionManager keys (en.json:955-1001) have no directory-picker strings. The backend builds `cd <quoted dir> && <command>` with no existence check (terminal/mod.rs:365-392), and the frontend's copy fallback (:616-619) runs only when the launch call errors. The session detail already has a 'Copy resume command' button (SessionManagerPage.tsx:1787-1805, `sessionManager.copyResumeCommand`). The Resume section above (en :76-95), updated by FEAT-12, is accurate. Not covered by FU-40 (auto-sync manual text) or DEVEX-16 (contributor docs).

**Proposal**

Delete the picker subsection (:97-111) in en, zh and ja. Replace it with one short note in each language: the terminal opens in the session's recorded project directory; if that directory was moved or deleted, the terminal reports that it cannot change into it and the CLI does not start. In that case, use **Copy resume command** in the session details and run the command from the project's new location.

**Acceptance criteria**

`grep -rnE 'Directory Picker|目录选择器|ディレクトリピッカー' docs/user-manual` returns nothing. Each language's Resume Session section states the working-directory behaviour and points to the Copy resume command button for moved projects, without claiming that a moved directory triggers the clipboard fallback. The diff touches only the three 3.4-sessions.md files.

**Source**

C19 implementer 5; C19 merge log

<a id="fu-69"></a>

### FU-69 — Show the post-download live-sync warning after a WebDAV/S3 download instead of a plain success toast

- **Area**: SYNC
- **Type**: fix · **Priority**: P2 · **Effort**: S

**Problem**

After a cloud download, webdav_sync_download and s3_sync_download run the post-import live sync and attach its failure as `warning` to the result (commands/webdav_sync.rs:137-148, commands/s3_sync.rs:129-140). The frontend ignores it: useRemoteSyncActions.onDownloadConfirm (src/hooks/useRemoteSyncActions.ts:179-193) awaits download() and always shows message("downloadSuccess"), and WebDavSyncResult (src/lib/api/settings.ts:33-35) does not even type `warning`. When the live sync partly fails (e.g. an unparseable live file for one app), the user is told the download succeeded while the app configs no longer match the restored database. The DB-restore path already shows this case (BackupListSection.tsx:105-115, settings.backupManager.restorePartialSuccess), and SQL import shows importPartialSuccess (useImportExport.ts:113-124).

**Evidence**

I read both download commands, attach_warning/post_sync_warning_from_result (commands/sync_support.rs:31-56), the hook and the result type. Both SYNC audit finders recorded 'download post-sync warning not shown in the UI' as pre-existing.

**Proposal**

Add `warning?: string` to the download result type. In onDownloadConfirm, when result.warning is set, show a warning toast with a new per-transport key (settings.webdavSync.downloadPartialSuccess / settings.s3Sync.downloadPartialSuccess, in en/zh/zh-TW/ja, worded like restorePartialSuccess) and the warning as its description, instead of the success toast. Keep the full query invalidation.

**Acceptance criteria**

Table-driven useRemoteSyncActions tests for both transports: a download that resolves with { warning: "x" } shows the partial-success warning toast with description "x" and no success toast; one without warning behaves as today. localeParity and usedKeys pass.

**Source**

AUDIT-SYNC finder 2; AUDIT-SYNC finder 1

<a id="fu-70"></a>

### FU-70 — Roll back a fresh repo or ZIP skill install when syncing to the app fails, instead of leaving an enabled DB row

- **Area**: SYNC
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

finish_install saves the new InstalledSkill row (enabled for current_app) at src-tauri/src/services/skill.rs:1293 and only then calls sync_to_app_dir at :1296. install_from_zip does the same at :3718 and :3721. When the app sync fails, for example with APP_ENTRY_BACKUP_FAILED (a same-named user dir in the app that cannot be backed up) or a copy error, the command returns an error, but the row stays enabled for that app and the SSOT dir stays too. The user is told the install failed, yet the skill is listed as installed and enabled. The next background sync_to_app (from sync_current_to_live after a cloud download or config import) then backs up and replaces the user's dir, which the failed install had promised to leave alone. In install_from_zip the `?` also aborts the rest of the ZIP batch and leaves the failing skill half-registered. Other paths already handle this: the same-repo re-enable branch (:1130-1136, review fix f108278) and toggle_app (:1950-1960) sync before they write the DB, and restore_from_backup (:1916-1927) deletes the row and the restored dir when the sync fails.

**Evidence**

I read finish_install (skill.rs:1181-1305), install_from_zip (:3588-3731), restore_from_backup (:1905-1934) and prepare_install's same-repo branch (:1126-1142). The only backup-failure install test, install_existing_skill_keeps_db_when_backup_fails (:5429), covers just the same-repo branch. The C05 reviewer and SYNC-21 review list this as 'not fixed, within spec'.

**Proposal**

Follow restore_from_backup. If sync_to_app_dir fails in finish_install or install_from_zip, delete the row that was just saved, and remove the SSOT dir only if this call created it (finish_install: only when it downloaded, i.e. `downloaded.is_some()`; install_from_zip: always, because it skips existing destinations). Then return the original error, so AppEntryBackupFailed can still be downcast. Another option: sync first and save afterwards, as toggle_app does, with the same cleanup on failure.

**Acceptance criteria**

Lib tests in services/skill.rs, using TestHome, foreign_claude_entry and block_backup_dir (:5132-5160): (a) with no DB row, a pre-existing SSOT dir `foo` (the adopt path, no download), a foreign ~/.claude/skills/foo and a blocked skill-backups dir, `install(.., Claude)` returns AppEntryBackupFailed and leaves no DB row; the pre-existing SSOT dir and the app entry stay byte-identical. (b) install_from_zip of a one-skill ZIP in the same setup returns the error and leaves neither a row nor an SSOT dir. (c) The existing skill_sync integration tests and services::skill lib tests pass.

**Source**

C05 implementer 3; C05 reviewer follow-up 1; REVIEW SYNC-21; C05 merge log

<a id="fu-71"></a>

### FU-71 — Fail the skills.zip build instead of uploading an empty archive when the SSOT root cannot be canonicalized

- **Area**: SYNC
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

zip_dir_to (src-tauri/src/services/webdav_sync/archive.rs:37-66) does `fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf())` at :49 and then uses that root for the containment check of every entry (:395-411). An entry is skipped when its own canonicalize fails ('unresolvable entry') or when the result does not start with the root ('outside skills root'). Suppose canonicalize fails for the SSOT, for example on a Windows volume where GetFinalPathNameByHandle fails, which a config-dir override can select. Then every entry is skipped with only a log warning, and a valid but empty skills.zip is uploaded. On download, preserve_and_backup (:233-264) keeps only unmanaged entries that are absent from the archive (:254). The managed skill dirs on every other device therefore move into the bak dir and are deleted on commit, while their DB rows still list them.

**Evidence**

I read zip_dir_to, ZipWalk::zip_dir (:378-460) and preserve_and_backup. The C05 reviewer and SYNC-14 review note the fallback as pre-existing. Nothing checks for an empty archive on upload (build_local_snapshot zips without a check). Deferred SYNC-24 adds entry and byte limits to the same zip_dir_to but does not touch the canonicalize fallback.

**Proposal**

In zip_dir_to, return a localized error (e.g. webdav.sync.skills_ssot_dir_failed) when canonicalize(source) fails, instead of falling back to the raw path. Also canonicalize only entries that are symlinks: a non-link entry reached from the canonical root lies inside it by construction, so a later canonicalize failure on it cannot silently drop real files. To make this testable, factor the canonicalize call behind a parameter (zip_dir_to_with) so a test can inject a failure. Deferred SYNC-24 also changes zip_dir_to's signature (a ZipLimits parameter); land them in sequence.

**Acceptance criteria**

A unit test with an injected root canonicalize failure gets Err and leaves no file at dest. A tree of regular files zips exactly as today; the existing determinism, symlink, cycle and dangling-link tests in archive.rs pass. `cargo test --lib webdav_sync::archive` passes.

**Source**

C05 reviewer follow-up 4; REVIEW SYNC-14; C05 merge log

<a id="fu-72"></a>

### FU-72 — Keep the backend-owned sync status when save_settings receives a stale s3Sync copy

- **Area**: SYNC
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

merge_settings_for_save (src-tauri/src/commands/settings.rs:13-48) takes webdav_sync and s3_sync from the frontend payload whenever they are present, status included. preserve_backend_owned_fields (:62-70) protects only the current providers and local_migrations. The main save paths strip both sync objects (src/hooks/useSettings.ts:181-182 and :312-313). Three one-off confirm handlers strip only webdavSync and echo the cached s3Sync, status included: ProviderForm.tsx:263, UsageScriptModal.tsx:473 and FirstRunNoticeDialog.tsx:29. A stale cache can therefore write back an old last_remote_manifest_hash, skills_zip sha or ETag. The next S3 auto upload then compares against the old hash (sync_protocol.rs:273-288) and reports sync.remote_changed by mistake. The dedicated s3_sync_save_settings already treats the status as server-owned (commands/s3_sync.rs:154-157).

**Evidence**

I read merge_settings_for_save, preserve_backend_owned_fields and the three handlers; settingsApi.save invokes save_settings (src/lib/api/settings.ts:42-44). The window is small, because sync events invalidate the settings query, but it is real. The C07 reviewer narrowed the implementer's note to these three callers.

**Proposal**

In preserve_backend_owned_fields, copy `status` from current into target for webdav_sync and s3_sync whenever both sides hold the config, so the frontend can never change sync status through save_settings. Optionally also strip s3Sync in the three handlers, for symmetry with useSettings.

**Acceptance criteria**

A unit test next to save_settings_should_preserve_existing_webdav_when_payload_omits_it: an incoming s3_sync and webdav_sync whose status differs from the existing one (e.g. an older last_remote_manifest_hash) merges to the existing status, and the other S3/WebDAV fields still come from the payload. The existing merge and secret-preservation tests pass. `cargo test --lib commands::settings` passes.

**Source**

C07 implementer; C07 reviewer (notes for orchestrator); C07 merge log

<a id="fu-73"></a>

### FU-73 — Record the skills.zip ETag from the PUT response instead of a later HEAD

- **Area**: SYNC
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

put_snapshot_with (src-tauri/src/services/sync_protocol.rs:561-629) PUTs skills.zip (:590-592) and then reads its ETag with a separate HEAD (:594-603), which persist records as the skills.zip proof. The doc comment (:550-560) documents the window: if another device PUTs skills.zip between this PUT and the HEAD, and then fails before writing its manifest, this device records the other archive's ETag next to its own sha. Its next auto upload then passes can_skip_skills_zip and does not re-PUT, so the remote keeps the other device's skills.zip under this device's manifest. The PUT responses are discarded: RemoteStore::put returns `()` (:367), webdav::put_bytes (src-tauri/src/services/webdav.rs:225-247) and S3Store::put (s3_sync.rs:237-239) drop the response headers, although S3 always returns an ETag on PUT and most WebDAV servers do.

**Evidence**

I read put_snapshot_with, remote_skills_zip_unchanged/can_skip_skills_zip and the two store implementations. Both the C07 implementer and reviewer suggest using the PUT-response ETag; SYNC-26 review accepted the race as documented.

**Proposal**

Make RemoteStore::put return `Result<Option<String>>` (the response ETag). Implement it in WebDavStore (put_bytes returns the ETag header), S3Store (put_object) and MemoryStore. In put_snapshot_with, use the PUT-response ETag for skills.zip and the manifest, and fall back to HEAD only when the response carries none. Update the doc comment to describe the remaining window, which exists only when the response has no ETag.

**Acceptance criteria**

A MemoryStore test makes put return ETag "A" while a later HEAD would return "B" (simulating another device's PUT in between); the persisted skills_zip_etag is "A". When put returns None, the HEAD value is recorded, as today. The four existing MemoryStore tests and the store URL/key parity tests pass. `cargo test --lib sync_protocol` passes.

**Source**

C07 implementer; C07 reviewer; REVIEW SYNC-26; C07 merge log

<a id="fu-74"></a>

### FU-74 — Serialize DB backup restore and SQL import with the shared sync lock

- **Area**: SYNC
- **Type**: fix · **Priority**: P3 · **Effort**: S

**Problem**

sync_mutex (src-tauri/src/services/sync_protocol.rs:109-135) serializes cloud upload and download. A download holds it (commands/webdav_sync.rs:131, commands/s3_sync.rs:124) while apply_snapshot (sync_protocol.rs:801-846) reads the installed skills, extracts skills.zip, swaps the SSOT (:831) and then imports the DB (:833). restore_db_backup (commands/import_export.rs:177-193) and import_config_from_file (:44-62) also replace the whole database, but they take no sync lock, and the Backups and Import controls stay enabled while a transfer runs. A restore or SQL import that completes while a download is still extracting or swapping is silently overwritten by the download's DB import. The restore or import has already reported success, and its post-import live sync has already projected the DB that then gets overwritten. That post-import sync also runs SkillService::sync_to_app → get_ssot_dir, which the sync_mutex doc says recreates an empty SSOT if it runs in the middle of the swap.

**Evidence**

I read the sync_mutex doc ('only the outermost entry points take this lock: the Tauri sync commands and the auto-sync workers'), apply_snapshot, restore_db_backup, import_config_from_file and both download commands. BackupListSection disables its buttons only on its own isRestoring/isDeleting state. Both SYNC audit finders recorded 'restore and import not taking the sync lock' as pre-existing. Out of scope: a restore run after a download has finished still pairs backup skill rows with the remote SSOT. That is inherent to DB-only backups and the lock does not change it. Deferred FU-41 covers the skill commands; this ticket covers the two DB-replacing commands.

**Proposal**

Run the DB-replacing part of restore_db_backup and import_config_from_file (the restore or import plus its post-import sync) under run_with_sync_lock. Wrap the existing spawn_blocking future at the command entry point and map the JoinError into AppError. Services stay lock-free, as the sync_mutex doc requires. Update the sync_mutex doc to list these entry points. FU-50 (run_post_import_sync on the main AppState) edits the same two entry points; land them together or in sequence.

**Acceptance criteria**

A #[tokio::test] in the pattern of shared_lock_serializes_webdav_and_s3_operations (sync_protocol.rs:955): while the test holds sync_mutex(), the extracted inner futures of restore_db_backup and import_config_from_file do not complete within a short timeout, and they complete after the guard drops. The restore_and_sync tests in database/backup.rs pass. `cargo clippy --all-targets -- -D warnings` is clean.

**Source**

AUDIT-SYNC finder 2; AUDIT-SYNC finder 1

<a id="fu-75"></a>

### FU-75 — Batch live MCP writes in import_mcp_server_map so a JSON bulk or deep-link import rewrites ~/.claude.json and Gemini settings.json once

- **Area**: SYNC
- **Type**: perf · **Priority**: P3 · **Effort**: M

**Problem**

import_mcp_server_map (src-tauri/src/deeplink/mcp.rs:141-237) is shared by deep-link import and the FEAT-14 'Import JSON' bulk import (commands/mcp.rs:239, capped at 100 servers by MAX_BULK_IMPORT_SERVERS at :204). It calls McpService::upsert_server once per entry (:217). Each upsert re-reads every MCP row (services/mcp.rs:26-31) and projects that one server into each enabled app. For Claude and Gemini that is a full read-modify-write of the shared file per server: mcp/claude.rs:131-137 calls apply_changes_to_claude with a single upsert, and Gemini settings.json is handled the same way. A 100-server import can therefore rewrite ~/.claude.json, which is often several MB and is written concurrently by Claude Code, up to 100 times. That is the I/O and lost-update window that SYNC-13 removed for project_servers_to_app (services/mcp.rs:230-262). The audit fix 1b861df added only the LiveBackupBatch (deeplink/mcp.rs:150), which dedupes backups, not writes.

**Evidence**

Read import_mcp_server_map, McpService::upsert_server (services/mcp.rs:22-57), sync_server_to_app_no_config (:118-157), mcp/claude.rs:131-137 and the batched projection in project_servers_to_app at 58aa20e. Write counters for tests exist at claude_mcp.rs:402-409 and gemini_mcp.rs:201-208 (writes_for_test). The C16 note says batching belongs in import_mcp_server_map; the MCPSKILL audit only confirmed that imports go through the apply path, one server at a time. Not covered by deferred SYNC-34, which deduplicates the six import-from-app wrappers in services/mcp.rs, not this deep-link/JSON path.

**Proposal**

Split import_mcp_server_map into: (1) validate and merge every entry into McpServer rows, recording per-entry validation failures; (2) save the rows, reading get_all_mcp_servers once; (3) project once per app: one apply_changes_to_claude / apply_changes_to_gemini call carrying every upsert for that app (merges never disable an app, so there are no removals), and the existing per-server path for the other apps. If an app's batch write fails, report every entry projected to that app as failed with the error. Keep the LiveBackupBatch, keep store_only writing nothing live, and keep 'existing ids merge apps only'.

**Acceptance criteria**

- Importing 20 new servers enabled for Claude and Gemini raises claude_mcp::writes_for_test() and gemini_mcp::writes_for_test() by exactly 1 each, and a second identical import raises them by 0.
- Validation failures are still reported per entry in `failed`, and store_only still writes no live file.
- import_server_map_takes_one_hermes_backup_holding_the_pre_import_file, the deeplink tests (deeplink/tests.rs) and tests/mcp_commands.rs pass unchanged.

**Source**

C22 merge log; AUDIT-CONFIG verifier 2; C16 implementer (SYNC-13 note); C16 merge log

**Merged from**

- Bulk and deep-link MCP import still rewrites ~/.claude.json and Gemini settings.json once per server
- Batch live MCP writes in import_mcp_server_map (JSON bulk import and deep links)

<a id="fu-76"></a>

### FU-76 — Invalidate only the settings query after saving WebDAV/S3 settings and after the sync-type switch

- **Area**: SYNC
- **Type**: perf · **Priority**: P3 · **Effort**: S

**Problem**

WebdavSyncSection calls the unfiltered queryClient.invalidateQueries() after a WebDAV save (src/components/settings/WebdavSyncSection.tsx:519), after an S3 save (:631) and after the WebDAV/S3 mutual-exclusion switch (:705). These actions change only the settings file. The unfiltered call still marks every cached query stale and refetches every active one (providers, MCP, skills, usage and so on). FEUX-33 already narrowed the upload path to ["settings"] (src/hooks/useRemoteSyncActions.ts:140). Only a download, which replaces the database, needs a full refresh (:187).

**Evidence**

I read the three handlers. The save commands (webdav_sync_save_settings, s3_sync_save_settings) only write settings. The C08 implementer and reviewer note it as left over from FEUX-33.

**Proposal**

Replace the three calls with `queryClient.invalidateQueries({ queryKey: ["settings"] })`, the useSettingsQuery key.

**Acceptance criteria**

WebdavSyncSection tests spy on invalidateQueries. A WebDAV save, an S3 save and a mutual-exclusion switch each call it only with { queryKey: ["settings"] }. Download keeps its full invalidation. The existing WebdavSyncSection and useRemoteSyncActions tests pass.

**Source**

C08 implementer 5; C08 reviewer; C08 merge log

<a id="fu-77"></a>

### FU-77 — Localize env_manager delete and restore errors (only ENV_CONFLICT_STALE is mapped)

- **Area**: SYNC
- **Type**: i18n · **Priority**: P3 · **Effort**: S

**Problem**

FU-11 gave the two stale-line delete errors a code (ENV_CONFLICT_STALE, src-tauri/src/services/env_manager.rs:142-150), which the banner maps to env.error.staleConflict. Every other error on the delete and Undo (restore) paths is a Chinese-only string that EnvWarningBanner shows raw as the toast description: env.delete.error with String(error) at src/components/env/EnvWarningBanner.tsx:136-144, and env.restore.error with String(error) at :98 for the SYNC-29 Undo. Users can actually hit the write and read failures:
- the delete-path wrapper '删除环境变量失败: 写入文件失败 {path}: {e}. 备份已保存到: …' (:63; on Windows '删除环境变量失败: … 备份已保存到' at :37), e.g. when an rc file or its symlink target is read-only;
- file read failure (:126, :460);
- backup dir, serialize and write failures (:289, :301-341);
- backup read and parse failures (:422-425);
- the restore write failure (:474);
- the Windows registry delete and restore errors (:397-414, :488-500).
The rest need a tampered request or backup file: unknown source type (:116, :415), invalid path format (:160), disallowed file (:162), invalid backup line or name (:239, :245), restore location rejected (:362-364) and unsupported restore type (:453). English and Japanese users get Chinese text.

**Evidence**

I grepped env_manager.rs for format!/Err strings and read the banner's delete and Undo error handling. The frontend only sends conflicts from check_env_conflicts and the backupPath that delete returned, so the allow-list and backup-location checks are defensive. The C08 implementer and reviewer list this as left over from FU-11.

**Proposal**

Use the backend's localized convention, '{zh} ({en})' (AppError::Localized, error.rs:49, e.g. AppError::localized(key, zh, en).to_string()), for every env_manager error returned to the frontend, including the :37 and :63 delete wrappers. Keep ENV_CONFLICT_STALE unchanged: it is parsed as JSON and must not be wrapped. Alternatively, give the reachable errors (the delete and restore write failures and the read failure) codes in the ENV_CONFLICT_STALE JSON format and map them in envErrorParser with keys in all 4 locales.

**Acceptance criteria**

Unit tests in env_manager's cfg(unix) module show that a disallowed-file delete and a restore from outside the backups dir return messages containing English text. Both are cheap to trigger and go through the same conversion as the write and read failures. The existing stale-conflict test (the ENV_CONFLICT_STALE marker is still parseable JSON), the banner tests and localeParity pass.

**Source**

C08 implementer 7; C08 reviewer; C08 merge log

<a id="fu-78"></a>

### FU-78 — Derive the displayed sync remote path and 'supported protocol' text from one frontend constant guarded against the Rust sync constants

- **Area**: SYNC
- **Type**: refactor · **Priority**: P3 · **Effort**: S

**Problem**

The sync layout version is defined once in the backend: PROTOCOL_VERSION = 2 and DB_COMPAT_VERSION = 6 (src-tauri/src/services/sync_protocol.rs:28-29), used for the remote keys and paths. The frontend repeats it as literals. WebdavSyncSection.tsx:746-747 builds the displayed remote paths with a hard-coded "v2/db-v6". The locales hard-code it in settings.webdavSync.incompatibleVersion and settings.s3Sync.incompatibleVersion ('This client supports protocol v2 / db-v6') and in both legacyNotice strings (en.json:545, :559, :575, :652, and the same keys in zh, zh-TW and ja). The next DB_COMPAT_VERSION bump will show users a wrong remote path and a wrong supported version, and no test would catch it.

**Evidence**

A grep for 'db-v6' and 'v2/db' in src/ finds the two WebdavSyncSection lines and 4 strings in each of the 4 locales. The C08 implementer and reviewer flagged this as out of lane.

**Proposal**

Add one frontend constant (e.g. SYNC_LAYOUT = { protocol: 2, dbCompat: 6 } in src/config) and use it for currentRemotePath and currentS3RemotePath. Replace the literals in the four locale strings with interpolation (e.g. {{supportedLayout}}) filled from the constant. Add a guard test that fails when the constant and the Rust constants differ, for example a vitest that reads src-tauri/src/services/sync_protocol.rs and parses PROTOCOL_VERSION and DB_COMPAT_VERSION.

**Acceptance criteria**

A grep for 'db-v6' in src/ matches only the constant. The guard test fails if either side changes alone. The i18n parity, usedKeys and dynamicKeys tests, WebdavSyncSection and useRemoteSyncActions tests pass, and `pnpm typecheck` is clean.

**Source**

C08 implementer 4; C08 reviewer; C08 merge log
