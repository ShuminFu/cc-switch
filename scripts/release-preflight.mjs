#!/usr/bin/env node
// Release preflight checks, run before any build of a release tag.
//
//   node scripts/release-preflight.mjs verify-version --tag vX.Y.Z
//
// (CCS-1041) the tag without `v` must equal the version in package.json,
// src-tauri/Cargo.toml and src-tauri/tauri.conf.json, and a stable tag needs
// a `## [x.y.z]` heading in CHANGELOG.md. Otherwise the updater would serve a
// manifest whose version differs from the binary's, and clients would loop
// on updates.
//
//   node scripts/release-preflight.mjs secrets
//
// (CCS-1043) every secret and variable the release reads is configured in
// the `release` environment. The workflow passes `HAS_<NAME>=true|false` for
// each secret (never the value) and the variables as `VAR_<NAME>`.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { isPrerelease, parseVersion } from "./updater-manifest.mjs";

const repoRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);

/** `version` of the `[package]` table of a Cargo.toml. */
export function cargoPackageVersion(toml) {
  let inPackage = false;
  for (const line of toml.split(/\r?\n/)) {
    const table = /^\s*\[([^\]]+)\]\s*$/.exec(line);
    if (table) {
      inPackage = table[1].trim() === "package";
      continue;
    }
    const m = inPackage && /^\s*version\s*=\s*"([^"]+)"/.exec(line);
    if (m) return m[1];
  }
  return null;
}

/** Problems with `tag` against the versions declared in the tree at `root`. */
export function versionProblems(tag, root = repoRoot) {
  const version = String(tag).replace(/^v/, "");
  if (!parseVersion(version)) return [`tag ${tag} is not a version`];
  const read = (rel) => fs.readFileSync(path.join(root, rel), "utf8");
  const declared = {
    "package.json": JSON.parse(read("package.json")).version,
    "src-tauri/Cargo.toml": cargoPackageVersion(read("src-tauri/Cargo.toml")),
    "src-tauri/tauri.conf.json": JSON.parse(read("src-tauri/tauri.conf.json"))
      .version,
  };
  const problems = [];
  for (const [file, v] of Object.entries(declared)) {
    if (v !== version) {
      problems.push(`${file} declares ${v ?? "no version"}, tag is ${tag}`);
    }
  }
  if (!isPrerelease(version)) {
    const escaped = version.replace(/[.+]/g, "\\$&");
    const heading = new RegExp(`^## \\[${escaped}\\]`, "m");
    if (!heading.test(read("CHANGELOG.md"))) {
      problems.push(`CHANGELOG.md has no "## [${version}]" heading`);
    }
  }
  return problems;
}

/**
 * Everything the release reads from the `release` environment. `required`
 * entries must be set; an `allOrNone` group may be absent (with a warning)
 * but never half-configured.
 */
export const RELEASE_CONFIG = {
  required: [
    "TAURI_SIGNING_PRIVATE_KEY",
    "APPLE_CERTIFICATE",
    "APPLE_CERTIFICATE_PASSWORD",
    "KEYCHAIN_PASSWORD",
    "APPLE_ID",
    "APPLE_PASSWORD",
    "APPLE_TEAM_ID",
  ],
  optional: ["TAURI_SIGNING_PRIVATE_KEY_PASSWORD"],
  allOrNone: [
    {
      name: "Windows code signing",
      secrets: ["AZURE_TENANT_ID", "AZURE_CLIENT_ID", "AZURE_CLIENT_SECRET"],
      variables: [
        "AZURE_SIGNING_ENDPOINT",
        "AZURE_SIGNING_ACCOUNT",
        "AZURE_SIGNING_PROFILE",
      ],
    },
  ],
};

/**
 * @param {Record<string, string | undefined>} env `HAS_<secret>` flags and
 *   `VAR_<variable>` values, as the preflight job passes them.
 * @returns {{ errors: string[], warnings: string[] }}
 */
export function releaseConfigProblems(env, config = RELEASE_CONFIG) {
  const hasSecret = (name) => env[`HAS_${name}`] === "true";
  const hasVar = (name) => Boolean(env[`VAR_${name}`]?.trim());
  const errors = [];
  const warnings = [];
  for (const name of config.required) {
    if (!hasSecret(name)) errors.push(`secret ${name} is not set`);
  }
  for (const group of config.allOrNone) {
    const missing = [
      ...group.secrets.filter((n) => !hasSecret(n)).map((n) => `secret ${n}`),
      ...group.variables.filter((n) => !hasVar(n)).map((n) => `variable ${n}`),
    ];
    const total = group.secrets.length + group.variables.length;
    if (missing.length === total) {
      warnings.push(`${group.name} is not configured; artifacts stay unsigned`);
    } else if (missing.length) {
      errors.push(
        `${group.name} is half-configured: missing ${missing.join(", ")}`,
      );
    }
  }
  return { errors, warnings };
}

function arg(argv, name) {
  const i = argv.indexOf(`--${name}`);
  return i >= 0 ? argv[i + 1] : undefined;
}

function main() {
  const argv = process.argv.slice(2);
  if (argv[0] === "verify-version") {
    const tag = arg(argv, "tag");
    if (!tag) throw new Error("--tag is required");
    const problems = versionProblems(tag, arg(argv, "root") ?? repoRoot);
    if (problems.length) {
      for (const p of problems) console.error(`::error::${p}`);
      process.exit(1);
    }
    console.log(`${tag} matches package.json, Cargo.toml, tauri.conf.json`);
    return;
  }
  if (argv[0] === "secrets") {
    const { errors, warnings } = releaseConfigProblems(process.env);
    for (const w of warnings) console.log(`::warning::${w}`);
    for (const e of errors) console.error(`::error::${e}`);
    if (errors.length) {
      console.error(
        "Configure them in Settings > Environments > release (RELEASING.md, Secrets).",
      );
      process.exit(1);
    }
    console.log("Release secrets and variables are configured");
    return;
  }
  throw new Error("usage: release-preflight.mjs verify-version|secrets");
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
