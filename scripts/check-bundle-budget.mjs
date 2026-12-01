#!/usr/bin/env node
// CCS-529: fail when the JavaScript needed before first paint (entry chunk
// and its static imports, plus the largest single locale: since CCS-1101
// English is no longer preloaded as a fallback) exceeds the budget. Reads
// dist/bundle-report.json written by scripts/bundle-report-plugin.ts during
// `pnpm build:renderer`.
//
// CCS-1104: also fail when a module that was moved out of the startup
// bundle returns to an initial chunk. FORBIDDEN_IN_INITIAL is the default
// list; `--forbid <module id or prefix>` (repeatable) adds to it.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const BUDGET_BYTES = 1.2 * 1024 * 1024;

/**
 * Module ids (or `dir/` prefixes) that must stay out of the startup chunks,
 * as bundle-report.json's `initialModules` spells them.
 */
export const FORBIDDEN_IN_INITIAL = [
  // CCS-1104
  "src/config/hermesProviderPresets.ts",
  "src/icons/extracted/metadata.ts",
  "src/icons/extracted/index.ts",
  "cmdk/",
  "src/components/DeepLinkImportDialog.tsx",
  "src/components/UsageFooter.tsx",
  "src/components/SubscriptionQuotaFooter.tsx",
  "src/components/CopilotQuotaFooter.tsx",
  "src/components/CodexOauthQuotaFooter.tsx",
  // CCS-1102: LazyMotion with domAnimation only.
  "framer-motion/dist/es/projection/node/create-projection-node.mjs",
  "framer-motion/dist/es/gestures/drag/",
];

/** Forbidden patterns matched by the report's initial modules. */
export function forbiddenInitialModules(initialModules, forbidden) {
  return forbidden.flatMap((pattern) =>
    initialModules
      .filter((id) =>
        pattern.endsWith("/") ? id.startsWith(pattern) : id === pattern,
      )
      .map((id) => ({ pattern, id })),
  );
}

/** `--forbid a --forbid b` → ["a", "b"]. */
export function parseForbidArgs(argv) {
  const out = [];
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--forbid" && argv[i + 1]) out.push(argv[++i]);
    else if (argv[i].startsWith("--forbid=")) out.push(argv[i].slice(9));
  }
  return out;
}

const mb = (n) => `${(n / 1024 / 1024).toFixed(2)} MB`;

function main() {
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
  let failed = false;

  const used = report.startupBytes ?? report.initialBytes;
  console.log(
    `Startup JS ${mb(used)} (entry graph ${mb(report.initialBytes)} + largest locale${report.largestLocale ? ` ${report.largestLocale}` : ""}), budget ${mb(BUDGET_BYTES)}`,
  );
  if (used > BUDGET_BYTES) {
    failed = true;
    console.error("Startup JavaScript is over budget. Largest startup chunks:");
    for (const c of report.chunks.filter((c) => c.initial).slice(0, 5)) {
      console.error(`  ${c.file} ${mb(c.bytes)}`);
      for (const m of c.topModules.slice(0, 8)) {
        console.error(`    ${(m.bytes / 1024).toFixed(0)} KB ${m.id}`);
      }
    }
  }

  if (!Array.isArray(report.initialModules)) {
    failed = true;
    console.error(
      "bundle-report.json has no initialModules; rebuild with pnpm build:renderer.",
    );
  } else {
    const forbidden = [
      ...FORBIDDEN_IN_INITIAL,
      ...parseForbidArgs(process.argv.slice(2)),
    ];
    const hits = forbiddenInitialModules(report.initialModules, forbidden);
    if (hits.length > 0) {
      failed = true;
      console.error(
        "Modules that must be lazily loaded are back in the startup bundle:",
      );
      for (const { pattern, id } of hits) {
        console.error(`  ${id}${id === pattern ? "" : ` (${pattern})`}`);
      }
    }
  }

  if (failed) process.exit(1);
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main();
}
