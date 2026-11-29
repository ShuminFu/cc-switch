#!/usr/bin/env node
// QA-11: package.json, src-tauri/Cargo.toml and tauri.conf.json must agree.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export function readVersions() {
  const pkg = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8")).version;
  const tauri = JSON.parse(
    fs.readFileSync(path.join(root, "src-tauri/tauri.conf.json"), "utf8"),
  ).version;
  const cargoToml = fs.readFileSync(path.join(root, "src-tauri/Cargo.toml"), "utf8");
  const cargo = cargoToml.match(/^\[package\][\s\S]*?^version\s*=\s*"([^"]+)"/m)?.[1];
  return { "package.json": pkg, "tauri.conf.json": tauri, "Cargo.toml": cargo };
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const versions = readVersions();
  const unique = new Set(Object.values(versions));
  if (unique.size !== 1) {
    console.error("Version mismatch:", versions);
    process.exit(1);
  }
  console.log(`versions consistent: ${[...unique][0]}`);
}
