# Flatpak Build Guide

This directory contains the Flatpak manifest (`com.ccswitch.desktop`) for CC Switch, used to convert the generated `.deb` artifact into an installable `.flatpak` package via CI or local builds.

## Dependencies

- `flatpak`
- `flatpak-builder`
- Flathub remote (for installing `org.gnome.Platform//46` runtime)

For Ubuntu/Debian:

```bash
sudo apt install flatpak flatpak-builder
flatpak remote-add --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
flatpak install -y --user flathub org.gnome.Platform//46 org.gnome.Sdk//46
```

## Local Build (Generate .flatpak from .deb)

1) Build the deb on Linux first:

```bash
pnpm tauri build -- --bundles deb
```

2) Copy the generated deb to this directory:

```bash
cp "$(find src-tauri/target/release/bundle -name '*.deb' | head -n 1)" flatpak/cc-switch.deb
```

3) Build the local Flatpak repository and export the `.flatpak`:

```bash
flatpak-builder --force-clean --user --disable-cache --repo flatpak-repo flatpak-build flatpak/com.ccswitch.desktop.yml
flatpak build-bundle --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo flatpak-repo CC-Switch-Linux.flatpak com.ccswitch.desktop
```

4) Install and run:

```bash
flatpak install --user ./CC-Switch-Linux.flatpak
flatpak run com.ccswitch.desktop
```

## Permissions Note

The manifest grants only what CC Switch needs (REL-05):

- **Keychain**: `--talk-name=org.freedesktop.secrets`, so provider keys and sync
  credentials are sealed with the desktop keyring (GNOME Keyring / KWallet)
  instead of staying in the database. Check it in Settings → Advanced →
  "Keep API keys in the system keychain": the status must read "On", not
  "Unavailable".
- **Files**: the configuration directories of the managed apps (`~/.cc-switch`,
  `~/.claude`, `~/.claude.json`, `~/.codex`, `~/.gemini`, `~/.grok`,
  `~/.hermes`, `~/.openclaw`, `~/.agents`, `~/.claude-desktop`,
  `~/.config/opencode`, `~/.config/Claude`, `~/.local/share/opencode`) and
  read-only access to the shell rc files (environment-variable conflict check).
  There is no `--filesystem=home`.
- **Deep links**: the desktop file declares `MimeType=x-scheme-handler/ccswitch;`
  and `Exec=cc-switch %u`, so `ccswitch://` links open the Flatpak app.

Consequences of not granting the whole home directory:

- A **custom config directory** outside the list above (Settings → directory
  overrides) needs an override, e.g.
  `flatpak override --user --filesystem=~/work/claude-config com.ccswitch.desktop`.
- `~/.claude.json` is a file, and Flatpak cannot create a granted file. If it
  does not exist yet, run Claude Code once (or create it with `{}`).
- **Removing conflicting environment variables** from shell rc files writes the
  rc file and a `.cc-switch.bak` next to it, which the read-only grant does not
  allow. Do it by hand, or grant home for that session:
  `flatpak override --user --filesystem=home com.ccswitch.desktop`.

To see or reset overrides: `flatpak override --user --show com.ccswitch.desktop`,
`flatpak override --user --reset com.ccswitch.desktop`.
