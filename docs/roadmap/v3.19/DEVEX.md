# DEVEX — Tooling, CI, release, test infrastructure, contributor docs

Reviewed tickets selected for the v3.19 development phase. Each ticket was drafted by an area auditor (carried backlog items were re-validated against the code at commit `8e8ebd9`), checked by two independent adversarial skeptics, then ruled on and amended by a design reviewer. The **Review notes** of a ticket override its proposal where they differ. Line numbers refer to `8e8ebd9`.

| Ticket | Batch | Type | Priority | Effort | Title |
|---|---|---|---|---|---|
| [DEVEX-13](#devex-13) | C12 (wave 1) | security | P2 | S | Close secret-exposure gaps in the Vite config, the workflows' tokens and secrets, and the unused asset protocol |
| [DEVEX-06](#devex-06) | C12 (wave 1) | devex | P2 | S | Make the declared MSRV true and run CI on the pinned toolchain with --locked and --all-targets |
| [DEVEX-05](#devex-05) | C12 (wave 1) | refactor | P2 | S | Remove unused Rust crates and deduplicate the major versions our manifest causes |
| [DEVEX-31](#devex-31) | C12 (wave 1) | security | P2 | S | Pin third-party GitHub Actions to commit SHAs |
| [DEVEX-21](#devex-21) | C21 (wave 1) | test | P2 | M | Add an IPC contract test between invoke() calls, Rust command signatures and MSW handlers |

---

<a id="devex-13"></a>

### DEVEX-13: Close secret-exposure gaps in the Vite config, the workflows' tokens and secrets, and the unused asset protocol
- **Origin**: backlog DEVEX-13
- **Type**: security
- **Priority**: P2
- **Effort**: S
- **Files**: `vite.config.ts`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `src-tauri/tauri.conf.json`,
  `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `tests/config/buildSecurity.test.ts` (new)
- **Problem**:
  1. `vite.config.ts:30` `envPrefix: ["VITE_", "TAURI_"]`. During releases `TAURI_SIGNING_PRIVATE_KEY` and
     `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` are written to `$GITHUB_ENV` (`release.yml:221-223`) before `pnpm tauri build`
     runs `beforeBuildCommand` (`pnpm run build:renderer`). Only `import.meta.env.DEV` is used today
     (`SettingsPage.tsx:162`), but any future wholesale `import.meta.env` access would inline the **updater signing key**
     into shipped JS. Tauri 2's own variables use `TAURI_ENV_`.
  2. Tokens: `ci.yml` has no `permissions:` block and its checkouts (`:19`, `:68`) persist credentials. `release.yml:8-9`
     grants `contents: write` to **every** job; the `release` job (`:55-`) does not need it (it only uploads workflow
     artifacts; `GITHUB_TOKEN` is used only in `publish-release` and `assemble-latest-json`, which declare their own
     `contents: write` at `:629-630`, `:678-679`), yet its checkout (`:72`) persists that write token in `.git/config`
     while hundreds of crate build scripts, the Tauri CLI and pnpm's allowed install scripts run.
  3. Secrets are expanded directly into `release.yml` script bodies: signing key `:175`, `:181`; password `:222-223`;
     Apple secrets `:234`, `:242`, `:245`, `:250`, `:253`. The format-error path prints the first 10 characters of the key
     (`:202`). The value written to `GITHUB_ENV` is `KEY_B64` (`:211-221`), a re-encoding of the rebuilt key file, which
     is **not guaranteed** to be masked (the runner masks the secret and its base64 form; the raw two-line secret branch
     produces a different encoding).
  4. Orphaned asset protocol: `tauri.conf.json:30-33` enables `assetProtocol` with `"scope": []` and `Cargo.toml:31`
     enables `protocol-asset`, with 0 consumers (`convertFileSrc`, `asset://`, `asset.localhost`). SHELL-15 deferred it
     back here (`docs/roadmap/next-phase/SHELL.md:568`).
- **Proposed solution**:
  1. `envPrefix: ["VITE_", "TAURI_ENV_"]`.
  2. `ci.yml`: top-level `permissions: { contents: read }`; `persist-credentials: false` on both checkouts.
     `release.yml`: top-level `permissions: contents: read` (the two publishing jobs keep their own `contents: write`);
     `persist-credentials: false` on the `verify-version` and `release` checkouts.
  3. `release.yml`: pass secrets through each step's `env:` map (`TAURI_KEY_RAW`, `TAURI_KEY_PASSWORD`,
     `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `KEYCHAIN_PASSWORD`) and reference them as quoted shell
     variables; delete the key-prefix echo at `:202`; `echo "::add-mask::$KEY_B64"` before writing it to `$GITHUB_ENV`
     (and mask the password the same way). One `env:` map per step.
  4. Remove `app.security.assetProtocol` from `tauri.conf.json` and `"protocol-asset"` from the `tauri` features **together**
     (tauri-build fails when they disagree: `tauri-build-2.5.6/src/manifest.rs:72-78`, `tauri-utils-2.8.3/src/config.rs:2788`).
     Regenerate `Cargo.lock` with an offline resolve (never hand-merge).
  5. `tests/config/buildSecurity.test.ts` (node env; read files as text; do not import `vite.config.ts`). Assert:
     - `envPrefix` has no exact `"TAURI_"` entry;
     - every line in `.github/workflows/*.yml` containing `${{ secrets.` matches
       `^\s*(-\s+)?[A-Za-z_][A-Za-z0-9_-]*:\s*["']?\$\{\{\s*secrets\.[A-Za-z0-9_]+\s*\}\}["']?\s*$` (map entries in `env:`/`with:`);
     - `release.yml` contains `::add-mask::` and no `head -c`;
     - `ci.yml` and `release.yml` have a top-level `permissions` with `contents: read` (parse with the `yaml` package if
       present, otherwise a text check of the top-level block);
     - `tauri.conf.json` has no enabled `assetProtocol`, and the `tauri` dependency in `Cargo.toml` (parsed with
       `smol-toml`) has no `protocol-asset` feature.
- **Acceptance criteria**: the test passes; `pnpm build:renderer` and `cargo-slot check --manifest-path src-tauri/Cargo.toml`
  pass; all workflows parse as YAML; `tests/config/tauriCsp.test.ts` stays green.
- **Test plan**: `pnpm vitest run tests/config/buildSecurity.test.ts tests/config/tauriCsp.test.ts`, `pnpm build:renderer`,
  `cargo-slot check`, YAML parse.
- **Risks / compat**: future code wanting Tauri build variables must use `import.meta.env.TAURI_ENV_*` (none today).
  Neither workflow pushes with git, so `persist-credentials: false` is safe (`gh` calls use `GH_TOKEN` explicitly).
  Re-enabling local-file display later needs the config block, the feature and a real scope.
- **Depends on**: none
- **Prior review notes**: Tauri's docs write `'TAURI_ENV_*'` with a literal `*`; use `TAURI_ENV_`. Keep SHELL-15's
  `tauriCsp.test.ts` green (it reads only `app.security.csp`).
- **Review notes**:
  - Skeptics confirmed all items. Changes: (a) the masking claim is softened to "not guaranteed"; `::add-mask::` stays as
    cheap defense; (b) adopted skeptic 1's larger win — `release.yml` top-level `contents: read` and no persisted token in
    the build job (verified: no step in `release`/`verify-version` uses git or `GITHUB_TOKEN`); (c) the secrets regex
    tolerates quotes and hyphenated keys, and the test also pins the `permissions` blocks.
  - Implementer: if `yaml` is not a dependency, do not add one; a text check of the first non-comment top-level
    `permissions:` block is enough. Serialize the `Cargo.lock` change with DEVEX-05 / FU-02 / PROXYCORE-22.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-06"></a>

### DEVEX-06: Make the declared MSRV true and run CI on the pinned toolchain with --locked and --all-targets
- **Origin**: backlog DEVEX-06
- **Type**: devex
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/Cargo.toml`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, plus Rust sources
  flagged by newly enabled MSRV-gated clippy lints
- **Problem**:
  - `src-tauri/Cargo.toml:9` declares `rust-version = "1.85.0"`, but the locked crates need more: `time 0.3.47` /
    `time-core` / `time-macros`, `image 0.25.10`, `home 0.5.12` declare 1.88; `zbus 5.14.0` / `zvariant 5.10.0` declare
    1.87 (≈195 macOS/Windows-only locked packages are not in the local registry, so 1.88 is a lower bound). Clippy uses
    `rust-version` as MSRV, so lints for newer std APIs stay disabled although the only toolchain used is
    `rust-toolchain.toml` → `channel = "1.95"`.
  - CI and release install `dtolnay/rust-toolchain@stable` (`ci.yml:71`, `release.yml:80`); the first `cargo` call then
    switches to 1.95 from `rust-toolchain.toml`, so jobs install two toolchains.
  - **CI lints less than the project gate**: `ci.yml:105` runs `cargo clippy --manifest-path src-tauri/Cargo.toml --
    -D warnings` without `--all-targets`, so `#[cfg(test)]` modules and `src-tauri/tests/*.rs` are never linted in CI,
    while the project gate is `cargo clippy --all-targets -- -D warnings`.
  - `cargo clippy` / `cargo test` run without `--locked` (`ci.yml:105`, `:108`); the cache key (`ci.yml:94`) ignores the
    toolchain, so a toolchain bump restores a stale `target/`.
- **Proposed solution**:
  1. `rust-version = "1.95"`. Run `cargo-slot clippy --all-targets -- -D warnings` and fix newly enabled MSRV-gated lints
     with the mechanical suggestions. If more than ~30 sites need fixes, use `"1.88"` instead and report it.
  2. In `ci.yml` (backend job) and `release.yml` (release job), before Rust setup, add:
     ```yaml
     - name: Read Rust toolchain channel
       id: rust-toolchain
       shell: bash
       run: |
         ch=$(sed -nE 's/^channel *= *"([^"]+)".*/\1/p' rust-toolchain.toml)
         test -n "$ch"
         echo "channel=$ch" >> "$GITHUB_OUTPUT"
     ```
     Replace `dtolnay/rust-toolchain@stable` with **`dtolnay/rust-toolchain@v1`** and
     `toolchain: ${{ steps.rust-toolchain.outputs.channel }}`; keep `components: rustfmt, clippy` in CI and the existing
     `rustup target add` steps in release.
  3. CI: `cargo clippy --locked --all-targets --manifest-path src-tauri/Cargo.toml -- -D warnings` and
     `cargo test --locked --manifest-path src-tauri/Cargo.toml`.
  4. CI cache key `${{ runner.os }}-cargo-${{ steps.rust-toolchain.outputs.channel }}-${{ hashFiles('src-tauri/Cargo.lock') }}`,
     restore-key `${{ runner.os }}-cargo-${{ steps.rust-toolchain.outputs.channel }}-`.
- **Acceptance criteria**:
  - `rust-version` is `"1.95"` (or `"1.88"` with a reported reason).
  - `cargo-slot clippy --locked --all-targets -- -D warnings` and `cargo-slot test --locked` pass locally.
  - Neither workflow contains `dtolnay/rust-toolchain@stable` or `@master`; both use `@v1` with `toolchain:` from the
    read step; the CI clippy step has `--all-targets` and `--locked`; both workflows parse as YAML.
- **Test plan**: the two cargo commands; `python3 -c 'import yaml,sys;[yaml.safe_load(open(f)) for f in sys.argv[1:]]'
  .github/workflows/ci.yml .github/workflows/release.yml`.
- **Risks / compat**: packagers on an older rustc get a clear MSRV error. `--all-targets` is new on the **Windows and
  macOS** CI legs, where cfg-gated test code has never been linted; findings there cannot be reproduced in the container
  (see review notes).
- **Depends on**: none
- **Prior review notes**: do not replace the action with a bare `rustup toolchain install` (drops the rustup bootstrap on
  the ARM partner images) and do not use `actions-rust-lang/setup-rust-toolchain` (sets `RUSTFLAGS=-D warnings` and its
  own cache). The `windows-11-arm` leg already runs `shell: bash` steps.
- **Review notes**:
  - Skeptics confirmed all facts. Changed `@master` to `@v1`: the tag exists (`683b588`, 2026-10-15), requires
    `toolchain:`, and keeps the "Install rustup if needed" steps for Linux/macOS/Windows incl. ARM64, and it is the
    reference DEVEX-31 pins (Dependabot can track a tag, not a branch).
  - Removed the claim "`--all-targets` adds nothing": true on Linux only. Say in the commit body that the first Windows/
    macOS CI run may surface lints in `#[cfg(windows)]`/`#[cfg(target_os = "macos")]` test code; fix them in a follow-up
    commit with minimal, obviously correct edits.
  - Docs: DEVEX-16's wording ("rustup installs the pinned toolchain from `rust-toolchain.toml`") stays correct; do not
    add a version number in CONTRIBUTING here.
  - Cross-area: DATA FU-02 picked rquickjs 0.11 because of the 1.85 MSRV; with 1.95 a newer rquickjs is allowed (tell
    the DATA implementer; not part of this ticket).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-05"></a>

### DEVEX-05: Remove unused Rust crates and deduplicate the major versions our manifest causes
- **Origin**: backlog DEVEX-05
- **Type**: refactor
- **Priority**: P2
- **Effort**: S
- **Files**: `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`
- **Problem**:
  - Direct dependencies with zero uses in `src-tauri/src`, `src-tauri/tests` or `build.rs` (grep for `tower_http`,
    `http_body::`, `objc2`, `NSColor`, `msg_send`, `NSApp` finds nothing):
    - `Cargo.toml:57` `tower-http = { version = "0.5", features = ["cors"] }`;
    - `:62` `http-body = "1"` (only `http-body-util` is used; `http-body 1.0.1` stays via hyper/axum);
    - `:103-105` the whole `[target.'cfg(target_os = "macos")'.dependencies]` table (`objc2 = "0.5"`,
      `objc2-app-kit = { version = "0.2", features = ["NSColor"] }`), which drags a second objc2 stack (`objc2 0.5.2`,
      `objc-sys`, `block2 0.5.1`, six `objc2-* 0.2.2` crates) next to Tauri's `objc2 0.6.x`.
  - Old majors that exist only because of our pins (`cargo tree --locked --offline -i` lists `cc-switch` as the only
    dependent): `tower` `:56` `"0.4"` → 0.4.13 (0.5.3 elsewhere); `tower-http` 0.5.2; `brotli` `:49` `"7"` → 7.0.0
    (+ `brotli-decompressor 4.0.3`; 8.0.2 is used by tauri-codegen/tauri-utils on the build side); `webpki-roots` `:67`
    `"0.26"` → 0.26.11 (itself a shim over 1.0.6, which hyper-rustls/reqwest use); `dirs` `:40` `"5.0"` → 5.0.1
    (+ `dirs-sys 0.4.1`; Tauri uses 6.0.0).
  - The APIs we use exist unchanged in the newer majors: `<Router as tower::Service<…>>::call` (`proxy/server.rs:524`;
    `tower-0.5.3` re-exports `tower_service::Service`); `brotli::Decompressor::new` (`proxy/content_encoding.rs:110`) and
    test-only `brotli::CompressorWriter::new` (`:322`); `webpki_roots::TLS_SERVER_ROOTS` (`proxy/hyper_client.rs:683`);
    all 21 `dirs::` call sites (`home_dir`, `data_dir`, `data_local_dir`, … in `config.rs`, `settings.rs`,
    `panic_hook.rs`, `app_store.rs`, `env_manager.rs`, `commands/misc.rs`, `prompt_files.rs`, `auto_launch.rs`,
    `claude_plugin.rs`) exist in dirs 6 (`dirs-sys 0.4→0.5` differs only in a Windows handle init).
- **Proposed solution**:
  - Delete `tower-http`, `http-body` and the whole macOS dependency table.
  - Change the pins to `tower = "0.5"`, `brotli = "8"`, `webpki-roots = "1"`, `dirs = "6"`.
  - Regenerate the lockfile with a plain offline resolve (`/home/user/bin/cargo-slot tree --offline --manifest-path
    src-tauri/Cargo.toml >/dev/null`, or the first `cargo-slot check`). **Do not** run `cargo update -p tower` (ambiguous
    spec). No source change is expected.
- **Acceptance criteria**:
  - `cargo tree -i tower@0.4.13 --offline --manifest-path src-tauri/Cargo.toml` fails with "not found"; same for
    `brotli@7.0.0`, `webpki-roots@0.26.11`, `dirs@5.0.1`, `tower-http@0.5.2`.
  - The `Cargo.lock` diff only removes packages (`tower 0.4.13`, `tower-http 0.5.2`, `brotli 7.0.0`,
    `brotli-decompressor 4.0.3`, `webpki-roots 0.26.11`, `dirs 5.0.1`, `dirs-sys 0.4.1`, `objc2 0.5.2`, `objc-sys`,
    `block2 0.5.1`, the six `objc2-* 0.2.2`, and anything only they pulled in) and edits the `cc-switch` dependency list;
    no other package changes version.
  - `cargo clippy --all-targets -- -D warnings` and `cargo test` pass on Linux.
- **Test plan**: `cargo-slot test --manifest-path src-tauri/Cargo.toml --lib proxy::` (content-encoding incl.
  `brotli_bomb_is_rejected`, hyper-client tests), then the full gates; the `cargo tree -i` checks; `git diff --stat
  src-tauri/Cargo.lock`.
- **Risks / compat**: the macOS-only removal cannot be compiled here (0 uses found); the macOS CI leg is the check. brotli 8
  is behaviour-compatible for the `Decompressor` reader that PROXYCORE-07's cap wraps. No user-data impact.
- **Depends on**: none (serialize with the other `Cargo.lock` changers: DEVEX-13, DATA FU-02 rquickjs bump,
  PROXYCORE-22 `percent-encoding`, FU-14 if it touches `Cargo.toml`)
- **Prior review notes**: a plain resolve on a scratch copy removed exactly the listed packages offline; regenerate
  `Cargo.lock` on conflicts, never hand-merge.
- **Review notes**:
  - Both skeptics confirmed every claim. Corrections folded in: `dirs` is used at 21 sites, not 3 (all compatible); the
    brotli dedupe is lockfile hygiene, not a smaller binary (8.0.2 was build-side only).
  - Implementer: use `cargo-slot` for every cargo call (including `tree`); if the lockfile conflicts at merge, re-run the
    offline resolve on the merged `Cargo.toml`. If any `cargo tree -i` check still shows an old version, find the second
    dependent with `cargo tree -i <pkg>@<ver> --target all` before touching other pins.
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-31"></a>

### DEVEX-31: Pin third-party GitHub Actions to commit SHAs
- **Origin**: new
- **Type**: security
- **Priority**: P2
- **Effort**: S
- **Files**: `.github/workflows/release.yml`, `.github/workflows/ci.yml`, `.github/workflows/claude.yml`,
  `tests/config/workflowPins.test.ts` (new)
- **Problem**:
  - The release job holds the updater signing key (written to `$GITHUB_ENV` at `release.yml:221-223`, present for every
    later step) and Apple credentials; `publish-release` holds a `contents: write` token (`:629-630`). Third-party actions
    use mutable refs: `dtolnay/rust-toolchain@stable` (a **branch**; `release.yml:80`, `ci.yml:71`),
    `pnpm/action-setup@v6` (`release.yml:124`, `ci.yml:27`), `softprops/action-gh-release@v3` (`release.yml:646`),
    `anthropics/claude-code-action@v1` (`claude.yml:50`, with `CLAUDE_CODE_OAUTH_TOKEN`).
  - A moved or compromised ref (the 2025 `tj-actions/changed-files` incident) would run attacker code in those jobs.
    `pnpm/action-setup` installs the `pnpm` binary that later runs `pnpm tauri build` with the signing key in the
    environment; `softprops/action-gh-release` could replace release assets.
  - `.github/dependabot.yml:31-39` updates the `github-actions` ecosystem monthly; Dependabot bumps SHA pins whose comment
    names a version tag.
- **Proposed solution**:
  - Replace each non-`actions/*` reference with the full 40-hex commit SHA of an exact version tag and a trailing comment
    naming that tag: `pnpm/action-setup@<sha> # v6.1.1`, `softprops/action-gh-release@<sha> # v3.0.5`,
    `anthropics/claude-code-action@<sha> # v1.0.296` (re-resolve the latest patch of the current major at implementation
    time with `git ls-remote --tags https://github.com/<owner>/<repo>`, using the dereferenced `^{}` commit for annotated
    tags). `dtolnay/rust-toolchain` publishes no semver tags: pin the moving `v1` tag's commit with `# v1` and an explicit
    `toolchain:` input (DEVEX-06's channel output if it has landed, otherwise `toolchain: stable`, today's behaviour).
  - GitHub-owned `actions/*` stay on major tags (documented exception in the test).
  - `tests/config/workflowPins.test.ts` (node env, text scan of `.github/workflows/*.yml`): every `uses:` whose owner is not
    `actions` matches `@[0-9a-f]{40}\s+#\s+v\d+(\.\d+){0,2}\s*$`; every `dtolnay/rust-toolchain` step has a `toolchain:`
    input; failures name `file:line`.
- **Acceptance criteria**:
  - The test passes; all workflows parse as YAML; each pinned SHA equals what `git ls-remote` reports for the commented tag
    (record the output in the commit body).
- **Test plan**: `pnpm vitest run tests/config/workflowPins.test.ts`; negative check (restore `@v6` on one line → failure
  naming `file:line`); YAML parse.
- **Risks / compat**: needs network access to github.com for `git ls-remote` (works in this container); if unavailable,
  stop and report rather than guess. Workflow semantics unchanged. The `dtolnay` pin is bumped by hand when `v1` moves
  (Dependabot only proposes new tags).
- **Depends on**: DEVEX-06 (if both are selected, pin after DEVEX-06 switches to `@v1`; land last among workflow editors)
- **Review notes**:
  - Both skeptics: `dtolnay/rust-toolchain@stable` is a branch, so the original "`# v…` comment" rule could not be met and
    Dependabot cannot bump it. The editor verified `refs/tags/v1` (`683b588`, 2026-10-15; requires `toolchain:`; keeps the
    rustup bootstrap) → pin `v1` with `# v1`, the same reference DEVEX-06 now uses. Other actions are pinned to exact
    patch tags so Dependabot keeps them current.
  - Landing order for workflow editors: DEVEX-13 → DEVEX-06 → DEVEX-11 → FU-20 → DEVEX-24 → DEVEX-26 → DEVEX-31 (new
    `uses:` lines added by others are `actions/*`, which stay exempt).
- **Verdict**: ACCEPT_WITH_CHANGES

---

<a id="devex-21"></a>

### DEVEX-21: Add an IPC contract test between invoke() calls, Rust command signatures and MSW handlers
- **Origin**: new
- **Type**: test
- **Priority**: P2
- **Effort**: M
- **Files**: `tests/config/ipcContract.test.ts` (new), `tests/msw/handlers.ts`
- **Problem**:
  - Nothing tests the frontend↔backend IPC contract. Frontend tests route `invoke` to MSW (`tests/msw/tauriMocks.ts:7-30`),
    whose handlers accept any payload (`withJson<…>(request)` in `tests/msw/handlers.ts:32-40`); Rust tests call services
    directly. A renamed Rust parameter or command compiles, passes `cargo test` and vitest, and fails only at runtime
    with "command X missing required key Y" (`tauri-2.10.3/src/ipc/command.rs:97-101`), which many callers swallow. A
    rename into an `Option` parameter fails silently (missing `Option` keys become `None`, `:134-143`; extra keys are
    ignored).
  - Scale: 284 commands in `generate_handler![…]` (`src-tauri/src/lib.rs:1257-1580`), each with a `#[tauri::command]`
    definition; 290 literal `invoke("…")` calls in `src` (288 snake_case + `queryProviderUsage`, `testUsageScript`); 3
    identifier payloads (`src/lib/api/mcp.ts:59`, `:77`, `src/lib/api/config.ts:99`). Tauri derives each argument key from
    the parameter name: `unraw()` then lowerCamelCase unless `rename_all = "snake_case"`
    (`tauri-macros-2.5.5/src/command/wrapper.rs:438-466`); `_app: String` (`commands/mcp.rs:137`) expects `app`.
  - Two prototype scans at `8e8ebd9` find **no** name/key mismatch today (the guard can land green) but find mock drift:
    5 MSW handlers mock commands that no longer exist — `import_mcp_from_claude`, `import_mcp_from_codex`
    (`handlers.ts:193-194`), `select_config_directory` (`:278`), `reorder_failover_queue`, `set_failover_item_enabled`
    (`:372-373`).
  - 12 registered commands have no frontend reference (`enter_lightweight_mode`, `exit_lightweight_mode`,
    `is_lightweight_mode`, `get_claude_config_status`, `get_config_status`, `get_copilot_optimizer_config`,
    `set_copilot_optimizer_config`, `get_hermes_live_provider`, `import_from_deeplink`, `is_claude_plugin_applied`,
    `read_claude_plugin_config`, `get_claude_plugin_status`), so dead IPC surface accumulates unnoticed.
- **Proposed solution**:
  1. `tests/config/ipcContract.test.ts` (`// @vitest-environment node`):
     - **Rust side** (text scan): the `generate_handler![…]` list (last path segment of each entry). For each
       `#[tauri::command…]` attribute in `src-tauri/src/**/*.rs`, take the span from the attribute to the fn body's `{`;
       strip `//`/`///` comments **within that span only** (doc comments mentioning `#[tauri::command(async)]` exist at
       `commands/usage.rs:14` and `:16`); allow further attributes between the command attribute and the fn
       (`#[allow(deprecated)] // …` at `commands/mcp.rs:54,145`), non-`pub` and `async` fns (`lib.rs:182`
       `async fn update_tray_menu`), and camelCase fn names. Split parameters on top-level commas; drop `#[…]` parameter
       attributes; drop **injected** parameters by matching the type's last path segment **exactly** (ignoring generics
       and references): `State`, `AppHandle`, `Window`, `WebviewWindow`, `Webview`, `Request` **only as
       `tauri::ipc::Request`/`ipc::Request`**, `CommandScope`, `GlobalScope`. `Channel<…>` is **not** injected (it is
       read from a payload key, `tauri-2.10.3/src/ipc/channel.rs:300-314`). Key = parameter name with leading `r#`
       removed, then lowerCamelCase (heck semantics: leading underscores dropped) unless the attribute has
       `rename_all = "snake_case"`; `Option<…>` parameters are optional.
     - **TS side**: parse non-test `src/**/*.{ts,tsx}` with the `typescript` compiler API (devDependency) and collect
       `invoke(<string literal>, <arg>?)`: command name, `file:line`, and for an `ObjectLiteralExpression` its property
       names (shorthand and normal); a spread makes the payload "open"; an identifier payload is checked by name only.
     - Assertions, each aggregated into one `expect(problems).toEqual([])` with `file:line` in each message:
       (a) every invoked command is registered; (b) every registered command has a parsed definition — **every** one,
       no numeric floor (report unparseable commands as problems); (c) for closed literal payloads: no unknown keys and
       every non-`Option` parameter present; a call without a payload targets a command with no required parameters;
       (d) every literal Tauri route in `tests/**` — `` `${TAURI_ENDPOINT}/<name>` `` and `"http://tauri.local/<name>"`
       (e.g. `tests/integration/App.test.tsx:386`, `SettingsDialog.test.tsx:264`) — names a registered command
       (parameterized routes such as DEVEX-14's `/:command` are ignored); (e) every registered command is invoked from
       `src` or listed in a commented `BACKEND_ONLY_OR_UNUSED` allowlist seeded with the 12 names above, and every
       allowlist entry is still registered and still uninvoked.
     - Parser self-tests on inline fixtures: a Rust signature with attributes + trailing comment, a non-`pub async fn`,
       `Option`, `State<'_, AppState>`, `tauri::AppHandle<R>`, `_app`, `r#type`, `rename_all = "snake_case"`, and
       `request: DeepLinkImportRequest` / `items: Vec<DeleteSessionRequest>` (must be kept as payload keys); a TS call
       with shorthand, nested object values and a spread.
  2. Delete the 5 stale MSW handlers.
- **Acceptance criteria**:
  - The test passes at HEAD after the stale handlers are removed; all 284 commands (or the count at landing) parse.
  - Temporary edits fail it naming `file:line` and the key/command: renaming a Rust parameter of a command invoked with a
    literal payload; removing a command from `generate_handler!`; adding `invoke("nope_cmd")`; re-adding a handler for
    `reorder_failover_queue`; adding a `server.use(http.post("http://tauri.local/nope_cmd", …))` in a test.
  - `pnpm test:unit` and `pnpm typecheck` pass.
- **Test plan**: `pnpm vitest run tests/config/ipcContract.test.ts` with the negative edits above (reverted), then
  `pnpm test:unit`.
- **Risks / compat**: test-only. A regex Rust scanner can miss exotic signatures; the self-tests and the "every registered
  command parses" rule guard it. The allowlist couples to tickets that add backend-only commands or start invoking an
  allowlisted one: they (or the batch integrator) update the list.
- **Depends on**: none (coordinate with DEVEX-14 in `handlers.ts`; with FEARCH FU-22 and PROXYCORE-09, which delete commands
  and their frontend wrappers)
- **Review notes**:
  - Both skeptics reproduced the scan (284/290/0 mismatches/5 stale/12 uninvoked). Spec bugs fixed: the substring filter
    on `Request` would have dropped real payload parameters `request: DeepLinkImportRequest` (`commands/deeplink.rs:30,40,59`)
    and `items: Vec<…DeleteSessionRequest>` (`commands/session_manager.rs:80`) → exact last-segment matching; `Channel`
    removed from the injected list; extra attributes, non-pub fns and camelCase names handled; the `> 250` floor replaced
    by "every registered command parses" (a naive regex missed exactly 3 commands and would have passed the floor);
    test-file route overrides scanned too.
  - PROXYCORE-09 deletes `src/hooks/useProxyConfig.ts` together with `update_proxy_config`, which keeps (a) green; FU-22
    deletes its commands, wrappers and the `handlers.ts:361` handler, which keeps (d) green. Land DEVEX-21 before DEVEX-14.
  - Optional, not required: resolve `const payload = { … }` in the same function for the 3 identifier payloads.
- **Verdict**: ACCEPT_WITH_CHANGES

---
