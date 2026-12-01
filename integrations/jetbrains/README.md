# CC Switch for JetBrains IDEs

Shows the current [CC Switch](https://github.com/farion1231/cc-switch) provider of Claude Code, Codex, Gemini CLI (or any app you choose) and today's spend in the status bar of IntelliJ IDEA, PyCharm, WebStorm, GoLand and the other IntelliJ-based IDEs (2025.1 or newer), switches providers from a popup and pins a provider per project.

## Requirements

* CC Switch 3.17 or newer, running (it serves the local automation API), **or**
* [`cc-switch-cli`](../../docs/user-manual/en/7-automation/7.1-cli.md) on your `PATH` (used when the API token is kept in the OS keychain, or when the app is closed).

## Use

* The status bar shows e.g. `Claude: DeepSeek · Codex: OpenAI · $1.23 today`. Hover for details, including providers pinned for this project.
* Click it (or **Tools | CC Switch | Switch Provider…**) → pick the app → pick the provider. The CC Switch window and tray update at once.
* **Tools | CC Switch | Pin Provider for This Project…** writes `[provider]` in the project's `.cc-switch.toml` (AG-01) without switching the global provider; `cc-switch-cli run` and CC Switch apply it for this project. The file holds names only and is safe to commit; other tables and comments are kept, and the edit is undoable.
* **Tools | CC Switch | Refresh Status** refreshes immediately.

## Settings

**Settings | Tools | CC Switch**: apps (default `claude, codex, gemini`), data folder (empty = `~/.cc-switch`, set it for portable mode), `cc-switch-cli` path, refresh interval (30 s) and whether to show today's spend.

## Security

Same model as the [VS Code extension](../vscode/README.md#security): the plugin connects to the local socket / named pipe that only your user can open, authenticates with the token from `local-api.json` for each connection and never stores or logs it; with the token in the keychain it runs `cc-switch-cli` instead. Provider lists carry ids, names and categories only, never API keys.

## Layout

| Folder | |
|---|---|
| `core/` | IDE-independent Kotlin: JSON-RPC client, CLI fallback, discovery, `.cc-switch.toml` editing, texts. Unit tests need only Maven Central. |
| `plugin/` | IntelliJ Platform plugin (status bar widget, actions, settings). Compiles `core/` sources in. |

## Develop

Requires JDK 21 and Gradle 8.14 (CI uses `gradle/actions/setup-gradle`; no wrapper jar is committed).

```bash
cd integrations/jetbrains/core && gradle test            # core unit tests
cd ../plugin
gradle test                # platform tests (headless IDE, plugin.xml loaded)
gradle runIde              # sandbox IDE with the plugin
gradle smokeIde            # start an IDE, check registrations, write build/smoke/result.txt, exit
gradle verifyPlugin        # plugin verifier against `verifierIdeVersions`
gradle buildPlugin         # build/distributions/cc-switch-jetbrains-<version>.zip
```

`.github/workflows/jetbrains.yml` runs all of these on changes under `integrations/jetbrains/`.

## Publishing (owner)

Publishing needs a JetBrains Marketplace account and is not automated on push. The owner:

1. Creates the vendor and uploads the first version of the plugin (`dev.ccswitch.jetbrains`) by hand on plugins.jetbrains.com (the Marketplace requires the first upload through the web UI).
2. Creates a plugin-signing certificate (see JetBrains' "Plugin Signing" guide) and a Marketplace permanent token.
3. Adds the repository secrets `JETBRAINS_CERTIFICATE_CHAIN`, `JETBRAINS_PRIVATE_KEY`, `JETBRAINS_PRIVATE_KEY_PASSWORD` and `JETBRAINS_MARKETPLACE_TOKEN` to a `jetbrains-marketplace` environment.
4. Bumps `pluginVersion` and, with each IntelliJ release, `verifierIdeVersions` in `plugin/gradle.properties`, then runs the **JetBrains Plugin** workflow with `publish` checked.

This package is separate from the CC Switch app: it is not part of the root pnpm workspace, typecheck, lint or Cargo build.
