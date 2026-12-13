#!/usr/bin/env node
// Release preflight (CCS-007): the pushed tag must equal v{version} in
// package.json, src-tauri/Cargo.toml and src-tauri/tauri.conf.json. A mismatch
// would ship binaries whose reported version differs from latest.json, which
// makes every client re-download the same update forever.
//
// Usage: node scripts/check-release-version.mjs <tag>   (e.g. v3.17.1)
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** Reads `version` from the [package] table of a Cargo.toml. */
export function cargoPackageVersion(cargoToml) {
  let inPackage = false;
  for (const raw of cargoToml.split(/\r?\n/)) {
    const line = raw.trim();
    if (line.startsWith("[")) {
      inPackage = line === "[package]";
      continue;
    }
    if (!inPackage) continue;
    const match = line.match(/^version\s*=\s*"([^"]+)"/);
    if (match) return match[1];
  }
  return null;
}

/**
 * @returns {string[]} human-readable problems; empty when everything matches.
 */
export function checkReleaseVersion({
  tag,
  packageJson,
  cargoToml,
  tauriConf,
}) {
  const problems = [];
  if (!/^v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(tag ?? "")) {
    problems.push(`Tag "${tag}" is not of the form v<major>.<minor>.<patch>`);
    return problems;
  }
  const expected = tag.slice(1);
  const sources = {
    "package.json": JSON.parse(packageJson).version ?? null,
    "src-tauri/Cargo.toml": cargoPackageVersion(cargoToml),
    "src-tauri/tauri.conf.json": JSON.parse(tauriConf).version ?? null,
  };
  for (const [file, version] of Object.entries(sources)) {
    if (version !== expected) {
      problems.push(
        `${file} version is ${version === null ? "missing" : `"${version}"`}, expected "${expected}" from tag ${tag}`,
      );
    }
  }
  return problems;
}

function main() {
  const tag = process.argv[2] ?? process.env.GITHUB_REF_NAME;
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const read = (rel) => fs.readFileSync(path.join(root, rel), "utf8");
  const problems = checkReleaseVersion({
    tag,
    packageJson: read("package.json"),
    cargoToml: read("src-tauri/Cargo.toml"),
    tauriConf: read("src-tauri/tauri.conf.json"),
  });
  if (problems.length > 0) {
    for (const problem of problems) console.error(`::error::${problem}`);
    process.exit(1);
  }
  console.log(`Version check passed: ${tag}`);
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main();
}
