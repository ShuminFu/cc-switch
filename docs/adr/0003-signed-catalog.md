# ADR-0003: Remote preset/pricing catalog signed with the updater key

- **Status:** Accepted
- **Date:** 2026-11-29
- **Tickets:** FEAT-08

## Context

Preset and price changes required an app release.

## Decision

- `catalog.json` is published as a release asset and signed with the existing minisign key (`tauri signer`).
- The app verifies it against the updater public key, caches it, refuses downgrades, and falls back to a bundled copy.
- Presets are merged by name after the bundled ones. New price rows never overwrite existing ones.

## Consequences

- **No new key to manage:** the catalog reuses the updater's signing key.
- **Shared key compromise:** a compromised updater key also compromises the catalog. That is acceptable, because the same key already controls app binaries.
- **Bundled preset types:** catalog presets must match the bundled TypeScript preset shapes.

## Alternatives considered

- **A separate catalog key:** one more secret to manage.
- **Serving the catalog from a CDN with TLS only:** no integrity protection beyond the host.
