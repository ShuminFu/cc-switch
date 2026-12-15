#!/usr/bin/env bash
# Install a freshly built .flatpak bundle and check that it launches
# (flatpak.yml "Smoke-test the bundle", CCS-025):
#   - the bundle installs on the runtime named in the manifest;
#   - the Secret Service permission is granted (sync credentials and the vault
#     key go to the keychain, not settings.json);
#   - the app starts under a virtual X display with a session bus and an
#     unlocked gnome-keyring, and is still running after SMOKE_SECONDS.
#
# Run inside a D-Bus session, e.g.:
#   dbus-run-session -- bash scripts/ci/smoke-flatpak.sh CC-Switch-Linux-x86_64.flatpak
set -euo pipefail

bundle="${1:?usage: smoke-flatpak.sh <file.flatpak>}"
app_id="com.ccswitch.desktop"
seconds="${SMOKE_SECONDS:-25}"
log="$(mktemp)"

echo "=== Installing $bundle ==="
flatpak install --user -y --noninteractive --bundle "$bundle"
flatpak info --user "$app_id"

echo "=== Permissions ==="
perms="$(flatpak info --user --show-permissions "$app_id")"
echo "$perms"
if ! grep -q 'org.freedesktop.secrets=talk' <<<"$perms"; then
  echo "::error::$app_id is not allowed to talk to org.freedesktop.secrets" >&2
  exit 1
fi

echo "=== Keyring ==="
# An unlocked login keyring, as on a desktop session.
printf 'smoke' | gnome-keyring-daemon --unlock --components=secrets >/dev/null

echo "=== Launch (${seconds}s) ==="
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
xvfb_pid=$!
trap 'kill "$xvfb_pid" 2>/dev/null || true' EXIT
export DISPLAY=:99
sleep 2

flatpak run --user "$app_id" >"$log" 2>&1 &
app_pid=$!
sleep "$seconds"

if ! kill -0 "$app_pid" 2>/dev/null; then
  status=0
  wait "$app_pid" || status=$?
  echo "::error::$app_id exited within ${seconds}s (status $status)" >&2
  cat "$log" >&2
  exit 1
fi
if grep -qiE 'panicked at|segmentation fault' "$log"; then
  echo "::error::$app_id logged a crash" >&2
  cat "$log" >&2
  exit 1
fi
# Reported, not enforced: Xvfb has no StatusNotifierWatcher, so the tray icon
# itself can only be checked on a real desktop session.
if grep -qi 'tray' "$log"; then
  echo "::warning::tray-related output (expected without a StatusNotifierWatcher):"
  grep -i 'tray' "$log" || true
fi
cat "$log"

flatpak kill "$app_id" 2>/dev/null || kill "$app_pid" 2>/dev/null || true
wait "$app_pid" 2>/dev/null || true
echo "✅ .flatpak smoke test passed"
