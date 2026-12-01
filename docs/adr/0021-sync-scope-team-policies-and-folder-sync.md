# ADR-0021: What syncs (routing rules, proxy hooks, prompt history), team policies, in-app signing and folder sync

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** CL-01, CL-02, CL-03, CL-04, CL-05, CL-06, CA-12, QA-02

## Context

The per-record merge sync (TS-01, ADR-0002) covered providers, MCP servers, skills, agents, commands, prompts, profiles, skill repositories and settings. Three phase-2 tables stayed on one device: `routing_rules` (PX-02, RT-05 conditions), `provider_hooks` (PX-10 request/response scripts) and `prompt_versions` (PL-14). "Hooks" also exist in a second place: the live-config overlay (ADR-0015), a device-local file merged into the CLIs' own settings, which can hold Claude Code hooks pointing at local scripts.

Team bundles (TS-03) could distribute configuration but not enforce any of it, were signed outside the app, and were only fetched when a member asked. Merge sync only reached WebDAV and S3. The whole-snapshot sync mode had been kept "for one release" after TS-01.

## Decision

**Sync scope (CL-01).** Three new record kinds: `routing_rule` (key: rule id), `provider_hook` (key: app + provider id — hooks are keyed by provider) and `prompt_version`. Prompt versions are append-only, but their `id` is a local AUTOINCREMENT row id, so schema v31 adds `prompt_versions.uid`, a content-derived id (SHA-256 of app, prompt id, timestamp, source, name and content). The same version therefore has the same id on every device, including rows that were copied by an earlier snapshot sync, and the history merges as a set; pruning to 50 versions becomes ordinary deletions. History is ordered by `created_at` (then row id), not by row id, because synced rows are inserted later than they were written. `routing::save_rules` keeps the timestamps of rules it did not change, so saving one rule is one sync change, not one per rule.

The **live-config overlay file stays device-local** (ADR-0015 unchanged): it names local paths and scripts and is written into files CC Switch does not own. "Provider hooks" in sync means the PX-10 proxy hooks, which live in the database, run in the sandbox and do not reference the file system. The three kinds also appear in the git export (`routing-rules/`, `provider-hooks/<app>/`, `prompt-versions/`). They are not team-bundle items: routing rules reach members through policies (below); proxy hooks are scripts that run on every request and are not distributed to members by a third party.

**Team policies (CL-02).** A bundle may carry an optional `policy` (covered by the bundle signature): allowed provider base-URL globs, required budgets, routing rules per app and required proxy settings (listen address/port, logging, per-app automatic failover). Applying the bundle installs the budgets and rules and stores the policy on the subscription. While subscribed, `budget::save_budgets`, `routing::save_rules` and the proxy-config commands refuse changes to locked items with `team.policy_locked`; this service-level check covers the UI and the local API (`budgets.save`) alike. Base URLs, and locked items changed by other means (an old backup, another device's sync), are reported by `get_team_policy_status` as violations and never corrected automatically. Unsubscribing removes the policy and unlocks everything; the installed items stay as local ones.

**Updates (CL-03).** A daily worker downloads every subscribed bundle and signature. A newer valid version sets `availableVersion` and records one `team_bundle_update` activity event; nothing is applied. An invalid signature records one `team_bundle_invalid` warning per problem. A network error changes nothing and is not reported.

**Join links (CL-04).** `ccswitch://v1/team?url=…&pubkey=…&name=…` opens the bundle diff (`preview_team_join`) before anything is subscribed. The URL must be HTTPS (`file:` only in debug builds) and the key a valid minisign public key; SR-03 link signatures apply as for other links.

**In-app signing (CL-05).** The admin's Ed25519 key is generated with `ring`, its seed encrypted with the admin's passphrase (Argon2id + XChaCha20-Poly1305, the sync envelope) and stored in the keychain. Signatures are minisign `ED` (BLAKE2b-512 prehashed) in the `tauri signer` file encoding, so `catalog::verify`, `minisign -V` and existing members accept them unchanged.

**Folder transport (CL-06).** `FolderTransport` implements `SyncTransport` on a local folder that a cloud client keeps in step: writes go to a hidden temp file in the same folder and are renamed into place; a lock file (`.cc-switch-sync.lock`, stale after 10 minutes, taken through the new `SyncTransport::lock`) serializes merges from machines sharing the folder; conflict copies created by Dropbox, OneDrive, iCloud Drive, Nextcloud or Syncthing are detected by name, never read, and listed in the UI. The folder path is device-local (`sync-local.json`). WebDAV wins over S3, S3 over the folder.

**Snapshot mode removed (CA-12).** `sync-local.json` files that still say `"syncMode": "snapshot"` are rewritten on load; merge is the only mode for manual, automatic and background sync. The manual "upload / download snapshot" buttons of WebDAV and S3 remain as explicit full transfers.

## Consequences

- Routing rules and proxy hooks now follow the user to every device; a hook edited on two devices is a normal conflict in `SyncConflictDialog`.
- Older clients that receive the remote `db.sql` still import the tables (they were always in the snapshot); they simply do not merge them record by record.
- Policies lock only what CC Switch itself writes; a member can still edit `config.json` or the database by hand, which then shows up as a violation.
- Property tests (QA-02) run the real `plan_merge` and change-log rules on a two-device model (1,000 cases per property) and replay saved scenarios through real databases and the folder transport. Shrunk failures are persisted by proptest under `src-tauri/proptest-regressions/`.

## Alternatives considered

- **Syncing the live overlay file**: rejected; it holds local paths and scripts and would break ADR-0015's device-local guarantee.
- **Prompt history as child rows of the prompt record**: every edit would conflict with any edit of the same prompt on another device, and versions written on both devices could not both survive.
- **Random UUIDs for existing prompt versions**: two devices upgrading the same history would duplicate every version on the first sync.
- **Applying policy violations automatically**: rejected; silently rewriting a member's providers or proxy settings is surprising and can break their setup.
- **A separate signing tool**: kept as an option (`minisign`/`tauri signer` signatures still verify), but admins should not need extra software.
