#!/usr/bin/env node
/**
 * PL-08: generate package-manager manifests for a release.
 *
 *   node scripts/build-packages.mjs --tag v3.17.0 --assets dl/ --out packaging/out
 *   node scripts/build-packages.mjs --tag v3.17.0 --checksums SHA256SUMS --out packaging/out
 *
 * Options:
 *   --tag <vX.Y.Z>        release tag (required)
 *   --repo <owner/name>   GitHub repository (default: $GITHUB_REPOSITORY or farion1231/cc-switch)
 *   --assets <dir>        downloaded release assets (hashed here)
 *   --checksums <file>    `sha256sum` output instead of --assets
 *   --date <YYYY-MM-DD>   release date (default: today, UTC)
 *   --channels <list>     comma-separated subset of homebrew,winget,scoop,aur,flatpak
 *   --out <dir>           output directory (default: packaging/out)
 *   --strict              fail when a channel lacks assets (default: skip it)
 *
 * Only writes files; submitting them to Homebrew / winget-pkgs / Scoop /
 * AUR / Flathub is a manual step (see packaging/README.md).
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  CHANNELS,
  hashDirectory,
  parseChecksums,
  renderPackages,
} from "./lib/packaging.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function parseArgs(argv) {
  const opts = {};
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--strict") opts.strict = true;
    else if (arg.startsWith("--")) opts[arg.slice(2)] = argv[++i];
    else throw new Error(`unexpected argument ${arg}`);
  }
  return opts;
}

export function main(argv = process.argv.slice(2)) {
  const opts = parseArgs(argv);
  if (!opts.tag) throw new Error("--tag is required");
  let checksums;
  if (opts.assets) checksums = hashDirectory(opts.assets);
  else if (opts.checksums)
    checksums = parseChecksums(fs.readFileSync(opts.checksums, "utf8"));
  else throw new Error("--assets or --checksums is required");

  const { files, missing } = renderPackages({
    tag: opts.tag,
    repo: opts.repo || process.env.GITHUB_REPOSITORY || "farion1231/cc-switch",
    date: opts.date || new Date().toISOString().slice(0, 10),
    checksums,
    templatesDir: path.join(root, "packaging", "templates"),
    flatpakDir: path.join(root, "flatpak"),
    channels: opts.channels ? opts.channels.split(",") : CHANNELS,
  });
  for (const [channel, assets] of Object.entries(missing)) {
    const msg = `${channel}: skipped, missing ${assets.join(", ")}`;
    if (opts.strict) throw new Error(msg);
    console.warn(msg);
  }
  const out = path.resolve(opts.out || path.join(root, "packaging", "out"));
  for (const [rel, content] of Object.entries(files)) {
    const target = path.join(out, rel);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.writeFileSync(target, content);
    console.log(`wrote ${path.relative(process.cwd(), target)}`);
  }
  if (files["flatpak/com.ccswitch.desktop.yml"]) {
    fs.copyFileSync(
      path.join(root, "src-tauri", "icons", "128x128.png"),
      path.join(out, "flatpak", "128x128.png"),
    );
  }
  return { files, missing };
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  try {
    main();
  } catch (e) {
    console.error(`build-packages: ${e.message}`);
    process.exit(1);
  }
}
