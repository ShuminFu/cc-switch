/**
 * CA-07: native-speaker review of the UI translations.
 *
 * - `buildSheet` makes a review sheet (CSV) for one locale: every key that is
 *   not reviewed yet (or whose English/translation changed since), with the
 *   English text, the current translation, where the key is used in src/,
 *   and automatic flags (placeholder mismatch, untranslated, much longer).
 * - Reviewers fill `verdict` (ok / fix / question), `correction` and
 *   `comment` in any spreadsheet and send the CSV back.
 * - `applySheet` writes corrections into the locale file and records each
 *   accepted key with a fingerprint of (English, translation) in
 *   docs/dev/i18n-review/<locale>.json, plus the reviewer's handle and date.
 *   A later change of either text changes the fingerprint, so the key shows
 *   up as unreviewed again.
 */
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

export const REVIEW_LOCALES = ["de", "fr", "es", "ko", "pt-BR"];
export const COLUMNS = [
  "key",
  "english",
  "translation",
  "verdict",
  "correction",
  "comment",
  "flags",
  "context",
];
export const VERDICTS = ["", "ok", "fix", "question"];
export const DO_NOT_TRANSLATE = [
  "CC Switch",
  "Claude Code",
  "Claude Desktop",
  "Codex",
  "Gemini CLI",
  "OpenCode",
  "OpenClaw",
  "Hermes",
  "Grok Build",
  "MCP",
  "API",
  "JSON",
  "TOML",
  "WebDAV",
];

/** Nested object → Map of dotted key → string (document order). */
export function flatten(obj, prefix = "", out = new Map()) {
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === "object" && !Array.isArray(v)) flatten(v, key, out);
    else out.set(key, v);
  }
  return out;
}

/** Set a dotted key in a nested object (the key must already exist). */
export function setKey(obj, key, value) {
  const parts = key.split(".");
  let node = obj;
  for (const p of parts.slice(0, -1)) {
    if (!node[p] || typeof node[p] !== "object")
      throw new Error(`unknown key ${key}`);
    node = node[p];
  }
  const last = parts[parts.length - 1];
  if (!(last in node)) throw new Error(`unknown key ${key}`);
  node[last] = value;
}

/** Fingerprint of an (English, translation) pair. */
export function fingerprint(english, translation) {
  return crypto
    .createHash("sha256")
    .update(`${english}\u0000${translation}`)
    .digest("hex")
    .slice(0, 16);
}

/** `{{name}}` interpolations and `<0>`/`<b>` trans tags, sorted. */
export function placeholders(text) {
  const s = String(text ?? "");
  return [...s.matchAll(/\{\{\s*[\w.-]+\s*\}\}|<\/?[\w-]+\s*\/?>/g)]
    .map((m) => m[0].replace(/\s+/g, ""))
    .sort();
}

/** Automatic findings for one row. */
export function flagsFor(english, translation) {
  const flags = [];
  const a = placeholders(english).join(" ");
  const b = placeholders(translation).join(" ");
  if (a !== b) flags.push("placeholders differ");
  if (
    english === translation &&
    /[a-z]{3,}/i.test(english) &&
    !DO_NOT_TRANSLATE.includes(english.trim())
  ) {
    flags.push("same as English");
  }
  if (english.length >= 12 && translation.length > english.length * 2) {
    flags.push("over 2x longer than English");
  }
  return flags;
}

const PLURAL = /_(zero|one|two|few|many|other)$/;

/** Where each key is used: key root → ["src/…:line", …]. */
export function findContexts(srcDir, root = path.dirname(srcDir)) {
  const out = new Map();
  const walk = (dir) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      const p = path.join(dir, e.name);
      if (e.isDirectory()) {
        if (e.name !== "locales" && e.name !== "generated") walk(p);
      } else if (/\.(tsx?|jsx?)$/.test(e.name)) {
        const lines = fs.readFileSync(p, "utf8").split("\n");
        lines.forEach((line, i) => {
          for (const m of line.matchAll(
            /\bt\(\s*["'`]([\w.-]+)["'`]|i18nKey=["']([\w.-]+)["']/g,
          )) {
            const key = m[1] ?? m[2];
            const list = out.get(key) ?? [];
            list.push(`${path.relative(root, p).replace(/\\/g, "/")}:${i + 1}`);
            out.set(key, list);
          }
        });
      }
    }
  };
  walk(srcDir);
  return out;
}

/** Empty review record for a locale. */
export function emptyRecord(locale) {
  return { locale, reviews: [], keys: {} };
}

/** Review state of every key: "reviewed" | "changed" | "new". */
export function keyStates(enFlat, trFlat, record) {
  const states = new Map();
  for (const [key, english] of enFlat) {
    const fp = record.keys[key];
    const current = fingerprint(english, trFlat.get(key) ?? "");
    states.set(key, !fp ? "new" : fp === current ? "reviewed" : "changed");
  }
  return states;
}

/** Counts per state. */
export function reviewStatus(enFlat, trFlat, record) {
  const counts = { total: enFlat.size, reviewed: 0, changed: 0, new: 0 };
  for (const s of keyStates(enFlat, trFlat, record).values()) counts[s]++;
  return counts;
}

/** Rows of the review sheet. `all` includes reviewed keys too. */
export function buildSheet({
  enFlat,
  trFlat,
  record,
  contexts = new Map(),
  all = false,
}) {
  const states = keyStates(enFlat, trFlat, record);
  const rows = [];
  for (const [key, english] of enFlat) {
    const state = states.get(key);
    if (!all && state === "reviewed") continue;
    const translation = trFlat.get(key) ?? "";
    const used =
      contexts.get(key) ?? contexts.get(key.replace(PLURAL, "")) ?? [];
    const flags = flagsFor(String(english), String(translation));
    if (state === "changed") flags.unshift("changed since last review");
    rows.push({
      key,
      english: String(english),
      translation: String(translation),
      verdict: "",
      correction: "",
      comment: "",
      flags: flags.join("; "),
      context: used.length
        ? used.slice(0, 3).join(" ") +
          (used.length > 3 ? ` (+${used.length - 3})` : "")
        : "(built dynamically or unused)",
    });
  }
  return rows;
}

// ---- CSV (RFC 4180; Excel/Sheets/LibreOffice round-trip) ----

const cell = (v) => {
  const s = String(v ?? "");
  return /[",\r\n]/.test(s) || /^\s|\s$/.test(s)
    ? `"${s.replace(/"/g, '""')}"`
    : s;
};

export function toCsv(rows, columns = COLUMNS) {
  return (
    "﻿" +
    [
      columns.join(","),
      ...rows.map((r) => columns.map((c) => cell(r[c])).join(",")),
    ].join("\r\n") +
    "\r\n"
  );
}

export function parseCsv(
  text,
  required = ["key", "translation", "verdict", "correction"],
) {
  const s = text.replace(/^﻿/, "");
  const records = [];
  let row = [];
  let field = "";
  let quoted = false;
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (quoted) {
      if (c === '"' && s[i + 1] === '"') {
        field += '"';
        i++;
      } else if (c === '"') quoted = false;
      else field += c;
    } else if (c === '"' && field === "") quoted = true;
    else if (c === ",") {
      row.push(field);
      field = "";
    } else if (c === "\n" || c === "\r") {
      if (c === "\r" && s[i + 1] === "\n") i++;
      row.push(field);
      records.push(row);
      row = [];
      field = "";
    } else field += c;
  }
  if (field !== "" || row.length) {
    row.push(field);
    records.push(row);
  }
  const [header, ...body] = records.filter((r) => r.some((f) => f !== ""));
  if (!header) return [];
  const cols = header.map((h) => h.trim().toLowerCase());
  for (const need of required) {
    if (!cols.includes(need)) throw new Error(`sheet has no "${need}" column`);
  }
  return body.map((r) =>
    Object.fromEntries(cols.map((c, i) => [c, r[i] ?? ""])),
  );
}

/**
 * Apply a returned sheet. Returns `{ locale, record, changes, accepted,
 * errors }`; `locale` (nested object) and `record` are new objects.
 */
export function applySheet({
  rows,
  enFlat,
  localeObj,
  record,
  reviewer,
  date,
}) {
  if (!/^[\w.-]+$/.test(reviewer ?? ""))
    throw new Error("reviewer handle is required (letters, digits, . _ -)");
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date ?? ""))
    throw new Error(`bad date ${date}`);
  const locale = structuredClone(localeObj);
  const next = structuredClone(record);
  const trFlat = flatten(locale);
  const errors = [];
  const changes = [];
  let accepted = 0;
  for (const row of rows) {
    const key = row.key?.trim();
    if (!key) continue;
    const verdict = (row.verdict ?? "").trim().toLowerCase();
    const correction = row.correction ?? "";
    if (!VERDICTS.includes(verdict)) {
      errors.push(
        `${key}: unknown verdict "${row.verdict}" (use ok, fix or question)`,
      );
      continue;
    }
    if (!enFlat.has(key)) {
      errors.push(
        `${key}: no such key (renamed or removed since the sheet was made)`,
      );
      continue;
    }
    const english = String(enFlat.get(key));
    const current = String(trFlat.get(key) ?? "");
    if (verdict === "question" || (!verdict && !correction.trim())) continue;
    if (row.translation !== undefined && row.translation !== current) {
      errors.push(
        `${key}: the translation changed since the sheet was made; export a new sheet`,
      );
      continue;
    }
    let final = current;
    if (correction.trim()) {
      final = correction;
      const want = placeholders(english).join(" ");
      if (placeholders(final).join(" ") !== want) {
        errors.push(
          `${key}: correction must keep the placeholders ${want || "(none)"}`,
        );
        continue;
      }
      if (final !== current) {
        setKey(locale, key, final);
        changes.push({ key, from: current, to: final });
      }
    } else if (verdict === "fix") {
      errors.push(`${key}: verdict "fix" needs a correction`);
      continue;
    }
    next.keys[key] = fingerprint(english, final);
    accepted++;
  }
  next.keys = Object.fromEntries(
    Object.entries(next.keys).sort(([a], [b]) => (a < b ? -1 : 1)),
  );
  if (accepted) {
    next.reviews.push({ reviewer, date, accepted, corrected: changes.length });
  }
  return { locale, record: next, changes, accepted, errors };
}

/**
 * Markdown table for docs/dev/i18n-review.md. Built from the review records
 * only, so adding UI strings elsewhere never makes the document stale.
 */
export function statusTable(records) {
  const rows = records.map((record) => {
    const last = record.reviews[record.reviews.length - 1];
    const who = last
      ? [...new Set(record.reviews.map((r) => `@${r.reviewer}`))].join(", ")
      : "_none yet_";
    const when = last ? last.date : "_pending_";
    return `| ${record.locale} | ${who} | ${when} | ${Object.keys(record.keys).length} |`;
  });
  return [
    "| Locale | Reviewers | Last review | Keys recorded as reviewed |",
    "|---|---|---|---|",
    ...rows,
  ].join("\n");
}

/** Live counts (console only): reviewed / changed since / never reviewed. */
export function liveTable(entries) {
  return [
    "locale   reviewed  changed  new  total",
    ...entries.map(
      ({ locale, status: s }) =>
        `${locale.padEnd(8)} ${String(s.reviewed).padStart(8)} ${String(s.changed).padStart(8)} ${String(s.new).padStart(4)} ${String(s.total).padStart(6)}`,
    ),
  ].join("\n");
}

const START = "<!-- i18n-review-status -->";
const END = "<!-- /i18n-review-status -->";

export function writeStatusBlock(text, table) {
  const re = new RegExp(`${START}[\\s\\S]*?${END}`);
  if (!re.test(text)) throw new Error("i18n-review-status markers missing");
  return text.replace(re, `${START}\n${table}\n${END}`);
}

export function readStatusBlock(text) {
  const m = new RegExp(`${START}\\n([\\s\\S]*?)\\n${END}`).exec(text);
  return m ? m[1] : null;
}
