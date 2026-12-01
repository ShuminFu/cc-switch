# Releasing CC Switch

Releases are built and published by `.github/workflows/release.yml` when a
tag matching `v*` is pushed. The workflow:

1. checks, before anything is built, that the tag matches the version in
   `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`
   (and, for a stable tag, that `CHANGELOG.md` has a `## [x.y.z]` heading),
   and that every secret and variable of the `release` environment is set
   (`Tag matches the declared version`, `Release secrets and variables`);
2. runs the full CI suite and the desktop UI e2e suites (`e2e.yml` with
   `ui-only: true`: Linux/WebKitGTK and Windows/WebView2);
3. builds every platform, attesting each platform's assets in its own job;
4. publishes the GitHub Release, the updater manifests, the signed
   `pricing.json`, the SBOMs and `SHA256SUMS`.

**A failing check, CI or e2e job blocks the release**, and a release run is
never cancelled half-way (pushing the same tag again waits for it).

## Stable vs. pre-release tags

The tag name decides the release channel:

| Tag                         | GitHub release        | Marked "latest"                       | Stable channel | Beta channel |
| --------------------------- | --------------------- | ------------------------------------- | -------------- | ------------ |
| `v4.1.0`                    | regular release       | if newer than the current "latest"    | if newer       | if newer     |
| `v4.1.0-beta.1`, `-rc.1`, … | pre-release           | never                                 | never          | if newer     |

Rule: **any tag containing `-` is a pre-release**; every other tag is a stable
release (`prerelease: ${{ contains(github.ref_name, '-') }}`).

A hotfix on an older line (v4.0.2 after v4.1.0) is a regular release but does
not become "latest" (CCS-1040): `scripts/updater-manifest.mjs make-latest`
compares the tag with `/releases/latest`, so the pre-channel updater endpoint
and `releases/latest/download/pricing.json` keep serving v4.1.0.

Do not promote or demote releases by hand in the GitHub UI; push a new tag
instead.

## Update channels (CCS-801)

Users pick **Stable** or **Beta** in Settings → About (stored as
`updateChannel` in `settings.json`, default stable). The backend
(`src-tauri/src/update_channel.rs`) builds every updater — the check, the
download and the "is an update available" probe of the recovery screen — with
the endpoints of that channel:

| Channel | Endpoints, in order                                                                                                            |
| ------- | ------------------------------------------------------------------------------------------------------------------------------ |
| stable  | `releases/download/updater/latest.json`, then `releases/latest/download/latest.json`                                           |
| beta    | `releases/download/updater/beta.json`, then `releases/download/updater/latest.json`                                            |

The `updater` release is a permanent pre-release that only holds the channel
manifests; the workflow creates it on first use. **Do not delete it.** Its
assets are written by the `Publish updater manifests` job
(`scripts/updater-manifest.mjs`):

- `latest.json` — replaced by a stable tag that is newer than the one it
  serves;
- `beta.json` — replaced by any tag (stable or pre-release) that is newer than
  the one it serves, so beta users also move onto the final release;
- neither manifest ever moves backwards, so a hotfix on an older line does not
  hide a newer release;
- the job fails unless all six updater platforms (`darwin-aarch64`,
  `darwin-x86_64`, `windows-x86_64`, `windows-aarch64`, `linux-x86_64`,
  `linux-aarch64`) have a signed artifact (`--expect`, CCS-924), so a channel
  never moves with a platform missing;
- the currently published manifests are read fail-closed (CCS-925): if a
  manifest is listed on the `updater` release but cannot be downloaded or
  parsed, the job fails instead of treating the channel as unpublished.

Each tag's own release also gets its `latest.json`, which keeps the
pre-channel endpoint (`/releases/latest/download/latest.json`, used by
clients older than CCS-801 and as the stable fallback) working.

On the client the stable channel additionally refuses any version with a
pre-release suffix, even if one ends up in a stable manifest.

The job verifies that every manifest it published is served at its fixed URL
and carries a verifiable attestation, that the stable manifest never serves a
pre-release, and, for a release that became "latest", that `/releases/latest`
points at the new tag, is not marked as a pre-release and serves the new
`latest.json`. The job fails otherwise.

## Checklist

1. Bump the version in `package.json`, `src-tauri/Cargo.toml` and
   `src-tauri/tauri.conf.json`; add the `## [x.y.z]` section to
   `CHANGELOG.md`. The release fails within a minute if any of them
   disagrees with the tag.
   Optionally write `docs/release-notes/<tag>-{en,zh,ja}.md`
   (`pnpm release:notes --tag <tag> --scaffold` drafts them); the release
   body links them and lists the commits either way.
2. Merge to `main` and wait for CI to pass. A pull request that changes the
   release machinery also runs the `Release dry run` workflow (below).
3. Tag and push: `git tag v4.1.0 && git push origin v4.1.0`
   (or `v4.1.0-beta.1` for a pre-release).
4. Check the `Release` workflow run, including the `Verify the channel
   endpoints serve this release` step and, for a release that became
   "latest", `Verify stable release is served by /releases/latest`.

## Secrets and variables (CCS-1043)

Everything lives in **one place: the `release` environment** (Settings →
Environments → `release`). Every job that reads a secret (`preflight`, the
build matrix, `publish-pricing`) runs in that environment; do not store copies
at repository level. Give the environment a deployment rule for `v*` tags and
no required reviewers (each job would otherwise wait for an approval).

| Kind     | Name                                 | Required    | Used by                                   |
| -------- | ------------------------------------ | ----------- | ----------------------------------------- |
| Secret   | `TAURI_SIGNING_PRIVATE_KEY`          | yes         | updater signatures (builds), `pricing.json` |
| Secret   | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | if the key has one | same                              |
| Secret   | `APPLE_CERTIFICATE`                  | yes         | macOS code signing (.p12, base64)         |
| Secret   | `APPLE_CERTIFICATE_PASSWORD`         | yes         | macOS code signing                        |
| Secret   | `KEYCHAIN_PASSWORD`                  | yes         | temporary macOS build keychain            |
| Secret   | `APPLE_ID`                           | yes         | notarization                              |
| Secret   | `APPLE_PASSWORD`                     | yes         | notarization (app-specific password)      |
| Secret   | `APPLE_TEAM_ID`                      | yes         | notarization                              |
| Secret   | `AZURE_TENANT_ID`                    | all six or none | Windows code signing                  |
| Secret   | `AZURE_CLIENT_ID`                    | all six or none | Windows code signing                  |
| Secret   | `AZURE_CLIENT_SECRET`                | all six or none | Windows code signing                  |
| Variable | `AZURE_SIGNING_ENDPOINT`             | all six or none | Windows code signing                  |
| Variable | `AZURE_SIGNING_ACCOUNT`              | all six or none | Windows code signing                  |
| Variable | `AZURE_SIGNING_PROFILE`              | all six or none | Windows code signing                  |

The `Release secrets and variables` job (`scripts/release-preflight.mjs
secrets`) fails before any build when a required secret is missing or the
Windows signing set is only partly configured; with none of the six, Windows
builds are unsigned and the job warns.

Secrets reach the steps only through `env:`. The updater key is passed to the
one command that signs (`node scripts/tauri-signing-key.mjs exec -- …`), which
masks it and never writes it to `$GITHUB_ENV` or a file; the signer is the
lockfile-pinned Tauri CLI (`pnpm tauri signer sign`). `pnpm check:toolchain`
rejects `${{ secrets.* }}` inside `run:` scripts and `npx --yes`.

## Windows code signing (CCS-802)

The Windows MSI installers and portable executables (x64 and ARM64) are
signed with [Azure Artifact Signing](https://learn.microsoft.com/azure/artifact-signing/)
(formerly Trusted Signing). The release job writes a Tauri config overlay that
sets `bundle.windows.signCommand` to `scripts/windows-sign.ps1`, so Tauri signs
the app executable and the MSI while it bundles them. The script downloads
the pinned `Microsoft.ArtifactSigning.Client` package, checks its SHA-256 and
that its dlib is signed by Microsoft, and runs `signtool sign /fd SHA256 /tr
http://timestamp.acs.microsoft.com /td SHA256 /dlib …`. The `Verify Windows
code signatures` step then runs `signtool verify /pa` on every MSI and on the
executable inside every portable zip and fails the release if one is not
signed.

Configure the six `AZURE_*` entries of the table above in the `release`
environment. The service principal needs the **Artifact Signing Certificate
Profile Signer** role on the certificate profile. Until all six are set,
Windows builds are produced **unsigned** and both the configuration step and
the verification step print a warning annotation; nothing else changes.

To check a downloaded artifact by hand: `signtool verify /pa /v
CC-Switch-vX.Y.Z-Windows.msi` (or right-click → Properties → Digital
Signatures).

## Checksums, SBOM and provenance (CCS-803, CCS-1427)

Every asset carries a SLSA build-provenance attestation
(`actions/attest-build-provenance`) from the job that produced it:

- the installers, archives and updater signatures — from the matrix build
  job of their platform, right after they are prepared;
- the tag's `latest.json` and the channel manifests `latest.json` /
  `beta.json` of the `updater` release — from `Publish updater manifests`,
  which also runs `gh attestation verify` on the manifests as served;
- `SHA256SUMS`, the SBOMs and `pricing.json(.minisig)` — from the last job,
  `Checksums, SBOM and provenance`.

That last job also adds to the release:

- `CC-Switch-<tag>-cargo.cdx.json` and `CC-Switch-<tag>-npm.cdx.json` —
  CycloneDX SBOMs of the Rust (`src-tauri/Cargo.lock`) and npm
  (`pnpm-lock.yaml`) dependency trees, generated with syft
  (`.github/actions/sbom`, shared with the dry run);
- `SHA256SUMS` — SHA-256 of every other asset, including the SBOMs,
  `latest.json` and `pricing.json(.minisig)`.

It then downloads the release again and fails unless
`sha256sum -c SHA256SUMS` and `gh attestation verify <asset> --repo <repo>`
pass for every asset.

Users can check a download with:

```sh
sha256sum -c SHA256SUMS --ignore-missing
gh attestation verify CC-Switch-v4.1.0-Windows.msi --repo farion1231/cc-switch
```

## Release dry run (CCS-926)

`.github/workflows/release-dryrun.yml` runs on manual dispatch and on pull
requests that touch `release.yml`, the dry run itself, `.github/actions/`,
`updater-manifest.mjs`, `release-notes.mjs`, `release-preflight.mjs`,
`tauri-signing-key.mjs` or `windows-sign.ps1`. Without a tag or real keys it:

- builds each OS once, unsigned, with the release's bundle flags and a
  throw-away updater key through the same signing wrapper, and checks the
  updater signature exists;
- runs `updater-manifest.mjs --expect` over synthetic `.sig` files (and
  checks a missing platform fails), `release-notes.mjs`, the version check
  and a parse of `windows-sign.ps1`;
- generates both SBOMs with their component check, writes `SHA256SUMS` and
  runs `sha256sum -c`, attests the files and verifies the attestations;
- publishes them to a draft `v99.0.0-dryrun.<run id>` release, reads the
  asset list back and deletes the release.

Pull requests from forks stop after the builds (their token cannot attest or
create releases).

## Bad release (CCS-1044)

Clients only ever move **forward**: the updater installs a version only if it
is newer than the running one, and the channel manifests never move
backwards. A bad release is therefore fixed by releasing something newer, not
by going back.

1. **Roll forward (preferred).** Fix or revert on `main`, bump the patch
   version (`4.1.1`, or `4.2.0-beta.2` for a beta) and tag it. Every client on
   the bad version updates to it through the normal path.
2. **Stop the bad version from spreading while the fix builds.** Re-upload
   the previous manifests to the `updater` release, which stops clients that
   have not updated yet from fetching the bad version:

   ```sh
   gh release download v4.0.9 --pattern latest.json --dir prev --repo farion1231/cc-switch
   gh release upload updater prev/latest.json --clobber --repo farion1231/cc-switch
   # beta.json too, if the bad tag moved it (copy the same file as beta.json)
   ```

   Clients already on the bad version stay there until the roll-forward
   release: they never downgrade. The next tag's manifest job compares with
   what is published and moves the channels forward again.
3. **Pull the bad release.** Edit it on GitHub and tick *Set as a
   pre-release* (stable clients and `/releases/latest` stop pointing at it;
   make the previous release "latest" again with `gh release edit v4.0.9
   --latest`), or delete its installer assets so nobody downloads it by hand.
   Do not delete the tag or the release while clients may still download its
   updater artifacts: an updater mid-download would fail.
4. **Database.** A release that raised the database schema (`SCHEMA_VERSION`
   in `src-tauri/src/database/schema.rs`) leaves a database the older version
   refuses ("database too new"). A user who reinstalls an older version by
   hand restores the backup taken right before the upgrade:
   `~/.cc-switch/backups/db_backup_YYYYMMDD_HHMMSS.db`
   (`%USERPROFILE%\.cc-switch\backups\` on Windows, or the `backups/` folder
   of a custom configuration directory). The steps are in the user manual FAQ
   ("Downgraded and the app says the database is too new", en/zh/ja). Old
   backups are pruned to the configured retention count, so point affected
   users to it early. A roll-forward release must keep reading the newer
   schema; never ship a "downgrade" that lowers `SCHEMA_VERSION`.

## CI gates (CCS-1413, CCS-1416, CCS-922)

- Branch protection requires only **`ci-ok`** (`ci.yml`) and **`e2e-ok`**
  (`e2e.yml`). Each one needs every job of its workflow and fails if any
  failed or was cancelled; skipped jobs (docs-only pull requests, push-only
  suites) count as passed, so renaming a matrix leg cannot drop a check.
- Backend tests run under `cargo nextest run --profile ci`
  (`.config/nextest.toml`: two retries with flaky tests reported as FLAKY,
  JUnit output, slow-test timeouts), split in two partitions on Linux.
  `cargo test` keeps working locally.
- npm production dependencies: high and critical advisories fail CI unless
  listed with a reason and an expiry date in
  `.github/npm-audit-allowlist.json`; licenses must be in the `allow` list
  of `src-tauri/deny.toml`; every ignored RustSec advisory in `deny.toml`
  carries a "review by YYYY-MM-DD" date (`scripts/check-npm-deps.mjs`).
  `Nightly advisories` runs cargo and npm advisories every night and opens
  an issue when they fail.
- The MSRV (`rust-version` in `src-tauri/Cargo.toml`) equals the pinned
  toolchain in `rust-toolchain.toml`; `pnpm check:toolchain` enforces it and
  the "Rust X+" requirement in the READMEs.

## Release notes (CCS-811)

The release body is generated on every tag by the `Draft release notes` job
(`scripts/release-notes.mjs`), in parallel with the builds:

1. a trilingual (English / 中文 / 日本語) header with the download table,
   updater and signing notes and how to verify a download;
2. links to the hand-written `docs/release-notes/<tag>-{en,zh,ja}.md` when
   they exist in the tagged commit;
3. "What's changed": the [conventional commits](https://www.conventionalcommits.org)
   since the previous tag, grouped into breaking changes, features, fixes,
   performance, refactoring, docs, tests, CI/build and other (`chore`,
   `style` and merge commits are left out; `#123` becomes a PR link). For a
   stable tag the previous *stable* tag is used, so the notes cover the whole
   beta cycle.

The same body is shown in the job summary. To start the hand-written notes,
scaffold the three files from the same commit list (existing files are kept):

```sh
git tag v4.1.0            # locally, before pushing the tag
pnpm release:notes --tag v4.1.0 --scaffold
```
