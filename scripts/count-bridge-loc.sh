#!/usr/bin/env bash
# Count non-test lines of the protocol-bridge code (REF-13 size metric).
#
# Files: src-tauri/src/proxy/providers/{transform*,streaming*,codex_chat_*,
# codex_responses_sse,reasoning_bridge,stop_reason}.rs and
# src-tauri/src/proxy/providers/canonical/*.rs, excluding the parity-test modules
# (*parity_tests.rs) and snapshot.rs (the test-only snapshot helper).
#
# Within each file every item annotated `#[cfg(test)]` is removed: the attribute, the
# item and its brace-matched body, or a single `mod x;` line. All remaining lines are
# counted, blank lines and comments included.
#
# Usage: scripts/count-bridge-loc.sh [--per-file]
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
dir="$root/src-tauri/src/proxy/providers"
shopt -s nullglob
files=()
for f in "$dir"/transform*.rs "$dir"/streaming*.rs "$dir"/codex_chat_*.rs \
         "$dir"/codex_responses_sse.rs "$dir"/reasoning_bridge.rs "$dir"/stop_reason.rs \
         "$dir"/canonical/*.rs; do
  case "$(basename "$f")" in
    *parity_tests.rs|snapshot.rs) continue ;;
  esac
  [ -f "$f" ] && files+=("$f")
done

count_file() {
  awk '
    function braces(s,   t, o, c) {
      t = s
      gsub(/"([^"\\]|\\.)*"/, "", t)   # string literals
      gsub(/\047.\047/, "", t)           # char literals such as the brace char
      sub(/\/\/.*/, "", t)               # line comments
      o = gsub(/\{/, "{", t); c = gsub(/\}/, "}", t)
      return o - c
    }
    BEGIN { skip = 0; depth = 0; opened = 0; n = 0 }
    {
      if (skip) {
        if ($0 ~ /^[[:space:]]*#\[/ && !opened) next   # further attributes
        d = braces($0); depth += d
        if (index($0, "{")) opened = 1
        if (!opened && $0 ~ /;[[:space:]]*$/) { skip = 0; next }
        if (opened && depth <= 0) { skip = 0 }
        next
      }
      if ($0 ~ /^[[:space:]]*#\[cfg\(test\)\][[:space:]]*$/) { skip = 1; depth = 0; opened = 0; next }
      n++
    }
    END { print n }
  ' "$1"
}

total=0
for f in "${files[@]}"; do
  n=$(count_file "$f")
  total=$((total + n))
  if [ "${1:-}" = "--per-file" ]; then
    printf '%6d  %s\n' "$n" "${f#"$root"/}"
  fi
done
echo "$total"
