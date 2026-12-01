#!/usr/bin/env node
/**
 * CA-03: first green runs of the dormant CI jobs, then required checks.
 *
 *   node scripts/ci-first-runs.mjs plan                  # what to start, in order, and what is still pending
 *   node scripts/ci-first-runs.mjs check                 # inventory vs. workflow files (also a unit test)
 *   node scripts/ci-first-runs.mjs record <id> <run-url> [--date YYYY-MM-DD]
 *   node scripts/ci-first-runs.mjs protect --repo owner/name [--apply]
 *
 * `record` writes the run into docs/dev/ci-first-runs.md. `protect` reads the
 * current required checks of `main` with `gh api`, adds "Frontend Checks",
 * "Backend Checks" and "Desktop E2E", and prints (or with --apply, sends)
 * the PATCH; it never removes a check or touches other protection settings.
 */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  INVENTORY,
  REQUIRED_CHECKS,
  checkInventory,
  mergeContexts,
  readLedger,
  recordRun,
} from "./lib/ci-inventory.mjs";
import { readWorkflows } from "./lib/workflows.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const LEDGER = path.join(root, "docs/dev/ci-first-runs.md");
const argv = process.argv.slice(2);
const opt = (n) => {
  const i = argv.indexOf(`--${n}`);
  return i >= 0 ? argv[i + 1] : undefined;
};

switch (argv[0]) {
  case "check": {
    const problems = checkInventory(
      readWorkflows(path.join(root, ".github/workflows")),
    );
    for (const p of problems) console.error(`- ${p}`);
    console.log(problems.length ? "inventory: FAIL" : "inventory: ok");
    process.exit(problems.length ? 1 : 0);
    break;
  }
  case "plan": {
    const runs = readLedger(fs.readFileSync(LEDGER, "utf8"));
    for (const item of INVENTORY) {
      const done = runs[item.id];
      console.log(
        `${done ? "[x]" : "[ ]"} ${item.id} (${item.ticket}) — ${item.what}`,
      );
      console.log(
        done ? `      green: ${done.url}` : `      start: ${item.run}`,
      );
    }
    const pending = INVENTORY.filter((i) => !runs[i.id]).length;
    console.log(
      `\n${pending} of ${INVENTORY.length} still need a first green run.`,
    );
    console.log(
      "Record each with: node scripts/ci-first-runs.mjs record <id> <run-url>",
    );
    break;
  }
  case "record": {
    const [, id, url] = argv;
    const date = opt("date") ?? new Date().toISOString().slice(0, 10);
    fs.writeFileSync(
      LEDGER,
      recordRun(fs.readFileSync(LEDGER, "utf8"), id, url, date),
    );
    console.log(`recorded ${id}: ${url}`);
    break;
  }
  case "protect": {
    const repo = opt("repo");
    if (!repo) throw new Error("--repo owner/name is required");
    const endpoint = `repos/${repo}/branches/main/protection/required_status_checks`;
    let current = { strict: false, contexts: [] };
    try {
      current = JSON.parse(
        execFileSync("gh", ["api", endpoint], { encoding: "utf8" }),
      );
    } catch {
      console.error(
        `could not read ${endpoint} (no protection yet, or gh not logged in); starting empty`,
      );
    }
    const contexts = mergeContexts(current.contexts ?? [], REQUIRED_CHECKS);
    const body = JSON.stringify({ strict: Boolean(current.strict), contexts });
    const cmd = ["api", "-X", "PATCH", endpoint, "--input", "-"];
    console.log(`gh ${cmd.join(" ")} <<< '${body}'`);
    if (argv.includes("--apply")) {
      execFileSync("gh", cmd, {
        input: body,
        stdio: ["pipe", "inherit", "inherit"],
      });
      console.log("required checks updated");
    } else {
      console.log("(dry run; add --apply to send it)");
    }
    break;
  }
  default:
    console.error("usage: ci-first-runs.mjs plan|check|record|protect");
    process.exit(2);
}
