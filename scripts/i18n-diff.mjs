#!/usr/bin/env node
/**
 * NX-12: list English strings added or changed since a git ref, and whether
 * each locale changed the same key since then — a to-do list for translators.
 *
 *   node scripts/i18n-diff.mjs <ref> [--json]
 *
 * Exit code 0 always; `--strict` exits 1 when any locale is stale.
 */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const localeDir = "src/i18n/locales";
const args = process.argv.slice(2);
const ref = args.find((a) => !a.startsWith("--"));
if (!ref) {
  console.error("usage: node scripts/i18n-diff.mjs <git-ref> [--json] [--strict]");
  process.exit(2);
}

function flatten(obj, prefix = "", out = new Map()) {
  for (const [k, v] of Object.entries(obj ?? {})) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === "object" && !Array.isArray(v)) flatten(v, key, out);
    else out.set(key, v);
  }
  return out;
}

function atRef(file) {
  try {
    const text = execFileSync("git", ["show", `${ref}:${localeDir}/${file}`], {
      cwd: root,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    });
    return flatten(JSON.parse(text));
  } catch {
    return new Map(); // locale did not exist at <ref>
  }
}

const now = (file) =>
  flatten(JSON.parse(fs.readFileSync(path.join(root, localeDir, file), "utf8")));

const enOld = atRef("en.json");
const enNew = now("en.json");
const changed = [...enNew.keys()].filter((k) => enOld.get(k) !== enNew.get(k));
const locales = fs
  .readdirSync(path.join(root, localeDir))
  .filter((f) => f.endsWith(".json") && f !== "en.json");

const report = {};
for (const file of locales) {
  const old = atRef(file);
  const cur = now(file);
  report[file.replace(/\.json$/, "")] = changed.filter(
    (k) => old.has(k) && old.get(k) === cur.get(k),
  );
}

if (args.includes("--json")) {
  console.log(JSON.stringify({ ref, changed, stale: report }, null, 2));
} else {
  console.log(`English keys added/changed since ${ref}: ${changed.length}`);
  for (const [loc, keys] of Object.entries(report)) {
    console.log(`\n[${loc}] ${keys.length} key(s) changed in English but not here:`);
    for (const k of keys) console.log(`  - ${k}: ${JSON.stringify(enNew.get(k))}`);
  }
}
const stale = Object.values(report).some((k) => k.length > 0);
process.exit(args.includes("--strict") && stale ? 1 : 0);
