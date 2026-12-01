# Releasing CC Switch

The runbook for cutting a release, the secrets it needs and how the signing keys
are kept. Everything here runs in GitHub Actions; a maintainer needs write access
to the repository and approval rights on the `release` environment.

| Workflow | Runs | Does |
|----------|------|------|
| `ci.yml` | every PR and push to `main` | frontend + backend checks (Linux, Windows), coverage, `cargo deny`, `pnpm audit`, actionlint + zizmor |
| `ci-macos.yml` | `main`, nightly, PRs labelled `ci:macos`, manual | backend checks on macOS; cancels itself with an error if no runner appears in 15 min |
| `e2e.yml` | every PR and push to `main` | tauri-driver smoke test; Claude Code / Codex / Gemini CLI through the proxy |
| `release.yml` | tag `v*`, or manual (dry run) | preflight → builds (5 platforms) + SBOMs → checksums, provenance, **pre-release** |
| `release-promote.yml` | manual | verifies a pre-release and makes it the stable `latest` the updater serves |

## 1. Secrets and variables

All release secrets live in the **`release` environment** (Settings →
Environments → `release`), not as repository secrets, so only jobs that declare
`environment: release` can read them. Protect the environment:

- **Required reviewers**: at least one maintainer other than the person
  tagging approves each run.
- **Deployment branches and tags**: selected tags `v*` plus `main` (the dry run
  runs from a branch you dispatch it on; restrict to `main` if you prefer).

| Name | Kind | Used for |
|------|------|----------|
| `TAURI_SIGNING_PRIVATE_KEY` | secret | Updater signing key (minisign). Accepted as the file `tauri signer generate` writes (one base64 line), the two-line key text, or the bare second line. |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | secret | Its password (empty if none). |
| `APPLE_CERTIFICATE` | secret | Base64 of the "Developer ID Application" certificate + key exported as `.p12`. |
| `APPLE_CERTIFICATE_PASSWORD` | secret | The `.p12` password. |
| `KEYCHAIN_PASSWORD` | secret | Any random string; protects the throw-away keychain on the runner. |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` | secrets | Notarization: Apple ID, an **app-specific password** for it, and the team id. |
| `WINDOWS_CERTIFICATE` | secret | *Option A* — base64 of an OV/EV code-signing certificate exported as `.pfx` (with private key). |
| `WINDOWS_CERTIFICATE_PASSWORD` | secret | *Option A* — the `.pfx` password. |
| `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` | secrets | *Option B* — Azure Artifact Signing (formerly Trusted Signing): an app registration with the "Artifact Signing Certificate Profile Signer" role. |
| `AZURE_SIGNING_ENDPOINT` | variable | *Option B* — e.g. `https://wus2.codesigning.azure.net`. |
| `AZURE_SIGNING_ACCOUNT` | variable | *Option B* — the Artifact Signing account name. |
| `AZURE_CERTIFICATE_PROFILE` | variable | *Option B* — the certificate profile name. |

Windows signing (REL-04) switches itself on: with `WINDOWS_CERTIFICATE` set the
PFX is imported into the runner's user store and `signtool` signs by thumbprint;
otherwise, with `AZURE_CLIENT_SECRET` and `AZURE_SIGNING_ACCOUNT` set,
`artifact-signing-cli` signs through Azure; with neither, the build is unsigned
and the run shows an "Unsigned Windows build" warning. When it signs, Tauri runs
`scripts/release-tools/windows-sign.ps1` for the app binary and the MSI; the
script verifies each signature (`signtool verify /pa`, `Get-AuthenticodeSignature`),
and "Prepare Windows Assets" verifies the MSI and the portable exe again and
fails the build if either is not validly signed.

EV certificates bought since 2023 live on a hardware token or cloud HSM and
cannot be exported as `.pfx`; use Option B (or a cloud HSM with its own signing
tool in `windows-sign.ps1`).

## 2. Cutting a release

Replace `3.18.0` with the new version throughout.

1. **Versions.** On a branch, set the version in all four places and refresh the
   lockfile:
   - `package.json` → `"version"`
   - `src-tauri/tauri.conf.json` → `"version"`
   - `src-tauri/Cargo.toml` → `[package] version`
   - `src-tauri/Cargo.lock` → run `cargo check --manifest-path src-tauri/Cargo.toml`
2. **Notes.** Write `docs/release-notes/v3.18.0-en.md`, `-zh.md`, `-ja.md`
   (copy the previous release's structure). The first blockquote paragraph of
   the English file is the summary the **in-app updater** shows; the whole
   English file becomes the GitHub release body (relative links are rewritten
   to the tag). Move the `## [Unreleased]` entries of `CHANGELOG.md` under
   `## [3.18.0] - <date>`.
3. **Preflight locally.**
   `node scripts/release-tools/preflight.mjs --tag v3.18.0` must print
   `✓ preflight passed`.
4. **Merge** the PR. Wait until **CI is green on the merge commit** of `main`
   (the release preflight checks exactly that commit).
5. **Dry run.** Actions → Release → *Run workflow* on `main`, tag `v3.18.0`,
   *dry run* checked. It runs preflight, all five builds (signed, if the
   environment's secrets are available to the run), the SBOMs and the
   assembly, and uploads `dry-run-release` (latest.json, SHA256SUMS, the
   release body) plus every build's assets. Nothing is published. Look at the
   body and latest.json.
6. **Tag and push.**
   ```sh
   git switch main && git pull
   git tag -s v3.18.0 -m "CC Switch v3.18.0"   # or -a if you do not sign tags
   git push origin v3.18.0
   ```
   Approve the `release` environment when asked. The run publishes a
   **pre-release** with every asset, `latest.json`, `SHA256SUMS`, the two SBOMs
   and a provenance attestation. Users are not offered it yet.
7. **Check the pre-release.**
   - Download it and verify it as described in SECURITY.md → *Verifying a
     release* (`sha256sum -c`, `gh attestation verify`).
   - Install on Windows (SmartScreen shows the publisher when signed), macOS
     (opens without a Gatekeeper prompt) and one Linux format.
   - Optional: point a previous version at the pre-release's `latest.json` to
     test the update path.
8. **Promote.** Actions → *Release: promote* → tag `v3.18.0`. It re-verifies the
   checksums and the attestation, marks the release as the stable latest and
   checks that `releases/latest/download/latest.json` now serves 3.18.0. From
   then on the in-app updater offers it.

Pre-release tags (`v3.18.0-beta.1`) go through steps 1–7 only; the promote
workflow refuses them, so they never reach the updater.

### If something goes wrong

| Situation | Action |
|-----------|--------|
| Preflight fails | Fix the version / notes, merge, wait for CI, re-run (re-push the tag with `git push --force origin v3.18.0` only if the tag was never published). |
| One platform's build fails | Nothing was published (publishing waits for every build). Fix and push a new tag `v3.18.1`, or re-run the failed job if it was a flake. |
| macOS runner never starts | Re-run later; the release cannot publish without the macOS build. |
| A bad build was **published but not promoted** | Delete the pre-release and its tag; users never saw it. |
| A bad build was **promoted** | Immediately run `gh release edit v<previous> --latest` so the updater serves the previous version again (users who already updated stay on the bad one), then release a fixed patch version. |

## 3. Debug symbols

Each release attaches symbols for crash reports:

- `CC-Switch-<tag>-Windows[-arm64]-pdb.zip` — `cc_switch.pdb`. Open a crash dump
  in WinDbg / Visual Studio with the folder holding the `.pdb` on the symbol path.
- `CC-Switch-<tag>-macOS-dSYM.zip` — one `.dSYM` per architecture. Symbolicate
  with `atos -o cc-switch-aarch64-apple-darwin.dSYM/Contents/Resources/DWARF/cc-switch -arch arm64 -l <load address> <addresses>`.
- `CC-Switch-<tag>-Linux-<arch>-debug.tar.gz` — `cc-switch.debug`, the split
  DWARF of the binary inside the AppImage / `.deb` / `.rpm`. The shipped binary
  carries a `.gnu_debuglink` to it, so `gdb` finds it when the file sits next
  to the binary or under `/usr/lib/debug`; for a single address use
  `addr2line -e cc-switch.debug -f -C <address>`.

The shipped binaries stay stripped: the workflow sets
`CARGO_PROFILE_RELEASE_DEBUG=line-tables-only` (plus `split-debuginfo=packed` on
macOS and `strip=none` on Windows, where MSVC keeps debug info in the `.pdb`
anyway) only for the release build. On Linux it builds with `strip=none`
(`tauri build --no-bundle`), copies the debug sections out with
`objcopy --only-keep-debug`, strips the binary with `objcopy --strip-all`, adds
the `--add-gnu-debuglink`, and only then bundles it (`tauri bundle`).

## 4. Key custody

### Updater signing key (most critical)

Every installed copy of CC Switch trusts exactly one public key, embedded at
build time from `src-tauri/tauri.conf.json` → `plugins.updater.pubkey`. Whoever
holds the matching private key can push an update to every user.

- **Where it lives**: the `TAURI_SIGNING_PRIVATE_KEY` secret of the `release`
  environment, and an **offline backup** (key file + password) in the
  maintainers' password manager, accessible to two maintainers. No copy on
  laptops or in chat.
- **Never** print it in a workflow: the release workflow reads it only through
  `env:`, writes it to a temp file that is deleted in the always-run cleanup
  step, and never echoes any part of it.
- **Losing it**: existing installs can no longer be updated automatically.
  Users must download the next version by hand (announce it in the release
  notes and on the website).

**Rotating** (scheduled, or after a suspected leak):

1. `pnpm tauri signer generate -w ~/.tauri/cc-switch-<year>.key` (set a password).
2. Release **N** (a normal release) is still signed with the **old** key but
   ships the **new** public key in `tauri.conf.json`. Installs update to N with
   the old key and from then on trust only the new one.
3. Replace `TAURI_SIGNING_PRIVATE_KEY` / `_PASSWORD` with the new key; release
   **N+1** onwards are signed with it. Keep the old key until N has been out
   long enough (most users updated), then destroy it.

If the key **leaked**, do the same immediately; anyone still on a version older
than N trusts the leaked key, so say so in N's release notes.

### Apple Developer ID

- The `.p12` (certificate + private key) is exported from the Keychain of the
  account holder; keep the original in the password manager.
- Developer ID certificates last 5 years: create the new one before expiry,
  re-export, update `APPLE_CERTIFICATE` / `APPLE_CERTIFICATE_PASSWORD`.
- `APPLE_PASSWORD` is an app-specific password; revoke and replace it at
  appleid.apple.com if leaked. Notarization failures show the reason in the
  "Build Tauri App (macOS)" / "Notarize macOS DMG" logs (`xcrun notarytool log <id>`).

### Windows code signing

- Option A: the `.pfx` and its password live only in the `release` environment
  and the password manager. Renew before expiry (1–3 years) and replace the
  secret; timestamped signatures stay valid after the certificate expires.
- Option B: rotate `AZURE_CLIENT_SECRET` before it expires; the certificates
  themselves are managed (and rotated daily) by Azure.

## 5. Flatpak

The Flatpak is not built by CI. To build it from a release's `.deb`, follow
`flatpak/README.md`; the manifest grants Secret Service access (so the vault
works) and only the managed config directories.
