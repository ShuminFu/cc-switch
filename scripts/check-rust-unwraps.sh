#!/usr/bin/env bash
# QA-03 ratchet: count non-test `unwrap()` / `expect()` calls in the Rust lib.
#
# lib.rs warns on clippy::unwrap_used / clippy::expect_used; modules that
# already had calls carry an explicit `allow`. `--force-warn` overrides those
# allows, so this counts every non-test call in the crate (test code is
# compiled out: `cargo clippy --lib` builds without cfg(test)).
#
# Fails when the count exceeds the committed baseline. When it drops, lower
# the baseline with `scripts/check-rust-unwraps.sh --update` and commit it.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BASELINE_FILE="$ROOT/scripts/rust-unwrap-baseline.txt"

output="$(cargo clippy --manifest-path "$ROOT/src-tauri/Cargo.toml" --lib --message-format=short -- \
  --force-warn clippy::unwrap_used --force-warn clippy::expect_used 2>&1)" || {
  echo "$output" | tail -40
  echo "cargo clippy failed" >&2
  exit 2
}

sites="$(echo "$output" | grep -E 'warning: used `(unwrap|expect)\(\)`' | sort -u || true)"
count="$(printf '%s' "$sites" | grep -c . || true)"
baseline="$(grep -Eo '^[0-9]+' "$BASELINE_FILE" | head -1)"

if [[ "${1:-}" == "--update" ]]; then
  echo "$count" > "$BASELINE_FILE"
  echo "Baseline updated: $baseline -> $count"
  exit 0
fi

echo "Non-test unwrap()/expect() calls: $count (baseline $baseline)"
if (( count > baseline )); then
  echo "$sites"
  echo "::error::unwrap()/expect() count grew from $baseline to $count. Return an error instead, or justify with #[allow(clippy::unwrap_used)] in an allowlisted module and raise the baseline." >&2
  exit 1
fi
if (( count < baseline )); then
  echo "Count dropped below the baseline; lock it in with: scripts/check-rust-unwraps.sh --update"
fi
