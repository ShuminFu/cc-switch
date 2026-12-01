# ADR-0010: Declarative, data-only plugins and apps

- **Status:** Accepted
- **Date:** 2026-11-30
- **Tickets:** PL-05, PL-06

## Context

Supporting a new CLI meant a new `AppType` variant and code in a dozen places (live-config IO, MCP target, presets, forms, proxy, tray; see `docs/dev/adding-an-app.md`). Users regularly ask for more CLIs, and third parties want to ship presets for their gateways. A plugin system could let them do that, but CC Switch writes credentials into files that other programs execute or trust, so a plugin must not be able to run code or write arbitrary files.

## Decision

1. **Plugins are data, not code.** A plugin is one JSON document in the `cc-switch-plugin` format (`schemaVersion` 1), parsed with `deny_unknown_fields` and validated by `services/declarative_apps/{spec,plugins}.rs`. It can contain an **app spec** and **provider presets** for the built-in apps. There is no script, template language or expression evaluation beyond substituting `{{apiKey}}`, `{{baseUrl}}` and `{{model}}` into string values. The optional QuickJS step from the ticket proposal was left out: the usage-script sandbox shows it can be bounded, but no app we looked at needs it, and data-only plugins are much easier to review.
2. **One engine executes every spec.** `engine.rs` knows three operations: write a provider's values at declared key paths (JSON objects or `.env` files), and read/write MCP servers in one of three shapes (`standard`, `gemini`, `typed`). Multi-file writes go through `config::apply_staged`, single writes through `atomic_write`.
3. **Declared paths are the sandbox.** Every file a spec may touch is listed up front as a `~/`-relative path. Validation rejects absolute paths, `.`/`..` components, backslashes and protected locations (`.ssh`, `.gnupg`, cloud credentials, shell start-up files, `.cc-switch`, …). At write time the path is resolved again: the file must not be a symlink and its deepest existing ancestor must canonicalize inside the home directory. Writes reference files by id, so the engine cannot be pointed at an undeclared file.
4. **Plugins are opt-in.** Plugins are read from `<data>/plugins/*.json` or `<data>/plugins/*/plugin.json` (symlinks ignored, 64 files, 256 KB each) and stay inactive until the user enables them in Settings → Advanced → Extensions, which shows the files each plugin may write. Invalid plugins are listed with their error and cannot be enabled.
5. **Built-in declarative apps use the same format.** Qwen Code and Crush (PL-06) are declared as spec documents in `app_adapter.rs`, next to the `AppType` registry, so the format is exercised by first-party apps and covered by the same tests (validation, switch, FEAT-11-style MCP round trip).
6. **State lives in the `settings` table** (`declarative_app.<id>`: providers, current provider, synced MCP server ids; `plugins_enabled`). No schema migration is needed.

## Consequences

* Adding a CLI whose configuration is "some keys in a JSON or .env file plus an MCP object" is a data change. A sample plugin (`docs/plugins/examples/acme-cli.json`) adds a fictional app with providers and MCP without Rust changes.
* Declarative apps get providers and MCP only. Proxy takeover, failover, usage tracking, sessions, skills and prompts still need a full `AppType` integration. (Since ADR-0020 a spec may declare a `proxy` section: its provider can be routed through the proxy's passthrough route with usage tracking. Since ADR-0022 a spec may declare `promptFile`, `skillsDir` and `sessions`.)
* API keys of declarative providers (any secret-looking field such as `apiKey`) are moved to the system keychain when secure storage is on, like other provider secrets (SR-01); older plaintext state is migrated on first read, and keychain entries of deleted providers are removed.
* Catalog-distributed plugins would need a signature check like the catalog (ADR-0003); only local plugins are supported for now. (Done in ADR-0022.)
* Usage-script templates are not a plugin kind yet; they can be added as another optional, data-only section. (Done in ADR-0022: `usageScripts`.)

## Alternatives considered

* **QuickJS plugins** (ticket proposal): flexible, but every plugin becomes code to audit, and a hook that computes file paths or contents defeats the declared-path sandbox.
* **New `AppType` per CLI**: full feature set, but ~4,000 lines per app (Grok Build) and no way for users to add their own.
* **JSON Schema validation with a crate**: a published schema (`docs/plugins/plugin.schema.json`) documents the format for authors, but validation stays in Rust (serde + explicit checks) so the security rules (paths, ids, placeholders) are enforced in one place.
