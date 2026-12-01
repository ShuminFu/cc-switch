#!/usr/bin/env node
/**
 * QA-07: fail when a bench exceeds its absolute budget.
 *
 * Reads criterion's `--output-format bencher` lines
 * (`test name ... bench:  1,234,567 ns/iter (+/- 89)`) from the file given
 * as the first argument and compares them with src-tauri/benches/budgets.json
 * (`{ "group/name": budget_ms }`). Benches without a budget are ignored; a
 * budget whose bench did not run is an error, so renames do not silently
 * drop a budget. The relative check (> 20 % slower than main) is done by
 * github-action-benchmark in bench.yml.
 *
 * Usage: node scripts/check-bench-budgets.mjs bench-output.txt
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const budgets = JSON.parse(
  fs.readFileSync(path.join(root, "src-tauri/benches/budgets.json"), "utf8"),
);
const output = fs.readFileSync(process.argv[2] ?? "bench-output.txt", "utf8");

const measured = new Map();
for (const match of output.matchAll(
  /^test (\S+) \.\.\. bench:\s+([\d,]+) ns\/iter/gm,
)) {
  measured.set(match[1], Number(match[2].replace(/,/g, "")) / 1e6);
}

let failed = false;
for (const [name, budgetMs] of Object.entries(budgets)) {
  if (name.startsWith("$")) continue;
  const ms = measured.get(name);
  if (ms === undefined) {
    console.error(`✗ ${name}: no result (budget ${budgetMs} ms)`);
    failed = true;
  } else if (ms > budgetMs) {
    console.error(`✗ ${name}: ${ms.toFixed(2)} ms > budget ${budgetMs} ms`);
    failed = true;
  } else {
    console.log(`✓ ${name}: ${ms.toFixed(2)} ms ≤ ${budgetMs} ms`);
  }
}
process.exit(failed ? 1 : 0);
