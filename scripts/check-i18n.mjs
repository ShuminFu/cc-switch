#!/usr/bin/env node
/**
 * i18n consistency check (INFRA-02).
 *
 * 1. Every locale must have exactly the key set of the reference locale (zh).
 * 2. Every static key used in src/ via t("...") / i18n.t("...") / i18nKey="..."
 *    must exist in the reference locale (plural forms `_one`/`_other` count).
 * 3. Unused keys are reported as a warning only (dynamic keys make this fuzzy).
 *
 * Exit code is non-zero when (1) or (2) fails.
 * Usage: node scripts/check-i18n.mjs [--unused]
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const localesDir = path.join(root, "src/i18n/locales");
const REFERENCE = "zh";
const showUnused = process.argv.includes("--unused");

function flatten(obj, prefix = "", out = new Map()) {
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === "object" && !Array.isArray(v)) {
      flatten(v, key, out);
    } else {
      out.set(key, v);
    }
  }
  return out;
}

const locales = Object.fromEntries(
  fs
    .readdirSync(localesDir)
    .filter((f) => f.endsWith(".json"))
    .map((f) => [
      f.replace(/\.json$/, ""),
      flatten(JSON.parse(fs.readFileSync(path.join(localesDir, f), "utf8"))),
    ]),
);

const ref = locales[REFERENCE];
if (!ref) {
  console.error(`Reference locale ${REFERENCE}.json not found`);
  process.exit(2);
}

let failed = false;

// 1. parity
for (const [name, keys] of Object.entries(locales)) {
  if (name === REFERENCE) continue;
  const missing = [...ref.keys()].filter((k) => !keys.has(k));
  const extra = [...keys.keys()].filter((k) => !ref.has(k));
  if (missing.length || extra.length) {
    failed = true;
    console.error(`\n✗ ${name}.json differs from ${REFERENCE}.json`);
    for (const k of missing) console.error(`    missing: ${k}`);
    for (const k of extra) console.error(`    extra:   ${k}`);
  }
}

// 2. used keys exist
function walk(dir, files = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === "node_modules" || entry.name === "icons") continue;
      walk(p, files);
    } else if (/\.(tsx?|jsx?)$/.test(entry.name)) {
      files.push(p);
    }
  }
  return files;
}

const KEY_PATTERNS = [
  /(?<![\w$])(?:i18n\.)?t\(\s*["'`]([A-Za-z0-9_.-]+)["'`]/g,
  /i18nKey=["']([A-Za-z0-9_.-]+)["']/g,
];
const PLURAL_SUFFIXES = ["_zero", "_one", "_two", "_few", "_many", "_other"];
const exists = (k) =>
  ref.has(k) || PLURAL_SUFFIXES.some((s) => ref.has(`${k}${s}`));

const used = new Map();
for (const file of walk(path.join(root, "src"))) {
  const text = fs.readFileSync(file, "utf8");
  for (const re of KEY_PATTERNS) {
    for (const m of text.matchAll(re)) {
      const key = m[1];
      // Only namespaced keys ("a.b") are i18n keys; skip things like t("x") helpers.
      if (!key.includes(".") || key.endsWith(".")) continue;
      const line = text.slice(0, m.index).split("\n").length;
      if (!used.has(key)) used.set(key, []);
      used.get(key).push(`${path.relative(root, file)}:${line}`);
    }
  }
}

const unknown = [...used.entries()].filter(([k]) => !exists(k));
if (unknown.length) {
  failed = true;
  console.error(
    `\n✗ ${unknown.length} key(s) used in src/ but missing from ${REFERENCE}.json`,
  );
  for (const [k, locs] of unknown) console.error(`    ${k}  (${locs[0]})`);
}

// 3. unused (informational)
if (showUnused) {
  const usedPrefixes = [...used.keys()];
  const unused = [...ref.keys()].filter(
    (k) =>
      !used.has(k) &&
      !PLURAL_SUFFIXES.some(
        (s) => k.endsWith(s) && used.has(k.slice(0, -s.length)),
      ) &&
      !usedPrefixes.some((u) => k.startsWith(`${u}.`)),
  );
  console.warn(
    `\n⚠ ${unused.length} key(s) possibly unused (dynamic keys not detected)`,
  );
}

if (failed) {
  console.error("\ni18n check failed.");
  process.exit(1);
}
console.log(
  `✓ i18n OK: ${Object.keys(locales).length} locales, ${ref.size} keys, ${used.size} static keys used`,
);
