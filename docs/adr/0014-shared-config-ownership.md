# ADR-0014: Writing into files CC Switch does not own

- **Status:** Accepted
- **Date:** 2026-12-01
- **Tickets:** EX-01, EX-02, EX-03, EX-04, EX-07, EX-08, EX-09

## Context

Phase 3's extension work (M4) makes CC Switch write into files that it shares with people and other tools: Claude Desktop's `claude_desktop_config.json` and OpenClaw's `openclaw.json` (EX-03), a repository's `.mcp.json` / `.gemini/settings.json` and skills folders (EX-02, EX-09), and hand-edited TOML / YAML configs of more CLIs (EX-07, EX-08). Earlier targets (Claude Code, Codex, Gemini CLI, ...) treat every MCP entry with a known id as CC Switch's and rewrite whole JSON documents. That is not good enough when the files hold the user's own entries and comments, or are committed to git. At the same time MCP server credentials were still plaintext in the database (EX-01), and OAuth-protected servers were reported as broken (EX-04).

## Decision

1. **Record ownership, remove only what we wrote.** Where a file mixes CC Switch's entries with the user's, the ids CC Switch wrote are recorded outside that file: `<data>/mcp-managed.json` for Claude Desktop / OpenClaw MCP servers, `settings.mcp_project_managed` per project for `.mcp.json` / `.gemini/settings.json`. Disabling a server removes it only if its id is recorded; a project entry the user wrote by hand under the same id is never overwritten (`mcp.project_conflict`). We do not add marker keys to the files themselves, because the owning apps may reject unknown keys and markers leak into commits.
2. **Edit in place, keep everything else.** JSON5 goes through the existing OpenClaw writer, TOML through `toml_edit` (key decor and comments kept), and YAML through a small line-based editor (`declarative_apps/formats.rs`): only the lines of the written key change, flow-style parents are rewritten as a whole, and every edit is parsed again and must read back exactly as intended, otherwise nothing is written. We chose this over a YAML round-trip library because none in the dependency tree keeps comments, and the declarative engine only ever sets or removes whole keys.
3. **Secrets never leave the keychain into shared files.** MCP `env` / `headers` secrets (SR-01 key rule) are keychain references in the database; live user-level configs still get plaintext because the CLIs read them. Anything meant to be shared gets no secret: team bundles blank them (and keep the member's own value on apply), git export keeps references, project files get `${VAR}` references that Claude Code and Gemini CLI expand from the environment, and token-shaped strings in `args` / `url` are replaced too. OAuth tokens for remote MCP servers (EX-04) are stored the same way and are used only by CC Switch's own health checks and tool listing; they are never written into a CLI's config.
4. **Project content is copied, not linked.** Skills installed into a project are real folders (the user-level sync may use symlinks into the SSOT), because a repository must not point into one user's home directory.

## Consequences

* Turning a toggle off can leave an entry behind if its ownership record is lost (e.g. `mcp-managed.json` deleted); the user then removes it by hand, which is safer than deleting entries we cannot attribute.
* The YAML editor deliberately supports block mappings well and everything else conservatively (whole-key rewrites for flow style, refusal instead of a lossy write). Exotic YAML (anchors used as values, complex keys) may be refused; the file is then left untouched.
* Formats of third-party files we could not verify against a running CLI (OpenClaw `mcp.servers`, Goose, Aider) are documented as assumptions with the version checked, so a plugin or a later release can correct them.
* `${VAR}` references in project files require the user to export the variables; the UI lists them.

## Alternatives considered

* **Marker keys in the files** (`"_managedBy": "cc-switch"`): simplest bookkeeping, but pollutes committed files and may be rejected by strict config schemas.
* **Writing secrets into project files with a `.gitignore` entry**: easy to get wrong, and `.mcp.json` is meant to be committed.
* **Full YAML round-trip parser**: would add a large dependency for a narrow use, and still needs the read-back check to be trusted.
