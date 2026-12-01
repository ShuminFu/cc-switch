# QA-13: real clients through the token-guarded proxy

QA-13 checks that the real Claude Code, Codex and Gemini CLIs work through the
local proxy once CC Switch has taken them over:

- the CLI gets an answer (the round trip works);
- the CLI presents the install token that takeover wrote into its live config,
  and the guard accepts it;
- the upstream receives the provider key, never the proxy token;
- a request with a wrong token is rejected before it is forwarded;
- stopping takeover gives every client its provider key back.

The three CLIs are covered by `tests/e2e/real-clients.mjs`. CI runs it in
`.github/workflows/e2e.yml` (job `real-clients`). Claude Desktop is a GUI app
with no headless mode, so it is checked by hand with the steps in part 2.

## 1. The automated run (Claude Code, Codex, Gemini CLI)

### What you need

- Linux with WebKitGTK, `WebKitWebDriver` (package `webkit2gtk-driver`), Xvfb
  and D-Bus (`xvfb dbus dbus-x11`), as in the `real-clients` job.
- `tauri-driver` 2.2.0: `cargo install tauri-driver --locked --version 2.2.0`.
- The pinned CLIs from `e2e.yml` (`CLAUDE_CODE_VERSION`, `CODEX_VERSION`,
  `GEMINI_CLI_VERSION`) on `PATH`. A global install is not needed; a local
  one works:

  ```bash
  mkdir -p /tmp/qa13-clients && cd /tmp/qa13-clients
  npm init -y >/dev/null
  npm install "@anthropic-ai/claude-code@2.1.333" "@openai/codex@0.172.0" "@google/gemini-cli@0.71.1"
  export PATH="/tmp/qa13-clients/node_modules/.bin:$PATH"
  ```

  The script tests only the clients it finds on `PATH`; `--require` makes a
  missing one an error.

### Run it

```bash
pnpm install --frozen-lockfile
pnpm tauri build --debug --no-bundle          # src-tauri/target/debug/cc-switch
xvfb-run -a dbus-run-session -- node tests/e2e/real-clients.mjs --require claude,codex,gemini
```

`CC_SWITCH_APP=<path>` points at another binary; `E2E_ARTIFACTS=<dir>` moves
the report, screenshots and the tauri-driver log (default `e2e-artifacts/`).
Everything runs in a throwaway `HOME`; no real key or config of yours is read
or touched, and every request goes to the mock upstream
(`tests/e2e/mock-upstream.mjs`) on loopback.

The run prints one line per client and writes `real-clients-report.json`
with the time of every step. A passing run ends like this:

```text
✓ claude (1 upstream request(s))
✓ codex (1 upstream request(s))
✓ gemini (1 upstream request(s))
```

### Where each client keeps its key

The script reads the key from where the app writes it, which is also where
the CLI reads it:

| Client | Live file | Key |
| --- | --- | --- |
| Claude Code | `~/.claude/settings.json` | `env.ANTHROPIC_AUTH_TOKEN` |
| Codex | `~/.codex/config.toml` | `experimental_bearer_token` of the active `[model_providers.<id>]` (an `Authorization: Bearer` entry in its `http_headers` also counts). `auth.json` is left alone: it is the user's ChatGPT login cache. |
| Gemini CLI | `~/.gemini/.env` | `GEMINI_API_KEY` (with `GOOGLE_GEMINI_BASE_URL`) |

Gemini CLI reads `~/.gemini/.env` **only in a trusted folder**. Folder trust is
on by default in current Gemini CLI releases, and an untrusted headless run
(`gemini -p ...`) ignores that file and fails with "When using Gemini API, you
must specify the GEMINI_API_KEY environment variable". A user answers the trust
prompt once per folder; the script does the same by writing
`~/.gemini/trustedFolders.json` for its work directory. If a user reports that
error after switching providers, ask them to trust the folder (or run
`gemini` there interactively once). Without trust, Gemini CLI also falls back
to the OS keychain, which on a desktop without a keyring opens a keyring
prompt and hangs a headless run.

### When it fails

- `required clients not on PATH`: install the pinned CLIs (above).
- `app binary not found`: build first, or set `CC_SWITCH_APP`.
- A client step fails: the assertion message carries the CLI's exit code,
  stdout and the last 4 KB of stderr; `real-clients-tauri-driver.log` has the
  app's log.

## 2. Claude Desktop (manual, macOS and Windows)

CC Switch does not write Claude Desktop's 3P configuration on Linux (see
[2.6 Claude Desktop](../user-manual/en/2-providers/2.6-claude-desktop.md)).
Run this on macOS and on Windows before closing a release that touches the
proxy, the token guard or Claude Desktop routing. Use a test account; nothing
below needs a real provider key.

### Setup

1. Quit Claude Desktop and CC Switch. Back up the Claude Desktop config library
   (macOS: `~/Library/Application Support/Claude/configLibrary/`, Windows:
   `%APPDATA%\Claude\configLibrary\`) and `~/.cc-switch/`.
2. Start the mock upstream from a checkout and note the port it prints:

   ```bash
   node tests/e2e/mock-upstream.mjs 18080
   ```

3. Start CC Switch. Settings → Routing → Local Routing → enable **Show
   Routing Toggle on Main Page**.

### A. Model mapping mode (through the proxy)

1. Under **Claude Desktop**, add a custom provider: endpoint
   `http://127.0.0.1:18080`, API key `sk-qa13-desktop-upstream`, **Needs model
   mapping** on, and map Sonnet to `gpt-mock` (any name works with the mock).
2. Enable it, turn on Claude Desktop local routing, then fully quit and reopen
   Claude Desktop.
3. Expected: Claude Desktop's model picker shows the mapped Sonnet route. Send
   "Reply with the single word OK." The answer contains `MOCK_UPSTREAM_OK`.
4. Open `http://127.0.0.1:18080/__requests`. Expected: the last request
   carries `sk-qa13-desktop-upstream`, and no header contains the CC Switch
   gateway token or `PROXY_MANAGED`.
5. Find the gateway token: it is `inferenceGatewayApiKey` in the profile
   CC Switch wrote into the config library. Send a request with a wrong token:

   ```bash
   curl -s -o /dev/null -w '%{http_code}\n' -X POST \
     http://127.0.0.1:15721/claude-desktop/v1/messages \
     -H 'content-type: application/json' -H 'x-api-key: not-the-token' \
     -d '{"model":"x","max_tokens":1,"messages":[]}'
   ```

   Expected: `401`, and `/__requests` shows no new request.

### B. Direct mode

1. Add a second provider with **Needs model mapping** off, endpoint
   `http://127.0.0.1:18080`, key `sk-qa13-desktop-direct`, and a manual model
   `claude-sonnet-4-5`.
2. Enable it, fully quit and reopen Claude Desktop, send the same prompt.
3. Expected: the answer contains `MOCK_UPSTREAM_OK`; `/__requests` shows the
   request with `sk-qa13-desktop-direct`; CC Switch's routing can be off.

### C. Restore

1. Switch back to **Claude Desktop Official** (or turn local routing off),
   quit and reopen Claude Desktop.
2. Expected: Claude Desktop uses its own sign-in again; the CC Switch-managed
   profile is no longer the active one in the config library.
3. Restore the backups from Setup step 1 if anything else changed.

Record the OS and versions (CC Switch, Claude Desktop) and the result of A, B
and C in the release checklist.
