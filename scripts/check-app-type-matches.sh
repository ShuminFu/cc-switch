#!/usr/bin/env bash
# CCS-608: per-app behaviour belongs in the app adapters
# (src-tauri/src/services/provider/adapters.rs: AppAdapter and its
# capabilities mcp / prompts / skills_dir / override_dir / config_dir /
# common_config / owned_keys), not in `match app_type { AppType::X => … }`
# arms spread over the codebase.
#
# Counts `AppType::X =>` arms in production code (test modules excluded).
#
# - ALLOWED files may contain arms, for the reason given.
# - RATCHET files still contain arms from before the adapter capabilities;
#   their count may only go down (lower the number when you migrate one).
# - Any other file must have none.
set -euo pipefail

cd "$(dirname "$0")/../src-tauri/src"

declare -A ALLOWED=(
  # The adapter registry itself.
  ["services/provider/adapters.rs"]="adapter implementations"
  # AppType's own definition (as_str, flags) and the per-app fields of the
  # persisted McpApps / SkillApps / CommonConfigSnippets structs.
  ["app_config.rs"]="AppType definition and per-app persisted fields"
  # Per-app slots of the persisted settings.json schema (override dirs,
  # current provider, visible apps).
  ["settings.rs"]="per-app fields of the settings schema"
  # ProfileScope / PerApp mirror a persisted snapshot schema shared with
  # src/lib/profiles (only 3 scopes by design).
  ["services/profile.rs"]="persisted per-scope profile schema"
  # Proxy routing / takeover: owned by the proxy refactor (CCS-601/602),
  # which is migrating these to typed ProviderKind / ApiFormat.
  ["services/proxy/takeover.rs"]="proxy area (CCS-601/602)"
  ["services/proxy/hot_switch.rs"]="proxy area (CCS-601/602)"
  ["proxy/providers/mod.rs"]="proxy area (CCS-601/602)"
  ["services/stream_check.rs"]="proxy area (CCS-601/602)"
)

declare -A RATCHET=(
  ["services/provider/live.rs"]=18
  ["services/provider/validation.rs"]=15
  ["services/provider/injection.rs"]=5
  ["services/config.rs"]=8
  ["commands/config.rs"]=8
  ["provider.rs"]=7
  ["deeplink/provider.rs"]=7
  ["services/terminal/provider_launch.rs"]=2
)

PATTERN='AppType::[A-Za-z]+ *(\|[^=]*)?=>'

count_arms() {
  awk '
    /^#\[cfg\(test\)\]/ { pending = 1; next }
    pending && /^(pub(\([a-z]+\))? )?mod / { exit }
    { pending = 0; print }
  ' "$1" | grep -cE "$PATTERN" || true
}

status=0
while IFS= read -r file; do
  file=${file#./}
  case "$file" in
    *tests.rs | *_tests.rs | */tests/*) continue ;;
  esac
  n=$(count_arms "$file")
  [ "$n" -eq 0 ] && continue
  if [ -n "${ALLOWED[$file]:-}" ]; then
    continue
  fi
  if [ -n "${RATCHET[$file]:-}" ]; then
    if [ "$n" -gt "${RATCHET[$file]}" ]; then
      echo "error: $file has $n AppType match arms (ratchet ${RATCHET[$file]}); add a capability to AppAdapter instead."
      status=1
    fi
    continue
  fi
  echo "error: $file has $n AppType match arms; per-app behaviour belongs in an AppAdapter capability."
  status=1
done < <(grep -rlE --include='*.rs' "$PATTERN" .)

if [ "$status" -ne 0 ]; then
  exit 1
fi
echo "AppType match arms: only in adapters, allowed files and ratcheted files"
