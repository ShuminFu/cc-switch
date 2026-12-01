#!/usr/bin/env node
// FEAT-16: render the Homebrew cask and winget manifests for a release from
// the templates in packaging/, using the SHA-256 of the downloaded assets.
//
// Usage:
//   node scripts/render-package-manifests.mjs --tag v3.18.0 --assets dl \
//     --out dist/package-manifests [--winget-id Publisher.Package] [--date 2026-12-01]
//
// The assets directory must hold the release files the manifests point at:
//   CC-Switch-<tag>-macOS.dmg, CC-Switch-<tag>-Windows.msi,
//   CC-Switch-<tag>-Windows-arm64.msi
// Missing assets are an error, so CI never publishes a manifest with a
// placeholder hash.
import { createHash } from "node:crypto";
import { createReadStream, existsSync } from "node:fs";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const DEFAULT_WINGET_ID = "farion1231.CCSwitch";

export function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 1) {
    const key = argv[i];
    if (!key.startsWith("--")) throw new Error(`unexpected argument: ${key}`);
    const value = argv[i + 1];
    if (value === undefined || value.startsWith("--")) {
      throw new Error(`missing value for ${key}`);
    }
    args[key.slice(2)] = value;
    i += 1;
  }
  return args;
}

/** `v3.18.0` → `3.18.0`; rejects anything that is not a plain semver tag. */
export function versionFromTag(tag) {
  const match = /^v?(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)$/.exec(tag ?? "");
  if (!match) throw new Error(`not a release tag: ${tag}`);
  return match[1];
}

export function assetNames(tag) {
  return {
    SHA256_DMG: `CC-Switch-${tag}-macOS.dmg`,
    SHA256_MSI_X64: `CC-Switch-${tag}-Windows.msi`,
    SHA256_MSI_ARM64: `CC-Switch-${tag}-Windows-arm64.msi`,
  };
}

/** Replace every `{{NAME}}`; an unknown placeholder is an error. */
export function render(template, values) {
  return template.replace(/\{\{([A-Z0-9_]+)\}\}/g, (_, name) => {
    if (!(name in values)) throw new Error(`no value for {{${name}}}`);
    return values[name];
  });
}

export function sha256File(file) {
  return new Promise((resolve, reject) => {
    const hash = createHash("sha256");
    createReadStream(file)
      .on("data", (chunk) => hash.update(chunk))
      .on("error", reject)
      .on("end", () => resolve(hash.digest("hex")));
  });
}

export const OUTPUTS = (wingetId) => [
  ["packaging/homebrew/cc-switch.rb.in", "homebrew/cc-switch.rb"],
  ["packaging/winget/version.yaml.in", `winget/${wingetId}.yaml`],
  ["packaging/winget/installer.yaml.in", `winget/${wingetId}.installer.yaml`],
  [
    "packaging/winget/locale.en-US.yaml.in",
    `winget/${wingetId}.locale.en-US.yaml`,
  ],
];

export async function renderAll({ tag, assets, out, wingetId, date }) {
  const version = versionFromTag(tag);
  const releaseTag = `v${version}`;
  const values = {
    TAG: releaseTag,
    VERSION: version,
    PACKAGE_ID: wingetId || DEFAULT_WINGET_ID,
    RELEASE_DATE: date || new Date().toISOString().slice(0, 10),
  };
  for (const [key, file] of Object.entries(assetNames(releaseTag))) {
    const full = path.join(assets, file);
    if (!existsSync(full)) throw new Error(`missing release asset: ${full}`);
    values[key] = await sha256File(full);
  }
  const written = [];
  for (const [template, target] of OUTPUTS(values.PACKAGE_ID)) {
    const text = render(
      await readFile(path.join(ROOT, template), "utf8"),
      values,
    );
    const dest = path.join(out, target);
    await mkdir(path.dirname(dest), { recursive: true });
    await writeFile(dest, text);
    written.push(dest);
  }
  return written;
}

const isMain =
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  try {
    const args = parseArgs(process.argv.slice(2));
    if (!args.tag || !args.assets || !args.out) {
      throw new Error(
        "usage: render-package-manifests.mjs --tag <vX.Y.Z> --assets <dir> --out <dir> [--winget-id <id>] [--date YYYY-MM-DD]",
      );
    }
    const written = await renderAll({
      tag: args.tag,
      assets: args.assets,
      out: args.out,
      wingetId: args["winget-id"],
      date: args.date,
    });
    for (const file of written) console.log(`wrote ${file}`);
  } catch (error) {
    console.error(String(error?.message ?? error));
    process.exit(1);
  }
}
