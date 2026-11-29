#!/usr/bin/env node
/**
 * Bundle size budget (INFRA-06).
 *
 * Reports the gzipped size of every JS chunk in dist/assets and fails when the
 * largest (entry) chunk or the total exceeds the budget. Run after
 * `pnpm build:renderer`. Budgets start slightly above today's size; lower them
 * as code splitting (PERF-01) lands.
 */
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

const BUDGET_MAIN_GZIP_KB = Number(process.env.BUDGET_MAIN_GZIP_KB ?? 900);
const BUDGET_TOTAL_GZIP_KB = Number(process.env.BUDGET_TOTAL_GZIP_KB ?? 1400);

const assets = path.resolve("dist/assets");
if (!fs.existsSync(assets)) {
  console.error("dist/assets not found — run `pnpm build:renderer` first");
  process.exit(2);
}

const rows = fs
  .readdirSync(assets)
  .filter((f) => f.endsWith(".js"))
  .map((f) => {
    const buf = fs.readFileSync(path.join(assets, f));
    return {
      file: f,
      raw: buf.length,
      gzip: zlib.gzipSync(buf, { level: 9 }).length,
    };
  })
  .sort((a, b) => b.gzip - a.gzip);

const kb = (n) => (n / 1024).toFixed(1);
for (const r of rows)
  console.log(
    `${kb(r.gzip).padStart(8)} KB gz  ${kb(r.raw).padStart(9)} KB  ${r.file}`,
  );
const total = rows.reduce((s, r) => s + r.gzip, 0);
const main = rows[0]?.gzip ?? 0;
console.log(
  `\nlargest chunk: ${kb(main)} KB gz (budget ${BUDGET_MAIN_GZIP_KB} KB)`,
);
console.log(
  `total JS:      ${kb(total)} KB gz (budget ${BUDGET_TOTAL_GZIP_KB} KB)`,
);

let failed = false;
if (main / 1024 > BUDGET_MAIN_GZIP_KB) {
  console.error("✗ largest chunk exceeds budget");
  failed = true;
}
if (total / 1024 > BUDGET_TOTAL_GZIP_KB) {
  console.error("✗ total JS exceeds budget");
  failed = true;
}
process.exit(failed ? 1 : 0);
