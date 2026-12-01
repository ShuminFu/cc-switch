#!/usr/bin/env bash
# Fails when new blocking block_on calls are added to the backend, or when
# call sites were removed without lowering the baseline.
# The guard lives in scripts/check-guards.mjs (tested by
# tests/scripts/check-guards.test.mjs, CCS-1420); this wrapper keeps the CI
# step and the local command unchanged.
set -euo pipefail
exec node "$(dirname "$0")/check-guards.mjs" block-on
