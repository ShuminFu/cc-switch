# ADR-0005: Per-app enablement in a normalized table

- **Status:** Accepted
- **Date:** 2026-11-29
- **Tickets:** REF-02

## Context

Each new app required a migration that added an `enabled_<app>` column to `mcp_servers` and `skills`.

## Decision

- `resource_app_enablement(resource_type, resource_id, app, enabled)` (schema v17) is the source of truth, with one row per known app.
- The legacy columns are still written for one release and are read only for resources that have no rows.

## Consequences

- Adding an app needs no migration.
- The columns must be dropped in a later release (NX-04).

## Alternatives considered

- **A JSON array column:** harder to query and to keep consistent.
- **Keeping the columns:** a migration for every new app.
