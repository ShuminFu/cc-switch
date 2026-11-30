#!/usr/bin/env bash
# DX-01: one-shot developer setup for CC Switch (Linux and macOS).
#
#   scripts/bootstrap.sh              system packages + Rust + Node/pnpm + deps
#   scripts/bootstrap.sh --deps-only  only the system packages (used by CI)
#   scripts/bootstrap.sh --gate       also run the full local gate afterwards
#
# Idempotent: tools that are already installed are kept. Linux needs sudo
# (or root) for the system packages; supported: apt (Debian/Ubuntu), dnf
# (Fedora), pacman (Arch). macOS uses the Xcode command line tools.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEPS_ONLY=0
RUN_GATE=0
for arg in "$@"; do
  case "$arg" in
    --deps-only) DEPS_ONLY=1 ;;
    --gate) RUN_GATE=1 ;;
    -h | --help)
      sed -n '2,10p' "$0"
      exit 0
      ;;
    *)
      echo "unknown option: $arg" >&2
      exit 2
      ;;
  esac
done

log() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
have() { command -v "$1" >/dev/null 2>&1; }

SUDO=""
if [ "$(id -u)" -ne 0 ] && have sudo; then SUDO="sudo"; fi

install_linux_packages() {
  if have apt-get; then
    log "Installing system packages (apt)"
    $SUDO apt-get update
    $SUDO apt-get install -y --no-install-recommends \
      build-essential curl file git pkg-config libssl-dev \
      libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev libdbus-1-dev
    $SUDO apt-get install -y --no-install-recommends libwebkit2gtk-4.1-dev ||
      $SUDO apt-get install -y --no-install-recommends libwebkit2gtk-4.0-dev
    $SUDO apt-get install -y --no-install-recommends libsoup-3.0-dev ||
      $SUDO apt-get install -y --no-install-recommends libsoup2.4-dev
  elif have dnf; then
    log "Installing system packages (dnf)"
    $SUDO dnf install -y gcc gcc-c++ make curl file git pkgconf-pkg-config \
      openssl-devel gtk3-devel librsvg2-devel libappindicator-gtk3-devel \
      dbus-devel webkit2gtk4.1-devel libsoup3-devel
  elif have pacman; then
    log "Installing system packages (pacman)"
    $SUDO pacman -Sy --needed --noconfirm base-devel curl file git openssl \
      gtk3 librsvg libappindicator-gtk3 dbus webkit2gtk-4.1 libsoup3
  else
    echo "Unsupported Linux package manager; install the Tauri prerequisites" \
      "by hand: https://v2.tauri.app/start/prerequisites/" >&2
    exit 1
  fi
}

install_macos_packages() {
  if ! xcode-select -p >/dev/null 2>&1; then
    log "Installing Xcode command line tools (follow the dialog)"
    xcode-select --install || true
  fi
}

case "$(uname -s)" in
  Linux) install_linux_packages ;;
  Darwin) install_macos_packages ;;
  *)
    echo "Use the Tauri prerequisites guide on this OS:" \
      "https://v2.tauri.app/start/prerequisites/" >&2
    exit 1
    ;;
esac

[ "$DEPS_ONLY" -eq 1 ] && exit 0

if ! have rustup; then
  log "Installing rustup"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs |
    sh -s -- -y --default-toolchain none --profile minimal
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
fi
log "Installing the Rust toolchain from rust-toolchain.toml"
(cd "$ROOT" && rustup show active-toolchain >/dev/null 2>&1 || rustup toolchain install)

if ! have node; then
  echo "Node.js 20+ is required (https://nodejs.org or your version manager)." >&2
  exit 1
fi
NODE_MAJOR="$(node -p 'process.versions.node.split(".")[0]')"
if [ "$NODE_MAJOR" -lt 20 ]; then
  echo "Node.js 20+ is required (found $(node -v))." >&2
  exit 1
fi
if ! have pnpm; then
  log "Enabling pnpm via corepack"
  corepack enable pnpm 2>/dev/null || npm install -g pnpm@10
fi

log "Installing JavaScript dependencies"
(cd "$ROOT" && pnpm install --frozen-lockfile)

log "Fetching Rust dependencies"
(cd "$ROOT/src-tauri" && cargo fetch)

if [ "$RUN_GATE" -eq 1 ]; then
  log "Running the gate"
  (cd "$ROOT" && pnpm gate)
fi

log "Done. Start the app with: pnpm dev"
