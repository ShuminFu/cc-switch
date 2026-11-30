# ADR-0004: Activity events persisted in a capped table

- **Status:** Accepted
- **Date:** 2026-11-29
- **Tickets:** FEAT-15

## Context

Background events (failover, breaker trips, sync failures) were transient toasts, or dropped entirely.

## Decision

- `activity_events` (schema v16) stores `kind`, `app`, a JSON payload and a `read` flag, capped at 500 rows.
- `services/activity::record` is the single entry point. It never fails the caller, emits a debounced `activity-recorded` event, and can raise per-kind OS notifications.
- The UI renders localized text from `kind` and the payload.

## Consequences

- Messages are localized at render time, so a language switch applies to old events too.
- New event kinds need an i18n key and a Rust notification text.

## Alternatives considered

- **A log file:** not queryable, and has no read state.
- **Storing rendered strings:** they can't be re-localized.
