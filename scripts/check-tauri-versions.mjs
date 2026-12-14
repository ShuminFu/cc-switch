#!/usr/bin/env node
// Tauri version pairing (CCS-192): the Tauri CLI refuses to build when an
// @tauri-apps/* npm package and its Rust crate differ in major.minor. CI only
// notices at release time, so check the two lockfiles on every PR instead.
//
// Usage: node scripts/check-tauri-versions.mjs
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** npm package -> Rust crate that must share its major.minor. */
export const TAURI_PAIRS = {
  "@tauri-apps/api": "tauri",
  "@tauri-apps/plugin-dialog": "tauri-plugin-dialog",
  "@tauri-apps/plugin-process": "tauri-plugin-process",
  "@tauri-apps/plugin-updater": "tauri-plugin-updater",
};

/** Minimum @tauri-apps/cli that enforces the mismatch check itself. */
export const MIN_CLI_VERSION = "2.9.5";

/** Locked versions of the root importer's direct dependencies in pnpm-lock.yaml. */
export function pnpmLockedVersions(pnpmLock) {
  const versions = {};
  const lines = pnpmLock.split(/\r?\n/);
  const start = lines.findIndex((line) => line === "  .:");
  if (start === -1) return versions;
  let current = null;
  for (const line of lines.slice(start + 1)) {
    if (/^ {0,2}\S/.test(line)) break; // next importer or top-level section
    const name = line.match(/^ {6}'?([^':\s][^']*?)'?:\s*$/);
    if (name) {
      current = name[1];
      continue;
    }
    const version = line.match(/^ {8}version:\s*'?([^'\s(]+)/);
    if (version && current) {
      versions[current] = version[1];
      current = null;
    }
  }
  return versions;
}

/** Versions of every [[package]] in a Cargo.lock (first match wins). */
export function cargoLockedVersions(cargoLock) {
  const versions = {};
  const blocks = cargoLock.split(/\r?\n\[\[package\]\]\r?\n/);
  for (const block of blocks) {
    const name = block.match(/^name = "([^"]+)"/m);
    const version = block.match(/^version = "([^"]+)"/m);
    if (name && version && !(name[1] in versions)) {
      versions[name[1]] = version[1];
    }
  }
  return versions;
}

const majorMinor = (version) => version.split(".").slice(0, 2).join(".");

const compareVersions = (a, b) => {
  const pa = a.split(/[.-]/).map(Number);
  const pb = b.split(/[.-]/).map(Number);
  for (let i = 0; i < 3; i += 1) {
    if ((pa[i] ?? 0) !== (pb[i] ?? 0)) return (pa[i] ?? 0) - (pb[i] ?? 0);
  }
  return 0;
};

/**
 * @returns {string[]} human-readable problems; empty when everything matches.
 */
export function checkTauriVersions({ pnpmLock, cargoLock }) {
  const npm = pnpmLockedVersions(pnpmLock);
  const cargo = cargoLockedVersions(cargoLock);
  const problems = [];
  for (const [pkg, crate] of Object.entries(TAURI_PAIRS)) {
    const npmVersion = npm[pkg];
    const crateVersion = cargo[crate];
    if (!npmVersion || !crateVersion) {
      problems.push(
        `Cannot compare ${pkg} (${npmVersion ?? "not locked"}) with ${crate} (${crateVersion ?? "not locked"})`,
      );
      continue;
    }
    if (majorMinor(npmVersion) !== majorMinor(crateVersion)) {
      problems.push(
        `${pkg} ${npmVersion} does not match ${crate} ${crateVersion} (major.minor must be equal)`,
      );
    }
  }
  const cli = npm["@tauri-apps/cli"];
  if (!cli || compareVersions(cli, MIN_CLI_VERSION) < 0) {
    problems.push(
      `@tauri-apps/cli is ${cli ?? "not locked"}, expected >= ${MIN_CLI_VERSION}`,
    );
  }
  return problems;
}

function main() {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const read = (rel) => fs.readFileSync(path.join(root, rel), "utf8");
  const problems = checkTauriVersions({
    pnpmLock: read("pnpm-lock.yaml"),
    cargoLock: read("src-tauri/Cargo.lock"),
  });
  if (problems.length > 0) {
    for (const problem of problems) console.error(`::error::${problem}`);
    process.exit(1);
  }
  console.log("Tauri npm/crate versions match");
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main();
}
