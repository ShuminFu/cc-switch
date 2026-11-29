#!/usr/bin/env node
/**
 * Prepare a release (QA-11): bump the version in package.json,
 * src-tauri/Cargo.toml and src-tauri/tauri.conf.json, and move the
 * CHANGELOG "Unreleased" section under the new version.
 *
 * Usage: node scripts/release.mjs 3.18.0 [--date 2026-12-01]
 * Then review the diff, commit, and tag `v<version>` to trigger release.yml.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const [version] = process.argv.slice(2);
const dateArg = process.argv.indexOf("--date");
const date =
  dateArg > 0 ? process.argv[dateArg + 1] : new Date().toISOString().slice(0, 10);

if (!version || !/^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$/.test(version)) {
  console.error("usage: node scripts/release.mjs <semver> [--date YYYY-MM-DD]");
  process.exit(1);
}

const file = (p) => path.join(root, p);

const pkg = JSON.parse(fs.readFileSync(file("package.json"), "utf8"));
pkg.version = version;
fs.writeFileSync(file("package.json"), JSON.stringify(pkg, null, 2) + "\n");

const tauriConf = JSON.parse(fs.readFileSync(file("src-tauri/tauri.conf.json"), "utf8"));
tauriConf.version = version;
fs.writeFileSync(file("src-tauri/tauri.conf.json"), JSON.stringify(tauriConf, null, 2) + "\n");

const cargo = fs.readFileSync(file("src-tauri/Cargo.toml"), "utf8");
fs.writeFileSync(
  file("src-tauri/Cargo.toml"),
  cargo.replace(/^(\[package\][\s\S]*?^version\s*=\s*)"[^"]+"/m, `$1"${version}"`),
);

const changelogPath = file("CHANGELOG.md");
const changelog = fs.readFileSync(changelogPath, "utf8");
if (changelog.includes("## [Unreleased]")) {
  fs.writeFileSync(
    changelogPath,
    changelog.replace("## [Unreleased]", `## [Unreleased]\n\n## [${version}] - ${date}`),
  );
} else {
  console.warn("CHANGELOG.md has no '## [Unreleased]' section; add notes manually.");
}

console.log(`Prepared ${version}. Cargo.lock will update on the next cargo build.`);
