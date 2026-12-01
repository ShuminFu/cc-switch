# Declarative apps and plugins (PL-05 / PL-06)

Design and security rules: [ADR-0010](../adr/0010-declarative-plugins.md). Code: `src-tauri/src/services/declarative_apps/` (`spec.rs` validation, `engine.rs` file IO, `plugins.rs` loading). JSON Schema for authors: [`docs/plugins/plugin.schema.json`](../plugins/plugin.schema.json). Sample: [`docs/plugins/examples/acme-cli.json`](../plugins/examples/acme-cli.json).

## Plugin document

```jsonc
{
  "format": "cc-switch-plugin",
  "schemaVersion": 1,
  "id": "acme-cli",            // lowercase letters, digits, '-'
  "name": "Acme CLI",
  "version": "1.0.0",
  "app": { /* app spec, optional */ },
  "presets": {                 // optional: presets for built-in apps
    "claude": [{ "name": "Acme Gateway", "settingsConfig": { "env": { "ANTHROPIC_BASE_URL": "…" } } }]
  }
}
```

Put it in `~/.cc-switch/plugins/<name>.json` (or `<name>/plugin.json`; the folder follows a custom data directory and portable mode) and enable it in **Settings → Advanced → Extensions → Plugins**. Presets of enabled plugins appear in the "Add provider" preset list of that app (they are merged into the catalog presets).

## App spec

| Key | Meaning |
|---|---|
| `id`, `name`, `homepage` | Must not clash with a built-in app id or alias |
| `files[]` | `{ id, path, windowsPath?, format }`; `path` is `~/`-relative, `format` is `json` (object, dotted key paths), `toml` / `yaml` (EX-07: same dotted key paths; TOML is edited with `toml_edit`, YAML line by line, so comments and keys CC Switch does not write are kept; YAML flow-style parents are rewritten as a whole, and an edit that would not read back as written is refused) or `env` (`KEY=VALUE` lines) |
| `provider.fields[]` | Subset of `apiKey`, `baseUrl`, `model`, each with `required` and `placeholder` |
| `provider.writes[]` | `{ file, path, value }`: on switch, `value` (any JSON; string leaves may contain `{{apiKey}}` / `{{baseUrl}}` / `{{model}}`) is written at `path`. If a referenced field is empty the key is removed instead |
| `presets[]` | `{ name, website?, values: { baseUrl?, model? } }` |
| `mcp` | `{ file, path, format }`: where the app keeps its MCP servers; `format` is `standard` (Claude Code: `command`/`args`/`env`, `type` + `url`/`headers`), `gemini` (`httpUrl` for streamable HTTP, `url` for SSE), `typed` (Crush: `type` on every entry) or `goose` (Goose `extensions`: `cmd`/`args`/`envs`, `uri` with `type` `streamable_http` / `sse`, plus `name`, `enabled`, `timeout`). The file may be JSON, TOML or YAML |
| `proxy` | `{ protocol, baseUrlField }` (CA-18, ADR-0020): the app can be routed through the local proxy. `protocol` is `openai`, `anthropic` or `gemini`; `baseUrlField` names the declared field holding the base URL (it must be used by a write). While the app is taken over (More apps → *Route through the local proxy*), that field is written as `http://127.0.0.1:<port>/x/<app-id>/<provider-id>` and requests are logged with `app_type = <app-id>`. Only declare it for CLIs that append the API path to the base URL (Goose joins URLs, so it has none) |

## Rules enforced by the loader

* Unknown keys anywhere are errors (`deny_unknown_fields`).
* Paths: `~/` prefix, no `.`/`..`, no backslashes, not under `.ssh`, `.gnupg`, `.aws`, `.azure`, `.kube`, `.docker`, `.netrc`, `.git-credentials`, `.cc-switch`, shell start-up files, `.config/fish`, `.config/gh`, `.config/gcloud`, `Library/Keychains`. At write time the file must not be a symlink and must resolve inside the home directory.
* Writes and the MCP target must reference declared files; placeholders must reference declared fields; env files take string values only; MCP lives in a JSON file.
* Plugins: at most 64 files of 256 KB; duplicate plugin ids and invalid documents are listed with their error and cannot be enabled.

## Adding a built-in declarative app

Add a spec constant to `DECLARATIVE_APPS` in `src-tauri/src/app_adapter.rs`. The tests in `app_adapter.rs` and `services/declarative_apps/tests.rs` validate it and run the MCP round trip for every declarative app. Document the app (and any assumption about its config format) in the user manual, `2-providers/2.9-more-apps.md`, in every locale.
