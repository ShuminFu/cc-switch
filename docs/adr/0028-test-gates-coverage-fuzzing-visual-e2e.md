# ADR-0028: Test gates for Rust coverage, fuzzing, visual snapshots and desktop E2E

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** QA-01, QA-03, CA-10, CA-11

## Context

Phase 3 adds four kinds of test that each need a rule for what fails a build and how they stay stable on shared CI runners: Rust line coverage, fuzzing of the parsers that take untrusted input, pixel snapshots and real-engine contrast checks of the Ladle stories, and a larger desktop E2E suite.

## Decision

- **Rust coverage (QA-01).** The Linux `rust-test` job runs the suite once under `cargo llvm-cov` (no separate plain `cargo test`; debug info off, which coverage maps do not need). `scripts/check-rust-coverage.mjs` writes the line / function / region table to the job summary and fails below an absolute floor (`RUST_LINE_FLOOR`: the measured baseline minus one point — 73.63 % measured on 2026-12-01, floor 72.6) or more than 0.5 points below main's stored summary — the same relative rule as the frontend (NX-07), reusing its comparison. lcov is uploaded for tooling.
- **Fuzzing (QA-03).** Every fuzz entry point lives in `fuzz_api` and checks an invariant, not only "no panic": the frame-wise JSON reader must agree with `serde_json::from_slice`; plugin manifests, catalogs and team bundles survive a serialize → parse round trip; declarative TOML/YAML/JSON edits re-parse; local API responses are JSON-RPC 2.0 and nothing but `auth` answers before authentication. The inbound JSON reader takes its long-string threshold as a parameter (fuzz-only entry `parse_frames_split`) so small inputs reach the large-body path. The local API target runs `local_api::server::handle` over an in-memory stream against an in-memory database in a throwaway HOME and drops `proxy.start` lines. Seeds are committed (`fuzz/seeds/<target>/`, from the unit-test fixtures); fixed crashes go to `fuzz/regressions/<target>/`. Both are replayed by the stable smoke tests in `cargo test`, so a regression fails ordinary CI, and both feed the nightly cargo-fuzz run.
- **Visual snapshots (CA-10).** Playwright + Chromium over the built Ladle output, one full-page screenshot per story and theme, pixelmatch with a 0.2 % budget. Rendering is pinned (DejaVu fonts, no animation, scale 1, UTC) and the job runs on the same Ubuntu release the baselines were rendered on. axe runs with `color-contrast` enabled; contrast debt that existed when the check landed is a ratchet list (`known-violations.json`): new violations fail, and listed ones that disappear fail too until removed.
- **Desktop E2E (CA-11).** Each spec file gets its own seeded HOME. Where the UI would open a native file dialog (import/export), the spec calls the same backend command through the page's IPC bridge instead of adding a test-only path to the app (Tauri's `__TAURI_INTERNALS__` is frozen, so the dialog commands cannot be stubbed in the page). Flaky specs are never retried: `specFileRetries` is 0 and a flaky spec moves to `quarantine.json`, which the gating run excludes and a separate non-gating step runs.

## Consequences

- The Rust test job pays the instrumentation overhead once instead of running the suite twice (doctests are already off: `doctest = false` in `Cargo.toml`).
- Baselines are binary files in the repo (~0.5 MB); an intended UI change updates them with `pnpm --dir tests/visual update`. A font or Chromium change on the runner can require regenerating them from the uploaded `*.actual.png` files.
- The known contrast violations are visible in one file and can only shrink; fixing them means changing the default palette (a design decision outside these tickets).
- A quarantined spec stays visible in every run's log, so quarantine is not a silent skip.
