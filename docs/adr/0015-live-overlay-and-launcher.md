# ADR-0015: Live-config overlay for agent settings, and an unswitched launcher

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** AG-02, AG-03, AG-04, AG-05, AG-08, AG-09 (prompt markers: AG-13, AG-14, CA-13)

## Context

Phase 3 adds settings that live in the same files as the provider: Claude Code `hooks` and `permissions` in `~/.claude/settings.json`, Codex `approval_policy` / `sandbox_mode` and `[profiles.*]` in `~/.codex/config.toml`. A provider switch rewrites these files from provider data, proxy takeover rewrites them again and restores a backup on stop, and switching away backfills the live file into the provider snapshot and the common-config snippet. Anything CC Switch writes into those files therefore either disappears on the next switch or leaks into every provider.

Separately, users want to start a CLI once with another provider (`cc-switch-cli run`, a terminal per provider, resuming a session with a provider) without changing the global live config that other terminals use.

## Decision

1. **Live overlay.** Managed agent settings are kept in a device-local state file, `<config dir>/live-overlay.json` (`services/live_overlay`). Every Claude / Codex live writer calls `finalize_claude` / `finalize_codex` (strip the managed parts, then apply the current overlay); every live reader used for backfill, import, takeover backups and previews calls `strip_*`. Hooks, presets and Codex profiles are therefore re-applied after every switch, takeover and restore, and never end up in provider snapshots. Changing the overlay re-projects the live file in one staged apply (`config::apply_staged`).
2. **Recognising managed parts.** Claude's JSON has no comments, so managed hooks are matched by (event, matcher, command) and preset rules by text; rules that were already present when a preset was applied are recorded and kept on removal. Codex keys written by a preset carry a `# cc-switch:preset` comment holding the replaced value (JSON-encoded, with its decor), so removal restores the file byte for byte. Codex profiles are the `[profiles.<name>]` / `[model_providers.<name>]` tables named in the overlay; user-written profiles are never touched.
3. **Project presets** (`.claude/settings.local.json`) are edited directly. The original bytes and the fingerprint of what CC Switch wrote are recorded; removal restores the original when the file is unchanged since, otherwise only the preset's rules are removed.
4. **Unswitched launcher.** `services/launch` builds a `LaunchPlan` (program, args, env, temp files) per app: Claude Code `--settings <0600 temp file>`; Codex `-c key=value` overrides of the active model provider with the key in `CC_SWITCH_CODEX_API_KEY` (`env_key`), never on the command line; Gemini CLI env vars plus a temp system-settings file selecting API-key auth (`GEMINI_CLI_SYSTEM_SETTINGS_PATH`); Grok Build a temp `GROK_HOME` whose `config.toml` is the provider's, with links to the rest of `~/.grok`. The same plan feeds `cc-switch-cli run` (foreground, exit code and signals passed through, temp files removed afterwards), the provider terminal (rendered as a POSIX script or a batch file) and resume-with-provider.
5. **Prompt files** use `<!-- cc-switch:begin id -->` / `<!-- cc-switch:end id -->` markers when several prompts (or a shared prompt) are written into one file; a file without markers keeps the single-prompt behaviour.

## Consequences

- Hooks, presets and profiles survive switches and takeover without changing the provider model or the database schema.
- The overlay is device-local and is not part of sync, team bundles or SQL backups (hook / preset libraries can move into the database later if they need to be shared).
- Every new writer of `~/.claude/settings.json` or `~/.codex/config.toml` that writes provider data must go through `finalize_*`; MCP projection edits the raw file in place and keeps the overlay as it is.
- A preset rule identical to a provider's own rule is treated as the preset's while the preset is applied (it is recorded as pre-existing only if it was in the file at apply time).
- `cc-switch-cli run` for Codex keeps sessions in the real `CODEX_HOME` (no temp copy), so they can be resumed later; Grok Build sessions are shared through links on Unix only.

## Alternatives considered

- **Temp `CODEX_HOME` per run** (proposed in AG-02): sessions would be written into the temp directory and lost on cleanup, which breaks AG-09. `-c` overrides keep everything else of the user's config.
- **Hooks / presets in the common-config snippet:** the snippet only applies to providers that opt in, is edited as free text, and takeover backups would still restore stale values.
- **Hooking `atomic_write` by path:** catches every writer, but silently transforms writes that must be exact (takeover backups, restores) and hides the behaviour from readers of the writer code.
- **Exec-ing the CLI from `cc-switch-cli run`:** passes signals trivially but leaves the temp settings file (with the API key) behind.
