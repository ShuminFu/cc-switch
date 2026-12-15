# CodeQL baseline (CCS-026)

`.github/workflows/codeql.yml` scans JavaScript/TypeScript, GitHub Actions
workflows and Rust on every PR to `main`, every push to `main` and once a week.
Results appear under Security → Code scanning.

## What is scanned

- Query suite: `security-extended` (`.github/codeql/codeql-config.yml`).
- `paths-ignore`: `tests/**`, `src-tauri/tests/**`, `**/*.test.ts(x)`,
  `docs/roadmap/**`, `docs/next-phase/**` and build output.
- `scripts/ci/filter-sarif.mjs` runs between analysis and upload. It drops
  results whose primary location is Rust test code that `paths-ignore` cannot
  express:
  - inline `#[cfg(test)] mod … { … }` blocks in production files;
  - sibling test modules (`tests.rs`, `tests/`, `*_tests.rs`,
    `test_support.rs`, `proxy/testing.rs`, `config_props.rs`).

  `tests/scripts/filterSarif.test.ts` covers the filter.

## Triage rules

1. Fix real findings in code, with a regression test. Example:
   `urlHostIs()` (`src/utils/urlHost.ts`) replaced substring host checks
   flagged as "incomplete URL substring sanitization".
2. Dismiss a false positive only with a reason that cites this cluster:
   `CCS-026: <why it is not exploitable>`. Use "False positive" for wrong
   data flow and "Used in tests" for test fixtures the filter missed.
3. Never dismiss an alert in `src-tauri/src/secrets/`,
   `services/sync_protocol.rs` or `commands/bindings.rs` without a second
   reviewer.

## Known production false positives

Dismiss these on the first scan of `main` that reports them:

| Location                                                                             | Rule                           | Reason to record                                                      |
| ------------------------------------------------------------------------------------ | ------------------------------ | --------------------------------------------------------------------- |
| `src-tauri/src/lib.rs`, `tauri::generate_handler![…]`                                | Hard-coded cryptographic value | `CCS-026: macro expansion of the IPC handler table; no key material.` |
| `src-tauri/src/secrets/envelope.rs`, `new_header` (`let mut salt = [0u8; SALT_LEN]`) | Hard-coded cryptographic value | `CCS-026: buffer is overwritten by OsRng.fill_bytes before use.`      |
| `src-tauri/src/secrets/envelope.rs`, `derive_key` (`let mut out = [0u8; KEY_LEN]`)   | Hard-coded cryptographic value | `CCS-026: Argon2 output buffer, filled by hash_password_into.`        |

Not a dismissal candidate yet: `src/config/codingPlanProviders.ts` matches
unanchored patterns against the whole base URL, mirroring
`services/coding_plan.rs::detect_provider` (`url.contains`). Decide whether to
anchor both to the parsed hostname (preferred, with tests on both sides) before
triaging that alert.

## Maintainer setup (not in the repository)

These need repository admin rights:

1. Run the workflow on `main` (`workflow_dispatch`), then triage every open
   alert with the rules above until `main` has 0 open alerts at High or above.
2. Settings → Rules → Rulesets → New branch ruleset for `main`. Turn on
   "Require code scanning results", tool `CodeQL`, alerts threshold "Errors",
   security alerts threshold "High or higher".
3. Check the ruleset with a test PR that adds a hard-coded key under
   `src-tauri/src` (for example a `const KEY: [u8; 32] = [1; 32];` passed to
   `XChaCha20Poly1305::new`). The PR must be blocked. Close it unmerged.
