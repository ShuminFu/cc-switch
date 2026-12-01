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
| `OPERATION_FAILED` | an action failed (`AppError::failed`); `action` is a `backendErrors.actions` key | `action`, `detail` |
| `NOT_FOUND` | no provider / skill with that id (`AppError::not_found`); `kind` is a `backendErrors.kinds` key | `kind`, `id` |
| *i18n key* (e.g. `usage_script.timeout`) | `AppError::Localized` | `zh`, `en` |
| *coded key* (e.g. `failover.queue_empty`) | `AppError::Coded`, see below | per code |

### Coded errors (QA-04)

`AppError::coded(code, english_message, params)` (and the `failed` / `not_found` shorthands above) is the way to report a user-facing error from a command. `message` is English (logs, CLI, local API); the UI's `invoke()` replaces it with `backendErrors.<code>` from the locales, interpolating `params` (`src/lib/errors/codedErrors.ts`). Every code needs that key in **all** locales. `commands/` must not build Chinese error text: `commands::error_text_tests` fails on CJK string literals outside log macros. `AppError::Message` stays for internal errors (join failures, …), in English.

| Code | Meaning | params |
|---|---|---|
| `app.invalid_type` | unknown app id | `app` |
| `config.invalid_json` / `config.invalid_toml` | a config snippet does not parse | `detail` |
| `failover.proxy_takeover_required` | failover needs the app's proxy takeover first | – |
| `failover.queue_empty` / `failover.queue_empty_no_current` | nothing to fail over to (and no current provider to add) | – |
| `proxy.takeover_active` | stopping local routing while an app is still taken over | – |
| `switch.official_blocked_by_proxy` | switching to an official provider during proxy takeover | – |
| `remote.pairing_needs_lan` / `remote.no_lan_address` | see *Remote companion* below | – |
| `webdav.sync.not_configured` / `webdav.sync.disabled` / `s3.sync.not_configured` / `s3.sync.disabled` | WebDAV / S3 sync not set up or turned off | – |
| `sync.not_configured`, `team.subscription_not_found`, `team.bundle_changed` | see *Sync, teams and backups* below | – |
| `codex_unify.live_rewrite_failed` | the unified Codex history setting was rolled back | `detail` |
| `update.windows_install_failed` | the Windows installer failed after the exit cleanup ran | `detail` |
| `usage.modelIdRequired` / `usage.displayNameRequired` | model pricing without id / name | – |
| `usage.invalidPrice` / `usage.negativePrice` | a model price does not parse / is negative | `label`, `value` (`detail`) |
| `launch.dir_invalid` / `launch.dir_not_found` / `launch.not_a_directory` | the terminal working folder is not usable | `path` |

### Sync, teams and backups (N3)

| Code | Meaning |
|---|---|
| `sync.not_configured` | no enabled WebDAV/S3 sync |
| `sync.passphrase_rotated` | another device changed the sync passphrase (TS-05); the UI asks for the new one (`accept_sync_passphrase`) |
| `sync.passphrase_wrong` / `sync.passphrase_required` | wrong or missing sync passphrase |
| `sync.passphrase_too_short` | new passphrase under 8 characters |
| `sync.remote_busy` | the remote kept changing during a merge; retry |
| `team.signature_invalid` | team bundle signature does not verify with the subscription's key |
| `team.bundle_contains_secret` | a team bundle carried an API key and was rejected |
| `team.bundle_invalid` / `team.public_key_invalid` / `team.subscription_not_found` / `team.bundle_changed` | bundle / subscription problems |
| `sync.folder_locked` | another machine holds the sync folder's lock file (CL-06); retry shortly |
| `sync.folder_missing` / `sync.folder_invalid` / `sync.remote_too_large` | the sync folder is gone / not an absolute path / a sync file exceeds the size limit |
| `team.policy_locked` | a team policy locks this budget, routing rule or proxy setting (CL-02); unsubscribe to change it |
| `team.signing_key_missing` / `team.signing_key_exists` / `team.signing_key_unavailable` | no team signing key / one already exists / the keychain entry cannot be read (CL-05) |
| `team.signing_passphrase_wrong` / `team.signing_passphrase_too_short` | wrong signing key passphrase / under 8 characters |
| `deeplink.team_invalid` | a team join link has a non-HTTPS bundle URL, a malformed public key or a bad name (CL-04) |
| `git_export.git_failed` / `git_export.path_required` | git CLI failed / no repository folder |
| `backup.passphrase_required` / `backup.passphrase_wrong` / `backup.passphrase_too_short` / `backup.archive_invalid` / `backup.folder_required` | scheduled backup errors (TS-06) |
| `key_rotation.key_not_found` / `key_rotation.same_key` / `key_rotation.new_key_required` | key rotation errors (TS-07) |

### Extensions (M4)

| Code | Meaning |
|---|---|
| `mcp.claude_desktop_stdio_only` | a remote (http/sse) MCP server was enabled for Claude Desktop, which runs local stdio servers only (EX-03) |
| `mcp.project_conflict` | a project `.mcp.json` / `.gemini/settings.json` already has a hand-written server with that id; nothing was changed (EX-02) |
| `skill.invalid_skill_md` | the SKILL.md front matter breaks the editor rules (name / description); the message lists the problems (EX-09) |
| `skill.already_exists` / `skill.rename_not_supported` | a skill with that name exists / an edit changed the name (EX-09) |
| `skill.project_exists` | the project already has a skill folder with that name and **Replace** was not ticked (EX-09) |
| `plugin.signature_invalid` | a catalog plugin download (or the stored copy) does not verify with the release key; nothing was installed (CA-19) |
| `plugin.catalog_mismatch` | the signed download is not the plugin the catalog lists (other id or version) (CA-19) |
| `plugin.local_conflict` | a local plugin with the catalog plugin's id exists; remove it first (CA-19) |

### Updates (N4)

| Code | Meaning |
|---|---|
| `update.rollback_unavailable` | no previous version is kept (PL-10) |
| `update.rollback_schema_newer` | the database is newer than the kept version can read; nothing was changed |

### Agent workflows (phase 3, M1)

| Code | Meaning |
|---|---|
| `launch.unsupported_app` | `run` / provider terminal / resume with provider for an app other than Claude Code, Codex, Gemini CLI, Grok Build (AG-02/03/09) |
| `launch.provider_not_found` | no provider with that id or name |
| `launch.cli_not_found` | the CLI program could not be started (not on `PATH`) |
| `launch.resume_command_mismatch` | the session's resume command does not start the app's CLI |
| `claude_hooks.invalid` / `claude_hooks.spawn_failed` | invalid hook (unknown event, empty command, duplicate) / test run could not start (AG-05) |
| `permission_presets.unknown` / `permission_presets.unsupported_app` / `permission_presets.codex_project_unsupported` / `permission_presets.project_missing` | preset errors (AG-08) |
| `codex_profiles.invalid_provider` | the provider's Codex config cannot be turned into a profile (AG-04) |
| `prompt.unknown_variables` | a template prompt uses variables without a value; the message names them and nothing was written (CA-13) |
| `prompt.invalid_variable_name` | a global variable name is not `[A-Za-z_][A-Za-z0-9_.-]*` |
| `prompt.compose_required` | composition cannot be turned off while a prompt shared from another app is enabled (AG-13/14) |
| `library.file_conflict` | a subagent / command file with that name exists and was not written by CC Switch (or was edited since); nothing was overwritten (AG-06/07) |
| `library.invalid_name` / `library.name_exists` | the item name is not a safe file name / another item has that name |
| `project_pin.unsupported_app` / `project_pin.project_missing` | pins exist for Claude Code, Codex and Gemini CLI only / the project folder does not exist (AG-01) |

### Local API (phase 3, M4)

Local API clients get these in `error.data.code` ([reference](../reference/local-api.md)).

| Code | Meaning |
|---|---|
| `switch.official_blocked_by_proxy` | switching to an official provider while the app is taken over by the proxy |
| `local_api.events_need_app` | `events.subscribe` / `events.unsubscribe` outside a socket connection (the CLI's database mode) (EX-05) |
| `local_api.proxy_takeover_active` | `proxy.stop` while an app is still taken over; stop with `restore` or turn takeover off first (EX-05) |

### Accessibility and navigation (M5)

| Code | Meaning |
|---|---|
| `hotkey.invalid` | the palette shortcut could not be parsed, or has no Ctrl/Cmd/Alt modifier (AX-03) |
| `hotkey.conflict` | the OS refused the palette shortcut (usually another application owns it); the previous shortcut stays active (AX-03) |

Commands still returning `Result<_, String>` reject with a plain string (`code` undefined). New commands should return `AppError`.

## In the UI (DX-09)

Error toasts show the code, a **Learn more** link to `docs/user-manual/<lang>/5-faq/5.5-errors.md#err-<code>` and a **Copy details** button (`src/lib/errors/errorCodes.ts`, `src/components/ErrorToastDetails.tsx`). Import `toast` from `@/lib/toast` (eslint enforces it): `toast.error(title, { error })` attaches the code of `error`; without `error`, the wrapper matches the toast text against the structured errors `invoke()` saw in the last 15 s.

Adding a code: add a row above, add it to `DOCUMENTED_ERROR_CODES`, and give it an `<a id="err-<code-in-kebab-case>"></a>` anchor in every language of the manual page. `tests/lib/errorCodes.test.tsx` checks all three. Localized (i18n-key) codes share `#err-localized`.

Proxy HTTP errors use a separate envelope (`{"error": {"type", "message"}}`) with types `invalid_request_error` (400), `authentication_error` (401), `billing_error` (402, spend limit), `proxy_error`.

When every provider is unavailable (breaker open or rate limited, PX-14) the proxy answers `503` with `Retry-After` and a body in the client's protocol, whose message names the providers and the next probe time:

| Client | Body |
|---|---|
| Claude / Claude Desktop | `{"type":"error","error":{"type":"overloaded_error","message":…}}` |
| Codex / Grok Build | `{"error":{"message":…,"type":"server_error","code":"cc_switch_all_providers_circuit_open"}}` |
| Gemini | `{"error":{"code":503,"message":…,"status":"UNAVAILABLE"}}` |

When every candidate is at its concurrency limit (PX-08) the proxy answers `429` with an Anthropic `rate_limit_error` body so clients back off and retry.

### Remote companion (M5)

| Code | Meaning |
|---|---|
| `proxy.running_elsewhere` | another process (the headless `cc-switch-cli proxy serve`, or another app instance) runs the proxy on this database (MO-01) |
| `client_keys.invalid_name` / `client_keys.name_taken` / `client_keys.invalid_scope` / `client_keys.not_found` | client key errors (MO-05) |
| `remote.pairing_needs_lan` / `remote.no_lan_address` | the proxy listens on loopback only / no LAN address found for the pairing QR code (MO-06) |

The CLI prints errors as `{"error": {"code", "message", "exit"}}` on stderr with `--json` (MO-07). Proxy access errors use the proxy envelope: `authentication_error` (401, missing or invalid client key), `permission_error` (403, key lacks the route's scope, or a cross-origin / CSRF-less dashboard action), `rate_limit_error` (429 after 10 failed attempts per address and minute) and `overloaded_error` (503 while paused from the dashboard).
