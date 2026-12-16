#!/usr/bin/env bash
# Run the shipped `ccs` binary (CCS-100) through a short end-to-end check on a
# throwaway data directory: it starts, reports the expected version, lists
# providers, exports and re-imports a SQL backup, and `doctor` is green
# afterwards. release.yml runs it on every platform against the binary that
# goes into the release assets (and, on Linux, the one the .deb installs).
#
#   scripts/ci/smoke-ccs.sh path/to/ccs [expected-version]
#
# expected-version is the app version without a leading "v" (e.g. 3.20.3);
# omit it on branch dry runs, where the asset name is not a version.
set -euo pipefail

ccs="${1:?usage: smoke-ccs.sh <path-to-ccs> [expected-version]}"
expected="${2:-}"

if [ ! -x "$ccs" ]; then
  echo "::error::$ccs is not an executable file" >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/home" "$work/data"

# Native Windows binaries need Windows paths (Git Bash on the runners).
native() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -w "$1"; else printf '%s' "$1"; fi
}
data="$(native "$work/data")"
backup="$(native "$work/backup.sql")"

# Keep the run off the runner's real home where the platform honors HOME.
export HOME="$work/home"
export USERPROFILE
USERPROFILE="$(native "$work/home")"

run() {
  echo "+ ccs $*" >&2
  "$ccs" "$@"
}

expect() {
  local needle="$1" output="$2" what="$3"
  if ! printf '%s' "$output" | grep -q -- "$needle"; then
    echo "::error::ccs $what: expected '$needle' in:" >&2
    printf '%s\n' "$output" >&2
    exit 1
  fi
}

echo "=== ccs $ccs ==="
version="$(run --version)"
echo "$version"
expect '^ccs ' "$version" "--version"
if [ -n "$expected" ]; then
  expect "^ccs ${expected}\$" "$version" "--version"
fi

out="$(run --json --config-dir "$data" list)"
expect '"apps"' "$out" "list"

out="$(run --json --config-dir "$data" export "$backup")"
expect '"success": true' "$out" "export"

out="$(run --json --config-dir "$data" import "$backup")"
expect '"success": true' "$out" "import"

out="$(run --json --config-dir "$data" doctor)"
expect '"ok": true' "$out" "doctor"

out="$(run --json --config-dir "$data" proxy status)"
expect '"running": false' "$out" "proxy status"

echo "✅ ccs smoke test passed"
