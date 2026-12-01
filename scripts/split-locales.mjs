#!/usr/bin/env node
// CCS-1103: move copy that only lazily loaded views use out of the main
// locales into the `views` feature locale (src/i18n/features/views), so it
// is not part of the startup download.
//
// Keys stay in the main locale when a startup module can reference them:
// the startup modules are `initialModules` of dist/bundle-report.json (the
// Rollup module graph of the entry chunk and its static imports, written by
// `pnpm build:renderer`). A startup module references a key through any
// string literal equal to the key (or to a parent object / plural base of
// it) and through a template literal prefix (`apps.${id}`), so dynamic keys
// stay as well.
//
//   node scripts/split-locales.mjs           # report only
//   node scripts/split-locales.mjs --write   # move the keys
//
// Run `pnpm build:renderer` first; re-run after the startup graph changes.
// Keys already in the `views` feature that startup code now uses move back.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const localesDir = path.join(root, "src/i18n/locales");
const viewsDir = path.join(root, "src/i18n/features/views");

/** Flattens a locale tree into `a.b.c` → value. */
export function flatten(tree, prefix = "", out = {}) {
  for (const [key, value] of Object.entries(tree)) {
    const id = prefix ? `${prefix}.${key}` : key;
    if (value && typeof value === "object") flatten(value, id, out);
    else out[id] = value;
  }
  return out;
}

/** Inverse of `flatten`, keeping the key order given. */
export function unflatten(flat) {
  const tree = {};
  for (const [id, value] of Object.entries(flat)) {
    const parts = id.split(".");
    let node = tree;
    for (const part of parts.slice(0, -1)) node = node[part] ??= {};
    node[parts.at(-1)] = value;
  }
  return tree;
}

/** Key references in a module's source: literals and template prefixes. */
export function keyReferences(source) {
  const literals = new Set();
  const prefixes = new Set();
  for (const m of source.matchAll(/["'`]([A-Za-z][\w-]*(?:\.[\w-]+)+)["'`]/g)) {
    literals.add(m[1]);
  }
  // `group.${x}` and `group.${x}.label`: everything under `group.` stays.
  for (const m of source.matchAll(/`([A-Za-z][\w-]*(?:\.[\w-]+)*\.)\$\{/g)) {
    prefixes.add(m[1]);
  }
  // Single-word group literals used as a key prefix (t(`${group}.x`) is
  // too dynamic to follow; such groups are listed in KEEP_GROUPS).
  return { literals, prefixes };
}

/** Groups whose keys are built at runtime from data. */
export const KEEP_GROUPS = ["apps", "errors", "a11y", "common"];

/** Whether a startup module can reference `key`. */
export function isStartupKey(key, { literals, prefixes }) {
  if (KEEP_GROUPS.includes(key.split(".")[0])) return true;
  for (const prefix of prefixes) if (key.startsWith(prefix)) return true;
  // The key itself, a parent object (t returns objects with
  // returnObjects) or its plural / context base (`count_one`).
  const parts = key.split(".");
  for (let i = parts.length; i >= 2; i--) {
    const candidate = parts.slice(0, i).join(".");
    if (literals.has(candidate)) return true;
  }
  const base = key.replace(/_(zero|one|two|few|many|other)$/, "");
  return base !== key && literals.has(base);
}

function startupReferences(report) {
  const literals = new Set();
  const prefixes = new Set();
  for (const id of report.initialModules) {
    if (!id.startsWith("src/") || !/\.(tsx?|jsx?)$/.test(id)) continue;
    const file = path.join(root, id);
    if (!fs.existsSync(file)) continue;
    const refs = keyReferences(fs.readFileSync(file, "utf8"));
    refs.literals.forEach((l) => literals.add(l));
    refs.prefixes.forEach((p) => prefixes.add(p));
  }
  return { literals, prefixes };
}

const readJson = (file) =>
  fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, "utf8")) : {};
const writeJson = (file, value) =>
  fs.writeFileSync(file, `${JSON.stringify(value, null, 2)}\n`);

function main() {
  const write = process.argv.includes("--write");
  const reportPath = path.join(root, "dist/bundle-report.json");
  if (!fs.existsSync(reportPath)) {
    console.error(`${reportPath} not found; run pnpm build:renderer first.`);
    process.exit(1);
  }
  const refs = startupReferences(
    JSON.parse(fs.readFileSync(reportPath, "utf8")),
  );
  const languages = fs
    .readdirSync(localesDir)
    .filter((f) => f.endsWith(".json"))
    .map((f) => f.replace(/\.json$/, ""));

  for (const lng of languages) {
    const mainFile = path.join(localesDir, `${lng}.json`);
    const viewsFile = path.join(viewsDir, `${lng}.json`);
    const main = flatten(readJson(mainFile));
    const views = flatten(readJson(viewsFile));
    const nextMain = {};
    const nextViews = {};
    for (const [key, value] of Object.entries({ ...main, ...views })) {
      if (isStartupKey(key, refs)) nextMain[key] = value;
      else nextViews[key] = value;
    }
    const mainBytes = Buffer.byteLength(JSON.stringify(unflatten(nextMain)));
    console.log(
      `${lng}: ${Object.keys(nextMain).length} startup keys (${(mainBytes / 1024).toFixed(1)} KB), ` +
        `${Object.keys(nextViews).length} view keys`,
    );
    if (write) {
      fs.mkdirSync(viewsDir, { recursive: true });
      writeJson(mainFile, unflatten(nextMain));
      writeJson(viewsFile, unflatten(nextViews));
    }
  }
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main();
}
