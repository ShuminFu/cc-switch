#!/usr/bin/env bash
# Fails when a proxy handler reads a client request body without a size limit (CCS-402).
# The guard lives in scripts/check-guards.mjs (tested by
# tests/scripts/check-guards.test.mjs, CCS-1420); this wrapper keeps the CI
# step and the local command unchanged.
set -euo pipefail
exec node "$(dirname "$0")/check-guards.mjs" request-body-limit
