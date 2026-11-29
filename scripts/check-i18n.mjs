#!/usr/bin/env node
/**
 * i18n parity check (QA-02).
 *
 * - Every locale must have exactly the same key set as `en`.
 * - Every literal `t("key")` / `i18nKey="key"` used in src/ must exist in `en`.
 * - Unused keys are reported as a warning only (some keys are built dynamically).
 *
 * Usage: node scripts/check-i18n.mjs [--unused]
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const localeDir = path.join(root, "src/i18n/locales");
const srcDir = path.join(root, "src");
const BASE = "en";

function flatten(obj, prefix = "", out = new Map()) {
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === "object" && !Array.isArray(v)) flatten(v, key, out);
    else out.set(key, v);
  }
  return out;
}

const locales = fs
  .readdirSync(localeDir)
  .filter((f) => f.endsWith(".json"))
  .map((f) => f.replace(/\.json$/, ""));

const flat = Object.fromEntries(
  locales.map((l) => [
    l,
    flatten(JSON.parse(fs.readFileSync(path.join(localeDir, `${l}.json`), "utf8"))),
  ]),
);

// i18next plural forms: `foo_one`, `foo_other`, ... resolve from `t("foo")`.
const PLURAL = /_(zero|one|two|few|many|other)$/;
const baseKeys = flat[BASE];
const baseKeyRoots = new Set([...baseKeys.keys()].map((k) => k.replace(PLURAL, "")));

let errors = 0;
for (const loc of locales) {
  if (loc === BASE) continue;
  const keys = flat[loc];
  const missing = [...baseKeys.keys()].filter((k) => !keys.has(k));
  const extra = [...keys.keys()].filter((k) => !baseKeys.has(k));
  if (missing.length || extra.length) {
    errors += missing.length + extra.length;
    console.error(`\n[${loc}] ${missing.length} missing, ${extra.length} extra`);
    for (const k of missing) console.error(`  - missing: ${k}`);
    for (const k of extra) console.error(`  + extra:   ${k}`);
  }
}

function walk(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === "locales" || entry.name === "node_modules") continue;
      walk(p, out);
    } else if (/\.(tsx?|jsx?)$/.test(entry.name) && !/\.test\./.test(entry.name)) {
      out.push(p);
    }
  }
  return out;
}

const usage = /\b(?:t|i18n\.t)\(\s*["'`]([A-Za-z0-9_.-]+)["'`]|i18nKey=["']([A-Za-z0-9_.-]+)["']/g;
const used = new Map();
for (const file of walk(srcDir)) {
  const text = fs.readFileSync(file, "utf8");
  for (const m of text.matchAll(usage)) {
    const key = m[1] ?? m[2];
    // Skip template literals with interpolation and non-namespaced tokens.
    if (!key.includes(".") || key.endsWith(".")) continue;
    if (!used.has(key)) used.set(key, path.relative(root, file));
  }
}

const undefinedKeys = [...used.entries()].filter(
  ([k]) => !baseKeys.has(k) && !baseKeyRoots.has(k),
);
if (undefinedKeys.length) {
  errors += undefinedKeys.length;
  console.error(`\n${undefinedKeys.length} key(s) used in code but missing from ${BASE}.json:`);
  for (const [k, f] of undefinedKeys) console.error(`  ? ${k}  (${f})`);
}

if (process.argv.includes("--unused")) {
  const usedRoots = new Set(used.keys());
  const unused = [...baseKeyRoots].filter((k) => !usedRoots.has(k));
  console.warn(`\n(warning) ${unused.length} key(s) in ${BASE}.json have no literal usage`);
}

if (errors) {
  console.error(`\ni18n check failed with ${errors} problem(s).`);
  process.exit(1);
}
console.log(`i18n check passed: ${locales.length} locales, ${baseKeys.size} keys.`);
