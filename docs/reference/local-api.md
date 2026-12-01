# Local API reference

The running CC Switch app serves a local automation API for `cc-switch-cli`, launchers and editor extensions (VS Code, JetBrains). This page is the reference for client authors; the user-facing overview is [7.1 Command Line](../user-manual/en/7-automation/7.1-cli.md#local-automation-api).

A JSON Schema of every request and notification is in [`local-api.schema.json`](local-api.schema.json). Both files are generated from `src-tauri/src/local_api/spec.rs`; a test fails when they, the methods served by `local_api::methods::dispatch` or the CLI's commands drift apart (regenerate with `CC_SWITCH_UPDATE_REFERENCE=1 cargo test reference` in `src-tauri`).

## Connecting

1. Read `local-api.json` in the CC Switch data folder (`~/.cc-switch`, or the portable folder):

   ```json
   { "version": 2, "minVersion": 1, "endpoint": "/home/me/.cc-switch/run/api.sock",
     "token": "ccs-secret:v1:local-api/token", "pid": 4242, "dataDir": "…", "appVersion": "3.17.0" }
   ```

   * `version` is the protocol the app speaks, `minVersion` the oldest client protocol it still serves (absent before protocol 2: read it as 1).
   * `endpoint` is a Unix socket (macOS / Linux; `0600` in a `0700` folder) or a named pipe (Windows; current user only).
   * `token` is the token itself, or a `ccs-secret:v1:` reference to the OS keychain item `local-api/token` (service `cc-switch`). Clients that cannot read the keychain should run `cc-switch-cli --json …` instead.
2. Connect and send newline-delimited JSON-RPC 2.0. The first request must be `auth`:

   ```json
   {"jsonrpc":"2.0","id":1,"method":"auth","params":{"token":"…"}}
   ```

   The reply is `{"ok":true,"protocol":2,"appVersion":"…"}`. A wrong token, or any other method first, gets error `-32001` and the connection is closed. Unauthenticated connections are closed after 5 s, idle ones after 5 minutes (subscribers are never closed for being idle).
3. Send requests one per line; replies come in order, one per line.

## Errors

| `error.code` | Meaning |
|---|---|
| `-32700` | the line is not JSON |
| `-32601` | unknown method |
| `-32001` | missing or wrong token |
| `-32000` | the method failed; `error.data.code` is the [error code](../dev/error-codes.md) (`INVALID_INPUT` for a missing or malformed parameter) |

## Events (protocol 2)

After `events.subscribe` the connection also receives notifications, each on its own line and never inside a reply:

```json
{"jsonrpc":"2.0","method":"event","params":{"event":"provider-switched","data":{"appType":"claude","providerId":"p2","source":"app"},"ts":1764590000000}}
```

Events come from the services themselves, so a change made in the window, the tray, the proxy (failover), the CLI or another API client is seen alike, typically within a few milliseconds. Payloads never contain secrets. A subscriber that falls more than 256 events behind gets `events.lagged` and should re-read what it shows. Clients that never subscribe (protocol 1) never receive notifications.

## Compatibility

Protocol 2 only adds methods, parameters, result fields and the notification message. Protocol 1 methods, their parameters and result fields are unchanged, so protocol 1 clients keep working. Clients should ignore unknown result fields and unknown events.

## Methods

<!-- BEGIN GENERATED (do not edit; see src-tauri/src/local_api/spec.rs) -->
Protocol version **2** (clients of version 1 keep working).

| Method | Since | Changes data | CLI |
|---|---|---|---|
| [`app.info`](#appinfo) | v1 | no | `status` |
| [`apps.list`](#appslist) | v1 | no | `list [APP]` |
| [`providers.list`](#providerslist) | v1 | no | `list [APP]` |
| [`providers.switch`](#providersswitch) | v1 | yes | `switch <APP> <PROVIDER>` |
| [`profiles.list`](#profileslist) | v1 | no | `profile list` |
| [`profiles.activate`](#profilesactivate) | v1 | yes | `profile activate <PROJECT>` |
| [`proxy.status`](#proxystatus) | v1 | no | `proxy status` |
| [`usage.today`](#usagetoday) | v1 | no | `usage today [APP]` |
| [`proxy.start`](#proxystart) | v2 | yes | `proxy start` |
| [`proxy.stop`](#proxystop) | v2 | yes | `proxy stop [--restore]` |
| [`mcp.list`](#mcplist) | v2 | no | `mcp list` |
| [`mcp.toggle`](#mcptoggle) | v2 | yes | `mcp enable\|disable <SERVER> <APP>` |
| [`prompts.list`](#promptslist) | v2 | no | `prompts list <APP>` |
| [`prompts.enable`](#promptsenable) | v2 | yes | `prompts enable\|disable <APP> <PROMPT>` |
| [`budgets.list`](#budgetslist) | v2 | no | `budgets` |
| [`budgets.save`](#budgetssave) | v2 | yes | `budgets save <FILE>` |
| [`sessions.cost`](#sessionscost) | v2 | no | `session cost <SESSION>` |
| [`pins.list`](#pinslist) | v2 | no | `pin list [--dir DIR]` |
| [`pins.set`](#pinsset) | v2 | yes | `pin set <APP> <PROVIDER> [--dir DIR]` |
| [`pins.remove`](#pinsremove) | v2 | yes | `pin remove <APP> [--dir DIR]` |
| [`events.subscribe`](#eventssubscribe) | v2 | no | `events [EVENT...] [--count N]` |
| [`events.unsubscribe`](#eventsunsubscribe) | v2 | no | `events [EVENT...] [--count N]` |

### `app.info`

Version, protocol, data folder and the method / event lists.

Params: none.

Result: `{ version, protocol, minProtocol, portable, dataDir, methods: [{ name, mutation, since }], events: [name] }`

CLI: `cc-switch-cli status`

### `apps.list`

Supported apps.

Params: none.

Result: `[{ id, additive }]`

CLI: `cc-switch-cli list [APP]`

### `providers.list`

Providers of one app (ids, names and categories only).

| Param | Type | Required | |
|---|---|---|---|
| `app` | `claude` \| `claude-desktop` \| `codex` \| `gemini` \| `grokbuild` \| `opencode` \| `openclaw` \| `hermes` | yes | App id |

Result: `{ app, current, providers: [{ id, name, category, current }] }`

CLI: `cc-switch-cli list [APP]`

### `providers.switch`

Switch an app's current provider, like the tray.

| Param | Type | Required | |
|---|---|---|---|
| `app` | `claude` \| `claude-desktop` \| `codex` \| `gemini` \| `grokbuild` \| `opencode` \| `openclaw` \| `hermes` | yes | App id |
| `provider` | string | yes | Provider id or name (case-insensitive) |

Result: `{ app, providerId, providerName, warnings: [string] }`

Errors: `switch.official_blocked_by_proxy`

CLI: `cc-switch-cli switch <APP> <PROVIDER>`

### `profiles.list`

Projects and the active one per scope.

Params: none.

Result: `{ current: { <scope>: id | null }, profiles: [{ id, name }] }`

CLI: `cc-switch-cli profile list`

### `profiles.activate`

Activate a project.

| Param | Type | Required | |
|---|---|---|---|
| `profile` | string | yes | Project id or name |
| `scope` | `claude` \| `codex` \| `claude-desktop` | no | Project scope (default `claude`) |
| `cwd` | string | no | Folder the activation comes from (project variables, CA-13) |

Result: `{ profileId, profileName, scope, warnings: [string] }`

CLI: `cc-switch-cli profile activate <PROJECT>`

### `proxy.status`

Local proxy state and per-app takeover flags.

Params: none.

Result: proxy status (`running`, `address`, `port`, counters, …) plus `takeover: { <app>: { enabled, autoFailover } }`

CLI: `cc-switch-cli proxy status`

### `usage.today`

Requests, cost and tokens since local midnight.

| Param | Type | Required | |
|---|---|---|---|
| `app` | `claude` \| `claude-desktop` \| `codex` \| `gemini` \| `grokbuild` \| `opencode` \| `openclaw` \| `hermes` | no | Only this app |

Result: `{ totalRequests, totalCost, totalInputTokens, totalOutputTokens, totalCacheReadTokens, …, since, app }`

CLI: `cc-switch-cli usage today [APP]`

### `proxy.start`

Start the local proxy (no takeover change).

Params: none.

Result: `{ address, port, startedAt }`

Errors: `MESSAGE`

CLI: `cc-switch-cli proxy start`

### `proxy.stop`

Stop the local proxy. Refused while an app is taken over, unless `restore` also restores the live configs.

| Param | Type | Required | |
|---|---|---|---|
| `restore` | boolean | no | End every takeover and restore the live configs first |

Result: `{ stopped: true, restored }`

Errors: `local_api.proxy_takeover_active`, `MESSAGE`

CLI: `cc-switch-cli proxy stop [--restore]`

### `mcp.list`

MCP servers and the apps each is enabled for. Server specs (commands, URLs, env, headers) are never returned.

Params: none.

Result: `{ servers: [{ id, name, description, transport, tags, apps: { <app>: bool } }] }`

CLI: `cc-switch-cli mcp list`

### `mcp.toggle`

Enable or disable an MCP server for one app (writes the app's MCP config).

| Param | Type | Required | |
|---|---|---|---|
| `server` | string | yes | Server id or name |
| `app` | `claude` \| `claude-desktop` \| `codex` \| `gemini` \| `grokbuild` \| `opencode` \| `openclaw` \| `hermes` | yes | App id |
| `enabled` | boolean | yes | Enable (`true`) or disable |

Result: `{ serverId, serverName, app, enabled }`

Errors: `mcp.claude_desktop_stdio_only`

CLI: `cc-switch-cli mcp enable|disable <SERVER> <APP>`

### `prompts.list`

Prompts of an app (without their text).

| Param | Type | Required | |
|---|---|---|---|
| `app` | `claude` \| `claude-desktop` \| `codex` \| `gemini` \| `grokbuild` \| `opencode` \| `openclaw` \| `hermes` | yes | App id |

Result: `{ app, compose, prompts: [{ id, name, description, enabled, ownerApp }] }`

CLI: `cc-switch-cli prompts list <APP>`

### `prompts.enable`

Enable a prompt (the only one, unless composition is on) or disable it.

| Param | Type | Required | |
|---|---|---|---|
| `app` | `claude` \| `claude-desktop` \| `codex` \| `gemini` \| `grokbuild` \| `opencode` \| `openclaw` \| `hermes` | yes | App id |
| `prompt` | string | yes | Prompt id or name |
| `enabled` | boolean | no | Default `true` |

Result: `{ app, promptId, promptName, enabled, compose }`

Errors: `prompt.unknown_variables`

CLI: `cc-switch-cli prompts enable|disable <APP> <PROMPT>`

### `budgets.list`

Budgets with their spend in the current period (OB-01).

Params: none.

Result: `{ budgets: [{ budget, spentUsd, remainingUsd, percent, periodKey, exceeded, sessionId?, lockedByTeam }] }`

CLI: `cc-switch-cli budgets`

### `budgets.save`

Replace the whole budget list. Budgets locked by a team policy (CL-02) cannot be changed or removed.

| Param | Type | Required | |
|---|---|---|---|
| `budgets` | object[] | yes | The complete list of budgets, as `budgets.list` returns them under `budget` |

Result: Same as `budgets.list`

Errors: `team.policy_locked`

CLI: `cc-switch-cli budgets save <FILE>`

### `sessions.cost`

Requests, tokens and cost logged for one session id.

| Param | Type | Required | |
|---|---|---|---|
| `sessionId` | string | yes | Client session id (e.g. Claude Code's) |

Result: `{ sessionId, requests, inputTokens, outputTokens, cacheReadTokens, totalCostUsd (decimal string), providers: [id], firstTs, lastTs }`

CLI: `cc-switch-cli session cost <SESSION>`

### `pins.list`

Providers pinned in a project folder's `.cc-switch.toml` (AG-01).

| Param | Type | Required | |
|---|---|---|---|
| `dir` | string | yes | Project folder |

Result: `{ dir, pins: [{ app, provider, mode?, files }] }`

Errors: `project_pin.project_missing`

CLI: `cc-switch-cli pin list [--dir DIR]`

### `pins.set`

Pin a provider for a project folder without switching globally.

| Param | Type | Required | |
|---|---|---|---|
| `dir` | string | yes | Project folder |
| `app` | `claude` \| `codex` \| `gemini` | yes | App id |
| `provider` | string | yes | Provider id or name |

Result: `{ dir, app, provider, mode, files, warnings, hint? }`

Errors: `project_pin.unsupported_app`, `project_pin.project_missing`

CLI: `cc-switch-cli pin set <APP> <PROVIDER> [--dir DIR]`

### `pins.remove`

Remove a project pin and exactly what it wrote.

| Param | Type | Required | |
|---|---|---|---|
| `dir` | string | yes | Project folder |
| `app` | `claude` \| `codex` \| `gemini` | yes | App id |

Result: `{ dir, app, removed: true }`

Errors: `project_pin.unsupported_app`, `project_pin.project_missing`

CLI: `cc-switch-cli pin remove <APP> [--dir DIR]`

### `events.subscribe`

Receive events on this connection as JSON-RPC notifications. Calling it again replaces the filter. Only over the socket (not in the CLI's database mode).

| Param | Type | Required | |
|---|---|---|---|
| `events` | string[] | no | Event names (default: all) |

Result: `{ subscribed: [name] }`

Errors: `local_api.events_need_app`

CLI: `cc-switch-cli events [EVENT...] [--count N]`

### `events.unsubscribe`

Stop notifications on this connection.

Params: none.

Result: `{ subscribed: [] }`

Errors: `local_api.events_need_app`

CLI: `cc-switch-cli events [EVENT...] [--count N]`

### Events

| Event | When | `data` |
|---|---|---|
| `provider-switched` | An app's current provider changed (window, tray, API, CLI, project activation or failover). | `{ appType, providerId, source: "app" | "failover" }` |
| `profile-applied` | A project was activated. | `{ profileId, scope }` |
| `usage-log-recorded` | New usage rows were logged (coalesced over 200 ms); re-read `usage.today` / `budgets.list`. | `{}` |
| `budget-threshold` | A budget crossed one of its thresholds (OB-01). | `{ budgetId, budgetName, threshold, percent, spentUsd, amountUsd, period, sessionId, action }` |
| `limit-reached` | A provider spend limit was reached. | `{ app, … }` (the activity event's payload) |
| `proxy-state-changed` | The proxy started, stopped or changed takeover (coalesced over 200 ms). | `{}` |
| `mcp-toggled` | An MCP server was enabled or disabled for an app. | `{ serverId, app, enabled }` |
| `prompt-changed` | A prompt was enabled or disabled. | `{ app, promptId, enabled }` |
| `events.lagged` | The subscriber fell behind and missed events; re-read what it shows. | `{ missed }` |
<!-- END GENERATED -->
