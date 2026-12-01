#!/usr/bin/env bash
# CCS-611: writes to files other CLIs also write go through src-tauri/src/shared_file.rs.
# The guard lives in scripts/check-guards.mjs (tested by
# tests/scripts/check-guards.test.mjs, CCS-1420); this wrapper keeps the CI
# step and the local command unchanged.
set -euo pipefail
exec node "$(dirname "$0")/check-guards.mjs" shared-file-writes
