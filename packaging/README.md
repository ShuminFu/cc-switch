# Package-manager manifests (PL-08)

Templates for the package managers that distribute CC Switch, filled in per release by [`scripts/build-packages.mjs`](../scripts/build-packages.mjs) from the release assets' SHA-256 checksums. Generating is automatic; **submitting is not** — each channel needs an account or token held by a maintainer (see [What remains manual](#what-remains-manual)).

| Channel | Template | Package | Built from |
|---|---|---|---|
| Homebrew cask | `templates/homebrew/cc-switch.rb` | `cc-switch` | `CC-Switch-vX.Y.Z-macOS.dmg` (universal) |
| winget | `templates/winget/*.yaml` (manifest 1.6.0) | `CCSwitch.CCSwitch` | `-Windows.msi`, `-Windows-arm64.msi` |
| Scoop | `templates/scoop/cc-switch.json` | `cc-switch` | `-Windows-Portable.zip`, `-Windows-arm64-Portable.zip` (portable mode, `data` persisted) |
| AUR | `templates/aur/PKGBUILD`, `.SRCINFO` | `cc-switch-bin` | `-Linux-x86_64.deb`, `-Linux-arm64.deb` |
| Flathub | `../flatpak/com.ccswitch.desktop.yml` (transformed) | `com.ccswitch.desktop` | the same `.deb` files, as `url` + `sha256` sources |

Placeholders: `@VERSION@` (tag without `v`), `@REPO@`, `@OWNER@`, `@DATE@`, `@SHA_<KEY>@` / `@SHA_UPPER_<KEY>@` (keys in `scripts/lib/packaging.mjs`, `assetNames`). Rendering fails on an unknown placeholder, so a template can't ship one unfilled.

## Generate

```bash
# from downloaded release assets (what CI does)
gh release download v3.18.0 --dir dl
node scripts/build-packages.mjs --tag v3.18.0 --assets dl --out packaging/out

# or from a checksum list
node scripts/build-packages.mjs --tag v3.18.0 --checksums SHA256SUMS --out packaging/out
```

`--channels homebrew,aur` limits the output; a channel whose assets are missing is skipped with a warning (`--strict` turns that into an error). `packaging/out/` is git-ignored.

The release workflow runs the script in the *Assemble latest.json* job on every stable tag and attaches the result as the workflow artifact `package-manifests` — it never pushes anywhere.

Tests: `tests/scripts/packaging.test.ts` (part of `pnpm test:unit`).

## What remains manual

Within 48 h of a stable release (ticket target), a maintainer with the accounts below submits the generated files:

| Channel | Submit | Needs |
|---|---|---|
| Homebrew | PR to `Homebrew/homebrew-cask` replacing `Casks/c/cc-switch.rb` (or `brew bump-cask-pr cc-switch --version X.Y.Z`) | GitHub account |
| winget | PR to `microsoft/winget-pkgs` with `manifests/c/CCSwitch/CCSwitch/X.Y.Z/` (or `wingetcreate submit`) | GitHub account; first submission is reviewed by Microsoft |
| Scoop | PR to the bucket that carries `cc-switch` (an `extras`-style bucket, or a project bucket repo) | bucket maintainer access |
| AUR | `git push` of `PKGBUILD` + `.SRCINFO` to `ssh://aur@aur.archlinux.org/cc-switch-bin.git` | AUR account with the package's SSH key |
| Flathub | first time: submission PR to `flathub/flathub`; afterwards PRs to `flathub/com.ccswitch.desktop` | Flathub review; see below |

**Updates after the first submission (CA-06).** The release job `package-submit` runs `scripts/submit-packages.mjs` on every stable tag. Each channel runs only when its secret exists, so the job does nothing until the owner sets them up:

| Channel | Runner | Secret / variable | What it does |
|---|---|---|---|
| Homebrew | macOS | `HOMEBREW_GITHUB_API_TOKEN` (PAT, `public_repo`) | `brew bump-cask-pr --version X.Y.Z cc-switch` |
| winget | Windows | `WINGET_GITHUB_TOKEN` (PAT, `public_repo`) | `wingetcreate submit` with the generated manifests |
| Scoop | Linux | `SCOOP_GITHUB_TOKEN` + variable `SCOOP_BUCKET_REPO` (`owner/bucket`) | PR updating `bucket/cc-switch.json` |
| AUR | Linux | `AUR_SSH_PRIVATE_KEY` (key registered on the AUR account) | pushes `PKGBUILD` + `.SRCINFO` to `cc-switch-bin` |
| Flathub | Linux | `FLATHUB_TOKEN` (+ optional variable `FLATHUB_MIN_RUNTIME`) | PR to `flathub/com.ccswitch.desktop`, only once `flathub-check` passes |

Try it locally without side effects: `node scripts/submit-packages.mjs --tag v3.18.0 --manifests packaging/out --dry-run`. `node scripts/submit-packages.mjs flathub-check --manifests packaging/out --min-runtime <oldest supported GNOME runtime>` lists what still blocks Flathub review. Tests: `tests/scripts/packageSubmit.test.ts`.

**Flathub readiness.** The generated manifest builds from the released `.deb` files (Flathub accepts prebuilt binaries of redistributable apps; CC Switch is MIT). Before the first submission it still needs the GNOME runtime bumped to a supported version, `--filesystem=home` narrowed to the folders CC Switch manages (`~/.cc-switch`, `~/.claude`, `~/.codex`, `~/.gemini`, …) because reviewers require minimal permissions. Screenshots and the OARS content rating are in the metainfo (CA-06); `submit-packages.mjs flathub-check` reports what is left.

# Headless proxy service (MO-02)

`cc-switch-cli proxy serve` runs the proxy without the desktop window (MO-01, ADR-0024). Files to run it as a service:

| File | What |
|---|---|
| `docker/Dockerfile` | Image with the CLI only (built from source in a Rust stage). Runs as uid 10001, `HOME=/data` (volume), listens on `0.0.0.0:15721`. `docker run -p 15721:15721 -v "$HOME/.cc-switch:/data/.cc-switch" cc-switch-proxy` — the mounted folder must be writable by uid 10001. `/health` is open; every other request from outside the container needs a client key. |
| `systemd/cc-switch-proxy.service` | systemd **user** unit (`~/.config/systemd/user/`), binary in `~/.local/bin`. |
| `launchd/com.ccswitch.proxy.plist` | launchd agent (`~/Library/LaunchAgents/`, replace `@HOME@`). |

CI (`proxy-image` in `ci.yml`) builds the image on changes to `src-tauri/` or `packaging/docker/`, starts it with a temp data dir and checks `/health`, the non-root uid and that a request without a key gets 401. The release workflow pushes `ghcr.io/<owner>/<repo>-proxy:<version>` (and `latest` for stable tags).

Only one proxy may run on a database: the desktop app shows "proxy running elsewhere" while the service holds the lock, and a second service exits with an error.
