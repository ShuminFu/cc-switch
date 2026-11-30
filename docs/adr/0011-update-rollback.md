# ADR-0011: Keep the previous version for rollback; no delta updates

- **Status:** Accepted
- **Date:** 2026-11-30
- **Tickets:** PL-10

## Context

Updates are installed by `tauri-plugin-updater` (FEAT-17 channels, `install_update_and_restart`). A broken update could only be fixed by downloading and reinstalling an older release by hand. The ticket also asked to evaluate binary diffs to make updates smaller.

## Decision

**Rollback.** Right before `update.install()`, `services/rollback.rs` copies the running installation to `<data>/rollback/previous/` and writes `manifest.json` with its version, its `SCHEMA_VERSION` (the newest database schema it can open) and the install path. Only one previous version is kept. What is copied depends on what the updater replaces:

| Platform | Unit | Restore |
|---|---|---|
| macOS | the `.app` bundle (symlinks kept) | rename the current bundle aside, copy the saved one back |
| Windows | the install folder | rename every current file to `*.ccs-old` (the running exe can be renamed but not replaced), copy the saved files in; leftovers are deleted on the next start |
| Linux AppImage | the AppImage file | as macOS |
| Linux deb/rpm | – | not supported (the updater does not update these either) |

Settings → Advanced → Extensions shows the saved version and a **Roll back** button. `rollback_to_previous_version` refuses with `update.rollback_schema_newer`, before touching any file, when the database `user_version` is higher than the saved version's schema: that version would refuse to start on the database (the FIX-02 "database too new" path in `Database::init`). Otherwise it restores the files, runs the normal exit cleanup (proxy takeover restore, window state, tray, single-instance lock), starts the restored version and exits. The copy is consumed. A failed copy restores the renamed files.

**No delta updates.** The Tauri v2 updater has no differential mode: `latest.json` names one artifact per platform, the plugin downloads it completely and verifies the minisign signature over the whole file before installing. A delta scheme would need our own patch format, a second signature per (from, to) pair, a client-side patcher that rebuilds and re-verifies the full artifact, and release tooling that keeps old artifacts to diff against. The saving is limited: artifacts are already compressed (`.app.tar.gz`, NSIS installer, AppImage), so binary diffs of compressed files are poor unless we diff the uncompressed payload, and the macOS/Windows updaters install from the full artifact anyway. We will revisit if the updater gains delta support upstream.

## Consequences

* A broken update can be undone in one click as long as no database migration ran in between (or the migration is backward compatible within the same schema number). Each migration already keeps a pre-migration database backup in `~/.cc-switch/backups/`; the refusal message points there.
* The copy costs disk space (one installation, typically 20–60 MB) under the data folder, and makes installing an update a few seconds slower. Installations over 1 GB are not copied.
* Portable installs on Windows are covered by the same folder logic.

## Alternatives considered

* **Re-download the previous release from GitHub on demand:** needs the network at the moment something is broken, and the old updater signature/endpoint, and does not work for beta builds that were removed.
* **Keep several versions:** more disk use for little benefit; the database check would rule out most older versions anyway.
* **Downgrading the database:** migrations are not written to be reversible; restoring a pre-migration backup would silently lose data changed since the update.
