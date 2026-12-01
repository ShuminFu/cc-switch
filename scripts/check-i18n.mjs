#!/usr/bin/env node
// i18n consistency check (CCS-128).
//
// 1. Key parity: every locale in src/i18n/locales must define exactly the
//    same set of keys.
// 2. Used keys exist: every literal key passed to t("...") / i18n.t("...") /
//    <Trans i18nKey="..."> in src/ must exist in en.json (plural keys are
//    satisfied by `<key>_one` / `<key>_other`).
// 3. No hard-coded CJK UI copy: string literals / JSX text in src/ must not
//    contain CJK characters, except in the allowlisted files below (vendor
//    preset names, number-unit formatting, and matching of backend/script
//    messages that still needs structured error codes, see CCS-129).
// 4. No hard-coded English UI copy (CCS-812): JSX text and title /
//    aria-label / placeholder / alt literals that read like UI copy must go
//    through t() (product names and technical placeholders are allowed).
// 5. No `defaultValue` fallback for a literal key (CCS-734): every key exists
//    in every locale, so a fallback only hides a missing translation.
//    Interpolation placeholders must match the English value.
// 5c. Number/date formatting passes a locale (CCS-1039): no argument-less
//    `toLocaleString()` & co. (scripts/i18n-locale-calls.mjs).
// 6. No untranslated values (CCS-734): a non-English value identical to the
//    English one fails unless scripts/i18n-same-as-english.json allows it
//    (product names, file names, placeholders).
//
// `--report` prints per-locale untranslated counts without failing on them,
// for the translation-management (TMS) sync; see docs/i18n.md.
//
// Exits with a non-zero status when any problem is found.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";
import { localeCallHits } from "./i18n-locale-calls.mjs";

// CHECK_ROOT points the check at a fixture tree (tests/scripts, CCS-1420).
const root = process.env.CHECK_ROOT
  ? path.resolve(process.env.CHECK_ROOT)
  : path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const localesDir = path.join(root, "src/i18n/locales");
const srcDir = path.join(root, "src");
const REFERENCE_LOCALE = "en";

function flatten(obj, prefix = "", out = new Map()) {
  for (const [key, value] of Object.entries(obj)) {
    const full = prefix ? `${prefix}.${key}` : key;
    if (value && typeof value === "object" && !Array.isArray(value)) {
      flatten(value, full, out);
    } else {
      out.set(full, value);
    }
  }
  return out;
}

const locales = fs
  .readdirSync(localesDir)
  .filter((f) => f.endsWith(".json"))
  .map((f) => f.replace(/\.json$/, ""))
  .sort();

const keysByLocale = new Map();
for (const locale of locales) {
  const data = JSON.parse(
    fs.readFileSync(path.join(localesDir, `${locale}.json`), "utf8"),
  );
  keysByLocale.set(locale, flatten(data));
}

const problems = [];

// Feature locales (src/i18n/features/<feature>/<locale>.json) are loaded
// with their lazy UI chunk instead of at startup; they are checked as if
// they were part of the main locale files.
const featuresDir = path.join(root, "src/i18n/features");
if (fs.existsSync(featuresDir)) {
  for (const feature of fs.readdirSync(featuresDir).sort()) {
    const dir = path.join(featuresDir, feature);
    if (!fs.statSync(dir).isDirectory()) continue;
    for (const locale of locales) {
      const file = path.join(dir, `${locale}.json`);
      if (!fs.existsSync(file)) {
        problems.push(`[feature] ${feature}/${locale}.json is missing`);
        continue;
      }
      const keys = keysByLocale.get(locale);
      for (const [key, value] of flatten(
        JSON.parse(fs.readFileSync(file, "utf8")),
      )) {
        if (keys.has(key)) {
          problems.push(
            `[feature] ${feature}/${locale}.json redefines the key ${key}`,
          );
        }
        keys.set(key, value);
      }
    }
  }
}

// ---- 1. parity -------------------------------------------------------------
const union = new Set();
for (const keys of keysByLocale.values()) {
  for (const key of keys.keys()) union.add(key);
}
for (const locale of locales) {
  const keys = keysByLocale.get(locale);
  const missing = [...union].filter((key) => !keys.has(key)).sort();
  if (missing.length > 0) {
    problems.push(
      `[parity] ${locale}.json is missing ${missing.length} key(s):\n` +
        missing.map((k) => `    - ${k}`).join("\n"),
    );
  }
}

// ---- 2. used keys exist ----------------------------------------------------
const reference = keysByLocale.get(REFERENCE_LOCALE);
const PLURAL_SUFFIXES = ["_zero", "_one", "_two", "_few", "_many", "_other"];
const hasKey = (key) =>
  reference.has(key) || PLURAL_SUFFIXES.some((s) => reference.has(key + s));

function walk(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === "locales") continue;
      walk(full, out);
    } else if (
      /\.(ts|tsx)$/.test(entry.name) &&
      !entry.name.endsWith(".d.ts")
    ) {
      out.push(full);
    }
  }
  return out;
}

const KEY_PATTERNS = [
  // t("key"), i18n.t("key"), t('key')
  /(?<![\w$.])(?:i18n(?:next)?\.)?t\(\s*(["'])([A-Za-z0-9_.-]+)\1/g,
  /(?<![\w$])i18n\.t\(\s*(["'])([A-Za-z0-9_.-]+)\1/g,
  // <Trans i18nKey="key">
  /i18nKey=(["'])([A-Za-z0-9_.-]+)\1/g,
];

const missingUsed = new Map();
for (const file of walk(srcDir)) {
  const content = fs.readFileSync(file, "utf8");
  for (const pattern of KEY_PATTERNS) {
    for (const match of content.matchAll(pattern)) {
      const key = match[2];
      // Only dotted keys are i18n keys in this code base.
      if (!key.includes(".") || key.endsWith(".")) continue;
      if (hasKey(key)) continue;
      const line = content.slice(0, match.index).split("\n").length;
      const rel = path.relative(root, file);
      if (!missingUsed.has(key)) missingUsed.set(key, []);
      missingUsed.get(key).push(`${rel}:${line}`);
    }
  }
}
if (missingUsed.size > 0) {
  problems.push(
    `[used] ${missingUsed.size} key(s) used in src/ are missing from ${REFERENCE_LOCALE}.json:\n` +
      [...missingUsed.entries()]
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([key, refs]) => `    - ${key}  (${refs.join(", ")})`)
        .join("\n"),
  );
}

// ---- 3. no hard-coded CJK literals ----------------------------------------
const CJK_ALLOWLIST = [
  /^src\/config\//, // vendor preset names
  /^src\/icons\//, // icon metadata (vendor names / search aliases)
  /\.test\.tsx?$/,
  /^src\/components\/usage\/format\.ts$/, // 万/亿 number units
  /^src\/lib\/query\/queries\.ts$/, // matches usage-script error text
];
const CJK = /[\u3400-\u9fff\u3040-\u30ff]/;
const require = createRequire(import.meta.url);
const ts = require("typescript");
const cjkHits = [];
for (const file of walk(srcDir)) {
  const rel = path.relative(root, file).split(path.sep).join("/");
  if (CJK_ALLOWLIST.some((re) => re.test(rel))) continue;
  const text = fs.readFileSync(file, "utf8");
  if (!CJK.test(text)) continue;
  const sf = ts.createSourceFile(
    file,
    text,
    ts.ScriptTarget.Latest,
    true,
    file.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS,
  );
  const visit = (node) => {
    if (
      (ts.isStringLiteral(node) ||
        ts.isNoSubstitutionTemplateLiteral(node) ||
        ts.isTemplateHead(node) ||
        ts.isTemplateMiddle(node) ||
        ts.isTemplateTail(node) ||
        ts.isJsxText(node)) &&
      CJK.test(node.text)
    ) {
      const line = sf.getLineAndCharacterOfPosition(node.getStart()).line + 1;
      cjkHits.push(`    - ${rel}:${line}  ${node.text.trim().slice(0, 60)}`);
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
}
if (cjkHits.length > 0) {
  problems.push(
    `[cjk] ${cjkHits.length} hard-coded CJK string(s) in src/ (move them to the locale files):\n` +
      cjkHits.join("\n"),
  );
}

// ---- 4. no hard-coded English UI copy in JSX (CCS-812) --------------------
// JSX text and the title / aria-label / placeholder / alt attributes must
// come from t(). Product and vendor names, units, log levels and technical
// placeholders (URLs, paths, JSON/TOML samples, model ids) are not UI copy:
// a literal is flagged only when it reads like a sentence or label, i.e. it
// has an ellipsis or at least two plain words of which one is not a name.
const UI_ATTRS = new Set([
  "title",
  "aria-label",
  "aria-description",
  "placeholder",
  "alt",
]);
const NAMES = new Set(
  (
    "CC Switch Claude Code Codex Gemini CLI OpenAI Grok Build OpenCode " +
    "OpenClaw Hermes GitHub Copilot ChatGPT Alacritty " +
    "WezTerm Ghostty Slim OMO Desktop Kimi DeepSeek"
  ).split(" "),
);
// Existing literals, to be moved to the locale files (tracked by CCS-812).
// Do not add to this list: use t() for new copy.
const LITERAL_BASELINE = new Set([
  "src/components/settings/BackupListSection.tsx|Loading...",
  "src/components/universal/UniversalProviderFormModal.tsx|Reasoning Effort",
]);

function looksLikeUiCopy(raw) {
  const text = raw.replace(/\s+/g, " ").trim();
  if (!/[A-Za-z]{2,}/.test(text)) return false;
  // URLs, paths, code samples, key=value, templates.
  if (/[{}=<>\\@#`]|https?:|~\/|\/\w|\w\/|\$\{/.test(text)) return false;
  if (/^[A-Z][a-z]+(\.\.\.|…)$/.test(text)) return true;
  const words = text
    .split(" ")
    .map((w) => w.replace(/[.,:;!?()…]+$/g, "").replace(/^\(/, ""))
    .filter((w) => /^[A-Za-z][a-z]+$/.test(w));
  return words.length >= 2 && words.some((w) => !NAMES.has(w));
}

const literalHits = [];
for (const file of walk(srcDir)) {
  if (!file.endsWith(".tsx")) continue;
  const rel = path.relative(root, file).split(path.sep).join("/");
  if (/\.test\.tsx$/.test(rel)) continue;
  const text = fs.readFileSync(file, "utf8");
  const sf = ts.createSourceFile(
    file,
    text,
    ts.ScriptTarget.Latest,
    true,
    ts.ScriptKind.TSX,
  );
  const report = (node, kind, value) => {
    if (!looksLikeUiCopy(value)) return;
    if (LITERAL_BASELINE.has(`${rel}|${value.trim()}`)) return;
    const line = sf.getLineAndCharacterOfPosition(node.getStart()).line + 1;
    literalHits.push(
      `    - ${rel}:${line}  ${kind} "${value.trim().slice(0, 60)}"`,
    );
  };
  const visit = (node) => {
    if (ts.isJsxText(node)) {
      report(node, "text", node.text);
    } else if (
      ts.isJsxAttribute(node) &&
      UI_ATTRS.has(node.name.getText(sf)) &&
      node.initializer
    ) {
      const init = node.initializer;
      const expr = ts.isJsxExpression(init) ? init.expression : init;
      if (
        expr &&
        (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr))
      ) {
        report(node, node.name.getText(sf), expr.text);
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
}
if (literalHits.length > 0) {
  problems.push(
    `[literal] ${literalHits.length} hard-coded UI string(s) in JSX (use t() and the locale files):\n` +
      literalHits.join("\n"),
  );
}

// ---- 5. no defaultValue for literal keys ------------------------------------
const defaultValueHits = [];
for (const file of walk(srcDir)) {
  const text = fs.readFileSync(file, "utf8");
  if (!text.includes("defaultValue")) continue;
  const rel = path.relative(root, file).split(path.sep).join("/");
  const sf = ts.createSourceFile(
    file,
    text,
    ts.ScriptTarget.Latest,
    true,
    file.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS,
  );
  const isT = (expr) =>
    (ts.isIdentifier(expr) && expr.text === "t") ||
    (ts.isPropertyAccessExpression(expr) && expr.name.text === "t");
  const visit = (node) => {
    if (
      ts.isCallExpression(node) &&
      isT(node.expression) &&
      node.arguments.length >= 2 &&
      (ts.isStringLiteral(node.arguments[0]) ||
        ts.isNoSubstitutionTemplateLiteral(node.arguments[0])) &&
      ts.isObjectLiteralExpression(node.arguments[1]) &&
      node.arguments[1].properties.some(
        (p) =>
          p.name && ts.isIdentifier(p.name) && p.name.text === "defaultValue",
      )
    ) {
      const line = sf.getLineAndCharacterOfPosition(node.getStart()).line + 1;
      defaultValueHits.push(`    - ${rel}:${line}  ${node.arguments[0].text}`);
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
}
if (defaultValueHits.length > 0) {
  problems.push(
    `[defaultValue] ${defaultValueHits.length} t() call(s) pass a defaultValue for a literal key; add the key to every locale instead:\n` +
      defaultValueHits.join("\n"),
  );
}

// ---- 5b. interpolation placeholders match English --------------------------
const placeholders = (value) =>
  typeof value === "string"
    ? [...value.matchAll(/\{\{\s*(\w+)\s*\}\}/g)].map((m) => m[1]).sort()
    : [];
const placeholderHits = [];
for (const locale of locales) {
  if (locale === REFERENCE_LOCALE) continue;
  for (const [key, value] of keysByLocale.get(locale)) {
    const expected = placeholders(reference.get(key)).join(",");
    if (placeholders(value).join(",") !== expected) {
      placeholderHits.push(
        `    - ${locale}: ${key} (expected {{${expected}}})`,
      );
    }
  }
}
if (placeholderHits.length > 0) {
  problems.push(
    `[placeholders] ${placeholderHits.length} value(s) use different {{placeholders}} than English:\n` +
      placeholderHits.join("\n"),
  );
}

// ---- 5c. number/date formatting follows the app language (CCS-1039) --------
const LOCALE_CALL_ALLOWLIST = new Set([
  // Owned by the switch-pipeline work; to be moved to useFormatters there.
  "src/components/settings/SwitchHistoryTimeline.tsx",
]);
const localeHits = [];
for (const file of walk(srcDir)) {
  const rel = path.relative(root, file).split(path.sep).join("/");
  if (/\.test\.tsx?$/.test(rel) || LOCALE_CALL_ALLOWLIST.has(rel)) continue;
  for (const { line, call } of localeCallHits(
    file,
    fs.readFileSync(file, "utf8"),
  )) {
    localeHits.push(`    - ${rel}:${line}  ${call}()`);
  }
}
if (localeHits.length > 0) {
  problems.push(
    `[locale] ${localeHits.length} number/date formatting call(s) without a locale follow the OS instead of the app language (pass appLocale() or use useFormatters()):\n` +
      localeHits.join("\n"),
  );
}

// ---- 6. untranslated values -------------------------------------------------
const sameAsEnglish = JSON.parse(
  fs.readFileSync(path.join(root, "scripts/i18n-same-as-english.json"), "utf8"),
);
const allowedPatterns = sameAsEnglish.patterns.map((p) => new RegExp(p));
const allowedKeys = (locale) =>
  new Set([
    ...(sameAsEnglish.keys["*"] ?? []),
    ...(sameAsEnglish.keys[locale] ?? []),
  ]);
const untranslated = new Map();
for (const locale of locales) {
  if (locale === REFERENCE_LOCALE) continue;
  const allowed = allowedKeys(locale);
  const hits = [];
  for (const [key, value] of keysByLocale.get(locale)) {
    const english = reference.get(key);
    if (typeof value !== "string" || value !== english) continue;
    if (!/[A-Za-z]{2,}/.test(value)) continue; // numbers, symbols, "{{n}}%"
    if (allowed.has(key) || allowedPatterns.some((re) => re.test(key))) {
      continue;
    }
    hits.push(key);
  }
  untranslated.set(locale, hits);
}
const reportOnly = process.argv.includes("--report");
if (reportOnly) {
  for (const [locale, hits] of untranslated) {
    console.log(`${locale}: ${hits.length} untranslated value(s)`);
    for (const key of hits) console.log(`    - ${key}`);
  }
} else {
  for (const [locale, hits] of untranslated) {
    if (hits.length === 0) continue;
    problems.push(
      `[untranslated] ${locale}.json has ${hits.length} value(s) identical to English (translate them, or list legitimate ones in scripts/i18n-same-as-english.json):\n` +
        hits
          .map((k) => `    - ${k}: ${JSON.stringify(reference.get(k))}`)
          .join("\n"),
    );
  }
}

if (problems.length > 0) {
  console.error(problems.join("\n\n"));
  console.error(`\ni18n check failed (${problems.length} problem group(s)).`);
  process.exit(1);
}

console.log(
  `i18n check passed: ${locales.length} locales, ${union.size} keys each.`,
);
