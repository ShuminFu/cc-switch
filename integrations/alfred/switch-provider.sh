#!/bin/bash
# Alfred Run Script action for CC Switch (PL-04).
# Language: /bin/bash, "with input as argv". Input: "app<TAB>provider-id"
# from providers-filter.js. Connect a Post Notification output to show the
# result.
CLI="${CC_SWITCH_CLI:-}"
if [ -z "$CLI" ]; then
  for dir in /opt/homebrew/bin /usr/local/bin "$HOME/.local/bin"; do
    [ -x "$dir/cc-switch-cli" ] && CLI="$dir/cc-switch-cli" && break
  done
fi
CLI="${CLI:-cc-switch-cli}"
IFS=$'\t' read -r app provider <<<"$1"
"$CLI" switch "$app" "$provider" --yes 2>&1
