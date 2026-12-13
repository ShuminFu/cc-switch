# Release process

Releases are built by `.github/workflows/release.yml` when a `v*` tag is pushed.

## 1. Bump the version

The version lives in three files and all three must match the tag:

- `package.json` → `version`
- `src-tauri/Cargo.toml` → `[package] version` (and refresh `src-tauri/Cargo.lock`)
- `src-tauri/tauri.conf.json` → `version`

Check locally before tagging:

```bash
node scripts/check-release-version.mjs v3.17.1
```

The workflow's `verify-version` job runs the same check and fails before any
build leg starts if the tag and the manifests disagree. A mismatch would ship
binaries that report the old version while `latest.json` announces the new one,
so clients would download the same update on every start.

## 2. Tag and push

```bash
git tag v3.17.1
git push origin v3.17.1
```

The `release` job builds five legs (Windows x64, Windows ARM64, Linux x64,
Linux ARM64, macOS universal). Each leg compiles without signing secrets, then
bundles and signs the updater artifact in a separate step. A leg fails if its
updater artifact or its `.sig` is missing:

| Leg           | Updater artifact                        | `latest.json` keys                |
| ------------- | --------------------------------------- | --------------------------------- |
| macOS         | `CC-Switch-<tag>-macOS.tar.gz`          | `darwin-aarch64`, `darwin-x86_64` |
| Windows x64   | `CC-Switch-<tag>-Windows.msi`           | `windows-x86_64`                  |
| Windows ARM64 | `CC-Switch-<tag>-Windows-arm64.msi`     | `windows-aarch64`                 |
| Linux x64     | `CC-Switch-<tag>-Linux-x86_64.AppImage` | `linux-x86_64`                    |
| Linux ARM64   | `CC-Switch-<tag>-Linux-arm64.AppImage`  | `linux-aarch64`                   |

`publish-release` uploads all assets to a GitHub release marked **pre-release**.
`assemble-latest-json` then builds `latest.json` with `jq`, checks it with
`jq -e` (version equals the tag, all six platform keys present, every signature
and URL non-empty) and uploads it to the same release.

## 3. Promote the pre-release

The updater endpoint in `tauri.conf.json` is
`https://github.com/farion1231/cc-switch/releases/latest/download/latest.json`.
GitHub's `latest` alias ignores pre-releases, so **no client sees the update
until the release is promoted**. After smoke-testing the downloads:

1. Install at least one build and confirm it reports the new version.
2. Confirm `latest.json` is attached to the release and lists all six platforms.
3. Promote the release, either in the GitHub UI (edit the release, untick
   "Set as a pre-release", tick "Set as the latest release") or with:

   ```bash
   gh release edit v3.17.1 --prerelease=false --latest
   ```

From that moment installed clients pick up the update. To pull a bad release,
mark it as a pre-release again (or promote the previous release with
`--latest`); clients then fall back to the previous `latest.json`.

## Secrets used

| Secret                                                                 | Used by                                                                      |
| ---------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| `TAURI_SIGNING_PRIVATE_KEY`                                            | "Prepare Tauri signing key" (written to a temp file, deleted after bundling) |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`                                   | "Bundle and sign" steps only                                                 |
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `KEYCHAIN_PASSWORD` | "Import Apple signing certificate"                                           |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`                          | macOS bundle and DMG notarization steps                                      |

Build legs run with `contents: read`; only `publish-release` and
`assemble-latest-json` get `contents: write`.
