#!/bin/bash
# Activate a CC Switch project (PL-04).
# Needs cc-switch-cli on PATH (or CC_SWITCH_CLI set to its path).
#
# Required parameters:
# @raycast.schemaVersion 1
# @raycast.title Activate Project
# @raycast.mode compact
#
# Optional parameters:
# @raycast.packageName CC Switch
# @raycast.description Apply a saved project (providers, MCP, prompts)
# @raycast.argument1 { "type": "text", "placeholder": "Project name" }
# @raycast.argument2 { "type": "dropdown", "placeholder": "Scope", "optional": true, "data": [{"title": "Claude Code", "value": "claude"}, {"title": "Codex", "value": "codex"}, {"title": "Claude Desktop", "value": "claude-desktop"}] }

CLI="${CC_SWITCH_CLI:-cc-switch-cli}"
exec "$CLI" profile activate "$1" --scope "${2:-claude}" --yes
