#!/usr/bin/env node
// PERF-01: guard the JS loaded before first render (entry chunk + its static
// imports + the largest locale, which is fetched before the app renders).
// Baseline before code-splitting: 3,580 KB. Ticket AC: at least -40 %.
import fs from "node:fs";
import path from "node:path";

const BASELINE_KB = 3580;
// PERF-12: the 135 KB icon index left the initial bundle (it was 1,422 KB
// before). The size since then is printed by every run (`initial JS: ...`)
// and recorded in the CI log; it moves with each release, so it is not
// repeated here. The limit sits just below the pre-PERF-12 size, so the
// icon payload cannot creep back into the entry chunk.
const LIMIT_KB = 1420;
const dist = path.resolve("dist");
const html = fs.readFileSync(path.join(dist, "index.html"), "utf8");
const initial = [
  ...html.matchAll(/<script[^>]+src="\.\/(assets\/[^"]+\.js)"/g),
  ...html.matchAll(
    /<link rel="modulepreload"[^>]+href="\.\/(assets\/[^"]+\.js)"/g,
  ),
].map((m) => m[1]);
const assets = fs.readdirSync(path.join(dist, "assets"));
const localeSizes = assets
  .filter((f) => /^(zh|zh-TW|ja)-[\w-]+\.js$/.test(f))
  .map((f) => fs.statSync(path.join(dist, "assets", f)).size);
const entryBytes = initial.reduce(
  (sum, f) => sum + fs.statSync(path.join(dist, f)).size,
  0,
);
const totalKb = Math.round((entryBytes + Math.max(0, ...localeSizes)) / 1024);
const change = (((totalKb - BASELINE_KB) / BASELINE_KB) * 100).toFixed(1);
console.log(
  `initial JS: ${totalKb} KB (${initial.length} chunk(s) + largest locale), ${change}% vs ${BASELINE_KB} KB baseline, limit ${LIMIT_KB} KB`,
);
if (totalKb > LIMIT_KB) {
  console.error("Initial JS bundle exceeds the PERF-01 budget.");
  process.exit(1);
}
