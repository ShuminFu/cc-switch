#!/usr/bin/env node
// i18n key parity + usage check (QA-02).
// - every locale must have the same key set as en.json
// - every literal key used via t("...") / i18n.t("...") / i18nKey="..." in src/ must exist in en.json
// - zh-TW catalogs use Taiwan wording (scripts/check-zh-tw.mjs)
import fs from "node:fs";
import path from "node:path";
import url from "node:url";
import { check as checkFallbacks } from "./check-i18n-fallbacks.mjs";
import { check as checkBackendLiterals, checkCatalogs as checkBackendCatalogs } from "./check-backend-i18n.mjs";
import { check as checkZhTw } from "./check-zh-tw.mjs";

const root = path.resolve(path.dirname(url.fileURLToPath(import.meta.url)), "..");
const localeDir = path.join(root, "src/i18n/locales");

function flatten(obj, prefix = "", out = new Set()) {
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === "object" && !Array.isArray(v)) flatten(v, key, out);
    else out.add(key);
  }
  return out;
}

export function loadLocales() {
  const locales = {};
  for (const f of fs.readdirSync(localeDir)) {
    if (!f.endsWith(".json")) continue;
    locales[f.replace(/\.json$/, "")] = flatten(
      JSON.parse(fs.readFileSync(path.join(localeDir, f), "utf8")),
    );
  }
  return locales;
}

function walk(dir, files = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p, files);
    else if (/\.(ts|tsx)$/.test(e.name)) files.push(p);
  }
  return files;
}

// plural / context suffixes i18next resolves automatically
const SUFFIXES = ["_one", "_other", "_zero", "_two", "_few", "_many", "_plural"];

export function findUsedKeys() {
  const used = new Map();
  const re = /(?:\bt|i18n\.t|i18next\.t)\(\s*["'`]([A-Za-z0-9_.-]+)["'`]/g;
  const re2 = /i18nKey=["']([A-Za-z0-9_.-]+)["']/g;
  for (const file of walk(path.join(root, "src"))) {
    const src = fs.readFileSync(file, "utf8");
    for (const r of [re, re2]) {
      for (const m of src.matchAll(r)) {
        const key = m[1];
        if (!key.includes(".") || key.endsWith(".")) continue;
        if (!used.has(key)) used.set(key, path.relative(root, file));
      }
    }
  }
  return used;
}

export function check() {
  const locales = loadLocales();
  const en = locales.en;
  const problems = [];
  // I18N-05: plural forms differ per language (en has _one/_other, ja/zh only
  // _other), so parity compares the plural *base* key and requires `_other`.
  const pluralBase = (k) => {
    const m = /^(.*)_(zero|one|two|few|many|other)$/.exec(k);
    return m ? m[1] : null;
  };
  const normalise = (keys) =>
    new Set([...keys].map((k) => (pluralBase(k) !== null ? `${pluralBase(k)}_<plural>` : k)));
  const enNorm = normalise(en);
  for (const [name, keys] of Object.entries(locales)) {
    for (const k of keys) {
      const base = pluralBase(k);
      if (base !== null && !keys.has(`${base}_other`))
        problems.push(`${name}.json has plural key ${k} without ${base}_other`);
    }
    if (name === "en") continue;
    const norm = normalise(keys);
    const missing = [...enNorm].filter((k) => !norm.has(k));
    const extra = [...norm].filter((k) => !enNorm.has(k));
    if (missing.length) problems.push(`${name}.json is missing ${missing.length} keys: ${missing.join(", ")}`);
    if (extra.length) problems.push(`${name}.json has ${extra.length} keys not in en.json: ${extra.join(", ")}`);
  }
  const missingUsed = [];
  for (const [key, file] of findUsedKeys()) {
    const hasKey = en.has(key) || SUFFIXES.some((s) => en.has(key + s));
    // a key may point at an object node (e.g. returnObjects) — accept prefixes
    const isPrefix = [...en].some((k) => k.startsWith(key + "."));
    if (!hasKey && !isPrefix) missingUsed.push(`${key} (${file})`);
  }
  if (missingUsed.length) problems.push(`keys used in code but missing from en.json:\n  ${missingUsed.join("\n  ")}`);
  const fallbacks = checkFallbacks();
  if (fallbacks.length) problems.push(`inline t() fallbacks (I18N-02; use the locale files):\n  ${fallbacks.join("\n  ")}`);
  const backend = [...checkBackendLiterals(), ...checkBackendCatalogs()];
  if (backend.length)
    problems.push(
      `backend messages (I18N-03; build user-facing text with crate::tr! and src-tauri/locales/*.json, ` +
        `or mark intentional literals with "i18n-allow: <reason>"):\n  ${backend.join("\n  ")}`,
    );
  const zhTw = checkZhTw();
  if (zhTw.length)
    problems.push(
      `zh-TW wording (I18N-04; use the Taiwan form from the glossary in CONTRIBUTING.md, or allowlist a ` +
        `legitimate use in scripts/check-zh-tw.mjs):\n  ${zhTw.join("\n  ")}`,
    );
  return problems;
}

if (process.argv[1] && path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)) {
  const problems = check();
  if (problems.length) {
    console.error(problems.join("\n\n"));
    process.exit(1);
  }
  console.log("i18n check passed");
}
