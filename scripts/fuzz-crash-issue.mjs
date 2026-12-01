#!/usr/bin/env node
/**
 * CA-03: write the issue for a fuzz crash (used by .github/workflows/fuzz.yml).
 *
 *   node scripts/fuzz-crash-issue.mjs --target sse --artifacts src-tauri/fuzz/artifacts/sse \
 *     --run-url URL --sha SHA --out issue.md
 *
 * Prints the issue title; exits 3 when there is no crash file.
 */
import fs from "node:fs";
import {
  crashIssueBody,
  issueTitle,
  pickInput,
  readArtifacts,
} from "./lib/fuzz-issue.mjs";

const arg = (n) => {
  const i = process.argv.indexOf(`--${n}`);
  return i > 0 ? process.argv[i + 1] : undefined;
};
const target = arg("target");
const files = readArtifacts(arg("artifacts") ?? "");
if (!target || !pickInput(files.map((f) => f.name))) {
  console.error("no crash input found");
  process.exit(3);
}
fs.writeFileSync(
  arg("out") ?? "issue.md",
  crashIssueBody({
    target,
    files,
    runUrl: arg("run-url") ?? "(local)",
    sha: arg("sha") ?? "(unknown)",
  }),
);
console.log(issueTitle(target));
