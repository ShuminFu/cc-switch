#!/usr/bin/env node
// QA-01: ESLint warning ratchet.
//
//   node scripts/eslint-baseline.mjs           lint src/, fail on any error or
//                                              when a rule's warning count
//                                              exceeds .eslint-baseline.json
//   node scripts/eslint-baseline.mjs --update  rewrite the baseline with the
//                                              current counts (commit it when
//                                              counts go down)
import fs from "node:fs";
import path from "node:path";
import url from "node:url";
import { ESLint } from "eslint";

const root = path.resolve(path.dirname(url.fileURLToPath(import.meta.url)), "..");
const baselinePath = path.join(root, ".eslint-baseline.json");

/** Compare per-rule counts; returns human-readable regressions. */
export function compare(baseline, current) {
  const regressions = [];
  for (const [rule, count] of Object.entries(current)) {
    const allowed = baseline[rule] ?? 0;
    if (count > allowed) regressions.push(`${rule}: ${count} (baseline ${allowed})`);
  }
  return regressions;
}

async function main() {
  const update = process.argv.includes("--update");
  const eslint = new ESLint({ cwd: root });
  const results = await eslint.lintFiles(["src"]);
  const formatter = await eslint.loadFormatter("stylish");
  const output = await formatter.format(results);
  if (output) console.log(output);

  const errors = results.reduce((n, r) => n + r.errorCount + r.fatalErrorCount, 0);
  const counts = {};
  for (const r of results) {
    for (const m of r.messages) {
      if (m.severity !== 1) continue;
      const rule = m.ruleId ?? "(no rule)";
      counts[rule] = (counts[rule] ?? 0) + 1;
    }
  }
  const sorted = Object.fromEntries(Object.entries(counts).sort(([a], [b]) => a.localeCompare(b)));

  if (errors > 0) {
    console.error(`eslint: ${errors} error(s)`);
    process.exit(1);
  }
  if (update) {
    fs.writeFileSync(baselinePath, JSON.stringify(sorted, null, 2) + "\n");
    console.log(`eslint baseline updated: ${JSON.stringify(sorted)}`);
    return;
  }
  const baseline = JSON.parse(fs.readFileSync(baselinePath, "utf8"));
  const regressions = compare(baseline, sorted);
  if (regressions.length) {
    console.error("eslint warnings grew past .eslint-baseline.json:\n  " + regressions.join("\n  "));
    process.exit(1);
  }
  const improved = Object.entries(baseline).filter(([rule, n]) => (sorted[rule] ?? 0) < n);
  if (improved.length) {
    console.log(
      "eslint: fewer warnings than the baseline (" +
        improved.map(([r, n]) => `${r} ${n} → ${sorted[r] ?? 0}`).join(", ") +
        "); run `pnpm lint:baseline` and commit .eslint-baseline.json to lock it in",
    );
  }
  console.log("eslint baseline ok");
}

if (process.argv[1] && path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)) {
  await main();
}
