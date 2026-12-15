# Release Signing Key Management

Runbook for the keys and credentials the release workflow (`.github/workflows/release.yml`)
uses (CI-36). Keep this page current whenever a secret is added, rotated or removed. All
secrets live in the **`release` GitHub environment** (Settings → Environments → `release`),
which should require a maintainer's approval.

## Inventory

| Key / credential | Secret names | Used for | If lost | If leaked |
| --- | --- | --- | --- | --- |
| **Updater signing key** (minisign) | `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Signs every updater artifact; installed apps verify against the public key in `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`) | **Installed apps can never auto-update again.** Users must download a new build manually | An attacker who also controls the download URL can push an "update" to every user |
| **Preset catalog signing key** (minisign, CCS-013) | `CATALOG_SIGNING_KEY` (base64 of the two-line secret key file), `CATALOG_SIGNING_KEY_PASSWORD` | Signs `preset-catalog-v1.json` in the `sign-catalog` job; installed apps verify against `CATALOG_PUBLIC_KEYS` in `src-tauri/src/services/catalog.rs`. A separate key from the updater key | Apps keep the bundled catalog; add a new key (see "Rotating the catalog key") | An attacker who also controls the download URL can change the preset templates offered when adding a provider (never existing providers) |
| Apple Developer ID certificate | `APPLE_CERTIFICATE` (base64 `.p12`), `APPLE_CERTIFICATE_PASSWORD`, `KEYCHAIN_PASSWORD` | Code-signs the macOS app and DMG | Re-issue from the Apple Developer account; no user impact | Revoke in the Apple Developer account immediately; Apple's revocation also stops Gatekeeper accepting software signed with it |
| Notarization: App Store Connect API key (preferred) | `APPLE_API_KEY_ID`, `APPLE_API_ISSUER`, `APPLE_API_KEY_P8` | `xcrun notarytool` for the app and DMG (`scripts/ci/notarize-macos.sh`) | Create a new key | Revoke it in App Store Connect → Users and Access → Integrations |
| Notarization: Apple ID (legacy fallback) | `APPLE_ID`, `APPLE_PASSWORD` (app-specific password), `APPLE_TEAM_ID` | Same, used only when the API key secrets are absent | Generate a new app-specific password | Revoke the app-specific password at appleid.apple.com |
| Windows Authenticode certificate (optional) | `WINDOWS_CERTIFICATE` (base64 `.pfx`), `WINDOWS_CERTIFICATE_PASSWORD` | Signs `cc-switch.exe` and the MSI (CI-01). Without it Windows assets ship unsigned | Re-issue from the CA; no user impact | Ask the CA to revoke it |
| Upstream mirror token (optional, CCS-045) | `UPSTREAM_MIRROR_TOKEN` (repository secret, not the `release` environment) | `.github/workflows/upstream-sync.yml` `mirror` job, only when the `UPSTREAM_MIRROR` variable is `true`: fast-forwards the `upstream-mirror` branch to upstream's main. A fine-grained PAT or GitHub App token for this repository with **Contents: write** and **Workflows: write**; `GITHUB_TOKEN` cannot push commits that touch `.github/workflows/` | The mirror job fails with a clear error; the drift report is unaffected. Create a new token | Revoke it in the token owner's settings (or the App installation); it can push any branch, including workflow files, so treat it like a maintainer credential |
| `GITHUB_TOKEN` | automatic | Creating the release; attestations (`id-token: write`) | — | Scoped to the run |

## Fork release channel (CCS-013)

This fork must never be updated by upstream's (farion1231/cc-switch) releases: upstream refuses
the fork's newer database schema and drops fork-only settings keys. So fork builds trust only
fork keys and fetch only fork URLs:

| Setting | Where | Fork value |
| --- | --- | --- |
| Updater public key | `src-tauri/tauri.conf.json` `plugins.updater.pubkey` | The fork updater key. **Until the maintainer sets it, a clearly marked placeholder**: the in-app updater then refuses to check or install (`release_channel::ensure_updater_configured`) and points users at the fork's releases page |
| Updater endpoints | `src-tauri/tauri.conf.json` `plugins.updater.endpoints` | `https://github.com/ShuminFu/cc-switch/releases/latest/download/latest.json` only (no `dl.ccswitch.io`, which upstream owns) |
| Catalog URL | `CATALOG_URL` in `src-tauri/src/services/catalog.rs` | The fork's `preset-catalog-v1.json` release asset |
| Catalog keys | `CATALOG_PUBLIC_KEYS` in `src-tauri/src/services/catalog.rs` | Newest first. **Empty until the maintainer sets it**: the remote catalog fetch is then off and the bundled catalog is used |

`release.yml` runs `node scripts/ci/check-release-channel.mjs --strict` before a real release and
fails while the updater key is the placeholder or upstream's, an endpoint or the catalog URL is not
this repository's, or a catalog key equals the updater key. Run it locally without `--strict` to
see the current state.

One-time setup by the maintainer:

1. Updater key: `pnpm tauri signer generate -w cc-switch-fork-updater.key`. Put the public key
   (the base64 `.pub` content, exactly as Tauri prints it) into `plugins.updater.pubkey`, and the
   private key and password into the `TAURI_SIGNING_PRIVATE_KEY[_PASSWORD]` secrets of the
   `release` environment.
2. Catalog key: `minisign -G -p catalog.pub -s catalog.key`. Put the key line of `catalog.pub`
   (starts with `RW`) into `CATALOG_PUBLIC_KEYS`, `base64 -w0 catalog.key` into the
   `CATALOG_SIGNING_KEY` secret and its password into `CATALOG_SIGNING_KEY_PASSWORD`.
3. Run `node scripts/ci/check-release-channel.mjs`; it must print "Release channel is fork-owned."
4. Ship the first fork release as a manual download: builds made before step 1 cannot verify
   any update.

Version numbers do not need to sort above upstream's: the fork updater never reads upstream's
manifest, and upstream's updater never reads the fork's.

### Rotating the catalog key

`CATALOG_PUBLIC_KEYS` is a rotation list, so the catalog key can change without a gap:

1. Generate a new key and add its public key at the **front** of `CATALOG_PUBLIC_KEYS`, keeping
   the old one. Release.
2. Switch the `CATALOG_SIGNING_KEY[_PASSWORD]` secrets to the new key. The `sign-catalog` job
   verifies the signature against the first key in the list.
3. One release later, remove the old key from the list.

If the catalog key leaks, remove it from the list in an emergency release; until users update,
an attacker can only change the templates offered when adding a provider.

## Custody

- At least **two maintainers** hold an offline copy of the updater private key and its
  password (password manager entry plus an encrypted offline backup). Record who in the
  maintainers' private notes, not in this repository.
- The minisign key file is stored as-is: the two-line file that starts with
  `untrusted comment:`, base64-encoded as one line, is what `tauri signer generate` produces and
  what the workflow expects. The "Prepare Tauri signing key" step also accepts the raw two-line
  file and the bare key line for compatibility; when the secret is next re-entered, store the
  base64 form and the other branches can be deleted.
- Never paste a key into an issue, PR, chat or log. The workflow writes keys only to
  `$RUNNER_TEMP` with `umask 077`, masks them, and deletes them in the final step.

## Routine rotation

| What | When | How |
| --- | --- | --- |
| Apple app-specific password | Yearly, or when the person who owns the Apple ID leaves | Prefer replacing it with an App Store Connect API key (team-owned), then delete `APPLE_ID` / `APPLE_PASSWORD` |
| App Store Connect API key | Yearly | Create a new key with the Developer role, update the three secrets, run a signed dry run (`workflow_dispatch`, `sign: true`), revoke the old key |
| Apple / Windows certificates | Before expiry (the workflow logs the Windows certificate's expiry date) | Re-issue, update the secrets, signed dry run |
| Updater key | Only when compromised or when a stronger scheme is adopted | See below; it needs a release in between |

## Rotating the updater key

Tauri's updater trusts exactly **one** public key, the one compiled into the installed app. A new
key therefore has to reach users inside an update signed with the **old** key:

1. Generate a new key pair: `pnpm tauri signer generate -w cc-switch-updater-v2.key`.
2. Release N: put the new public key into `src-tauri/tauri.conf.json` and ship the release
   **signed with the old key** (secrets unchanged). Installed apps verify it with the old key
   they trust, install it, and from then on trust only the new key.
3. Switch the `TAURI_SIGNING_PRIVATE_KEY[_PASSWORD]` secrets to the new key.
4. Release N+1 onwards is signed with the new key.
5. Users who skip release N cannot auto-update past it; say so in the release notes of N+1 and
   keep N downloadable.

## Incident: updater key leaked

1. Assume an attacker can sign updates. Rotate immediately following the steps above, with
   release N as an emergency patch release.
2. Publish a GitHub security advisory telling users to update to N manually from the Releases
   page and to verify `SHA256SUMS` and the provenance attestation
   ([SECURITY.md](../../SECURITY.md#verifying-a-download)).
3. Review recent releases' `latest.json` and attestations for artifacts you did not build.

## Incident: updater key lost

1. Installed apps can no longer auto-update. Generate a new key, put its public key into
   `tauri.conf.json` and release normally.
2. Tell users in the release notes, the README and a pinned issue that this one update must be
   installed manually; after that, auto-update works again.

## Tabletop check

Once a year, a second maintainer walks through "updater key lost" and "updater key leaked"
using only this page and [RELEASING.md](../../RELEASING.md), and fixes whatever was unclear.
