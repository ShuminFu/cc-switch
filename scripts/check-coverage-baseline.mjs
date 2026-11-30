#!/usr/bin/env node
// NX-07: fail when frontend coverage drops more than MAX_DROP points below
// the baseline measured on main.
//
// Usage: node scripts/check-coverage-baseline.mjs <baseline.json> [current.json]
//   Both files are vitest `coverage-summary.json` (json-summary reporter).
//   current defaults to coverage/coverage-summary.json. A missing baseline
//   (first run, expired artifact) passes with a notice.
import { existsSync, readFileSync } from "node:fs";

export const MAX_DROP = 0.5;
export const METRICS = ["lines", "statements", "functions", "branches"];

/** Returns human-readable failures (empty = OK). */
export function compareCoverage(baseline, current, maxDrop = MAX_DROP) {
  const failures = [];
  for (const metric of METRICS) {
    const before = baseline?.total?.[metric]?.pct;
    const after = current?.total?.[metric]?.pct;
    if (typeof before !== "number" || typeof after !== "number") continue;
    const drop = Math.round((before - after) * 100) / 100;
    if (drop > maxDrop) {
      failures.push(
        `${metric}: ${after}% vs ${before}% on main (−${drop} points, max ${maxDrop})`,
      );
    }
  }
  return failures;
}

function main() {
  const [baselinePath, currentPath = "coverage/coverage-summary.json"] =
    process.argv.slice(2);
  if (!baselinePath || !existsSync(baselinePath)) {
    console.log("No coverage baseline from main yet; skipping the check.");
    return;
  }
  const baseline = JSON.parse(readFileSync(baselinePath, "utf8"));
  const current = JSON.parse(readFileSync(currentPath, "utf8"));
  const failures = compareCoverage(baseline, current);
  for (const metric of METRICS) {
    console.log(
      `${metric}: main ${baseline.total[metric].pct}% → PR ${current.total[metric].pct}%`,
    );
  }
  if (failures.length > 0) {
    console.error("Coverage dropped below main's baseline:");
    for (const f of failures) console.error(`  ${f}`);
    process.exit(1);
  }
}

if (import.meta.url === `file://${process.argv[1]}`) main();
