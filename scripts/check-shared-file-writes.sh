#!/usr/bin/env bash
# CCS-611: every write to a file that another CLI also writes must go through
# src-tauri/src/shared_file.rs (process-wide lock + changed-on-disk check +
# re-read-and-merge), never a direct write.
#
# Guarded modules (outside their #[cfg(test)] sections): the MCP projections
# (~/.claude.json, Codex/Grok config.toml, Gemini settings.json, OpenCode,
# Hermes), the Claude plugins file, OpenCode's opencode.json(c), OpenClaw's
# openclaw.json and Hermes' config.yaml.
#
# A direct write in a guarded module is allowed only on a line carrying
# `shared-file: exempt (<reason>)`, e.g. a file only cc-switch writes.
#
# Not guarded, by design: the provider live files written by a switch
# (Claude settings.json, Codex config.toml/auth.json, Gemini .env/settings.json,
# Grok config.toml) go through the switch transaction instead
# (services/provider/live.rs: snapshot + rollback across files, user-owned
# keys re-read from the live file right before the write, CCS-410/411).
set -euo pipefail

cd "$(dirname "$0")/.."

FILES=(
  src-tauri/src/claude_mcp.rs
  src-tauri/src/claude_plugin.rs
  src-tauri/src/gemini_mcp.rs
  src-tauri/src/opencode_config.rs
  src-tauri/src/openclaw_config.rs
  src-tauri/src/hermes_config.rs
)
for f in src-tauri/src/mcp/*.rs; do
  FILES+=("$f")
done

PATTERN='(^|[^_[:alnum:]])(atomic_write|atomic_write_with_mode|write_text_file|write_json_file)\(|fs::write\(|File::create\(|OpenOptions::new\(\)'

status=0
for f in "${FILES[@]}"; do
  [ -f "$f" ] || { echo "error: guarded file $f is missing; update $0"; status=1; continue; }
  # Production code only: stop at the first `#[cfg(test)]` followed by a
  # `mod` line (the test module at the end of the file).
  hits=$(awk '
    /^#\[cfg\(test\)\]/ { pending = 1; next }
    pending && /^(pub(\([a-z]+\))? )?mod / { exit }
    { pending = 0; print FILENAME ":" FNR ": " $0 }
  ' "$f" | grep -E "$PATTERN" | grep -v 'shared-file: exempt' || true)
  if [ -n "$hits" ]; then
    echo "$hits"
    status=1
  fi
done

if [ "$status" -ne 0 ]; then
  echo "error: direct writes to files other CLIs also write (see above)."
  echo "Use crate::shared_file::update_text_file / update_json_file, or mark a"
  echo "write to a cc-switch-only file with 'shared-file: exempt (<reason>)'."
  exit 1
fi
echo "shared-file write guard: ${#FILES[@]} modules clean"
