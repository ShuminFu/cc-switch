#!/bin/bash
# Switch the provider of an app with CC Switch (PL-04).
# Needs cc-switch-cli on PATH (or CC_SWITCH_CLI set to its path).
#
# Required parameters:
# @raycast.schemaVersion 1
# @raycast.title Switch Provider
# @raycast.mode compact
#
# Optional parameters:
# @raycast.packageName CC Switch
# @raycast.description Switch an app (Claude Code, Codex, ...) to another provider
# @raycast.argument1 { "type": "dropdown", "placeholder": "App", "data": [{"title": "Claude Code", "value": "claude"}, {"title": "Codex", "value": "codex"}, {"title": "Gemini CLI", "value": "gemini"}, {"title": "Claude Desktop", "value": "claude-desktop"}, {"title": "Grok Build", "value": "grokbuild"}, {"title": "OpenCode", "value": "opencode"}, {"title": "OpenClaw", "value": "openclaw"}, {"title": "Hermes", "value": "hermes"}] }
# @raycast.argument2 { "type": "text", "placeholder": "Provider name or id" }

CLI="${CC_SWITCH_CLI:-cc-switch-cli}"
exec "$CLI" switch "$1" "$2" --yes
