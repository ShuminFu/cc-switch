#!/usr/bin/env node
// Check that a build would update only from the fork's own release channel
// (CCS-013): the updater trusts a real minisign key that is not upstream's,
// every updater endpoint and the preset catalog URL are served by this
// repository, and the catalog keys are separate from the updater key.
//
//   node scripts/ci/check-release-channel.mjs [--strict]
//
// Without --strict, problems are printed as warnings (exit 0). release.yml
// runs it with --strict before a real release, so a release can never ship
// with upstream's key or the placeholder key.
//
// Environment: GITHUB_REPOSITORY (owner/repo, default ShuminFu/cc-switch).

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** Key id of upstream's (farion1231/cc-switch) updater key. */
export const UPSTREAM_UPDATER_KEY_ID = "C8028C9A573928E3";

/** minisign key id (16 hex chars) of a base64 public key line, or null. */
export function minisignKeyId(keyLine) {
  let bin;
  try {
    bin = Buffer.from(String(keyLine).trim(), "base64");
  } catch {
    return null;
  }
  if (bin.length !== 42 || bin[0] !== 0x45 || bin[1] !== 0x64) return null;
  return Buffer.from(bin.subarray(2, 10))
    .reverse()
    .toString("hex")
    .toUpperCase();
}

/** The key line of Tauri's `plugins.updater.pubkey` (a base64 `.pub` file). */
export function updaterKeyLine(pubkey) {
  const text = Buffer.from(String(pubkey ?? ""), "base64").toString("utf8");
  return (text.split(/\r?\n/)[1] ?? "").trim();
}

/** Parses CATALOG_URL and CATALOG_PUBLIC_KEYS out of services/catalog.rs. */
export function catalogConfig(catalogRs) {
  const url = catalogRs.match(/pub const CATALOG_URL: &str =\s*"([^"]+)"/)?.[1];
  const keysBlock = catalogRs.match(
    /pub const CATALOG_PUBLIC_KEYS: &\[&str\] = &\[([^\]]*)\]/,
  )?.[1];
  const keys =
    keysBlock == null
      ? null
      : [...keysBlock.matchAll(/"([^"]+)"/g)].map((m) => m[1]);
  return { url: url ?? null, keys };
}

/** Returns a list of problems (empty when the channel is fork-owned). */
export function checkReleaseChannel({ tauriConf, catalogRs, repository }) {
  const problems = [];
  const prefix = `https://github.com/${repository}/`;
  const updater = tauriConf?.plugins?.updater ?? {};

  const updaterId = minisignKeyId(updaterKeyLine(updater.pubkey));
  if (updaterId == null) {
    problems.push(
      "plugins.updater.pubkey is not a minisign public key (the fork updater key is not set; see docs/security/key-management.md)",
    );
  } else if (updaterId === UPSTREAM_UPDATER_KEY_ID) {
    problems.push(`plugins.updater.pubkey is upstream's key (${updaterId})`);
  }

  const endpoints = Array.isArray(updater.endpoints) ? updater.endpoints : [];
  if (endpoints.length === 0)
    problems.push("plugins.updater.endpoints is empty");
  for (const endpoint of endpoints) {
    if (!String(endpoint).startsWith(prefix)) {
      problems.push(
        `updater endpoint ${endpoint} is not served by ${repository}`,
      );
    }
  }

  const catalog = catalogConfig(catalogRs);
  if (!catalog.url?.startsWith(prefix)) {
    problems.push(`CATALOG_URL ${catalog.url} is not served by ${repository}`);
  }
  if (catalog.keys == null) {
    problems.push("CATALOG_PUBLIC_KEYS not found in services/catalog.rs");
  } else {
    for (const key of catalog.keys) {
      const id = minisignKeyId(key);
      if (id == null)
        problems.push(`catalog key ${key} is not a minisign public key`);
      else if (id === UPSTREAM_UPDATER_KEY_ID)
        problems.push(`catalog key ${id} is upstream's updater key`);
      else if (id === updaterId)
        problems.push(
          `catalog key ${id} is the updater key; the catalog needs its own key`,
        );
    }
  }
  return problems;
}

function main() {
  const root = path.resolve(
    path.dirname(fileURLToPath(import.meta.url)),
    "../..",
  );
  const strict = process.argv.includes("--strict");
  const problems = checkReleaseChannel({
    tauriConf: JSON.parse(
      fs.readFileSync(path.join(root, "src-tauri/tauri.conf.json"), "utf8"),
    ),
    catalogRs: fs.readFileSync(
      path.join(root, "src-tauri/src/services/catalog.rs"),
      "utf8",
    ),
    repository: process.env.GITHUB_REPOSITORY || "ShuminFu/cc-switch",
  });
  for (const problem of problems) {
    console.log(`${strict ? "::error::" : "::warning::"}${problem}`);
  }
  if (problems.length === 0) console.log("Release channel is fork-owned.");
  if (strict && problems.length > 0) process.exit(1);
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main();
}
