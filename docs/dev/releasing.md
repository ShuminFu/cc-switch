# Releasing

`pnpm release:prepare <version>` bumps every version file (checked by `pnpm versions:check`).

## Release notes

`pnpm release:notes <previous-tag> HEAD --version v<version>` drafts `docs/release-notes/v<version>-en.md` from the conventional commits since the previous tag, grouped by type with ticket ids (DX-08). Edit the draft, then translate it. `pnpm i18n:diff <previous-tag>` lists the UI strings that changed in English and are still untranslated in each locale (NX-12); translators can report problems through the "Translation review" issue template.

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

## Remote catalog (FEAT-08)

Presets and model prices can ship without an app release:

1. Edit `catalog/presets.json`. Entries use the same shape as the bundled presets for that app and are matched by `name`.
2. Run the **Catalog** workflow (Actions → Catalog → Run workflow). It also runs weekly to pick up new prices from models.dev.
   * `scripts/build-catalog.mjs` builds `catalog.json` with a timestamp version.
   * `tauri signer sign` signs it with the updater key.
   * The workflow uploads `catalog.json` + `catalog.json.sig` to the latest release. Every app release also gets a fresh catalog.
3. Apps fetch `releases/latest/download/catalog.json` at most once a day; set `catalogAutoUpdate: false` in settings.json to turn this off. They then:
   * verify the signature against the updater public key, so tampered or unsigned data is rejected;
   * refuse version downgrades;
   * cache the catalog in `~/.cc-switch/catalog/`.
   Offline, they use the cached copy, or the bundled `src-tauri/src/resources/catalog.json`.
4. Effect in the app:
   * new presets appear at the end of the "add provider" list, with ids prefixed `catalog-`;
   * new price rows are added to `model_pricing`. Existing rows, including user edits, are never changed.

To demonstrate a preset-only update: add a preset to `catalog/presets.json`, run the workflow, then restart the app (or call `refresh_catalog`). The preset shows up without a new build.

## Code signing (QA-09)

| Platform | How | Secrets (repository → Settings → Secrets) |
|---|---|---|
| macOS | Developer ID + notarization (existing steps) | `APPLE_*` |
| Windows | Authenticode via signtool. Tauri signs the exe/msi when a thumbprint is configured; the workflow imports the `.pfx` and runs `signtool verify /pa` on the outputs | `WINDOWS_CERTIFICATE` (base64 `.pfx`, OV/EV or Azure Trusted Signing export), `WINDOWS_CERTIFICATE_PASSWORD` |
| Linux | GPG: embedded rpm signature (`rpm --addsign`) plus detached `.asc` for every `.deb`/`.rpm`; the public key is published as `cc-switch-release-key.asc` in each release | `LINUX_GPG_PRIVATE_KEY` (armored), `LINUX_GPG_PASSPHRASE` |
| Updater | minisign (`tauri signer`) | `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` |

The Windows and Linux steps do nothing until their secrets exist: buying the certificate and creating the release key are owner decisions. Once they're added, the next tag produces signed artifacts with no workflow change.
