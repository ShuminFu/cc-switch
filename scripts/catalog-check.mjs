#!/usr/bin/env node
/**
 * CA-02: pre-upload check of a signed catalog, and the manual fallback test.
 *
 *   node scripts/catalog-check.mjs verify dist/catalog.json [--sig FILE] [--pubkey B64] [--summary FILE]
 *   node scripts/catalog-check.mjs tamper  ~/.cc-switch/catalog   # then restart the app: source "bundled"
 *   node scripts/catalog-check.mjs restore ~/.cc-switch/catalog
 *
 * `verify` uses the updater key from src-tauri/tauri.conf.json and the
 * bundled catalog's version (src-tauri/src/resources/catalog.json) unless
 * overridden. Exit code 1 when the app would reject the catalog.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  checkCatalog,
  restoreCache,
  tamperCache,
} from "./lib/catalog-check.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const [cmd, target] = process.argv.slice(2);
const arg = (name) => {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : undefined;
};
const readJson = (p) => JSON.parse(fs.readFileSync(p, "utf8"));

switch (cmd) {
  case "verify": {
    if (!target)
      throw new Error("usage: catalog-check.mjs verify <catalog.json>");
    const pubkey =
      arg("pubkey") ??
      readJson(path.join(root, "src-tauri/tauri.conf.json")).plugins.updater
        .pubkey;
    const bundledVersion = readJson(
      path.join(root, "src-tauri/src/resources/catalog.json"),
    ).version;
    const result = checkCatalog({
      data: fs.readFileSync(target),
      signature: fs.readFileSync(arg("sig") ?? `${target}.sig`, "utf8"),
      pubkey,
      bundledVersion,
    });
    const lines = [
      `### Catalog check: ${result.ok ? "PASS" : "FAIL"}`,
      "",
      `- version: ${result.catalog?.version} (bundled: ${bundledVersion})`,
      `- presets: ${result.presetCount}`,
      ...result.problems.map((p) => `- problem: ${p}`),
      "",
    ].join("\n");
    process.stdout.write(lines);
    if (arg("summary")) fs.appendFileSync(arg("summary"), lines);
    process.exit(result.ok ? 0 : 1);
    break;
  }
  case "tamper": {
    const { file, backup } = tamperCache(target);
    console.log(`corrupted ${file} (backup: ${backup}).`);
    console.log(
      "Restart CC Switch with the network off: the catalog-only preset is gone from the add-provider list (bundled copy in use) and the app log has '[catalog] ignoring cached catalog'. Then run `restore`.",
    );
    break;
  }
  case "restore":
    console.log(`restored ${restoreCache(target).file}`);
    break;
  default:
    console.error("usage: catalog-check.mjs verify|tamper|restore <path>");
    process.exit(2);
}
