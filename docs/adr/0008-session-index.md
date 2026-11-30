# ADR-0008: Persistent session index keyed by file stamp

- **Status:** Accepted
- **Date:** 2026-11-30
- **Tickets:** FEAT-05

## Context

Listing sessions re-parsed every session file on every call.

## Decision

- `session_manager::index` caches parsed metadata per `(provider, path)`, keyed by size and mtime. Whole-store lists, such as the OpenCode/Hermes SQLite databases, are keyed by the combined stamp of the database and its WAL file.
- The cache lives in memory and is persisted in the `session_index` table (schema v18), which is device-local and excluded from sync.
- Titles that come from outside a file (Codex thread titles, OpenClaw display names) are applied on top of the cached data.

## Consequences

- A warm list of 1,000 sessions takes about 3 ms, against about 260 ms cold.
- A file rewritten with the same size and mtime would be missed. In practice that would need clock manipulation.

## Alternatives considered

- **notify-based watching:** platform quirks, and it still needs a persisted cache.
- **Hashing file contents:** too slow for large logs.
