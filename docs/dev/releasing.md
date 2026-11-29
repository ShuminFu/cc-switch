# Releasing

`pnpm release:prepare <version>` bumps every version file (checked by `pnpm versions:check`).

## Release notes

Write `docs/release-notes/v<version>-{en,zh,ja}.md` (optionally `-de`) before tagging.
They are used in three places:

- The GitHub release body: the English notes plus a download table.
- The updater manifest: `notes` (English) and `notes_i18n` (all languages), built by
  `scripts/build-update-manifest.py`.
- The in-app update banner: it shows the notes in the user's UI language, falling back to English.

## Channels (FEAT-17)

| Tag | GitHub release | Stable channel (`releases/latest/download/latest.json`) | Beta channel (`updater-beta/beta.json`) |
|---|---|---|---|
| `v3.18.0` | normal release, becomes *latest* | ✅ | ✅ |
| `v3.18.0-beta.1` | pre-release | ❌ | ✅ |

The beta manifest lives on a rolling pre-release tagged `updater-beta`. The workflow creates it on first
use and overwrites `beta.json` on every release. Users pick the channel in **Settings → About**. Beta
falls back to the stable manifest if the beta one can't be fetched.
