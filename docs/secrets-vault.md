# Secrets at rest and in sync

This page covers how CC Switch protects credentials on disk and in cloud sync, what is
already in place, and how the opt-in provider API-key vault works
(backlog items SEC-05, SEC-06, SVC-04, CMD-04, DB-02, PRODUCT-01).

## Threat model

| Threat                                                                                      | Covered by                                                                                                                                                                                                            |
| ------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Another local account reads `~/.cc-switch` (shared Linux box, permissive umask)             | Owner-only permissions (Unix)                                                                                                                                                                                         |
| A WebDAV/S3 operator, a shared or leaked bucket, or a weak NAS reads the sync snapshot      | End-to-end sync encryption (opt-in)                                                                                                                                                                                   |
| Someone tampers with the remote snapshot                                                    | AEAD authentication of every encrypted artifact and of the manifest (hashes, sequence); with encryption on, a plaintext, unauthenticated or older remote snapshot is only applied after the user confirms (CCS-036)   |
| `settings.json` is copied by a backup or dotfile sync                                       | WebDAV password, S3 secret and sync passphrase are kept in the OS keychain                                                                                                                                            |
| `copilot_auth.json` / `codex_oauth_auth.json` are copied by a backup or a synced config dir | The Copilot GitHub token and the Codex refresh token are kept in the OS keychain (CCS-038)                                                                                                                            |
| Malware running as the same user                                                            | **Not covered.** Same-user processes can read the keychain items this app can read, and the CLI configs that CC Switch writes (`~/.claude/settings.json`, `~/.codex/auth.json`, ...) hold keys in plaintext by design |

## 1. File permissions (SEC-05)

On Unix:

- `~/.cc-switch` (or the configured app config directory) is created, or tightened, to `0700`.
  The home directory itself is never changed.
- `cc-switch.db` is created `0600` before SQLite opens it; SQLite gives `-wal`/`-shm` the same
  mode. An existing database with wider permissions is tightened at startup.
- Database backups in `backups/` are created `0600`, and that directory is `0700`.
- SQL exports are written with `atomic_write_secret` (new files `0600`; an existing target
  keeps its mode).
- `settings.json`, live config files and logs were already owner-only (wave 1).

Helpers: `config::ensure_private_dir`, `config::prepare_private_file`,
`config::restrict_file_to_owner`.

**Windows:** ACLs are left as they are. Files under `%USERPROFILE%\.cc-switch` inherit the
profile's ACL, which by default grants access to the user, `SYSTEM` and Administrators only.
Exports saved elsewhere inherit the ACL of the chosen folder. Explicit DACL hardening
(`SetNamedSecurityInfoW`) is not implemented.

## 1b. OAuth tokens (CCS-038, PROV-10)

The GitHub token of each Copilot account and the ChatGPT refresh token of each Codex account
are stored in the OS keychain as `oauth/copilot/<namespace>/<account id>` and
`oauth/codex/<namespace>/<account id>` (`secrets::oauth_tokens`). The JSON stores keep an empty
token, `token_in_keychain` / `refresh_token_in_keychain: true` and a random
`keychain_namespace`, so two config directories (a config-dir override) never share or delete
each other's items. The Codex `id_token` (a JWT that can exceed the Windows 2,560-byte credential
limit) and short-lived access tokens are not vaulted.

- The keychain is written first, then the JSON without the token.
- Tokens that older versions left in the JSON are moved on the first load.
- When no keychain is available the token stays in the JSON (`0600` on Unix) and a warning is
  logged once.
- A keychain read that fails at load (locked keychain) keeps the flag and is retried before the
  token is next used; the entry is never deleted or overwritten.
- Removing an account, or signing out of all accounts, deletes its keychain items.

## 2. End-to-end sync encryption (SEC-06, SVC-04)

Opt-in, in **Settings → Sync → End-to-end encryption**. One passphrase covers both WebDAV and S3.

- **KDF:** Argon2id, 64 MiB, 3 passes, 1 lane, 16-byte random salt, 32-byte key.
- **Cipher:** XChaCha20-Poly1305 with a random 24-byte nonce for each artifact.
- **Envelope (version 1):** `"CCSENC\0" + 0x01 | nonce (24) | ciphertext + tag`. The AAD is
  the magic followed by the artifact name, so `db.sql` and `skills.zip` cannot be swapped.
- **Manifest:** every snapshot this build writes, plaintext or encrypted, has `version: 4`.
  Older manifests stay readable: `2` is the earlier plaintext format, `3` the earlier,
  unauthenticated encrypted format. An encrypted manifest also carries an `encryption` object:
  `{ scheme: "argon2id-xchacha20poly1305", version: 1, kdf: {memoryKib, iterations, parallelism}, salt, keyCheck }`.
  `keyCheck` is a sealed constant, so a wrong passphrase is reported before any artifact is
  downloaded. Artifact hashes and sizes describe the ciphertext. The remote path stays `v2/db-v6/...`.
- **Manifest authentication (CCS-036):** `manifestMac` is an XChaCha20-Poly1305 tag (empty
  message, random nonce) over `"cc-switch manifest v1\0"` and the rest of the manifest, under
  the sync key. A download checks it before trusting any artifact hash, so pairing a manifest
  with another snapshot's `db.sql`, or editing the listed hashes, fails. A bad tag is never
  overridable.
- **Anti-rollback (CCS-036):** every upload writes `sequence`, one more than the highest
  sequence the device knows of (the remote manifest's or the last one it synced). Each device
  records the sequence of its last sync and refuses a remote snapshot with a lower one.
- **Limits:** KDF parameters read from a manifest are capped (1 GiB, 16 passes, 8 lanes).
  Download size limits apply to the ciphertext, which is always at least as large as the plaintext.
- **Key cache:** the most recently derived key is kept in memory, keyed by a digest of the
  passphrase, so auto-sync does not run Argon2 on every upload.

Behaviour:

| Situation                                                          | Result                                                                                                    |
| ------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------- |
| Encryption on, upload                                              | `db.sql` and `skills.zip` are uploaded as ciphertext                                                      |
| Encryption on, but the passphrase cannot be read (keychain locked) | Upload refused (`sync.encryption.passphrase_unavailable`); nothing is sent in plaintext                   |
| Encrypted remote, no passphrase configured                         | `sync.encryption.passphrase_required`                                                                     |
| Encrypted remote, wrong passphrase, or modified data               | `sync.encryption.wrong_passphrase`                                                                        |
| Encryption on, plaintext remote (older version or an attacker)     | Preview and download refused (`sync.encryption.plaintext_remote`) until the user confirms                 |
| Encrypted remote from an earlier version (manifest `version: 3`)   | Refused (`sync.encryption.unauthenticated_manifest`) until the user confirms; the next upload upgrades it |
| Manifest tag does not verify                                       | Refused (`sync.encryption.manifest_tampered`), no override                                                |
| Remote `sequence` lower than the last one synced (replay)          | Refused (`sync.snapshot_rollback`) until the user confirms                                                |
| Encryption off, plaintext remote                                   | Downloads as before                                                                                       |
| Encryption off, encrypted remote, automatic upload                 | Refused (`sync.encryption.downgrade_refused`); a confirmed manual upload overwrites it                    |
| Older CC Switch reads a remote written by this build (any `v4`)    | Stops with "manifest protocol version is incompatible: v4", before downloading anything                   |
| Older CC Switch uploads                                            | Replaces the encrypted snapshot with plaintext. **Upgrade every device before you turn encryption on.**   |

`fetch_remote_info` reports `encrypted`, `passphraseMatches` (`null` when the remote is not
encrypted or no passphrase is set), `encryptionRequired` (encryption is on here),
`authenticated` (an encrypted version 4 manifest) and `sequence`. The download dialog warns
before a plaintext snapshot is downloaded with encryption on.

Not encrypted: the manifest itself, which holds the device name, timestamps, hashes, the
sequence and the KDF salt (it is authenticated, not hidden). The anti-rollback check of a
plaintext snapshot only stops accidental replays: without a key, anyone who can write to the
remote can also write a higher sequence. Plain `http://` endpoints are still allowed; the existing `insecureTransport` warning is
unchanged. With encryption on, only the WebDAV/S3 credentials themselves are exposed on such links.

Losing the passphrase means the remote snapshot cannot be decrypted. Local data is not affected:
set a new passphrase and upload again.

## 3. Sync credentials in the OS keychain (CMD-04)

Backend: the `keyring` crate, using macOS Keychain, Windows Credential Manager, or the
freedesktop Secret Service (GNOME Keyring / KWallet) on Linux.
Service `com.ccswitch.desktop`; accounts `sync.webdav.password`, `sync.s3.secret-access-key`,
`sync.encryption.passphrase`.

- In memory, `AppSettings` keeps the real values, so the sync code is unchanged. When the file
  is written, each secret goes to the keychain and is blanked in `settings.json`, which records
  `passwordInKeychain` / `secretInKeychain` / `passphraseInKeychain: true`.
- **Migration:** at startup, any plaintext credential found in `settings.json` is moved to the
  keychain and the file is re-saved right away.
- **Fallback:** without a usable keychain (headless Linux without Secret Service, no D-Bus
  session), the secret stays in `settings.json` (`0600` on Unix) as before, and one warning is
  logged per secret.
- **Read failure** (for example a locked keychain): the entry is marked unresolved. Saves keep
  the keychain flag and never delete the entry. The entry is read again before each sync
  (CCS-046, P1-21), so once the keychain is unlocked the next sync uses the stored credential
  without a restart; until then sync fails with an authentication error.
- Clearing a secret, or removing the WebDAV/S3 configuration, deletes the keychain entry.
- An unchanged value is never rewritten, so frequent settings saves do not touch the keychain.
- Tests never use the real keychain. Unit tests, and any process with `CC_SWITCH_TEST_HOME`
  set, use an in-memory backend. `CC_SWITCH_SECRET_BACKEND=keyring|memory|none` forces a
  backend; `none` also lets users opt out of the keychain. The real-keychain test is skipped
  when no backend exists.

Code: `src-tauri/src/secrets/{mod.rs,sync_credentials.rs}`.

## 4. Provider API-key vault (DB-02, PRODUCT-01)

Opt-in, in **Settings → Advanced → Data management → Store API keys in the system keychain**.
Off by default. The setting (`providerSecretVault` in `settings.json`) is device-local and is
never synced.

### What it does

Secret fields of every provider's `settings_config` (`*_API_KEY`, `*_AUTH_TOKEN`, `apiKey`,
`access_token`, `refresh_token`, `id_token`, `*_secret`, `password`, ...) and the `apiKey` of
universal providers are stored in the OS keychain (same backend as section 3). The database
keeps a string placeholder in their place:

```text
cc-switch-secret:v1:<app>/<provider id>/<JSON pointer>      (keychain account: provider/<ref>)
cc-switch-secret:v1:universal/<id>/apiKey
```

References are deterministic: the same provider and field map to the same reference on every
device. The JSON keeps its shape, so code that expects a string never breaks.

**Per-database namespace (CCS-046).** The keychain account is `provider/<vault id>/<ref>`, where
the vault id is a random id stored in the device-local `provider_vault_id` setting of this
database. Two databases of one OS user (a config-dir override, a restored copy in another
directory) therefore never overwrite or delete each other's entries, even with identical provider
ids. The placeholders in the rows do not contain the id, and the setting is removed from every
SQL export and sync dump and never taken from an imported file. The id is created when the vault
is first switched on. A database whose rows already reference entries of an earlier build (account
`provider/<ref>`) gets an id at the next start: the entries are copied once into the namespace
(only when every copy succeeds; a locked keychain retries on the next start). The old entries are
kept, because another database may still reference them.

The app and provider id segments are percent-encoded outside `[A-Za-z0-9._-]` (`%` included), so
the mapping is injective: ids `a/b` (`a%2Fb`) and `a_b` never share an account (CCS-033). Earlier
builds replaced every other character with `_`; a background startup step
(`provider_vault_admin::rekey_legacy_refs`) copies such entries to the new reference once and
rewrites the rows.

**A provider only resolves its own references (CCS-033).** A placeholder whose reference does not
start with the row's own `<app>/<id>/` prefix is blanked on every read, write, import and vault
migration, never resolved, and imports report it as a key to re-enter. Otherwise a deep link,
share bundle, SQL dump or sync snapshot naming `claude/default/...` would put the default
provider's real key next to an endpoint of its choosing. Deep links that carry a placeholder
anywhere are rejected (`deeplink.vault_placeholder`); share bundles blank them on read.

### Where it is wired in

| Path                                                                                         | Behaviour                                                                                                                                                                                                                                                                                                                                               |
| -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| DAO reads (`get_all_providers`, `get_provider_by_id`, `get_current_omo_provider`, universal) | `provider_vault::for_read` replaces placeholders with the real values, through a per-process cache. Live-config writers, the proxy, failover, usage scripts and the UI therefore always see real keys. A placeholder whose entry is missing stays as it is (an obviously invalid key) and a warning is logged; a foreign placeholder is blanked.        |
| DAO writes (`save_provider`, `update_provider_settings_config`, universal save)              | With the vault on, `for_storage` writes the secrets to the keychain first and stores placeholders. If the keychain fails, the value is stored inline (as with the vault off) and a warning is logged; the settings panel reports it and **Retry** migrates it.                                                                                          |
| Overwrite / field removed                                                                    | Keychain entries this provider owns that the new row no longer references are deleted (`forget_stale`).                                                                                                                                                                                                                                                 |
| Provider delete (incl. universal)                                                            | All entries owned by the provider (`<app>/<id>/...`) are deleted. Entries of other providers are never touched.                                                                                                                                                                                                                                         |
| Live-config takeover backups (`proxy_live_backup`, CCS-039)                                  | While the proxy has taken an app over, the original live config is kept in the database. Its secret fields go through the same vault under the owner `live-backup/<app type>/...`; reading the backup resolves them, so stopping the takeover writes the real token back. Replacing or deleting the backup deletes the entries it no longer references. |
| Duplicate, deep-link import, usage scripts                                                   | They read through the DAO (real values) and save through it, so a duplicate gets its own entries under the new id; placeholders are never copied verbatim between providers.                                                                                                                                                                            |

### Switching on and off

`set_provider_secret_vault(enabled)` (`secrets::provider_vault_admin`):

- **On:** probes the keychain (store, read back, delete). Without a working keychain — headless
  Linux without a Secret Service, no D-Bus session, `CC_SWITCH_SECRET_BACKEND=none` — it is
  **refused** with `secrets.vault.keychain_unavailable`, and the UI disables the switch with an
  explanation. An encrypted file next to the database would add nothing against local reads,
  so there is no file fallback. Otherwise: safety backup, flag on, then every row is migrated
  (keychain writes first, then the rows in one transaction). If the keychain fails part-way,
  the migrated rows are kept and the rest stays inline (reported, retry possible).
- **Off:** flag off, safety backup, every resolvable placeholder is inlined and the rows are
  persisted; only then are the keychain entries deleted. Placeholders whose entry cannot be
  read stay and are listed in the panel: those keys must be re-entered.
- A provider whose key the keychain rejects (for example a value over the Windows 2,560-byte
  credential limit) keeps it inline; the other providers still migrate and the failing ones are
  listed in the warning (CCS-046).
- A release build refuses to switch the vault on when the secret backend is the in-memory test
  store (`CC_SWITCH_SECRET_BACKEND=memory` or `CC_SWITCH_TEST_HOME`): those keys would be lost on
  exit (`secrets.vault.ephemeral_backend`).
- Placeholders and inline values may coexist; every path handles the mixed state.
- Both directions also re-store the takeover backups of the live configs (`proxy_live_backup`,
  below).
- **On** ends with `VACUUM` and `PRAGMA wal_checkpoint(TRUNCATE)` (CCS-039, P1-11): the keys the
  rows held before do not survive in free pages, old cell content or WAL frames. The safety
  backup taken before the migration still holds them (it is the rollback copy).
- Whole-settings saves (`save_settings`) cannot change the flag; only this command does.

`get_provider_secret_vault_status` reports the flag, the backend, keychain availability, and
the number of vaulted, still-inline and unresolved secrets (with the affected providers).

### SQL export, cloud sync and backups (decision)

**Exports and sync bundles never contain resolved secrets while the vault is on.**

- `export_sql_string` (Settings export) and `export_sql_string_for_sync` (WebDAV/S3) keep the
  placeholders. Any secret still stored inline (keychain failure) is blanked in the export, never
  written out. The live database is not changed by an export.
- The SQL file starts with the usual header followed by an explicit warning:
  `-- cc-switch-vault: N provider secret(s) live in the OS keychain of the exporting device ...`
  and, if any were blanked, how many were left out.
- **Keys are not carried to other devices.** On a device that does not have the keychain
  entries, the user re-enters the keys. Section 2 encryption still protects everything else in
  the bundle. A future `secrets.bin` artifact sealed with the sync key could carry them; it is
  not implemented.

Import, sync download and backup restore (`Database::adapt_imported_secrets`, run on the
staging copy before it replaces the live database):

- A placeholder whose entry is missing here takes the key **this device already holds** for the
  same provider and field (inline, or from its own keychain). A sync download from a vault-on
  device therefore never wipes the keys of a vault-off device.
- With the vault on here, inline keys in the imported data move to this keychain.
- With the vault off here, resolvable placeholders become inline values again.
- What remains unresolved is logged and shown in the settings panel (re-enter those keys).

Binary backups in `backups/` are copies of the database, so they hold placeholders. Restoring one
on the same device works while the keychain entries exist; turning the vault off, or deleting a
provider, removes entries, after which older backups show those keys as unresolved.

### Not covered

- The CLI config files that CC Switch writes for Claude Code, Codex, Gemini and others still
  contain the active key by design. The vault keeps keys out of `cc-switch.db`, its backups,
  SQL exports and sync bundles.
- Only provider `settings_config` and the takeover backups (`proxy_live_backup`) are vaulted.
  In a Codex takeover backup, the top-level and `[model_providers.<id>]`
  `experimental_bearer_token` values of the `config` TOML are vaulted too (lifted into a
  `ccSwitchTomlSecrets` field while stored). Other secrets inside TOML strings (a provider's
  Codex `config` text, e.g. `experimental_bearer_token`), the provider `meta` column (key-pool keys and
  usage-script credentials: `apiKey`, `accessToken`, `secretAccessKey`), MCP server specs
  (`env`, `headers`, `args`, URL query tokens), common-config snippets and `global_proxy_url`
  (`user:pass@`, device-local and never synced) are not vaulted yet, so they stay in plain
  text in `cc-switch.db`, SQL exports and sync bundles even with the vault on. Share bundles,
  share links and config-history snapshots do redact them (`features/redact.rs`).
- There is no write guard in the live-file writers: a placeholder can reach a live file only
  when its entry is missing, and it is then an invalid key, not a crash.
- Malware running as the same user can read the keychain entries (see the threat model).

### Tests

All tests use the in-memory backend (unit tests always; any process with
`CC_SWITCH_TEST_HOME`, or `CC_SWITCH_SECRET_BACKEND=memory`). They cover: the
placeholder/resolve/restore primitives, DAO round trips (reads return real values, rows hold
placeholders), toggle on/off over a seeded database, deletion removing entries, universal
providers, exports with the vault on (no secrets, warning present, inline secrets blanked), and a
sync download onto a device that keeps its own key.

Code: `src-tauri/src/secrets/{provider_vault.rs,provider_vault_admin.rs,commands.rs}`,
`database/dao/{providers.rs,universal_providers.rs}`, `database/backup.rs`,
`src/components/settings/SecretsVaultSettings.tsx`.
