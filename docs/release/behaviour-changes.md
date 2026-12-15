# Behaviour changes and rollback paths

Release notes for changes that users could mistake for regressions. Review this page before every
pre-release and release (RELEASING.md, step 2) and copy the relevant entries into the Upgrade Notes
of `docs/release-notes/<tag>-<lang>.md` and the CHANGELOG. A pull request that flips a
user-visible default adds its row here, with a rollback, in the same pull request.

## Defaults changed by PR #1 (CCS-024)

Commit links are the original PR #1 commits (all reachable from the integration branch).

| Change | What users notice | Release note | Rollback |
| --- | --- | --- | --- |
| Device-local settings keys (DB-28, `8f74cb888`) | On two synced devices the local proxy access token, the global proxy URL, project bindings, usage and stream-check retention, the pricing seed version and `current_profile_id_*` / `profile_baseline_*` stop propagating. For v3.17 users only the global proxy URL, retention and the current profile change; the token and project bindings are new | "Sync now carries only shared data. Device-specific settings stay on each device; set them once per device." The sync panel shows this as a one-time notice | Set the value on each device. There is no switch back: these keys describe one machine and syncing them broke the other device |
| `proxy_config` device columns (DB-28) | The proxy's on/off state, listen address and port and the takeover flag are never taken from a sync download or a restored backup | "Downloading a sync snapshot or restoring a backup no longer turns the proxy on or moves it to another port" | Set the proxy address and port in the Proxy panel on each device |
| Restore keeps usage history (DB-42, `087f389f6`) | Restoring an older backup no longer rolls usage statistics back | "Restore keeps this device's usage history by default" | Untick "Keep usage history" in the restore dialog to roll usage back with the backup |
| Access token for non-local proxy clients (SEC-01, `08bd5242c`) | LAN clients and clients that reach the proxy through a non-loopback address get `401` | "Clients on other devices must send the proxy access token"; the Proxy panel shows the token whenever the listen address is not loopback | Send the token (`Authorization: Bearer`, `x-api-key`, `x-goog-api-key`); or listen on `127.0.0.1`. Docker, Podman and Lima clients on this machine using `host.docker.internal`, `gateway.docker.internal`, `host.containers.internal` or `host.lima.internal` need no token |
| Config directories follow `CODEX_HOME`, `CLAUDE_CONFIG_DIR`, `GEMINI_CLI_HOME`, `XDG_CONFIG_HOME` (CFG-12, `01b4f40b5`) | Users who set these variables see CC Switch read and write the directory the CLI uses, not the default one | "CC Switch now uses the same config directory as the CLI when its environment variable is set" | Set the directory explicitly in Settings > Directories (an override wins over the variable), or unset the variable |
| Deep links need explicit opt-in (SEC-02/SEC-03, `3bfdeb7ff`) | A deep link no longer switches the current provider, enables MCP servers or turns on usage scripts by itself | "Deep links import disabled by default; switch or enable after the import" | Enable or switch the imported item after the import |
| rustls instead of native-tls/OpenSSL (CI-14, `269d35902`, `126bd5c96`) | Corporate TLS interception CAs that were only in an OpenSSL bundle (not the OS store) are no longer trusted | "HTTPS uses rustls with the OS root store" | Install the CA in the OS trust store, or point `CC_SWITCH_EXTRA_CA_FILE` at a PEM bundle (or put it at `~/.cc-switch/extra-ca.pem`) |
| Narrower CSP and capabilities (CI-39/CMD-03, `c98de1441`) | Remote images other than GitHub avatars no longer load in the window | "The app window only loads local content" | None needed; report a missing icon as a bug |
| YAML via serde_norway (CI-15, `25426f19b`) | Hermes/OpenClaw YAML written by CC Switch may quote or indent scalars slightly differently | "YAML files may be re-formatted on save; values are unchanged" | None needed; values round-trip |
| Flatpak: explicit directory grants (SEC-19, `509685a1e`) | The Flatpak build no longer sees the whole home directory; custom config directories outside the granted list are invisible | "The Flatpak only accesses the tool directories it manages" | `flatpak override --user --filesystem=~/my-dir com.ccswitch.desktop`, or `--filesystem=home` for the old behaviour (flatpak/README.md) |
| Sync credentials in the OS keychain (CMD-04/SEC-06) | `settings.json` no longer holds the WebDAV password, S3 secret or sync passphrase; builds without keychain support read them as empty | "Sync credentials move into the OS keychain" | Settings > Sync > "Export sync credentials to settings.json" before switching builds (writes them back in plaintext until the next restart) |
| Fork release channel (CCS-013) | Fork builds no longer offer upstream releases; in-app updates and the remote preset catalog are off until the fork keys are set | See the section below | Download releases from the fork's releases page |

## Switching between fork and upstream builds (CCS-013)

This fork and upstream (farion1231/cc-switch) are separate release channels.

- **Updates stay in the channel you installed.** Fork builds trust only the fork's updater key and
  only read the fork's `latest.json`; they never offer upstream's releases, and upstream builds
  never offer the fork's. Until the fork's updater key is set (see
  [key-management.md](../security/key-management.md#fork-release-channel-ccs-013)), in-app updates
  in fork builds are off and the update check points to the fork's releases page.
- **Fork to upstream (downgrade).** Upstream supports database schema 18; this fork writes a newer
  schema, so upstream opens the "database too new" screen. Restore a backup made before the fork
  was installed (Settings > Backup, or `~/.cc-switch/backups/`), or keep using the fork.
  Upstream reads WebDAV/S3 passwords and the sync passphrase from `settings.json`, where the fork
  keeps them blank when they are in the OS keychain: before switching, use Settings > Sync >
  "Export credentials to settings.json" (CCS-024), or re-enter the secrets in upstream.
- **Upstream to fork.** The fork migrates the database forward on first start (after a backup)
  and moves sync credentials into the OS keychain.
- **Unknown settings are kept.** Fork builds keep `settings.json` keys they do not know (written by
  upstream or a newer build) across saves, so switching back and forth does not lose them.
  Upstream builds still drop the fork's keys (`passwordInKeychain`, `secretInKeychain`, ...).
- **Preset catalog.** Fork builds fetch the remote preset catalog only from the fork's releases,
  verified with the fork's catalog key. Until that key is set the fetch is off and the bundled
  catalog is used.
