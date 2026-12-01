#!/usr/bin/env node
/**
 * CA-07: native-speaker review packets for the UI translations.
 *
 *   node scripts/i18n-review.mjs export --locale de [--out i18n-review-out] [--all]
 *   node scripts/i18n-review.mjs apply  --locale de --sheet returned.csv --reviewer <handle> [--date YYYY-MM-DD] [--dry-run]
 *   node scripts/i18n-review.mjs status [--write]
 *
 * `export` writes <out>/cc-switch-i18n-<locale>.csv and a README for the
 * reviewer. `apply` writes corrections into src/i18n/locales/<locale>.json
 * and records the reviewed keys in docs/dev/i18n-review/<locale>.json;
 * `status --write` refreshes the table in docs/dev/i18n-review.md.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  COLUMNS,
  DO_NOT_TRANSLATE,
  REVIEW_LOCALES,
  applySheet,
  buildSheet,
  emptyRecord,
  findContexts,
  flatten,
  liveTable,
  parseCsv,
  reviewStatus,
  statusTable,
  toCsv,
  writeStatusBlock,
} from "./lib/i18n-review.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const localeDir = path.join(root, "src/i18n/locales");
const recordDir = path.join(root, "docs/dev/i18n-review");
const statusDoc = path.join(root, "docs/dev/i18n-review.md");
const argv = process.argv.slice(2);
const opt = (n) => {
  const i = argv.indexOf(`--${n}`);
  return i >= 0 ? argv[i + 1] : undefined;
};
const readJson = (p) => JSON.parse(fs.readFileSync(p, "utf8"));
const localeFile = (l) => path.join(localeDir, `${l}.json`);
const recordFile = (l) => path.join(recordDir, `${l}.json`);
const loadRecord = (l) =>
  fs.existsSync(recordFile(l)) ? readJson(recordFile(l)) : emptyRecord(l);
const enFlat = () => flatten(readJson(localeFile("en")));

function requireLocale() {
  const locale = opt("locale");
  if (!locale || !fs.existsSync(localeFile(locale)) || locale === "en") {
    throw new Error(
      `--locale must be one of the translated locales (${REVIEW_LOCALES.join(", ")}, …)`,
    );
  }
  return locale;
}

function readme(locale, count) {
  return `# CC Switch — translation review (${locale})

Thank you for reviewing! The file \`cc-switch-i18n-${locale}.csv\` has ${count} interface strings.
Open it in any spreadsheet (Excel, Google Sheets, LibreOffice; UTF-8, comma-separated) and for each row:

| Column | You |
|---|---|
| key, english, translation | read only — do not edit |
| verdict | \`ok\` (translation is right), \`fix\` (put the better text in *correction*), \`question\` (unsure; explain in *comment*) — empty = not reviewed yet |
| correction | the corrected translation (only with \`fix\`) |
| comment | anything for the maintainers |
| flags | automatic hints: placeholders differ, same as English, much longer than English, changed since last review |
| context | where the string is used in the source (\`src/…:line\`) |

Rules:

* Keep placeholders exactly: \`{{name}}\` and tags like \`<0>…</0>\` must appear in the correction as in English.
* Do not translate product names: ${DO_NOT_TRANSLATE.join(", ")}.
* Use the terms the app already uses for the same thing (search the *translation* column), the informal or formal address the locale already uses, and the OS's own words for menus and settings.
* Partial reviews are fine — return the sheet with the rows you did; the rest stay pending.
* You can try strings in the app: Settings → General → Language.

Send the CSV back with the handle you want to be credited with (GitHub or other).
`;
}

switch (argv[0]) {
  case "export": {
    const locale = requireLocale();
    const out = path.resolve(opt("out") ?? "i18n-review-out");
    const rows = buildSheet({
      enFlat: enFlat(),
      trFlat: flatten(readJson(localeFile(locale))),
      record: loadRecord(locale),
      contexts: findContexts(path.join(root, "src"), root),
      all: argv.includes("--all"),
    });
    fs.mkdirSync(out, { recursive: true });
    fs.writeFileSync(
      path.join(out, `cc-switch-i18n-${locale}.csv`),
      toCsv(rows, COLUMNS),
    );
    fs.writeFileSync(
      path.join(out, `README-${locale}.md`),
      readme(locale, rows.length),
    );
    const flagged = rows.filter((r) => r.flags).length;
    console.log(`${locale}: ${rows.length} rows (${flagged} flagged) → ${out}`);
    break;
  }
  case "apply": {
    const locale = requireLocale();
    const sheet = opt("sheet");
    if (!sheet) throw new Error("--sheet <returned.csv> is required");
    const result = applySheet({
      rows: parseCsv(fs.readFileSync(sheet, "utf8")),
      enFlat: enFlat(),
      localeObj: readJson(localeFile(locale)),
      record: loadRecord(locale),
      reviewer: opt("reviewer"),
      date: opt("date") ?? new Date().toISOString().slice(0, 10),
    });
    for (const c of result.changes)
      console.log(
        `~ ${c.key}: ${JSON.stringify(c.from)} → ${JSON.stringify(c.to)}`,
      );
    for (const e of result.errors) console.error(`! ${e}`);
    console.log(
      `${locale}: ${result.accepted} keys reviewed, ${result.changes.length} corrected, ${result.errors.length} rows rejected`,
    );
    if (argv.includes("--dry-run")) break;
    fs.writeFileSync(
      localeFile(locale),
      JSON.stringify(result.locale, null, 2) + "\n",
    );
    fs.mkdirSync(recordDir, { recursive: true });
    fs.writeFileSync(
      recordFile(locale),
      JSON.stringify(result.record, null, 2) + "\n",
    );
    console.log(
      "Run `node scripts/i18n-review.mjs status --write` and `pnpm i18n:check`, then commit.",
    );
    if (result.errors.length) process.exitCode = 1;
    break;
  }
  case "status": {
    const en = enFlat();
    const records = REVIEW_LOCALES.map(loadRecord);
    console.log(
      liveTable(
        records.map((record) => ({
          locale: record.locale,
          status: reviewStatus(
            en,
            flatten(readJson(localeFile(record.locale))),
            record,
          ),
        })),
      ),
    );
    if (argv.includes("--write")) {
      const table = statusTable(records);
      fs.writeFileSync(
        statusDoc,
        writeStatusBlock(fs.readFileSync(statusDoc, "utf8"), table),
      );
      console.log(`updated ${path.relative(root, statusDoc)}`);
    }
    break;
  }
  default:
    console.error("usage: i18n-review.mjs export|apply|status");
    process.exit(2);
}
