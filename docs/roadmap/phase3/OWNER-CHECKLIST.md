# Owner checklist: CA-01 … CA-08

Everything code-side for these carry-overs is in the repository (ADR-0026). What is left needs the repository owner: secrets, certificates, store accounts, GitHub settings, workflow runs and human reviewers. Do the sections in this order; each ends with the acceptance boxes it lets you tick in [tickets.md](tickets.md).

Conventions: commands run from a clone of the repository with `gh` logged in as an admin. `OWNER/REPO` is the GitHub repository (e.g. `farion1231/cc-switch`). Secrets can be repository secrets or secrets of the `release` environment (the release build job uses that environment); `gh secret set NAME` reads the value from stdin.

## 0. Before you start

- [ ] Merge the branch that contains this file.
- [ ] Run the local gate once: `pnpm test:unit tests/scripts` (signature, catalog, CI-inventory, packaging, i18n-review and screen-reader script tests).

## 1. CA-03 (part 1): first runs of the dormant CI jobs

No secrets needed; start here because it gives fast feedback.

1. `node scripts/ci-first-runs.mjs plan` lists the jobs and the command that starts each one (`gh workflow run ci.yml`, `e2e-desktop.yml`, `fuzz.yml -f seconds=120`, `bench.yml`, `soak.yml -f seconds=120 -f clients=20`, `jetbrains.yml`, `catalog.yml -f dry_run=true`).
2. Start them, then watch: `gh run list --workflow <file> --limit 3`, `gh run view <id> --log-failed`.
3. Fix what fails (or open an issue and leave the job out of the required checks). Notes:
   - `fuzz.yml` needs `issues: write` (granted in the workflow); if your organization restricts `GITHUB_TOKEN`, allow it under Settings → Actions → General → Workflow permissions.
   - `bench.yml` stores its baseline on the first `main` run; the first PR run after that compares against it.
   - `jetbrains.yml` publishing stays off (`publish` input false); its Marketplace secrets belong to CA-23.
4. Record each green run: `node scripts/ci-first-runs.mjs record <id> <run URL>` (writes [docs/dev/ci-first-runs.md](../../dev/ci-first-runs.md)), commit, and link that file from the phase-3 STATUS.

The `release-beta` and `release-stable` rows are recorded in sections 2 and 6.

## 2. CA-01: Windows / Linux signing and a signed beta

1. **Windows certificate.** Buy an OV or EV code-signing certificate that can be exported as `.pfx` (an EV certificate on a hardware token cannot; then use Azure Trusted Signing and adapt the *Import Windows code signing certificate* step).
   - `gh secret set WINDOWS_CERTIFICATE < <(base64 -w0 codesign.pfx)` (PowerShell: `[Convert]::ToBase64String([IO.File]::ReadAllBytes("codesign.pfx")) | gh secret set WINDOWS_CERTIFICATE`)
   - `gh secret set WINDOWS_CERTIFICATE_PASSWORD`
2. **Linux release key.** Use RSA (the Ubuntu 22.04 `rpm` used for `rpm --addsign` cannot sign with Ed25519):
   - `gpg --quick-gen-key "CC Switch Release <release-address>" rsa4096 sign 3y`
   - `gpg --armor --export-secret-keys <FPR> | gh secret set LINUX_GPG_PRIVATE_KEY`
   - `gh secret set LINUX_GPG_PASSPHRASE`
   - Keep an offline backup of the key and a revocation certificate (`gpg --gen-revoke <FPR>`).
3. **Pin the fingerprint:** `node scripts/verify-release.mjs pin <FPR>` updates `packaging/signing/release-key.json`, SECURITY.md and the user manual's install page. Commit it before tagging, so the release check enforces it.
4. **Cut a beta:** bump the version as in [docs/dev/releasing.md](../../dev/releasing.md), then `git tag vX.Y.Z-beta.1 && git push origin vX.Y.Z-beta.1`.
5. **Check the run** (`gh run watch`):
   - Windows legs: *Verify Windows signatures* prints `signtool verify /pa` for the MSI and `cc-switch.exe` (and the run summary lists them).
   - *Publish GitHub Release* → *Verify release signatures*: the table shows `updater`, `gpg` (fingerprint pinned), `authenticode` and `macos-cli` rows, all ok.
6. **Check the published files yourself:** `gh release download vX.Y.Z-beta.1 --dir dl && node scripts/verify-release.mjs --assets dl --require gpg,authenticode,macos-cli`, and on Linux `gpg --import dl/cc-switch-release-key.asc && gpg --verify dl/CC-Switch-vX.Y.Z-beta.1-Linux-x86_64.deb.asc dl/CC-Switch-vX.Y.Z-beta.1-Linux-x86_64.deb`.
7. **Ratchet:** `gh variable set REQUIRE_SIGNING --body true` (from now on a missing certificate or key fails the release).
8. `node scripts/ci-first-runs.mjs record release-beta <run URL>`; link the run from STATUS.

Tick CA-01: *signtool verify /pa passing* and *gpg --verify passes*.

## 3. CA-04: signed CLI binaries

No new secrets: the macOS step reuses `APPLE_*`, Windows reuses the certificate from section 2, Linux the release key. The beta of section 2 already signed them.

1. In the beta run: macOS leg *Sign and notarize companion CLI (macOS)* ends with `spctl --assess --type install` accepted; Windows legs *Sign companion CLI (Windows)* show `signtool verify /pa` for `cc-switch-cli-*.exe`; the release table has `gpg` rows for `cc-switch-cli-*-Linux-*`.
2. On a Mac, with the downloaded file (quarantine attribute intact): `spctl --assess --type install -vv cc-switch-cli-vX.Y.Z-beta.1-macOS` → `accepted`, `source=Notarized Developer ID`.

Tick CA-04: both boxes.

## 4. CA-02: a preset through the remote catalog

1. Add one real vendor preset to `catalog/presets.json` (same shape as the bundled presets of that app: `name`, `settingsConfig`, …). The name must not match a bundled preset; `pnpm test:unit tests/scripts/catalogCheck.test.ts` checks that. Commit.
2. Dry run: `gh workflow run catalog.yml -f dry_run=true`; the run summary shows *Catalog check: PASS* and the preset count; the `catalog-dry-run` artifact has the signed file.
3. Publish: `gh workflow run catalog.yml` (uploads `catalog.json` + `.sig` to the latest stable release). Check: `gh release download --pattern 'catalog.json*' --dir cat --clobber && node scripts/catalog-check.mjs verify cat/catalog.json`.
4. Fresh install: on a machine (or user account) without `~/.cc-switch`, install the current release and start it; open *Add provider* for that app: the preset is at the end of the list. (An existing install picks it up within a day, or at once after deleting `~/.cc-switch/catalog/` and restarting.)
5. Tamper check: quit the app, `node scripts/catalog-check.mjs tamper ~/.cc-switch/catalog`, start it offline: the preset is gone (bundled copy) and the log has `[catalog] ignoring cached catalog`. Quit, `node scripts/catalog-check.mjs restore ~/.cc-switch/catalog`. Write the result into STATUS.

Tick CA-02: both boxes.

## 5. CA-03 (part 2): required checks

After `keychain-linux` and `e2e-desktop` are green (section 1):

1. `node scripts/ci-first-runs.mjs protect --repo OWNER/REPO` prints the PATCH that adds **Frontend Checks**, **Backend Checks** (now also gated on `keychain-linux`) and **Desktop E2E** to the required checks of `main`, keeping existing ones.
2. Run it again with `--apply`. Check under Settings → Branches → `main`.

Tick CA-03: *one green run of each job linked from STATUS* (when every row of `docs/dev/ci-first-runs.md` has a run) and *backend.needs includes keychain-linux; branch protection lists Desktop E2E*.

## 6. CA-05: VS Code Marketplace and Open VSX

1. **Marketplace:** create the publisher `cc-switch` at <https://marketplace.visualstudio.com/manage> (it must equal `publisher` in `integrations/vscode/package.json`; if the id is taken, change it there and the test follows). Create an Azure DevOps personal access token with scope *Marketplace → Manage*, organization *All accessible organizations*: `gh secret set VSCE_PAT`.
2. **Open VSX:** sign in at <https://open-vsx.org> with GitHub, sign the publisher agreement, create an access token, then `npx ovsx create-namespace cc-switch -p <token>` once: `gh secret set OVSX_PAT`.
3. Optional local check: `cd integrations/vscode && npm ci && npm run package && code --install-extension cc-switch-vscode-*.vsix`; `node scripts/vscode-release.mjs publish --dry-run` shows what the release job will do.
4. The next **stable** tag publishes (`vscode-extension` job; it skips a registry that already has the version, so bump `version` in `integrations/vscode/package.json` for later updates). To publish without waiting: `VSCE_PAT=… OVSX_PAT=… node scripts/vscode-release.mjs publish --vsix <file from the release>`.
5. Check: `code --install-extension cc-switch.cc-switch-vscode` and the same in VSCodium (Open VSX); the `.vsix` is attached to the release.
6. `node scripts/ci-first-runs.mjs record release-stable <run URL>` once that release ran green.

Tick CA-05.

## 7. CA-06: Flathub, AUR, Homebrew, winget (and Scoop)

First submissions are manual; afterwards the `package-submit` release job opens the version bumps when its secrets exist.

1. Generate the manifests of the current stable release: `gh release download vX.Y.Z --dir dl && node scripts/build-packages.mjs --tag vX.Y.Z --assets dl --out packaging/out`.
2. **Homebrew:** `brew info --cask cc-switch`. If the cask exists in `Homebrew/homebrew-cask`, nothing to submit; otherwise open a PR adding `packaging/out/homebrew/cc-switch.rb` as `Casks/c/cc-switch.rb` (`brew audit --new --cask cc-switch` first). Then a classic PAT with `public_repo`: `gh secret set HOMEBREW_GITHUB_API_TOKEN`.
3. **winget:** `wingetcreate submit --token <PAT> packaging/out/winget/manifests/c/CCSwitch/CCSwitch/X.Y.Z` (Microsoft reviews the first one). Then `gh secret set WINGET_GITHUB_TOKEN` (PAT, `public_repo`).
4. **AUR:** check who maintains `cc-switch-bin` (`https://aur.archlinux.org/packages/cc-switch-bin`); take over or become co-maintainer if needed. Add a dedicated SSH key to the AUR account, test with `makepkg -si` in a clone with `packaging/out/aur/{PKGBUILD,.SRCINFO}`, push. Then `gh secret set AUR_SSH_PRIVATE_KEY < aur_deploy_key`.
5. **Flathub:**
   - Replace `--filesystem=home` in `flatpak/com.ccswitch.desktop.yml` with the precise grants from `flatpak/README.md` (add the folders of every app CC Switch manages that are missing there), and move `runtime-version` to a GNOME runtime Flathub still supports; `gh variable set FLATHUB_MIN_RUNTIME --body <oldest supported>`.
   - `node scripts/submit-packages.mjs flathub-check --manifests packaging/out --min-runtime <N>` must print *Flathub: ready* (regenerate `packaging/out` after editing).
   - Build and run locally: `flatpak-builder --user --install --force-clean build packaging/out/flatpak/com.ccswitch.desktop.yml && flatpak run com.ccswitch.desktop`.
   - Submit following Flathub's app-submission guide (PR against the `new-pr` branch of `flathub/flathub`). After acceptance, a PAT with write access to `flathub/com.ccswitch.desktop`: `gh secret set FLATHUB_TOKEN`.
6. **Scoop (optional):** pick the bucket, then `gh variable set SCOOP_BUCKET_REPO --body owner/bucket` and `gh secret set SCOOP_GITHUB_TOKEN`.
7. Check the next stable release: `node scripts/submit-packages.mjs --tag vX.Y.Z --manifests packaging/out --dry-run` shows the plan; the `package-submit` jobs' summaries show what ran.
8. On clean machines: `brew install --cask cc-switch`, `winget install CCSwitch.CCSwitch`, `yay -S cc-switch-bin`, `flatpak install flathub com.ccswitch.desktop` install the current release.

Tick CA-06.

## 8. CA-07: native-speaker review (de, fr, es, ko, pt-BR)

Per locale:

1. Find a reviewer (the *Translation review* issue template is a good place to ask).
2. `node scripts/i18n-review.mjs export --locale de --out i18n-review-out` and send `cc-switch-i18n-de.csv` + `README-de.md`.
3. When the sheet comes back: `node scripts/i18n-review.mjs apply --locale de --sheet returned.csv --reviewer <handle> --dry-run`, resolve rejected rows with the reviewer, then run it without `--dry-run`.
4. `node scripts/i18n-review.mjs status --write && pnpm i18n:check`, commit `src/i18n/locales/de.json`, `docs/dev/i18n-review/de.json` and `docs/dev/i18n-review.md`.

Tick CA-07 when all five rows of [docs/dev/i18n-review.md](../../dev/i18n-review.md) show a reviewer and date.

## 9. CA-08: VoiceOver and NVDA pass

Per OS (macOS + VoiceOver, Windows + NVDA), on the current release:

1. `node scripts/a11y-manual.mjs checklist --os macos --out voiceover.md` and `node scripts/a11y-manual.mjs template --os macos --out voiceover-results.csv`; give both to the tester.
2. With the filled sheet: `node scripts/a11y-manual.mjs record --os macos --results voiceover-results.csv --tester <handle> --version X.Y.Z --issues-dir a11y-issues`. It refuses incomplete sheets, writes one issue draft per finding with its `gh issue create` command, and fills the macOS row of the Results table in [docs/dev/accessibility.md](../../dev/accessibility.md).
3. File the issues, then re-run `record` with `--issue-refs "#n,#m"`; commit.
4. Fix every serious or critical finding (milestone M0), re-test those checks, record again: the row must say *no serious findings*.

Tick CA-08 when both rows record date, version and result with no open serious finding.
