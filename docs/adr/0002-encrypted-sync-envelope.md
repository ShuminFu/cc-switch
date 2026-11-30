# ADR-0002: Versioned encryption envelope for sync payloads

- **Status:** Accepted
- **Date:** 2026-11-29
- **Tickets:** FEAT-07

## Context

WebDAV/S3 sync uploaded every provider key in clear text.

## Decision

Artifacts are wrapped in a `CCSENC` + version-byte envelope (`services/sync_crypto.rs`):

- The key is derived with Argon2id (19 MiB, t=2) and the data encrypted with XChaCha20-Poly1305, with the header as associated data.
- Manifest hashes describe the plaintext, so snapshot ids stay stable.
- Payloads without the magic header are legacy plaintext and import unchanged.

## Consequences

- One passphrase is shared by all devices, and it cannot be recovered.
- Clients older than this change fail on an encrypted artifact's size check instead of importing garbage.
- A future version can change the parameters, because the version byte is authenticated.

## Alternatives considered

- **The `age` crate:** heavier, and passphrase mode uses scrypt.
- **Encrypting the whole zip:** loses per-artifact verification.
