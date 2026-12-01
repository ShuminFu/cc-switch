# ADR-0022: Signed catalog plugins, usage-script templates and declarative prompts, skills and sessions

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** CA-19, CA-20, CA-21, CA-22

## Context

ADR-0010 limited plugins to local files and declarative apps to providers and MCP. It named the follow-ups: catalog distribution needs a signature check like the catalog (ADR-0003), usage-script templates are not a plugin kind, and skills, prompts and sessions need a full `AppType`. Each of these touches files or code paths that other programs or users also own, so the ownership rules of ADR-0014 apply.

## Decision

1. **Catalog plugins are signed per document with the release key.** The catalog gains a `plugins` index (`id`, `name`, `version`, `url`). Installing downloads the document and `<url>.sig`, verifies it with `catalog::verify` (the minisign release key that already signs the catalog and the app), checks that it is the indexed plugin (same id and version) and only then writes `<data>/plugins/<id>/plugin.json` with `plugin.json.sig`. The signature stays next to the plugin and is re-checked on every scan, so "signed" is a property of the file on disk, not a flag in the database. Failures are coded (`plugin.signature_invalid`, `plugin.catalog_mismatch`, `plugin.local_conflict`). Local plugins remain allowed and are shown as unsigned. Installed plugins start disabled, like local ones.
2. **Usage-script templates are data.** A plugin may carry `usageScripts` (`id`, `name`, `code`, `timeout`). The template picker lists templates of enabled plugins; choosing one copies its code into the editor as a custom script. Nothing runs at load time, and the code runs only in the existing QuickJS usage-script sandbox with its limits.
3. **Declarative prompts reuse AG-14 sharing.** A spec may declare `promptFile` (a `~/` Markdown path, sandboxed like declared files). A declarative app owns no prompts; prompts of built-in apps list it in `targetApps`, and its file is always written in composed form (AG-13 markers), so user text outside CC Switch's blocks is kept.
4. **Declarative skills are synced by selection.** A spec may declare `skillsDir`. The app's state records the selected skill directories; they are synced from the SSOT with the same symlink/copy code as built-in apps. An existing folder CC Switch did not write is never replaced, and deselection removes only a link into the SSOT or an unchanged copy.
5. **Declarative sessions are read-only JSON Lines.** A spec may declare `sessions` (`glob`, `role`, `text`, `timestamp`, `sessionId` field paths). One file is one session; files are found by a bounded walk that skips symlinks and protected locations, cached in the session index (ADR-0008) under the app id, indexed for search and exportable. Lines that are not JSON objects are skipped and counted (`SessionMeta.skippedLines`). Deleting is not offered, because CC Switch did not write these files.

## Consequences

* The release key now also vouches for third-party plugins we list; listing a plugin is a review decision by the owner, who signs it (`tauri signer sign`) and adds it to the catalog. Compromise of that key was already total (ADR-0003).
* No database migration: the new state lives in the existing `declarative_app.<id>` JSON (`skills`), and catalog plugins live in the plugins folder.
* A prompt block or skill written for a plugin app stays on disk when the plugin is disabled; re-enabling continues from the recorded state.
* The session spec covers CLIs that store one JSON Lines file per session. CLIs that use SQLite (Crush) or multi-session files still need a provider module.

## Alternatives considered

* **Pin plugin hashes in the signed catalog instead of signing each plugin:** also sound, but the stored plugin could then only be re-verified against the current catalog, and an older catalog would invalidate installed plugins; a detached signature keeps the check local to the file.
* **A separate plugin-signing key:** one more secret for the owner, and no security gain while the same person controls releases.
* **Letting declarative apps own prompts:** would need a prompt list per plugin app in the UI and DB; sharing covers the use case with the existing editor.
* **Session parsing hooks in the spec (expressions, regexes):** more formats, but it reintroduces code-like plugin content that ADR-0010 ruled out.
