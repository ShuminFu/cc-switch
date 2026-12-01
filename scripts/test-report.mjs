#!/usr/bin/env node
// QA-12: summarise a JUnit report (cargo-nextest or vitest) as Markdown for
// the CI job summary: test count, suite time, the slowest tests and every
// test that only passed on a retry (flaky).
//
//   node scripts/test-report.mjs <junit.xml> [--title "Backend tests"] [--top 10]
//
// Never fails the build: a missing report prints a note and exits 0, so the
// step can run with `if: always()` after a failed test step.
import fs from "node:fs";
import path from "node:path";
import url from "node:url";

function arg(name, fallback) {
  const i = process.argv.indexOf(name);
  return i > 0 ? process.argv[i + 1] : fallback;
}

function attr(tag, name) {
  const m = tag.match(new RegExp(`\\s${name}="([^"]*)"`));
  return m ? m[1] : undefined;
}

function unescape(s = "") {
  return s
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&amp;/g, "&");
}

/** Parse the testcases of a JUnit document. */
export function parseJunit(xml) {
  const cases = [];
  const re = /<testcase\b([^>]*?)(\/>|>([\s\S]*?)<\/testcase>)/g;
  for (const m of xml.matchAll(re)) {
    const head = `<testcase${m[1]}>`;
    const inner = m[3] ?? "";
    cases.push({
      name: unescape(attr(head, "name")),
      classname: unescape(attr(head, "classname") ?? ""),
      time: Number(attr(head, "time") ?? 0),
      failed: /<(failure|error)\b/.test(inner),
      flaky: /<flaky(Failure|Error)\b/.test(inner),
      skipped: /<skipped\b/.test(inner),
    });
  }
  return cases;
}

export function summarize(cases, { title = "Tests", top = 10 } = {}) {
  const total = cases.reduce((s, c) => s + c.time, 0);
  const failed = cases.filter((c) => c.failed);
  const flaky = cases.filter((c) => c.flaky && !c.failed);
  const slowest = [...cases].sort((a, b) => b.time - a.time).slice(0, top);
  const label = (c) => `\`${c.classname ? `${c.classname}::` : ""}${c.name}\``;
  const lines = [
    `### ${title}`,
    "",
    `${cases.length} tests, ${failed.length} failed, ${flaky.length} flaky, ` +
      `${cases.filter((c) => c.skipped).length} skipped; ` +
      `summed test time ${total.toFixed(1)} s.`,
    "",
  ];
  if (flaky.length) {
    lines.push("**Flaky (passed on retry):**", "");
    for (const c of flaky) lines.push(`- ${label(c)}`);
    lines.push("");
  }
  if (failed.length) {
    lines.push("**Failed:**", "");
    for (const c of failed) lines.push(`- ${label(c)}`);
    lines.push("");
  }
  lines.push(`| Slowest ${slowest.length} | s |`, "|---|---:|");
  for (const c of slowest) lines.push(`| ${label(c)} | ${c.time.toFixed(2)} |`);
  lines.push("");
  return lines.join("\n");
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)
) {
  const file = process.argv[2];
  const title = arg("--title", "Tests");
  if (!file || !fs.existsSync(file) || !fs.statSync(file).isFile()) {
    console.log(
      `### ${title}\n\nNo JUnit report at \`${file}\` (the test step did not get that far).\n`,
    );
  } else {
    const cases = parseJunit(fs.readFileSync(file, "utf8"));
    console.log(summarize(cases, { title, top: Number(arg("--top", 10)) }));
  }
}
