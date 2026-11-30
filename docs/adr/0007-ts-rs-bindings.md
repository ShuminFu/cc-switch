# ADR-0007: ts-rs and a hand-rolled command table instead of tauri-specta

- **Status:** Accepted
- **Date:** 2026-11-29
- **Tickets:** REF-04

## Context

The frontend duplicated Rust DTOs by hand, and command names were string literals.

## Decision

- DTOs derive `ts_rs::TS` under `cfg_attr(test)` and export to `src/types/generated/` during `cargo test`.
- `src-tauri/src/ipc_bindings.rs` renders typed `commands.ts` wrappers and the full command list.
- CI fails on drift.
- Frontend types are the generated type plus explicit refinements, such as narrow unions and serde-defaulted fields made optional.

## Consequences

- No new runtime dependency, and the release binary is unchanged.
- Wrappers are added module by module (NX-05).
- ts-rs marks `#[serde(default)]` fields as required, so refinements are needed on the frontend side.

## Alternatives considered

**tauri-specta v2:** replaces the `invoke_handler` registration across 300 commands at once, and at the time it required release-candidate versions.
