#!/usr/bin/env node
// INFRA-07: a feat/fix PR must add a line under CHANGELOG.md's [Unreleased]
// section, unless it carries the `no-changelog` label.
//
// Usage: node scripts/check-changelog.mjs <base-sha> [head-sha]
// Env:   PR_TITLE, PR_LABELS (comma separated)
import { execFileSync } from "node:child_process";

const [base, head = "HEAD"] = process.argv.slice(2);
if (!base) {
  console.error("usage: check-changelog.mjs <base-sha> [head-sha]");
  process.exit(2);
}

const title = process.env.PR_TITLE ?? "";
const labels = (process.env.PR_LABELS ?? "")
  .split(",")
  .map((l) => l.trim().toLowerCase())
  .filter(Boolean);

if (labels.includes("no-changelog")) {
  console.log("✓ `no-changelog` label present; skipping.");
  process.exit(0);
}

const kind = /^(feat|fix)(\(.+\))?!?:/i.exec(title)?.[1]?.toLowerCase();
const labelled = labels.some((l) =>
  ["feat", "fix", "feature", "bug"].includes(l),
);
if (!kind && !labelled) {
  console.log("✓ Not a feat/fix PR; no changelog entry required.");
  process.exit(0);
}

const git = (...args) => execFileSync("git", args, { encoding: "utf8" });

const changed = git("diff", "--name-only", `${base}...${head}`)
  .split("\n")
  .filter(Boolean);
if (!changed.includes("CHANGELOG.md")) {
  console.error(
    "✗ feat/fix PRs must add an entry under `## [Unreleased]` in CHANGELOG.md " +
      "(or add the `no-changelog` label).",
  );
  process.exit(1);
}

// The added lines must fall inside the [Unreleased] section of the new file.
const after = git("show", `${head}:CHANGELOG.md`).split("\n");
const start = after.findIndex((l) => /^## \[Unreleased\]/i.test(l));
if (start < 0) {
  console.error("✗ CHANGELOG.md has no `## [Unreleased]` section.");
  process.exit(1);
}
let end = after.findIndex((l, i) => i > start && /^## \[/.test(l));
if (end < 0) end = after.length;

const diff = git("diff", "-U0", `${base}...${head}`, "--", "CHANGELOG.md");
let added = 0;
for (const hunk of diff.matchAll(/^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@/gm)) {
  const first = Number(hunk[1]);
  const count = hunk[2] === undefined ? 1 : Number(hunk[2]);
  for (let line = first; line < first + count; line++) {
    const idx = line - 1;
    if (idx > start && idx < end && after[idx].trim()) added++;
  }
}

if (added === 0) {
  console.error(
    "✗ CHANGELOG.md changed, but nothing was added under `## [Unreleased]`.",
  );
  process.exit(1);
}
console.log(`✓ ${added} changelog line(s) added under [Unreleased].`);
