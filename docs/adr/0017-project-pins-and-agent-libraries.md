# ADR-0017: Per-project provider pins and file-based agent libraries

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** AG-01, AG-06, AG-07, AG-12

## Context

Profiles (FEAT-09) apply a provider by rewriting the user-level live config, so two terminals in two projects fight over one global provider. Phase 3 wave 1 added an unswitched launcher, the live overlay (ADR-0015) and ownership records for files CC Switch shares with users (ADR-0014). AG-01 asks for a per-project provider that never touches `~/.claude/settings.json`; AG-06/07 add libraries of subagents and slash commands that CC Switch writes into folders the user also writes into by hand; AG-12 moves session files around.

## Decision

1. **Pins are project-scoped config, chosen per mode.** `.cc-switch.toml` gains `[provider]` (`claude = "Kimi"`), names only, so it can be committed. Without the proxy, Claude Code gets `env` keys in `<project>/.claude/settings.local.json` (Claude Code's personal project file, above user settings), Gemini CLI gets `<project>/.gemini/.env` (the first `.env` Gemini CLI finds walking up from the working directory) plus `security.auth.selectedType` in `<project>/.gemini/settings.json`, and Codex — which has no per-directory config — gets its AG-04 profile (`codex --profile cc-<slug>`); `cc-switch-cli run` without `--provider` uses the pin. With proxy takeover on, the pin becomes two RT-05 routing rules on the project directory (the directory and everything below it) so the live config stays on the proxy.
2. **Provider-selecting keys are always written.** Claude Code merges `env` per key, so a key the pinned provider does not set (e.g. `ANTHROPIC_MODEL` of the global provider) would leak in. The pin writes the known provider keys (`ANTHROPIC_BASE_URL`, `…_AUTH_TOKEN`, `…_API_KEY`, the model keys) as empty strings when the provider has no value, assuming Claude Code treats an empty value as unset.
3. **Every key is recorded with what it replaced** (`<config dir>/project-pins.json`, device-local). Unpin writes back the previous value or removes the key, but only where the key still holds what CC Switch wrote; files and tables the pin created are deleted when left empty. A secret file that git tracks, or does not ignore, produces a warning instead of a refusal.
4. **Library files follow ADR-0014.** Subagents and commands are stored verbatim (Claude Code format) and rendered per app; each written file is recorded with the SHA-256 of its bytes in `<config dir>/library-managed.json`. A file is removed only when recorded and unchanged and is never overwritten when CC Switch did not write it. Import adopts files (records their current hash), which makes import → disable → enable byte-identical.
5. **Session clean-up moves, never deletes.** Session files go into a `session` trash entry (ADR-0009) with their original paths; restore refuses to overwrite.

## Consequences

* Pins in file mode depend on each CLI's precedence rules (documented in the manual); they need re-pinning when the proxy is switched on or off.
* `project-pins.json` and `library-managed.json` are device-local: a pin synced through `.cc-switch.toml` on another machine is a name only until pinned there.
* Library changes that arrive through sync are written by `post_apply_sync`; items disabled or deleted on another device are not removed from this device's folders until toggled here.

## Alternatives considered

* **Marker comments / keys in project files**: leak into commits and may be rejected by the CLIs' schemas (same reasoning as ADR-0014).
* **A shell hook that exports env vars per directory**: works only in shells with the hook and not for IDE-launched CLIs; the launcher already covers explicit runs.
* **Writing Codex config into the project**: Codex reads `~/.codex/config.toml` only, so a profile plus `cc-switch-cli run` is the reliable route.
