#!/usr/bin/env node
// CCS-529: fail when the JavaScript needed before first paint (entry chunk
// and its static imports, plus the English fallback and the largest other
// locale) exceeds the budget. Reads dist/bundle-report.json written by
// scripts/bundle-report-plugin.ts during `pnpm build:renderer`.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const BUDGET_BYTES = 1.2 * 1024 * 1024;
// CHECK_ROOT points the check at a fixture tree (tests/scripts, CCS-1420).
const root = process.env.CHECK_ROOT
  ? path.resolve(process.env.CHECK_ROOT)
  : path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const reportPath = path.join(root, "dist", "bundle-report.json");

if (!fs.existsSync(reportPath)) {
  console.error(`${reportPath} not found; run pnpm build:renderer first.`);
  process.exit(1);
}
const report = JSON.parse(fs.readFileSync(reportPath, "utf8"));
const mb = (n) => `${(n / 1024 / 1024).toFixed(2)} MB`;
const used = report.startupBytes ?? report.initialBytes;
console.log(
  `Startup JS ${mb(used)} (entry graph ${mb(report.initialBytes)}), budget ${mb(BUDGET_BYTES)}`,
);
if (used > BUDGET_BYTES) {
  console.error("Startup JavaScript is over budget. Largest startup chunks:");
  for (const c of report.chunks.filter((c) => c.initial).slice(0, 5)) {
    console.error(`  ${c.file} ${mb(c.bytes)}`);
    for (const m of c.topModules.slice(0, 8)) {
      console.error(`    ${(m.bytes / 1024).toFixed(0)} KB ${m.id}`);
    }
  }
  process.exit(1);
}
