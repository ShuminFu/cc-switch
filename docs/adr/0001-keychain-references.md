# ADR-0001: Store CC Switch secrets as keychain references

- **Status:** Accepted
- **Date:** 2026-11-29
- **Tickets:** FEAT-06

## Context

API keys and sync credentials were stored in plaintext in `cc-switch.db` and `settings.json`.

## Decision

Secret-looking JSON strings are replaced by `ccs-secret:v1:<account>` references. The values are stored in the OS keychain through the `keyring` crate (`src-tauri/src/secrets.rs`):

- The DAO and settings layers resolve references on read, so the rest of the app keeps seeing plaintext.
- Exports and sync payloads resolve references, keeping them portable.
- Imports re-protect plaintext.
- When no keychain works, secrets stay in plaintext and the UI shows a warning.

## Consequences

- **Positive:** no API key remains in CC Switch's own stores.
- **Negative:** downgrading requires turning the feature off first (`docs/dev/secure-storage.md`).
- **Limitation:** detection uses a key-name heuristic, so some secrets are not covered (SR-01).
- **Reads:** resolved values are cached in memory, so the proxy's hot path does not hit the keychain on every request.

## Alternatives considered

- **SQLCipher for the whole database:** a single passphrase UX, and it doesn't cover `settings.json`.
- **A dedicated `secret_ref` column:** every reader would need to know about it.
