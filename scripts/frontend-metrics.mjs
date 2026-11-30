#!/usr/bin/env node
// Frontend coverage and bundle-size metrics for the PR report (CCS-805).
//
//   node scripts/frontend-metrics.mjs collect --out metrics.json
//       reads coverage/coverage-summary.json (`pnpm test:coverage`) and
//       dist/bundle-report.json (`pnpm build:renderer`).
//   node scripts/frontend-metrics.mjs report --head metrics.json \
//       [--base base/metrics.json] --out report.md
//       writes a Markdown table with the deltas against `main`.
//
// The startup JS budget itself is enforced by scripts/check-bundle-budget.mjs.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const MARKER = "<!-- cc-switch:frontend-metrics -->";
const COVERAGE_KEYS = ["lines", "statements", "functions", "branches"];

export function collect({ coverageSummary, bundleReport }) {
  const total = coverageSummary?.total ?? {};
  const coverage = Object.fromEntries(
    COVERAGE_KEYS.map((k) => [k, total[k]?.pct ?? null]),
  );
  const chunks = bundleReport?.chunks ?? [];
  return {
    coverage,
    bundle: {
      startupBytes: bundleReport?.startupBytes ?? null,
      initialBytes: bundleReport?.initialBytes ?? null,
      totalJsBytes: chunks.length
        ? chunks.reduce((sum, c) => sum + c.bytes, 0)
        : null,
      chunks: chunks.length || null,
    },
  };
}

const kb = (n) => `${(n / 1024).toFixed(1)} KB`;

function delta(head, base, { unit, precision = 2 }) {
  if (head == null) return "n/a";
  if (base == null) return "—";
  const d = head - base;
  if (Math.abs(d) < 10 ** -precision / 2) return "±0";
  const sign = d > 0 ? "+" : "−";
  const abs = Math.abs(d);
  return unit === "bytes"
    ? `${sign}${kb(abs)}`
    : `${sign}${abs.toFixed(precision)}${unit}`;
}

export function renderReport(head, base) {
  const rows = [];
  for (const k of COVERAGE_KEYS) {
    const h = head.coverage?.[k];
    const b = base?.coverage?.[k];
    rows.push([
      `Coverage: ${k}`,
      h == null ? "n/a" : `${h.toFixed(2)}%`,
      b == null ? "—" : `${b.toFixed(2)}%`,
      delta(h, b, { unit: " pp" }),
    ]);
  }
  const sizes = [
    ["startupBytes", "Startup JS (entry + locales)"],
    ["initialBytes", "Entry graph JS"],
    ["totalJsBytes", "All JS chunks"],
  ];
  for (const [key, label] of sizes) {
    const h = head.bundle?.[key];
    const b = base?.bundle?.[key];
    rows.push([
      label,
      h == null ? "n/a" : kb(h),
      b == null ? "—" : kb(b),
      delta(h, b, { unit: "bytes" }),
    ]);
  }
  const table = [
    "| Metric | This PR | main | Δ |",
    "| --- | ---: | ---: | ---: |",
    ...rows.map((r) => `| ${r.join(" | ")} |`),
  ].join("\n");
  const note = base
    ? ""
    : "\n\n_No metrics from `main` yet; deltas appear once `main` has a run._";
  return `${MARKER}\n### Frontend coverage and bundle size\n\n${table}${note}\n`;
}

function readJson(file) {
  return file && fs.existsSync(file) && fs.statSync(file).isFile()
    ? JSON.parse(fs.readFileSync(file, "utf8"))
    : null;
}

function parseArgs(argv) {
  const [command, ...rest] = argv;
  const args = { command };
  for (let i = 0; i < rest.length; i += 2) {
    args[rest[i].replace(/^--/, "")] = rest[i + 1];
  }
  return args;
}

function main() {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const args = parseArgs(process.argv.slice(2));
  if (args.command === "collect") {
    const metrics = collect({
      coverageSummary: readJson(
        path.join(root, "coverage", "coverage-summary.json"),
      ),
      bundleReport: readJson(path.join(root, "dist", "bundle-report.json")),
    });
    const text = JSON.stringify(metrics, null, 2) + "\n";
    if (args.out) fs.writeFileSync(args.out, text);
    process.stdout.write(text);
  } else if (args.command === "report") {
    const head = readJson(args.head);
    if (!head) throw new Error(`--head ${args.head} not found`);
    const report = renderReport(head, readJson(args.base));
    if (args.out) fs.writeFileSync(args.out, report);
    process.stdout.write(report);
  } else {
    throw new Error("usage: frontend-metrics.mjs collect|report …");
  }
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  try {
    main();
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  }
}
