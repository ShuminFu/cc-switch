# ADR-0009: File-based trash for destructive actions

- **Status:** Accepted
- **Date:** 2026-11-29
- **Tickets:** FEAT-16

## Context

Deleting providers or MCP servers could not be undone.

## Decision

- Deletions write a JSON snapshot to `~/.cc-switch/trash/` (0600) and are purged after 30 days.
- Restore goes back through the normal add paths, so live configs are rewritten as well.

## Consequences

- **Plaintext keys:** snapshots contain the keys in plaintext for 30 days. This is documented in SECURITY.md.
- **No schema change:** none was needed.

## Alternatives considered

Soft-delete columns: every query would need a filter, and live-config cleanup would still have to happen.
