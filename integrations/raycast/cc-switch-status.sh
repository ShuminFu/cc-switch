#!/bin/bash
# Today's usage and the proxy state, refreshed every 5 minutes (PL-04).
# Needs cc-switch-cli on PATH (or CC_SWITCH_CLI set to its path).
#
# Required parameters:
# @raycast.schemaVersion 1
# @raycast.title CC Switch Status
# @raycast.mode inline
# @raycast.refreshTime 5m
#
# Optional parameters:
# @raycast.packageName CC Switch

CLI="${CC_SWITCH_CLI:-cc-switch-cli}"
usage="$("$CLI" usage today 2>/dev/null)"
proxy="$("$CLI" proxy status 2>/dev/null | head -n 1)"
echo "${usage:-usage unavailable} | ${proxy:-proxy unavailable}"
