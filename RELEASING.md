# Releasing CC Switch

Releases are built and published by `.github/workflows/release.yml` when a
tag matching `v*` is pushed. The workflow first runs the full CI suite and
the desktop UI e2e suites (`e2e.yml` with `ui-only: true`: Linux/WebKitGTK and
Windows/WebView2), then builds every platform, publishes the GitHub Release,
and finally publishes the updater manifests. **A failing CI or e2e job blocks
the release**: the build jobs `need` both.

## Stable vs. pre-release tags

The tag name decides the release channel:

| Tag                         | GitHub release        | Marked "latest" | Stable channel | Beta channel |
| --------------------------- | --------------------- | --------------- | -------------- | ------------ |
| `v4.1.0`                    | regular release       | yes             | yes            | yes          |
| `v4.1.0-beta.1`, `-rc.1`, … | pre-release           | no              | no             | yes          |

Rule: **any tag containing `-` is a pre-release**; every other tag is a stable
release (`prerelease: ${{ contains(github.ref_name, '-') }}`).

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
  hide a newer release.

Each tag's own release also gets its `latest.json`, which keeps the
pre-channel endpoint (`/releases/latest/download/latest.json`, used by
clients older than CCS-801 and as the stable fallback) working.

On the client the stable channel additionally refuses any version with a
pre-release suffix, even if one ends up in a stable manifest.

The job verifies that every manifest it published is served at its fixed URL,
that the stable manifest never serves a pre-release, and, for stable tags,
that `/releases/latest` points at the new tag, is not marked as a pre-release
and serves the new `latest.json`. The job fails otherwise.

To pull a bad beta, push a newer tag (for example `-beta.2`); to roll a
channel back by hand, re-upload an older manifest to the `updater` release
with `gh release upload updater latest.json --clobber`.

## Checklist

1. Bump the version in `package.json`, `src-tauri/Cargo.toml` and
   `src-tauri/tauri.conf.json`; update `CHANGELOG.md`.
   Optionally write `docs/release-notes/<tag>-{en,zh,ja}.md`
   (`pnpm release:notes --tag <tag> --scaffold` drafts them); the release
   body links them and lists the commits either way.
2. Merge to `main` and wait for CI to pass.
3. Tag and push: `git tag v4.1.0 && git push origin v4.1.0`
   (or `v4.1.0-beta.1` for a pre-release).
4. Check the `Release` workflow run, including the `Verify the channel
   endpoints serve this release` step and, for stable tags, `Verify stable
   release is served by /releases/latest`.

## Windows code signing (CCS-802)

The Windows MSI installers and portable executables (x64 and ARM64) are
signed with [Azure Artifact Signing](https://learn.microsoft.com/azure/artifact-signing/)
(formerly Trusted Signing). The release job writes a Tauri config overlay that
sets `bundle.windows.signCommand` to `scripts/windows-sign.ps1`, so Tauri signs
the app executable and the MSI while it bundles them. The script downloads
the pinned `Microsoft.ArtifactSigning.Client` package, checks that its dlib is
signed by Microsoft, and runs `signtool sign /fd SHA256 /tr
http://timestamp.acs.microsoft.com /td SHA256 /dlib …`. The `Verify Windows
code signatures` step then runs `signtool verify /pa` on every MSI and on the
executable inside every portable zip and fails the release if one is not
signed.

Configure, in the `release` environment (or at repository level):

| Kind | Name | Value |
| --- | --- | --- |
| Secret | `AZURE_TENANT_ID` | Entra ID tenant of the service principal |
| Secret | `AZURE_CLIENT_ID` | App registration (service principal) client id |
| Secret | `AZURE_CLIENT_SECRET` | Its client secret |
| Variable | `AZURE_SIGNING_ENDPOINT` | Account endpoint, e.g. `https://eus.codesigning.azure.net` |
| Variable | `AZURE_SIGNING_ACCOUNT` | Artifact Signing account name |
| Variable | `AZURE_SIGNING_PROFILE` | Certificate profile name (public trust) |

The service principal needs the **Artifact Signing Certificate Profile
Signer** role on the certificate profile. Until all six are set, Windows
builds are produced **unsigned** and both the configuration step and the
verification step print a warning annotation; nothing else changes.

To check a downloaded artifact by hand: `signtool verify /pa /v
CC-Switch-vX.Y.Z-Windows.msi` (or right-click → Properties → Digital
Signatures).

## Checksums, SBOM and provenance (CCS-803)

The last job of the release (`Checksums, SBOM and provenance`) runs after
every other job has uploaded its assets and adds to the release:

- `CC-Switch-<tag>-cargo.cdx.json` and `CC-Switch-<tag>-npm.cdx.json` —
  CycloneDX SBOMs of the Rust (`src-tauri/Cargo.lock`) and npm
  (`pnpm-lock.yaml`) dependency trees, generated with syft;
- `SHA256SUMS` — SHA-256 of every other asset, including the SBOMs,
  `latest.json` and `pricing.json(.minisig)`;
- a SLSA build-provenance attestation (`actions/attest-build-provenance`)
  for every asset, `SHA256SUMS` included.

The job then downloads the release again and fails unless
`sha256sum -c SHA256SUMS` and `gh attestation verify <asset> --repo <repo>`
pass for every asset.

Users can check a download with:

```sh
sha256sum -c SHA256SUMS --ignore-missing
gh attestation verify CC-Switch-v4.1.0-Windows.msi --repo farion1231/cc-switch
```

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
