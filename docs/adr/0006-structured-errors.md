# ADR-0006: Structured AppError across IPC

- **Status:** Accepted
- **Date:** 2026-11-29
- **Tickets:** REF-03

## Context

Most commands returned `Result<_, String>`, and the UI matched Chinese message text.

## Decision

- Every command returns `Result<_, AppError>`, serialized as `{ code, message, params }`.
- Codes are stable and documented in `docs/dev/error-codes.md`. MCP validation errors carry sub-codes.
- CI rejects `Result<_, String>` in `src-tauri/src/commands`.

## Consequences

- The UI maps errors by code.
- Messages can change freely.
- `Localized` errors still carry zh/en text for backwards compatibility.

## Alternatives considered

Per-module error enums: more boilerplate for little gain at the IPC boundary.
