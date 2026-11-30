# Project profiles: directory auto-activation and sharing (FEAT-09)

**Status:** approved by the repository owner (2026-11-30) and implemented, with confirmation always required before switching.

## Goals

* Switch to a project's profile when the user `cd`s into the project, without CC Switch watching the file system.
* Share a project definition with teammates.
* Never write to live configs without an explicit OK (the "guard against unexpected writes" requirement).

## Project file

A `.cc-switch.toml` at the project root (the nearest ancestor of the working directory wins):

```toml
profile = "Client X"     # project name in CC Switch (exact match, then case-insensitive)
scope = "claude"         # optional: claude | claude-desktop | codex (default: claude)
```

The file only names a project, so it holds no secrets and can be committed.

## Activation path

1. A **shell hook** (`get_profile_hook_script`: bash/zsh/fish/pwsh, copied from *Projects → Manage*) runs on directory change:
   * zsh uses `chpwd`, bash uses `PROMPT_COMMAND`, fish uses `--on-variable PWD`, and pwsh wraps `prompt`.
   * It walks up to the nearest `.cc-switch.toml` and reads `profile`/`scope` with plain text matching (no TOML parser needed).
   * It does nothing unless `scope:profile` differs from `$CC_SWITCH_PROFILE`, so staying inside a project opens nothing.
   * It opens `ccswitch://v1/import?resource=profile&action=activate&scope=…&name=…` with `open`/`xdg-open`/`Start-Process`. `$CC_SWITCH_OPEN` overrides the opener, and tests use it.
2. The app parses the link (`parse_profile_deeplink`) and shows the existing deeplink **confirmation dialog** ("Switch project?").
3. On confirm, `import_from_deeplink_unified` → `profile_link::activate_by_name` → `ProfileService::apply` (with the usual autosave of the previous project). Then the regular `provider-switched`/`profile-applied` events fire.

For the session launcher, `find_project_profile(dir)` exposes the same lookup, so a launch or resume in a project directory can offer the switch too.

### Why confirmation is always required

The confirmation dialog is the guard against unexpected writes. A shell can be driven by scripts, and profile apply turns proxy takeover off and rewrites live configs. Auto-apply without asking is a possible follow-up, as a per-project opt-in setting.

## Sharing

* `export_profile(id)` produces `{ "format": "cc-switch-profile", "version": 1, "name", "payload" }`. The payload references provider/MCP/skill/prompt ids and contains **no secrets**.
* `import_profile(json)` creates a new project. A name clash gets a ` (n)` suffix, and nothing is applied. Ids missing on the importing machine are skipped with warnings at apply time, as today.
* `ccswitch://v1/import?resource=profile&action=import&config=<base64 export>` does the same through the deeplink dialog.

## Tests

* `services::profile_link::tests`:
  * project file discovery and invalid files;
  * export validation and export → import round trip (name clash, payload equality, name lookup);
  * the generated **bash hook run in a real bash** with a fake opener (opens exactly once while staying in the project, with a correctly URL-encoded link);
  * a zsh syntax check when zsh is installed;
  * every shell has a hook.
* `deeplink::tests`: activation/import link parsing and rejection of bad scopes or missing names.
