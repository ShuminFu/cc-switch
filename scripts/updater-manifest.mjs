#!/usr/bin/env node
// Updater manifests per channel (CCS-801).
//
// The release workflow downloads every asset of the tag's release, then runs
//
//   node scripts/updater-manifest.mjs --assets dl --repo owner/name --tag vX.Y.Z \
//     --current-latest cur/latest.json --current-beta cur/beta.json --out out
//
// and gets in `out/`:
//
// - `release.json`  the manifest for this tag (uploaded to the tag's own
//                   release as `latest.json`, the pre-channel endpoint);
// - `latest.json`   only when this tag is stable and newer than the stable
//                   manifest currently published;
// - `beta.json`     when this tag (stable or pre-release) is newer than the
//                   beta manifest currently published.
//
// Both channel files go to the fixed `updater` release, which the app reads
// (`src-tauri/src/update_channel.rs`). Never moving a channel backwards keeps
// a hotfix on an older line from hiding a newer release.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** Parse `1.2.3`, `v1.2.3-beta.1`; returns null for anything else. */
export function parseVersion(raw) {
  const m =
    /^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/.exec(
      String(raw ?? "").trim(),
    );
  if (!m) return null;
  return {
    major: Number(m[1]),
    minor: Number(m[2]),
    patch: Number(m[3]),
    pre: m[4] ? m[4].split(".") : [],
  };
}

/** SemVer 2.0 precedence: negative when a < b, 0 when equal, positive when a > b. */
export function compareVersions(a, b) {
  const va = parseVersion(a);
  const vb = parseVersion(b);
  if (!va || !vb) throw new Error(`not a version: ${!va ? a : b}`);
  for (const k of ["major", "minor", "patch"]) {
    if (va[k] !== vb[k]) return va[k] - vb[k];
  }
  if (!va.pre.length || !vb.pre.length) {
    return (va.pre.length ? -1 : 0) + (vb.pre.length ? 1 : 0);
  }
  for (let i = 0; i < Math.max(va.pre.length, vb.pre.length); i++) {
    const x = va.pre[i];
    const y = vb.pre[i];
    if (x === undefined) return -1;
    if (y === undefined) return 1;
    const nx = /^\d+$/.test(x);
    const ny = /^\d+$/.test(y);
    if (nx && ny && Number(x) !== Number(y)) return Number(x) - Number(y);
    if (nx !== ny) return nx ? -1 : 1;
    if (x !== y) return x < y ? -1 : 1;
  }
  return 0;
}

export function isPrerelease(version) {
  const v = parseVersion(version);
  if (!v) throw new Error(`not a version: ${version}`);
  return v.pre.length > 0;
}

// Asset name -> updater platform keys. The macOS build is universal, so one
// archive serves both architectures.
const PLATFORM_RULES = [
  [/\.tar\.gz$/, ["darwin-aarch64", "darwin-x86_64"]],
  [/-Windows-arm64\.msi$/, ["windows-aarch64"]],
  [/-Windows\.msi$/, ["windows-x86_64"]],
  [/-Linux-arm64\.appimage$/i, ["linux-aarch64"]],
  [/-Linux-x86_64\.appimage$/i, ["linux-x86_64"]],
];

/**
 * @param {{ version: string, notes: string, pubDate: string, baseUrl: string,
 *           artifacts: { name: string, signature: string }[] }} input
 */
export function buildManifest({ version, notes, pubDate, baseUrl, artifacts }) {
  const platforms = {};
  for (const { name, signature } of artifacts) {
    const rule = PLATFORM_RULES.find(([re]) => re.test(name));
    if (!rule || !signature) continue;
    for (const key of rule[1]) {
      platforms[key] = { signature, url: `${baseUrl}/${name}` };
    }
  }
  return { version, notes, pub_date: pubDate, platforms };
}

/**
 * Which channel manifests to publish for `manifest`.
 * @returns {{ latest: object | null, beta: object | null }}
 */
export function channelUpdates(manifest, currentLatest, currentBeta) {
  const newer = (current) =>
    !current?.version ||
    !parseVersion(current.version) ||
    compareVersions(manifest.version, current.version) > 0;
  return {
    latest:
      !isPrerelease(manifest.version) && newer(currentLatest) ? manifest : null,
    beta: newer(currentBeta) ? manifest : null,
  };
}

function readJsonIfPresent(file) {
  if (!file || !fs.existsSync(file)) return null;
  try {
    return JSON.parse(fs.readFileSync(file, "utf8"));
  } catch {
    return null;
  }
}

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 2) {
    if (!argv[i].startsWith("--")) throw new Error(`unexpected ${argv[i]}`);
    args[argv[i].slice(2)] = argv[i + 1];
  }
  for (const req of ["assets", "repo", "tag", "out"]) {
    if (!args[req]) throw new Error(`--${req} is required`);
  }
  return args;
}

function main() {
  const args = parseArgs(process.argv.slice(2));
  const version = args.tag.replace(/^v/, "");
  if (!parseVersion(version))
    throw new Error(`tag ${args.tag} is not a version`);

  const artifacts = fs
    .readdirSync(args.assets)
    .filter((f) => f.endsWith(".sig"))
    .map((sig) => ({
      name: sig.slice(0, -".sig".length),
      signature: fs.readFileSync(path.join(args.assets, sig), "utf8").trim(),
    }));
  const manifest = buildManifest({
    version,
    notes: `Release ${args.tag}`,
    pubDate: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
    baseUrl: `https://github.com/${args.repo}/releases/download/${args.tag}`,
    artifacts,
  });
  if (Object.keys(manifest.platforms).length === 0) {
    throw new Error(`no signed updater artifacts in ${args.assets}`);
  }

  fs.mkdirSync(args.out, { recursive: true });
  const write = (name, data) => {
    fs.writeFileSync(
      path.join(args.out, name),
      JSON.stringify(data, null, 2) + "\n",
    );
    console.log(
      `wrote ${name} (${data.version}, ${Object.keys(data.platforms).join(", ")})`,
    );
  };
  write("release.json", manifest);
  const updates = channelUpdates(
    manifest,
    readJsonIfPresent(args["current-latest"]),
    readJsonIfPresent(args["current-beta"]),
  );
  if (updates.latest) write("latest.json", updates.latest);
  else console.log("stable channel unchanged");
  if (updates.beta) write("beta.json", updates.beta);
  else console.log("beta channel unchanged");
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  try {
    main();
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  }
}
