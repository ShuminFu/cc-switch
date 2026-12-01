# Secure storage (OS keychain)

FEAT-06 moves CC Switch's **own** secrets out of `cc-switch.db` and `settings.json` and into the OS keychain:

| Platform | Backend |
|---|---|
| macOS | Keychain (`apple-native`) |
| Windows | Credential Manager (`windows-native`) |
| Linux | Secret Service over D-Bus (GNOME Keyring, KWallet...) |

Live CLI config files (`~/.claude/settings.json`, `~/.codex/auth.json`, ...) still contain plaintext keys, because the CLIs read them.

## How it works

* `src-tauri/src/secrets.rs` probes the keychain once at startup (`init_from_settings_file`, called first in `run()`).
* On write, JSON string values whose key looks secret (`*api_key*`, `*apikey*`, `*secret*`, `*password*`, `*token`; `-` counts as `_`) are stored in the keychain under the service `cc-switch`. The value in the store is replaced with `ccs-secret:v1:<account>`:
  * providers' `settings_config`, with account `provider/<app>/<id>/<json.path>`;
  * universal providers, under `universal_providers/...`;
  * `settings.json`: `webdavSync.password`, `s3Sync.secretAccessKey` and `syncPassphrase`;
  * secrets **inside TOML strings** of a provider config (SR-01), e.g. Codex `settings_config.config`: `experimental_bearer_token`, `http_headers.Authorization`. The TOML is edited in place (comments and layout kept) and the account is `provider/<app>/<id>/<json.path>#<toml.path>`;
  * usage-script credentials in provider `meta` (`usage_script.apiKey`, `usage_script.accessToken`), account `provider/<app>/<id>/meta.usage_script/...`. Other `meta` keys are left alone (`apiKeyField` names a field, it is not a secret);
  * whole-value secrets in the `settings` table: `proxy_remote_access_token` and `claude_desktop_gateway_token` (account `settings/<key>`), and the usage webhook signing secret, URL (`usage/webhook-url`: Slack / Discord / ntfy URLs carry their credential) and Telegram bot / ntfy access token (`usage/webhook-token`, OB-10). The UI only gets a masked URL (`urlPreview`);
  * MCP servers (EX-01): secret-looking values in a server's `env`, `headers` and `http_headers` (same key rule), account `mcp/<server id>/<section>.<key>`. Other fields (`args`, `url`, ...) are left alone. Live configs, health checks and tool listing get the resolved values; team bundles blank them (and keep the member's own value on apply); git export keeps references. The migration runs with `PRAGMA secure_delete` and truncates the WAL afterwards, so the replaced plaintext does not stay in the database files (`mcp_secrets_leave_the_database_file` greps the files);
  * MCP OAuth tokens (EX-04): the `settings` document `mcp_oauth.<server id>` (`accessToken`, `refreshToken`, `clientSecret`), account `mcp_oauth.<server id>/...`. Used only by health checks / tool listing (`services/mcp_oauth.rs`);
  * managed-auth OAuth tokens (`copilot_auth.json`, `codex_oauth_auth.json` in the app config dir), under `managed_auth/copilot/...` and `managed_auth/codex_oauth/...`. A file written by an older version is rewritten with references the first time it is loaded.
* `Authorization` / `Proxy-Authorization` keys count as secret too.
* On read, the DAO and settings layers resolve references, so the rest of the app sees plaintext. Values are cached in memory after the first keychain read.
* On first launch with a keychain, a background pass (`Database::protect_all_secrets`) migrates existing plaintext. Imports run the same pass on the imported data.
* Exports and sync payloads resolve references, so they stay portable. Users can export **without** secrets (a checkbox in Import/Export), and sync can be end-to-end encrypted (FEAT-07).
* If a reference can't be resolved (missing entry, locked keychain), the reference string itself is kept, so a later save never wipes the stored secret.

## Audit

`database::secrets_pass::tests::fixture_scan_finds_no_plaintext_secrets_after_migration` builds a database the way an older version wrote it (every secret in plaintext, including the cases above), runs the migration and scans every text column of every table, plus a `settings.json` written by the settings store and the "export without secrets" dump, for common key shapes (`sk-…`, `ghp_…`, JWTs, `AIza…`, `whsec_…`, `Bearer …`). Add new secret locations to that fixture.

## Fallback

When no keychain works, for example on a headless Linux server with no Secret Service, secrets stay in plaintext. Settings → Advanced → Data then shows the reason. This path is covered by `database::secrets_pass::tests::headless_linux_fallback_keeps_plaintext`.

## Downgrading

Older versions don't understand `ccs-secret:v1:` references. Before downgrading:

1. Go to Settings → Advanced → Data and turn off **Store secrets in the system keychain**. This runs `set_secure_storage(false)`, which calls `Database::reveal_all_secrets` and rewrites `settings.json` with plaintext.
2. Install the older version.

If you have already downgraded without doing that: reinstall the current version, turn the option off, then downgrade again. Or export without the option enabled (exports always contain plaintext unless "Include API keys" is unchecked) and import the export into the older version.

The keychain entries are left in place, under service `cc-switch`. Remove them with the OS keychain tool if you want.
