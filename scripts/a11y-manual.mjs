#!/usr/bin/env node
/**
 * CA-08: manual screen-reader pass.
 *
 *   node scripts/a11y-manual.mjs checklist --os macos|windows [--out FILE.md]
 *   node scripts/a11y-manual.mjs template  --os macos|windows [--out FILE.csv]
 *   node scripts/a11y-manual.mjs record --os macos --results FILE.csv --tester <handle> --version 3.18.0 \
 *     [--date YYYY-MM-DD] [--issues-dir DIR] [--issue-refs "#101,#102"] [--dry-run]
 *
 * `record` validates the sheet (every check has pass/fail/na; failures have a
 * severity and notes), writes one issue draft per finding to --issues-dir
 * (file with `gh issue create --title … --body-file …`), and replaces the
 * OS's row in the Results table of docs/dev/accessibility.md.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  evaluateResults,
  issueDraft,
  parseResults,
  renderChecklist,
  resultsRow,
  resultsTemplate,
  updateResultsTable,
} from "./lib/a11y-manual.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const script = JSON.parse(
  fs.readFileSync(
    path.join(root, "docs/dev/screen-reader/script.json"),
    "utf8",
  ),
);
const doc = path.join(root, "docs/dev/accessibility.md");
const argv = process.argv.slice(2);
const opt = (n) => {
  const i = argv.indexOf(`--${n}`);
  return i >= 0 ? argv[i + 1] : undefined;
};
const os = opt("os");
const emit = (text) => {
  if (opt("out")) {
    fs.writeFileSync(opt("out"), text);
    console.log(`wrote ${opt("out")}`);
  } else process.stdout.write(text);
};

switch (argv[0]) {
  case "checklist":
    emit(renderChecklist(script, os));
    break;
  case "template":
    emit(resultsTemplate(script, os));
    break;
  case "record": {
    const tester = opt("tester");
    const version = opt("version");
    if (!/^[\w.-]+$/.test(tester ?? ""))
      throw new Error("--tester <handle> is required");
    if (!/^\d+\.\d+\.\d+/.test(version ?? ""))
      throw new Error("--version x.y.z is required");
    const date = opt("date") ?? new Date().toISOString().slice(0, 10);
    const rows = parseResults(fs.readFileSync(opt("results"), "utf8"));
    const { errors, summary, findings } = evaluateResults(rows, script, os);
    if (errors.length) {
      for (const e of errors) console.error(`! ${e}`);
      console.error(
        `${errors.length} problem(s) in the sheet; nothing recorded.`,
      );
      process.exit(1);
    }
    const readerName = script.readers[os].name;
    const issuesDir = opt("issues-dir");
    findings.forEach((f, i) => {
      const draft = issueDraft(f, { os, readerName, version, tester });
      console.log(`finding ${i + 1}: [${f.severity}] ${draft.title}`);
      if (issuesDir && !argv.includes("--dry-run")) {
        fs.mkdirSync(issuesDir, { recursive: true });
        const file = path.join(
          issuesDir,
          `${os}-${String(i + 1).padStart(2, "0")}.md`,
        );
        fs.writeFileSync(file, draft.body + "\n");
        console.log(
          `  gh issue create --title ${JSON.stringify(draft.title)} --label ${draft.labels.join(",")} --body-file ${file}`,
        );
      }
    });
    const issueRefs = (opt("issue-refs") ?? "")
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    const row = resultsRow({
      os,
      readerName,
      date,
      version,
      tester,
      summary,
      findings,
      issueRefs,
    });
    console.log(row);
    if (!argv.includes("--dry-run")) {
      fs.writeFileSync(
        doc,
        updateResultsTable(fs.readFileSync(doc, "utf8"), os, row),
      );
      console.log("updated docs/dev/accessibility.md");
    }
    break;
  }
  default:
    console.error(
      "usage: a11y-manual.mjs checklist|template|record --os macos|windows",
    );
    process.exit(2);
}
