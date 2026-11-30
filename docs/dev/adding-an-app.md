# Adding a supported app

> **Providers + MCP only?** If the CLI reads its settings from JSON or `.env` files, add a declarative spec to `DECLARATIVE_APPS` in `app_adapter.rs` instead (PL-06, see [plugins.md](plugins.md)); no other Rust or UI change is needed. The steps below are for a full integration (proxy, sessions, skills, prompts).

1. Add the variant to `AppType` (`src-tauri/src/app_config.rs`) and to `AppType::all()` / `as_str()`.
2. Register it in `src-tauri/src/app_adapter.rs` (`ADAPTERS`): id, aliases, capabilities. The registry tests fail until every `AppType` has exactly one entry; `AppType::from_str`, deeplink validation and MCP app parsing pick it up automatically.
3. Live config: add a `<app>_config.rs` reader/writer using `config::atomic_write`, and wire it into `services/provider/live/sync.rs` (`write_live_snapshot`) and `live/import.rs`.
4. If it supports MCP: add `mcp/<app>.rs` (`sync_single_server_to_*`, `remove_server_from_*`, `import_from_*`) and the per-app branch in `services/mcp.rs`. If it supports skills, add the skills dir.
5. Sessions (optional): add `session_manager/providers/<app>.rs` and a root in `session_manager::provider_roots`.
6. Frontend: presets in `src/config/<app>ProviderPresets.ts`, form fields under `src/components/providers/forms/`, icons, and i18n keys in **all** locales (`pnpm i18n:check`).
7. Tests: a round-trip integration test in `src-tauri/tests/` and preset tests in `tests/config/`.

Today step 3–4 still involve per-app `match` arms; moving that behaviour behind `AppAdapter` (REF-01 follow-up) will reduce this list further.
