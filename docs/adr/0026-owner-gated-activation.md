# ADR-0026: Owner-gated activation: dormant-until-secret jobs, verify before publish, recorded evidence

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** CA-01, CA-02, CA-03, CA-04, CA-05, CA-06, CA-07, CA-08

## Context

Eight carry-over tickets end in a step only the repository owner can take: certificates and keys (Authenticode, release GPG key, Apple ID), registry and store accounts (VS Code Marketplace, Open VSX, Homebrew, winget, Scoop, AUR, Flathub), GitHub settings (branch protection, first workflow runs) and people (native-speaker translators, screen-reader testers). Agents and contributors can prepare everything else but cannot run GitHub Actions, push tags or hold secrets. Without a rule, each such job is either missing (nothing to activate) or brittle (it fails the release until the secret exists), and "done" is hard to prove.

## Decision

1. **Dormant until the secret exists.** Every owner-gated step checks for its secret or variable and logs a skip when it is missing: Windows/Linux signing, CLI signing, Marketplace/Open VSX publishing, each package-manager channel (`scripts/lib/package-submit.mjs`). Unsigned or unpublished releases keep working.
2. **Ratchet once live.** After the first verified signed release the owner sets the repository variable `REQUIRE_SIGNING=true`; from then on a missing secret fails the release instead of shipping unsigned files.
3. **Verify in the pipeline, before publishing, with the app's own rules.** `scripts/verify-release.mjs` checks every signature of the merged assets in the `publish-release` job (minisign against the updater key, GPG against the pinned fingerprint in `packaging/signing/release-key.json`, Authenticode and macOS CLI signature presence) and writes the table to the run summary, which is the evidence the acceptance criteria ask for. `scripts/catalog-check.mjs` checks a signed catalog exactly as `services/catalog.rs` will before it is uploaded. The same scripts run on a downloaded release.
4. **Plans are printable.** Owner-facing scripts have a dry-run (`--dry-run`, `protect` without `--apply`, catalog `dry_run` input) that prints the exact commands, so a checklist can be followed and reviewed without side effects.
5. **Human results are recorded in the repository, by script, from one source.** First green CI runs (`docs/dev/ci-first-runs.md`), translation reviews (`docs/dev/i18n-review/<locale>.json`, fingerprinted per key so later edits show up as unreviewed) and screen-reader passes (Results table of `docs/dev/accessibility.md`, from a structured script) are written by `record`/`apply` commands; tests keep the generated tables and inventories in step with the workflows, views and locale files.
6. **Tests use throwaway keys only.** Signature tests generate minisign and GPG keys at test time or use the existing Rust fixtures; no real key material is committed.

The owner's remaining steps are listed, in order, in `docs/roadmap/phase3/OWNER-CHECKLIST.md`.

## Consequences

- Adding a secret is enough to activate a feature; no workflow edit is needed, and a forgotten secret no longer breaks releases (until `REQUIRE_SIGNING` is set on purpose).
- The release log contains a signature table for every release, signed or not, which makes regressions (an asset that lost its `.sig`/`.asc`) visible immediately.
- Acceptance boxes whose criterion is an external run, publication or human review stay unticked until the recorded evidence exists.
- Small hand-written readers (workflow jobs, PE/MSI/Mach-O signature presence, CSV) avoid new dependencies but only cover what the repository uses; `signtool`, `codesign` and `spctl` remain the authority on their platforms.

## Alternatives considered

- **Fail the release when a secret is missing from day one.** Rejected: it blocks every release until all accounts exist, and the owner gets certificates at different times.
- **Verify only after publishing** (in the assemble job). Rejected for the signed assets: a bad signature would already be public. The catalog is verified before upload for the same reason.
- **Third-party actions for store submissions** (e.g. winget-releaser, AUR publish actions). Rejected for now: one script with a dry-run that prints plain `brew`/`wingetcreate`/`git`/`gh` commands is easier for the owner to audit and to run by hand for the first submission.
- **Spreadsheet or issue-only tracking for reviews and manual passes.** Rejected: results would not be tied to the exact strings or app version and could not be checked by tests.
