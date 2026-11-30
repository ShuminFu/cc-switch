#!/bin/bash
# List the providers of every app; the current one is marked with * (PL-04).
# Needs cc-switch-cli on PATH (or CC_SWITCH_CLI set to its path).
#
# Required parameters:
# @raycast.schemaVersion 1
# @raycast.title List Providers
# @raycast.mode fullOutput
#
# Optional parameters:
# @raycast.packageName CC Switch

CLI="${CC_SWITCH_CLI:-cc-switch-cli}"
exec "$CLI" list
