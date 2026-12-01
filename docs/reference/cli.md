# `cc-switch-cli` reference

Every command, option and the [local API](local-api.md) methods each one calls. Usage, installation and examples are in [7.1 Command Line](../user-manual/en/7-automation/7.1-cli.md).

The tables are generated from `src-tauri/src/cli/spec.rs`, which also prints `cc-switch-cli --help`; a test fails when they drift from the parser, the shell completions or the local API (regenerate with `CC_SWITCH_UPDATE_REFERENCE=1 cargo test reference` in `src-tauri`).

* With the app running, commands go through the local API, so the window and the tray update immediately. Otherwise they open the database directly and run the same code (`events` needs the running app).
* Commands that change data (switch, project activation, MCP and prompt toggles, proxy start / stop, pins) ask for confirmation on a terminal; scripts must pass `--yes`.
* `--json` prints the local API result unchanged; `events --json` prints one notification (`{ event, data, ts }`) per line.

Exit codes: `0` success, `1` error, `2` wrong usage or confirmation refused, `3` app not running (`--remote`, `events`).

<!-- BEGIN GENERATED (do not edit; see src-tauri/src/cli/spec.rs) -->
| Command | What it does | Local API |
|---|---|---|
| `status` | Show whether the app is running and where data lives | `app.info` |
| `list [APP]` | List providers (all apps, or one app) | `apps.list`, `providers.list` |
| `switch <APP> <PROVIDER>` | Switch APP to PROVIDER (id or name) | `providers.switch` |
| `profile list` | List projects | `profiles.list` |
| `profile activate <PROJECT>` | Activate a project (id or name) | `profiles.activate` |
| `proxy status` | Show the local proxy status | `proxy.status` |
| `proxy start` | Start the local proxy | `proxy.start` |
| `proxy stop [--restore]` | Stop the local proxy (--restore: end takeovers and restore live configs) | `proxy.stop` |
| `usage today [APP]` | Show today's usage | `usage.today` |
| `budgets` | Show budgets and their spend in the current period | `budgets.list` |
| `budgets save <FILE>` | Replace all budgets with the JSON list in FILE (team-locked budgets cannot change) | `budgets.save` |
| `session cost <SESSION>` | Show requests, tokens and cost logged for a session id | `sessions.cost` |
| `mcp list` | List MCP servers and the apps they are enabled for | `mcp.list` |
| `mcp enable\|disable <SERVER> <APP>` | Enable / disable an MCP server for APP | `mcp.toggle` |
| `prompts list <APP>` | List APP's prompts (* = enabled) | `prompts.list` |
| `prompts enable\|disable <APP> <PROMPT>` | Enable / disable a prompt | `prompts.enable` |
| `pin list [--dir DIR]` | Providers pinned for the project in DIR (default: current folder) | `pins.list` |
| `pin set <APP> <PROVIDER> [--dir DIR]` | Pin PROVIDER for APP in the project, without switching (AG-01) | `pins.set` |
| `pin remove <APP> [--dir DIR]` | Remove the project's pin for APP | `pins.remove` |
| `events [EVENT...] [--count N]` | Print events from the running app as they happen (all, or the named ones; stop after N) | `events.subscribe`, `events.unsubscribe` |
| `proxy serve [--listen ADDR[:PORT]] [--data-dir DIR] [--require-key] [--log-level LEVEL]` | Run the proxy without the app: a headless service, stopped with SIGINT/SIGTERM (MO-01) | – |
| `run [--app APP] [--provider <PROVIDER>] [--cwd DIR] [-- ARGS...]` | Start APP's CLI once with PROVIDER, without switching (claude, codex, gemini, grokbuild; default claude; without --provider: the project's pin, AG-01) | – |
| `hook <SHELL>` | Print the project hook for bash\|zsh\|fish\|pwsh | – |
| `statusline` | Claude Code status line: reads its JSON on stdin and prints provider, session cost, today and budget | – |
| `statusline install\|uninstall` | Add / remove it in ~/.claude/settings.json | – |
| `completions <SHELL>` | Print shell completions for bash\|zsh\|fish\|pwsh | – |

| Option | |
|---|---|
| `--scope <SCOPE>` | Project scope: claude (default), codex, claude-desktop |
| `--dir <DIR>` | Project folder for pin commands (default: current folder) |
| `--restore` | proxy stop: end every takeover and restore the live configs |
| `--count <N>` | events: stop after N events |
| `-y, --yes` | Do not ask for confirmation (required when not on a terminal) |
| `-q, --quiet` | Print only errors |
| `--json` | Print machine-readable JSON |
| `--direct` | Work on the database even if the app is running |
| `--remote` | Fail instead of opening the database when the app is closed |
| `--ssh <[USER@]HOST>` | Run the command on HOST over ssh (cc-switch-cli --json there, MO-07) |
| `--ssh-cli <PATH>` | cc-switch-cli on the remote host (default: cc-switch-cli) |
| `-h, --help` | Show this help |
| `-V, --version` | Show the version |

`APP` is one of `claude`, `claude-desktop`, `codex`, `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`.
<!-- END GENERATED -->
