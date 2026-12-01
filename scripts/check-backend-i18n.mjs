#!/usr/bin/env node
// I18N-03: backend user-facing text must be localized (wired into `pnpm check:i18n`).
//
// Backend messages are rendered in the UI language by `crate::i18n`
// (`src-tauri/src/i18n.rs`) from the catalogs in `src-tauri/locales/*.json`:
// user-facing text is built with `crate::tr!("key", …)`; `AppError::localized(code,
// crate::tr!(…))` adds a stable error code on top.
//
// 1. check(): tokenizes `src-tauri/src/**/*.rs` and flags every string literal
//    that contains CJK ideographs and is NOT
//    - in a comment, a test module / test file, or a `#[test]` fn;
//    - inside a log / print / panic / assert macro (log-only text may stay);
//    - already bilingual ("English (中文)" / "中文 (English words)");
//    - on a line (or the line after a comment) marked `i18n-allow`, or between
//      `i18n-allow-start` / `i18n-allow-end` comments;
//    - in a file listed in ALLOWED_FILES (with a reason).
//    It also flags any hard-coded string (Chinese or not) passed as the message of
//    a `localized(…)` call: messages there must come from `crate::tr!`, so a new
//    zh/en two-language message cannot slip back in.
//    I18N-04: in the known user-facing files (ENGLISH_CHECKED_FILES) English-only
//    prose literals (`format!("Profile not found: {id}")`, `"Name is empty".into()`)
//    are flagged the same way, since the CJK test cannot see them.
// 2. checkCatalogs(): every catalog has en's keys and placeholders; en has no CJK.
//
// `node scripts/check-backend-i18n.mjs --list [kind]` prints the literals of one
// kind (flagged, log, bilingual, allowed, test) plus per-kind counts.
import fs from "node:fs";
import path from "node:path";
import url from "node:url";

const root = path.resolve(path.dirname(url.fileURLToPath(import.meta.url)), "..");
const srcDir = path.join(root, "src-tauri/src");

const HAN = /[㐀-鿿豈-﫿]/;

// Macros / calls whose string arguments never reach the UI.
const LOG_CALLS = new Set([
  "trace", "debug", "info", "warn", "error", "println", "eprintln", "print", "eprint",
  "panic", "unreachable", "todo", "unimplemented", "assert", "assert_eq", "assert_ne",
  "debug_assert", "debug_assert_eq", "debug_assert_ne", "expect", "log_info", "log_warn",
  "log_error", "log_debug",
]);
// Files whose Chinese literals are intentional and not error text.
export const ALLOWED_FILES = new Map([
  ["sec06_log_tests.rs", "test-only module"],
  ["test_log_capture.rs", "test-only helper"],
]);

// I18N-04: files whose non-log string literals reach the UI, so English-only
// prose there must go through `crate::tr!` too. Add a file here once it is clean.
export const ENGLISH_CHECKED_FILES = new Map([
  ["services/profile.rs", "project switch errors and warnings (shown in a toast)"],
  ["services/balance.rs", "balance query errors (shown in the usage footer)"],
  ["services/provider/usage.rs", "usage-script query errors (shown in the usage footer)"],
  ["commands/import_export.rs", "import / export results and errors"],
]);

// Two words of prose, e.g. "Profile not found" (not keys like "profile.notFound",
// identifiers, paths, MIME types or format-only strings like "{home}/{rest}").
const ENGLISH_PROSE = /[A-Za-z]{2,}[,'’:]?[ ]+[A-Za-z]{2,}/;

function isTestFile(rel) {
  return /(^|\/)tests?\.rs$/.test(rel) || /(^|\/)tests\//.test(rel) || /_tests?\.rs$/.test(rel);
}

/**
 * Tokenize Rust source; return Han string literals with their context. With
 * `{ english: true }` English prose literals are returned too (`english: true`).
 */
export function scanSource(src, { english = false } = {}) {
  const out = [];
  const lines = src.split("\n");
  const allowLines = new Set();
  let inRegion = false;
  lines.forEach((l, i) => {
    if (l.includes("i18n-allow-start")) inRegion = true;
    if (l.includes("i18n-allow-end")) inRegion = false;
    if (inRegion) allowLines.add(i + 1);
    if (l.includes("i18n-allow")) {
      allowLines.add(i + 1);
      if (/^\s*\/\//.test(l)) allowLines.add(i + 2);
    }
  });
  // stack frames: { name, test }
  const stack = [];
  let i = 0;
  let line = 1;
  let lastIdent = "";
  let lastIdentBang = false;
  let pendingTest = false; // saw #[cfg(test)] or #[test]
  const n = src.length;
  const inTest = () => stack.some((f) => f.test);
  const ctxNames = () => stack.map((f) => f.name).filter(Boolean);
  while (i < n) {
    const c = src[i];
    if (c === "\n") { line++; i++; continue; }
    // comments
    if (c === "/" && src[i + 1] === "/") {
      while (i < n && src[i] !== "\n") i++;
      continue;
    }
    if (c === "/" && src[i + 1] === "*") {
      let depth = 1; i += 2;
      while (i < n && depth > 0) {
        if (src[i] === "\n") line++;
        if (src[i] === "/" && src[i + 1] === "*") { depth++; i += 2; continue; }
        if (src[i] === "*" && src[i + 1] === "/") { depth--; i += 2; continue; }
        i++;
      }
      continue;
    }
    // attributes
    if (c === "#" && (src[i + 1] === "[" || (src[i + 1] === "!" && src[i + 2] === "["))) {
      const start = i;
      let j = src.indexOf("[", i);
      let depth = 0;
      for (; j < n; j++) {
        if (src[j] === "[") depth++;
        else if (src[j] === "]") { depth--; if (depth === 0) break; }
        else if (src[j] === "\n") line++;
        else if (src[j] === '"') { // skip strings in attrs, but scan for Han
          let k = j + 1;
          while (k < n && src[k] !== '"') { if (src[k] === "\\") k++; k++; }
          const lit = src.slice(j + 1, k);
          if (HAN.test(lit) && /^#\[\s*error\s*\(/.test(src.slice(start, j))) {
            out.push({ line, lit, ctx: ["#error"], test: inTest(), allowed: allowLines.has(line) });
          }
          j = k;
        }
      }
      const attr = src.slice(start, j + 1).replace(/\s+/g, "");
      if (attr === "#[cfg(test)]" || attr === "#[test]" || attr.startsWith("#[tokio::test") || attr === "#[cfg(all(test,unix))]") pendingTest = true;
      i = j + 1;
      continue;
    }
    // raw strings / byte strings / normal strings
    let strStart = -1, hashes = 0, raw = false;
    if (c === '"') { strStart = i + 1; }
    else if ((c === "r" || (c === "b" && src[i + 1] === "r")) && !/[A-Za-z0-9_]/.test(src[i - 1] || "")) {
      let j = c === "b" ? i + 2 : i + 1;
      let h = 0;
      while (src[j] === "#") { h++; j++; }
      if (src[j] === '"') { strStart = j + 1; hashes = h; raw = true; }
    } else if (c === "b" && src[i + 1] === '"' && !/[A-Za-z0-9_]/.test(src[i - 1] || "")) {
      strStart = i + 2;
    }
    if (strStart >= 0) {
      const litLine = line;
      let j = strStart;
      if (raw) {
        const term = '"' + "#".repeat(hashes);
        const end = src.indexOf(term, j);
        j = end < 0 ? n : end;
      } else {
        while (j < n && src[j] !== '"') { if (src[j] === "\\") j++; j++; }
      }
      const lit = src.slice(strStart, j);
      for (const ch of lit) if (ch === "\n") line++;
      // message argument of a `localized(code, message)` call?
      let li = -1;
      for (let k = stack.length - 1; k >= 0; k--) {
        if (stack[k].name === "tr") break;
        if (stack[k].name === "localized") { li = k; break; }
      }
      const inLocalizedMsg = li >= 0 && stack[li].commas >= 1;
      if (inLocalizedMsg && !HAN.test(lit)) {
        out.push({ line: litLine, lit, ctx: ctxNames(), test: inTest() || pendingTest, allowed: allowLines.has(litLine), hardcoded: true });
      }
      if (HAN.test(lit)) {
        out.push({ line: litLine, lit, ctx: ctxNames(), test: inTest() || pendingTest, allowed: allowLines.has(litLine) });
      } else if (english && !inLocalizedMsg && ENGLISH_PROSE.test(lit) && !ctxNames().includes("tr")) {
        out.push({ line: litLine, lit, ctx: ctxNames(), test: inTest() || pendingTest, allowed: allowLines.has(litLine), english: true });
      }
      i = raw ? j + 1 + hashes : j + 1;
      lastIdent = "";
      continue;
    }
    // char literal vs lifetime
    if (c === "'") {
      if (src[i + 1] === "\\") { const e = src.indexOf("'", i + 2); i = e + 1; continue; }
      if (src[i + 2] === "'" ) { i += 3; continue; }
      // multi-byte char literal like '中'
      const cp = src.codePointAt(i + 1);
      const w = cp > 0xffff ? 2 : 1;
      if (src[i + 1 + w] === "'") { i += 2 + w; continue; }
      i++; continue; // lifetime
    }
    if (/[A-Za-z_]/.test(c)) {
      let j = i;
      while (j < n && /[A-Za-z0-9_]/.test(src[j])) j++;
      lastIdent = src.slice(i, j);
      lastIdentBang = src[j] === "!";
      i = lastIdentBang ? j + 1 : j;
      continue;
    }
    if (c === "(" || c === "[" || c === "{") {
      const name = lastIdent && (c !== "{" || lastIdentBang) ? lastIdent : "";
      const test = c === "{" && pendingTest;
      if (c === "{" ) pendingTest = false;
      stack.push({ name, test, open: c, commas: 0 });
      lastIdent = "";
      i++;
      continue;
    }
    if (c === ")" || c === "]" || c === "}") {
      stack.pop();
      lastIdent = "";
      i++;
      continue;
    }
    if (c === "," && stack.length) stack[stack.length - 1].commas++;
    if (c === ";" ) pendingTest = pendingTest && false;
    if (!/\s/.test(c) && c !== ":" ) lastIdent = c === "!" ? lastIdent : "";
    i++;
  }
  return out;
}

function walk(dir, files = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p, files);
    else if (e.name.endsWith(".rs")) files.push(p);
  }
  return files;
}

// "English text (中文)" / "中文 (English text)": already carries an English
// rendering, so it is not Chinese-only.
const BILINGUAL = /\(\s*[A-Za-z][A-Za-z ,;:/-]* [A-Za-z][A-Za-z ,;:/-]*\)|^[A-Za-z][A-Za-z ]* [A-Za-z][^()]*\([^)]*[\u3400-\u9fff]/;

export function classify(hit) {
  if (hit.test) return "test";
  if (hit.allowed) return "allowed";
  if (hit.hardcoded) return "flagged";
  if (hit.english) return hit.ctx.some((n) => LOG_CALLS.has(n)) ? "log" : "flagged";
  if (BILINGUAL.test(hit.lit)) return "bilingual";
  if (hit.ctx.some((n) => LOG_CALLS.has(n))) return "log";
  return "flagged";
}

/** Classify every Han literal of one file (`rel` is relative to src-tauri/src). */
export function scanFile(rel, src) {
  const fileAllowed = ALLOWED_FILES.has(rel) || isTestFile(rel);
  const english = ENGLISH_CHECKED_FILES.has(rel);
  return scanSource(src, { english }).map((hit) => ({ ...hit, rel, kind: fileAllowed ? "allowed" : classify(hit) }));
}

export function scanTree() {
  const hits = [];
  for (const file of walk(srcDir)) {
    const rel = path.relative(srcDir, file).split(path.sep).join("/");
    hits.push(...scanFile(rel, fs.readFileSync(file, "utf8")));
  }
  return hits;
}

/** Chinese-only user-facing literals (should be empty). */
export function check() {
  return scanTree()
    .filter((h) => h.kind === "flagged")
    .map(
      (h) =>
        `src-tauri/src/${h.rel}:${h.line}: "${h.lit.slice(0, 80)}"  [${h.ctx.slice(-3).join(" > ")}]` +
        (h.hardcoded ? " (hard-coded message in localized(); use crate::tr!)" : "") +
        (h.english ? " (English-only user-facing text; use crate::tr!)" : ""),
    );
}

const localeDir = path.join(root, "src-tauri/locales");
const placeholders = (s) => [...new Set([...s.matchAll(/\{([^{}]*)\}/g)].map((m) => m[1]))].sort().join(",");

/** Backend catalogs: same keys and placeholders in every language; en has no CJK. */
export function checkCatalogs() {
  const problems = [];
  const cats = {};
  for (const f of fs.readdirSync(localeDir)) {
    if (f.endsWith(".json")) cats[f.replace(/\.json$/, "")] = JSON.parse(fs.readFileSync(path.join(localeDir, f), "utf8"));
  }
  const en = cats.en;
  if (!en) return ["src-tauri/locales/en.json is missing"];
  for (const lang of ["zh", "zh-TW", "ja"]) {
    if (!cats[lang]) problems.push(`src-tauri/locales/${lang}.json is missing`);
  }
  for (const [lang, cat] of Object.entries(cats)) {
    const missing = Object.keys(en).filter((k) => !(k in cat));
    const extra = Object.keys(cat).filter((k) => !(k in en));
    if (missing.length) problems.push(`src-tauri/locales/${lang}.json is missing ${missing.join(", ")}`);
    if (extra.length) problems.push(`src-tauri/locales/${lang}.json has keys not in en.json: ${extra.join(", ")}`);
    for (const [k, v] of Object.entries(cat)) {
      if (k in en && placeholders(v) !== placeholders(en[k])) {
        problems.push(`src-tauri/locales/${lang}.json "${k}": placeholders {${placeholders(v)}} differ from en {${placeholders(en[k])}}`);
      }
    }
  }
  for (const [k, v] of Object.entries(en)) {
    if (HAN.test(v)) problems.push(`src-tauri/locales/en.json "${k}" contains Chinese text`);
  }
  return problems;
}

if (process.argv[1] && path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)) {
  if (process.argv.includes("--list")) {
    // --list [kind]: print literals of one kind (default: flagged) and per-kind counts
    const kind = process.argv[process.argv.indexOf("--list") + 1] || "flagged";
    const hits = scanTree();
    const counts = {};
    for (const h of hits) counts[h.kind] = (counts[h.kind] || 0) + 1;
    for (const h of hits.filter((x) => x.kind === kind)) console.log(`src-tauri/src/${h.rel}:${h.line}: ${h.lit.slice(0, 120)}`);
    console.error(JSON.stringify(counts));
    process.exit(0);
  }
  const problems = [...check(), ...checkCatalogs()];
  if (problems.length) {
    console.error(
      `Backend i18n problems (I18N-03). Build user-facing text with crate::tr!("key", …) and add the key to every ` +
        `src-tauri/locales/*.json, keep log-only text in a log macro, or mark an intentional literal with an ` +
        `"i18n-allow: <reason>" comment:\n  ${problems.join("\n  ")}`,
    );
    process.exit(1);
  }
  console.log("backend i18n check passed");
}
