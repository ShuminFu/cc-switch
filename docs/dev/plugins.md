# Declarative apps and plugins (PL-05 / PL-06)

Design and security rules: [ADR-0010](../adr/0010-declarative-plugins.md). Code: `src-tauri/src/services/declarative_apps/` (`spec.rs` validation, `engine.rs` file IO, `plugins.rs` loading). JSON Schema for authors: [`docs/plugins/plugin.schema.json`](../plugins/plugin.schema.json). Samples: [`docs/plugins/examples/acme-cli.json`](../plugins/examples/acme-cli.json) (app + presets), [`acme-usage.json`](../plugins/examples/acme-usage.json) (usage-script template). Signed catalog plugins: [ADR-0022](../adr/0022-signed-catalog-plugins-and-declarative-extras.md).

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
  },
  "usageScripts": [            // optional (CA-20): usage-script templates
    { "id": "acme-balance", "name": "Acme balance", "timeout": 10,
      "code": "({ request: { url: \"{{baseUrl}}/balance\", … }, extractor: function (r) { … } })" }
  ]
}
```

A plugin must add at least one of `app`, `presets` or `usageScripts`. Usage-script templates of enabled plugins appear (with a puzzle icon) in the template picker of the usage-script editor; picking one copies its code into the editor as a custom script, so it runs in the same QuickJS sandbox and with the same limits as a hand-written script. Disabling the plugin removes the template from the picker; scripts already saved on a provider stay as they are.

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
| `promptFile` | CA-21: `~/`-relative Markdown file (e.g. `~/.qwen/QWEN.md`). Prompts of the built-in apps can be shared with the app (Prompts → edit → *Also write to*); enabled shared prompts are written between CC Switch's markers (AG-13), text outside them is kept |
| `skillsDir` | CA-21: `~/`-relative folder (e.g. `~/.qwen/skills`). Skills picked on the app's card are synced into it (symlink or copy, as for built-in apps). A folder that exists and was not written by CC Switch is never replaced; deselecting removes only CC Switch's link or unchanged copy |
| `sessions` | CA-22: `{ glob, role, text, timestamp?, sessionId? }`. `glob` is `~/`-relative (`*` within a name, a `**` segment for any depth; the first folder must be literal) and names JSON Lines files, one file per session; the other keys are dotted field paths (a numeric segment indexes an array). The sessions are listed, searched (UX-11) and exported like built-in sessions; lines that are not JSON objects are skipped and counted (shown in the session header), lines without role or text are ignored. Read-only: CC Switch does not delete these files. Symlinks are not followed |
| `proxy` | `{ protocol, baseUrlField }` (CA-18, ADR-0020): the app can be routed through the local proxy. `protocol` is `openai`, `anthropic` or `gemini`; `baseUrlField` names the declared field holding the base URL (it must be used by a write). While the app is taken over (More apps → *Route through the local proxy*), that field is written as `http://127.0.0.1:<port>/x/<app-id>/<provider-id>` and requests are logged with `app_type = <app-id>`. Only declare it for CLIs that append the API path to the base URL (Goose joins URLs, so it has none) |

## Rules enforced by the loader

* Unknown keys anywhere are errors (`deny_unknown_fields`).
* Paths: `~/` prefix, no `.`/`..`, no backslashes, not under `.ssh`, `.gnupg`, `.aws`, `.azure`, `.kube`, `.docker`, `.netrc`, `.git-credentials`, `.cc-switch`, shell start-up files, `.config/fish`, `.config/gh`, `.config/gcloud`, `Library/Keychains`. At write time the file must not be a symlink and must resolve inside the home directory.
* Writes and the MCP target must reference declared files; placeholders must reference declared fields; env files take string values only; MCP lives in a JSON file.
* Plugins: at most 64 files of 256 KB; duplicate plugin ids and invalid documents are listed with their error and cannot be enabled.
* Usage-script templates: at most 20 per plugin, ids unique, 1 byte to 64 KB of code, `timeout` 2-30 s.

## Signed catalog plugins (CA-19)

The signed catalog (`catalog.json`, ADR-0003) may carry a plugin index:

```jsonc
"plugins": [
  { "id": "acme-usage", "name": "Acme Gateway usage", "version": "1.0.0",
    "description": "…", "url": "https://…/acme-usage.json" }
]
```

**Settings → Advanced → Extensions → Plugins from the catalog** lists the entries. *Install* downloads `url` and `url + ".sig"`, verifies the signature with the release key (`catalog::verify`), checks that the document parses and has the indexed id and version, and only then writes `<data>/plugins/<id>/plugin.json` and `plugin.json.sig`. A tampered download fails with `plugin.signature_invalid` (a different plugin with `plugin.catalog_mismatch`) and nothing is written. Every scan re-verifies the stored signature, so a file edited afterwards is listed as invalid and cannot be enabled. Plugins without a signature file are local plugins: still allowed, listed as **Unsigned**. Catalog plugins are installed disabled; *Remove* deletes only folders that hold a signature file.

**Publishing (owner):** sign each plugin document with the release key, exactly as the catalog is signed — `pnpm tauri signer sign -k <release key> plugin.json` writes `plugin.json.sig` (base64 of the minisign signature) — upload both next to each other, and add the entry to `catalog.json` before signing the catalog. The tests use a throwaway key (`services/declarative_apps/fixtures/plugin-test.key.pub`); its fixture `signed-plugin.json` must stay byte-identical to `docs/plugins/examples/acme-usage.json` (re-sign both with a new throwaway key after editing the sample).

## Adding a built-in declarative app

Add a spec constant to `DECLARATIVE_APPS` in `src-tauri/src/app_adapter.rs`. The tests in `app_adapter.rs` and `services/declarative_apps/tests.rs` validate it and run the MCP round trip for every declarative app. Document the app (and any assumption about its config format) in the user manual, `2-providers/2.9-more-apps.md`, in every locale.
