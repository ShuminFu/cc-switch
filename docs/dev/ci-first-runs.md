# First CI runs (CA-03)

Jobs that are in the repository but have never had a green run on GitHub, with the command that starts each one. The owner starts them (`node scripts/ci-first-runs.mjs plan` prints the list), fixes or reports what fails, and records the first green run:

```bash
node scripts/ci-first-runs.mjs record keychain-linux https://github.com/<owner>/<repo>/actions/runs/<id>
```

The table is generated from `scripts/lib/ci-inventory.mjs`; `tests/scripts/ciInventory.test.ts` fails when a listed job or matrix leg disappears from `.github/workflows/`, when a workflow that must be started by hand has no `workflow_dispatch`, or when a required check is renamed or path-filtered.

Once `keychain-linux` and `e2e-desktop` are green, make the checks required: `node scripts/ci-first-runs.mjs protect --repo <owner>/<repo>` (dry run) and again with `--apply`. It adds **Frontend Checks**, **Backend Checks** (which now also needs `keychain-linux`) and **Desktop E2E** to the required checks of `main` and keeps any existing ones.

<!-- ci-first-runs -->
| Id | Ticket | Workflow / jobs | What | Start | First green run |
|---|---|---|---|---|---|
| `keychain-linux` | NX-10 | `ci.yml` `keychain-linux` | OS keychain round-trip against gnome-keyring (Secret Service) | `gh workflow run ci.yml --ref main` | _pending_ |
| `rust-cross-arm64` | PL-11 | `ci.yml` `rust-cross` | ARM64 Linux and Windows legs of `Rust checks` | `gh workflow run ci.yml --ref main` | _pending_ |
| `ci-build` | QA-07 | `ci.yml` `build` | `Build (Linux, no bundle)`: renderer + `tauri build --no-bundle` | `gh workflow run ci.yml --ref main` | _pending_ |
| `proxy-image-ci` | MO-02 | `ci.yml` `proxy-image` | headless proxy image builds, runs as uid 10001, /health, 401 without key | `gh workflow run ci.yml --ref main` | _pending_ |
| `e2e-desktop` | DX-04, AX-02 | `e2e-desktop.yml` `e2e` | WebdriverIO smoke specs incl. `04-zoom.e2e.ts` at 150 % (screenshots artifact) | `gh workflow run e2e-desktop.yml --ref main` | _pending_ |
| `fuzz` | SR-02 | `fuzz.yml` `fuzz` | cargo-fuzz targets sse, deeplink, config_merge (nightly); crash opens an issue | `gh workflow run fuzz.yml --ref main -f seconds=120` | _pending_ |
| `bench` | DX-05, QA-07 | `bench.yml` `bench` | criterion benches, absolute budgets (src-tauri/benches/budgets.json); the main run stores the baseline | `gh workflow run bench.yml --ref main` | _pending_ |
| `soak` | QA-06 | `soak.yml` `soak` | proxy soak (short run first, then the 10-minute default) | `gh workflow run soak.yml --ref main -f seconds=120 -f clients=20` | _pending_ |
| `jetbrains` | CA-23 | `jetbrains.yml` `core`, `plugin`, `smoke` | plugin core tests, platform tests + verifier, runIde smoke under Xvfb (publish stays off) | `gh workflow run jetbrains.yml --ref main` | _pending_ |
| `catalog-dry-run` | CA-02 | `catalog.yml` `publish` | build, sign and check catalog.json without uploading | `gh workflow run catalog.yml --ref main -f dry_run=true` | _pending_ |
| `release-beta` | CA-01, CA-04, CA-05, MO-02 | `release.yml` `release`, `publish-release`, `assemble-latest-json`, `proxy-image`, `vscode-extension` | signed beta release: signature table in the run summary, CLI signing, .vsix, GHCR proxy image | `git tag v<next>-beta.1 && git push origin v<next>-beta.1` | _pending_ |
| `release-stable` | CA-05, CA-06 | `release.yml` `assemble-latest-json`, `vscode-extension`, `package-submit` | first stable release after the secrets: package manifests, Marketplace / Open VSX publish, package-manager PRs | `git tag v<next> && git push origin v<next>` | _pending_ |
<!-- /ci-first-runs -->
