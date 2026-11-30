/**
 * PL-08: render package-manager manifests (Homebrew cask, winget, Scoop,
 * AUR, Flathub) for one release from templates in `packaging/templates/`
 * and the SHA-256 checksums of the release assets. Pure functions; the CLI
 * is `scripts/build-packages.mjs`. Nothing here publishes anything.
 */
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

/** Release asset name for each checksum key (`tag` includes the `v`). */
export function assetNames(tag) {
  return {
    MAC_DMG: `CC-Switch-${tag}-macOS.dmg`,
    WIN_X64_MSI: `CC-Switch-${tag}-Windows.msi`,
    WIN_ARM64_MSI: `CC-Switch-${tag}-Windows-arm64.msi`,
    WIN_X64_PORTABLE: `CC-Switch-${tag}-Windows-Portable.zip`,
    WIN_ARM64_PORTABLE: `CC-Switch-${tag}-Windows-arm64-Portable.zip`,
    LINUX_X64_DEB: `CC-Switch-${tag}-Linux-x86_64.deb`,
    LINUX_ARM64_DEB: `CC-Switch-${tag}-Linux-arm64.deb`,
  };
}

/** Assets each channel needs. */
export const CHANNEL_ASSETS = {
  homebrew: ["MAC_DMG"],
  winget: ["WIN_X64_MSI", "WIN_ARM64_MSI"],
  scoop: ["WIN_X64_PORTABLE", "WIN_ARM64_PORTABLE"],
  aur: ["LINUX_X64_DEB", "LINUX_ARM64_DEB"],
  flatpak: ["LINUX_X64_DEB", "LINUX_ARM64_DEB"],
};

export const CHANNELS = Object.keys(CHANNEL_ASSETS);

/** `vX.Y.Z[-pre]` → `X.Y.Z[-pre]`; rejects anything else. */
export function parseTag(tag) {
  const m = /^v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)$/.exec(tag);
  if (!m) throw new Error(`tag must look like v1.2.3, got "${tag}"`);
  return m[1];
}

/** Parse `sha256sum` output (`<hash>  <name>` or `<hash> *<name>`). */
export function parseChecksums(text) {
  const out = {};
  for (const line of text.split(/\r?\n/)) {
    const m = /^([0-9a-fA-F]{64})\s+\*?(.+)$/.exec(line.trim());
    if (m) out[path.basename(m[2].trim())] = m[1].toLowerCase();
  }
  return out;
}

/** SHA-256 of every file in `dir` (by file name). */
export function hashDirectory(dir) {
  const out = {};
  for (const name of fs.readdirSync(dir)) {
    const full = path.join(dir, name);
    if (!fs.statSync(full).isFile()) continue;
    out[name] = crypto
      .createHash("sha256")
      .update(fs.readFileSync(full))
      .digest("hex");
  }
  return out;
}

function substitute(template, vars) {
  return template.replace(/@([A-Z0-9_]+)@/g, (whole, key) => {
    if (!(key in vars))
      throw new Error(`template variable ${whole} is not set`);
    return vars[key];
  });
}

/** Flathub manifest: the local `cc-switch.deb` source becomes the release debs. */
export function flatpakManifest(manifest, vars) {
  const local = /( *)- type: file\n\1  path: cc-switch\.deb\n/;
  const m = local.exec(manifest);
  if (!m)
    throw new Error("flatpak manifest: local cc-switch.deb source not found");
  const ind = m[1];
  const deb = (arch, asset, key) =>
    `${ind}- type: file\n` +
    `${ind}  only-arches: [${arch}]\n` +
    `${ind}  url: https://github.com/${vars.REPO}/releases/download/v${vars.VERSION}/${asset}\n` +
    `${ind}  sha256: ${vars[`SHA_${key}`]}\n` +
    `${ind}  dest-filename: cc-switch.deb\n`;
  return manifest
    .replace(
      local,
      deb("x86_64", vars.ASSET_LINUX_X64_DEB, "LINUX_X64_DEB") +
        deb("aarch64", vars.ASSET_LINUX_ARM64_DEB, "LINUX_ARM64_DEB"),
    )
    .replace("path: ../src-tauri/icons/128x128.png", "path: 128x128.png");
}

/** Add this release to the AppStream metainfo (Flathub requires releases). */
export function metainfoWithRelease(xml, version, date) {
  const release = `    <release version="${version}" date="${date}"/>\n`;
  if (xml.includes("<releases>")) {
    return xml.replace(/<releases>\n?/, (m) => `${m}${release}`);
  }
  return xml.replace(
    "</component>",
    `  <releases>\n${release}  </releases>\n</component>`,
  );
}

/**
 * Render every requested channel. Returns `{ files, missing }`: `files`
 * maps output paths (relative to the output dir) to their contents;
 * `missing` lists channels skipped for lack of assets.
 */
export function renderPackages({
  tag,
  repo,
  date,
  checksums,
  templatesDir,
  flatpakDir,
  channels = CHANNELS,
}) {
  const version = parseTag(tag);
  if (!/^[\w.-]+\/[\w.-]+$/.test(repo)) {
    throw new Error(`repo must be owner/name, got "${repo}"`);
  }
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) {
    throw new Error(`date must be YYYY-MM-DD, got "${date}"`);
  }
  const names = assetNames(tag);
  const vars = {
    VERSION: version,
    REPO: repo,
    OWNER: repo.split("/")[0],
    DATE: date,
  };
  for (const [key, name] of Object.entries(names)) {
    vars[`ASSET_${key}`] = name;
    const sha = checksums[name];
    if (sha) {
      vars[`SHA_${key}`] = sha;
      vars[`SHA_UPPER_${key}`] = sha.toUpperCase();
    }
  }
  const read = (...p) => fs.readFileSync(path.join(templatesDir, ...p), "utf8");
  const files = {};
  const missing = {};
  for (const channel of channels) {
    if (!(channel in CHANNEL_ASSETS))
      throw new Error(`unknown channel ${channel}`);
    const absent = CHANNEL_ASSETS[channel].filter((k) => !checksums[names[k]]);
    if (absent.length) {
      missing[channel] = absent.map((k) => names[k]);
      continue;
    }
    switch (channel) {
      case "homebrew":
        files["homebrew/cc-switch.rb"] = substitute(
          read("homebrew", "cc-switch.rb"),
          vars,
        );
        break;
      case "winget": {
        const dir = `winget/manifests/c/CCSwitch/CCSwitch/${version}`;
        for (const f of [
          "CCSwitch.CCSwitch.yaml",
          "CCSwitch.CCSwitch.installer.yaml",
          "CCSwitch.CCSwitch.locale.en-US.yaml",
        ]) {
          files[`${dir}/${f}`] = substitute(read("winget", f), vars);
        }
        break;
      }
      case "scoop":
        files["scoop/cc-switch.json"] = substitute(
          read("scoop", "cc-switch.json"),
          vars,
        );
        break;
      case "aur":
        files["aur/PKGBUILD"] = substitute(read("aur", "PKGBUILD"), vars);
        files["aur/.SRCINFO"] = substitute(read("aur", ".SRCINFO"), vars);
        break;
      case "flatpak": {
        const fp = (n) => fs.readFileSync(path.join(flatpakDir, n), "utf8");
        files["flatpak/com.ccswitch.desktop.yml"] = flatpakManifest(
          fp("com.ccswitch.desktop.yml"),
          vars,
        );
        files["flatpak/com.ccswitch.desktop.desktop"] = fp(
          "com.ccswitch.desktop.desktop",
        );
        files["flatpak/com.ccswitch.desktop.metainfo.xml"] =
          metainfoWithRelease(
            fp("com.ccswitch.desktop.metainfo.xml"),
            version,
            date,
          );
        break;
      }
    }
  }
  return { files, missing };
}
