# Releasing

`pnpm release:prepare <version>` bumps every version file (checked by `pnpm versions:check`).

## Release notes

`pnpm release:notes <previous-tag> HEAD --version v<version>` drafts `docs/release-notes/v<version>-en.md` from the conventional commits since the previous tag, grouped by type with ticket ids (DX-08). Edit the draft, then translate it. `pnpm i18n:diff <previous-tag>` lists the UI strings that changed in English and are still untranslated in each locale (NX-12); translators can report problems through the "Translation review" issue template. Full native-speaker reviews use review packets and a per-locale record of reviewed keys: [i18n-review.md](i18n-review.md) (CA-07).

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

Before every upload (Catalog workflow and release job) `node scripts/catalog-check.mjs verify dist/catalog.json` checks the file the way the app will: signature against the updater key, format, preset shape and a version not older than the bundled copy (CA-02). Run the workflow with **dry_run** to get the signed, checked file as a workflow artifact without touching the release. `tests/scripts/catalogCheck.test.ts` fails when a preset in `catalog/presets.json` has the same name as a bundled one (the app would hide it). For the manual fallback check, `node scripts/catalog-check.mjs tamper ~/.cc-switch/catalog` corrupts the cached copy (restart: the bundled catalog is used) and `restore` undoes it.

## Code signing (QA-09)

| Platform | How | Secrets (repository → Settings → Secrets) |
|---|---|---|
| macOS | Developer ID + notarization (existing steps) | `APPLE_*` |
| Windows | Authenticode via signtool. Tauri signs the exe/msi when a thumbprint is configured; the workflow imports the `.pfx` and runs `signtool verify /pa` on the outputs | `WINDOWS_CERTIFICATE` (base64 `.pfx`, OV/EV or Azure Trusted Signing export), `WINDOWS_CERTIFICATE_PASSWORD` |
| Linux | GPG: embedded rpm signature (`rpm --addsign`) plus detached `.asc` for every `.deb`/`.rpm`; the public key is published as `cc-switch-release-key.asc` in each release | `LINUX_GPG_PRIVATE_KEY` (armored), `LINUX_GPG_PASSPHRASE` |
| Updater | minisign (`tauri signer`) | `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` |

The Windows and Linux steps do nothing until their secrets exist: buying the certificate and creating the release key are owner decisions. Once they're added, the next tag produces signed artifacts with no workflow change. After the first verified signed release, set the repository **variable** `REQUIRE_SIGNING=true`: from then on a missing certificate or key fails the release instead of producing unsigned files.

**Companion CLI (CA-04).** `cc-switch-cli` is signed like the app: macOS with the Developer ID (`codesign --options runtime --timestamp`), notarized as a zip and checked with `spctl --assess --type install`; Windows with `signtool sign` + `verify /pa` when the Authenticode certificate is configured; Linux with a detached `.asc` from the release key.

**Verification (CA-01).** Before the release is published, `node scripts/verify-release.mjs --assets release-assets` checks every updater `.sig` (minisign, updater key from `tauri.conf.json`), every Linux `.asc` against `cc-switch-release-key.asc` and the fingerprint pinned in `packaging/signing/release-key.json`, and that Windows `.msi`/`.exe` and the macOS CLI carry a signature (the platform jobs run `signtool verify /pa`, `codesign` and `spctl` themselves). The table goes to the run summary. With `REQUIRE_SIGNING=true` it also fails when a kind is unsigned. The same command works on a published release: `gh release download <tag> --dir dl && node scripts/verify-release.mjs --assets dl --require gpg`. `node scripts/verify-release.mjs pin <fingerprint>` records the release key in `release-key.json`, SECURITY.md and the user manual's install page. Tests use throwaway keys only (`tests/scripts/releaseVerify.test.ts`).

## VS Code extension (CA-05)

The release job `vscode-extension` runs `node scripts/vscode-release.mjs check` (Marketplace/Open VSX readiness: manifest fields, 128 px icon, `@types/vscode` not newer than `engines.vscode`, `.vscodeignore`), the extension's tests, packages `cc-switch-vscode-<version>.vsix` (README links rewritten to GitHub) and attaches it to the GitHub release. On stable tags it then publishes to the VS Code Marketplace when the `VSCE_PAT` secret exists and to Open VSX when `OVSX_PAT` exists; a registry that already lists the version is skipped, so bump `integrations/vscode/package.json` `version` to ship a new one. Local dry run: `node scripts/vscode-release.mjs publish --dry-run`.
