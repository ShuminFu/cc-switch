# ADR-0027: Every command returns a generated type; user-facing errors are coded

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** CA-09 (follow-up of NX-05), QA-04

## Context

NX-05 generated object-argument wrappers for every command the UI calls, but 132 of them were `cmd_untyped`: their DTOs did not derive `ts_rs::TS`, so the wrapper was `<R = unknown>` and each caller passed a hand-written type from `src/types`. Those types drifted from Rust (wrong field names such as `configPath` for `config_path`, `field?: T` where Rust sends `null`, missing fields), and nothing checked them. A dozen commands returned `serde_json::Value` built with `json!` even though the shape was fixed.

Errors had the opposite problem: ~100 sites under `commands/` built `AppError::Message` (code `MESSAGE`) from Chinese `format!` strings, or `AppError::Localized` with a Chinese and an English text, so the UI could only show Chinese or English, never the user's language, and could not branch on the error.

## Decision

**Typed returns.**

- Every DTO a command returns derives `ts_rs::TS` (under `cfg_attr(test)`) and every table entry is `cmd(name, args, ret)`; `cmd_untyped` is gone.
- Ad-hoc `json!` payloads became structs with the same serialized shape (`services::sync_results::{OperationResult, SyncTransferResult, RemoteInfoResponse}`, `DeepLinkImportResult`, `ImportedProfile`), with tests pinning the JSON.
- Payloads that are arbitrary JSON by nature (a provider fragment copied from `openclaw.json`, an app's live config file) return `JsonValue` (ts-rs's JSON type, written to `src/types/generated/JsonValue.ts` by the generator) and are listed with the reason in `JSON_VALUE_COMMANDS`. `wrappers_have_concrete_return_types` fails on a generic wrapper, an `unknown` return, or a `JsonValue` return that is not listed.
- Frontend types re-export the generated ones. Where the UI needs a refinement it declares `Omit<Generated, …> & {…}` so the generated value stays assignable (e.g. `SkillApps` indexed by any `AppId`, OpenClaw configs whose flattened extra keys ts-rs cannot express, `QuotaTier.planLabel` set by the UI).
- ts-rs 10 silently ignores a `#[serde(…)]` attribute it cannot parse, which includes `rename` combined with `skip_serializing_if`; such fields carry an explicit `ts(rename = …, optional)`. Fields skipped when empty (`Vec::is_empty`, `Not::not`) are `ts(as = "Option<T>", optional)`.

**Coded errors.**

- `AppError::Coded { code, message, params }` with `AppError::coded`, `AppError::failed(action, detail)` (`OPERATION_FAILED`) and `AppError::not_found(kind, id)` (`NOT_FOUND`). `message` is English, for logs, the CLI and the local API.
- The UI's `invoke()` replaces the message of a coded error with `backendErrors.<code>` from the locales, interpolating `params` (and translating `action` / `kind`), so `String(error)`, `error.message` and `extractErrorMessage` all show the UI language without call-site changes. Codes without a translation keep the backend message.
- Existing `Localized` codes raised from `commands/` keep their code and become coded errors.
- Guards: `commands::error_text_tests` fails on CJK string literals outside log macros under `commands/`, and on a coded error, action or kind without a `backendErrors` entry in every locale.

## Consequences

- Renaming or retyping a Rust DTO field breaks `pnpm typecheck` at the call sites instead of silently sending `undefined` to the UI. Generated types surfaced several real mismatches (e.g. `McpConfigResponse.config_path`, nullable `readmeUrl`, `SessionMeta.projectDir`), fixed in the UI or tests.
- Commands under `commands/` now report MESSAGE only for internal failures. Errors from `services/` are not all coded yet; `Localized` (zh / en params) keeps working for them.
- Technical details inside an `OPERATION_FAILED` (OS error text, exit codes) stay untranslated, in English.
