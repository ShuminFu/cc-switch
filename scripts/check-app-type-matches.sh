#!/usr/bin/env bash
# CCS-608: per-app behaviour belongs in the app adapters, not in AppType match arms.
# The guard lives in scripts/check-guards.mjs (tested by
# tests/scripts/check-guards.test.mjs, CCS-1420); this wrapper keeps the CI
# step and the local command unchanged.
set -euo pipefail
exec node "$(dirname "$0")/check-guards.mjs" app-type-matches
