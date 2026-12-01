#!/usr/bin/env bash
# Fails when new blocking `block_on` calls are added to the backend.
#
# `block_on` inside async code stalls a tokio worker (or the main thread in
# sync Tauri commands); new call sites should use async code or
# spawn_blocking instead. Lower the baseline when call sites are removed.
set -euo pipefail

BASELINE=31
count=$(grep -rn --include='*.rs' -E 'executor::block_on|async_runtime::block_on' src-tauri/src | wc -l | tr -d ' ')

if [ "$count" -gt "$BASELINE" ]; then
  echo "error: found $count block_on call sites in src-tauri/src (baseline $BASELINE)."
  echo "Use async code or tokio::task::spawn_blocking instead of block_on."
  exit 1
fi
echo "block_on call sites: $count (baseline $BASELINE)"
