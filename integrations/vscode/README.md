# CC Switch for VS Code

Shows the current [CC Switch](https://github.com/farion1231/cc-switch) provider of Claude Code, Codex, Gemini CLI (or any app you choose) in the status bar, and switches providers from a quick pick — without leaving the editor.

## Requirements

* CC Switch 3.17 or newer, running (it serves the local automation API), **or**
* [`cc-switch-cli`](../../docs/user-manual/en/7-automation/7.1-cli.md) on your `PATH` (used when the API token is kept in the OS keychain, or when the app is closed).

## Use

* The status bar shows e.g. `Claude: DeepSeek · Codex: OpenAI`. Hover for details.
* Click it (or run **CC Switch: Switch Provider**) → pick the app → pick the provider. The CC Switch window and tray update at once.
* **CC Switch: Refresh Status** refreshes immediately (it also refreshes every 30 s).

## Settings

| Setting | Default | |
|---|---|---|
| `ccSwitch.apps` | `["claude", "codex", "gemini"]` | Apps shown and offered for switching |
| `ccSwitch.dataDir` | `~/.cc-switch` | CC Switch data folder (set it for portable mode) |
| `ccSwitch.cliPath` | `cc-switch-cli` | CLI used as fallback |
| `ccSwitch.refreshIntervalSeconds` | `30` | Status bar refresh |

## Security

* The extension talks to CC Switch over its local socket / named pipe, which only your user account can open, and authenticates with the per-install token from `local-api.json`. The token is read for each connection and never stored, logged or sent anywhere else. When the token is kept in the OS keychain, the extension does not read the keychain; it runs `cc-switch-cli` instead.
* Provider lists contain ids, names and categories only. API keys never reach the extension.

## Develop

```bash
cd integrations/vscode
npm ci
npm test          # node:test unit tests (protocol client against a fake API, CLI fallback, formatting)
npm run build     # compiles to out/
npm run package   # builds a .vsix with @vscode/vsce
```

Press F5 in VS Code with this folder open to start an Extension Development Host (add a standard `launch.json` of type `extensionHost`).

This package is separate from the CC Switch app: it is not part of the root pnpm workspace, typecheck or lint.
