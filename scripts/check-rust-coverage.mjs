#!/usr/bin/env node
// QA-01: Rust line coverage report and gate.
//
// Usage: node scripts/check-rust-coverage.mjs <current.json> [baseline.json]
//   Both files are `cargo llvm-cov report --json --summary-only` output.
//   Writes a Markdown table to $GITHUB_STEP_SUMMARY (when set) and fails when
//   - line coverage is below RUST_LINE_FLOOR (measured baseline minus a small
//     margin; raise it as coverage grows), or
//   - a metric is more than MAX_DROP points below the baseline from main
//     (same rule as the frontend, scripts/check-coverage-baseline.mjs).
//   A missing baseline (first run, expired artifact) skips the second check.
import { appendFileSync, existsSync, readFileSync } from "node:fs";
import { compareCoverage } from "./check-coverage-baseline.mjs";

/**
 * Absolute floor for Rust line coverage. Not measured yet (the instrumented
 * build did not fit the dev container's disk): set it to the first value
 * the `rust-test` job reports on main minus one point. Until then the
 * relative check against main's stored summary is the gate.
 */
export const RUST_LINE_FLOOR = 0;

/** llvm-cov JSON summary → the `{ total: { metric: { pct, covered, total } } }` shape. */
export function toSummary(llvmCov) {
  const totals = llvmCov?.data?.[0]?.totals ?? {};
  const pick = (m) =>
    m && typeof m.percent === "number"
      ? {
          pct: Math.round(m.percent * 100) / 100,
          covered: m.covered,
          total: m.count,
        }
      : undefined;
  return {
    total: {
      lines: pick(totals.lines),
      functions: pick(totals.functions),
      regions: pick(totals.regions),
    },
  };
}

/** Failures of the absolute floor (empty = OK). */
export function checkFloor(summary, floor = RUST_LINE_FLOOR) {
  const pct = summary.total.lines?.pct;
  if (typeof pct !== "number") return ["no line coverage in the report"];
  return pct < floor ? [`lines: ${pct}% is below the floor of ${floor}%`] : [];
}

export function markdown(summary, baseline) {
  const rows = ["lines", "functions", "regions"]
    .filter((k) => summary.total[k])
    .map((k) => {
      const t = summary.total[k];
      const main = baseline?.total?.[k]?.pct;
      return `| ${k} | ${t.pct}% | ${t.covered}/${t.total} | ${typeof main === "number" ? `${main}%` : "—"} |`;
    });
  return [
    "### Rust coverage",
    "",
    "| metric | % | covered | main |",
    "|---|---|---|---|",
    ...rows,
    "",
  ].join("\n");
}

function main() {
  const [currentPath, baselinePath] = process.argv.slice(2);
  if (!currentPath) {
    console.error(
      "usage: check-rust-coverage.mjs <current.json> [baseline.json]",
    );
    process.exit(2);
  }
  const current = toSummary(JSON.parse(readFileSync(currentPath, "utf8")));
  const baseline =
    baselinePath && existsSync(baselinePath)
      ? toSummary(JSON.parse(readFileSync(baselinePath, "utf8")))
      : null;
  const table = markdown(current, baseline);
  console.log(table);
  if (process.env.GITHUB_STEP_SUMMARY)
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${table}\n`);
  if (!baseline)
    console.log(
      "No Rust coverage baseline from main yet; skipping the drop check.",
    );
  const failures = [
    ...checkFloor(current),
    ...(baseline ? compareCoverage(baseline, current) : []),
  ];
  if (failures.length > 0) {
    console.error("Rust coverage gate failed:");
    for (const f of failures) console.error(`  ${f}`);
    process.exit(1);
  }
}

if (import.meta.url === `file://${process.argv[1]}`) main();
