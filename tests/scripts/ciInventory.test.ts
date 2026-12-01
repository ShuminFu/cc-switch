import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  INVENTORY,
  REQUIRED_CHECKS,
  checkInventory,
  ledgerTable,
  mergeContexts,
  readLedger,
  recordRun,
} from "../../scripts/lib/ci-inventory.mjs";
import { parseWorkflow, readWorkflows } from "../../scripts/lib/workflows.mjs";
import {
  crashIssueBody,
  INLINE_LIMIT,
  pickInput,
} from "../../scripts/lib/fuzz-issue.mjs";

const root = path.resolve(__dirname, "../..");
const workflows = readWorkflows(path.join(root, ".github/workflows"));
const ledgerPath = path.join(root, "docs/dev/ci-first-runs.md");

describe("CA-03 workflow reader", () => {
  it("reads jobs, needs, triggers and matrix legs", () => {
    const wf = parseWorkflow(
      [
        "name: X",
        "on:",
        "  pull_request:",
        "    paths:",
        '      - "src/**"',
        "  workflow_dispatch:",
        "jobs:",
        "  a:",
        "    name: Job A",
        "    runs-on: ubuntu-latest",
        "    strategy:",
        "      matrix:",
        "        include:",
        "          - os: windows-11-arm",
        "  b:",
        "    needs:",
        "      - a",
        "    if: always()",
      ].join("\n"),
    );
    expect(wf.name).toBe("X");
    expect(wf.triggers).toEqual(["pull_request", "workflow_dispatch"]);
    expect(wf.pullRequestPaths).toBe(true);
    expect(wf.jobs.a.name).toBe("Job A");
    expect(wf.jobs.a.matrixOs).toEqual(["windows-11-arm"]);
    expect(wf.jobs.b.needs).toEqual(["a"]);
    expect(wf.jobs.b.if).toBe("always()");
  });
});

describe("CA-03 dormant-job inventory", () => {
  it("matches the workflow files", () => {
    expect(checkInventory(workflows)).toEqual([]);
  });

  it("covers the wave-3 jobs and the ticket's list", () => {
    const ids = INVENTORY.map((i) => i.id);
    for (const id of [
      "keychain-linux",
      "rust-cross-arm64",
      "e2e-desktop",
      "fuzz",
      "jetbrains",
      "proxy-image-ci",
      "bench",
    ]) {
      expect(ids).toContain(id);
    }
  });

  it("Backend Checks needs keychain-linux", () => {
    expect(workflows["ci.yml"].jobs.backend.needs).toContain("keychain-linux");
  });

  it("flags a renamed or path-filtered required check", () => {
    const changed = structuredClone(workflows);
    changed["e2e-desktop.yml"].jobs.e2e.name = "Smoke";
    changed["e2e-desktop.yml"].pullRequestPaths = true;
    const problems = checkInventory(changed);
    expect(problems.join("\n")).toMatch(/job is named "Smoke"/);
    expect(problems.join("\n")).toMatch(/filters pull_request by path/);
    delete changed["fuzz.yml"];
    expect(checkInventory(changed).join("\n")).toMatch(/fuzz.yml not found/);
  });

  it("merges required contexts without dropping existing ones", () => {
    expect(mergeContexts(["Frontend Checks", "CodeQL"])).toEqual([
      "Frontend Checks",
      "CodeQL",
      ...REQUIRED_CHECKS.map((r) => r.context).filter(
        (c) => c !== "Frontend Checks",
      ),
    ]);
  });
});

describe("CA-03 first-run ledger", () => {
  const text = fs.readFileSync(ledgerPath, "utf8");

  it("is generated from the inventory", () => {
    expect(text).toContain(ledgerTable(readLedger(text)));
  });

  it("records a green run and reads it back", () => {
    const url = "https://github.com/acme/cc-switch/actions/runs/123";
    const updated = recordRun(text, "fuzz", url, "2026-12-01");
    expect(readLedger(updated).fuzz).toEqual({ url, date: "2026-12-01" });
    expect(() => recordRun(text, "nope", url, "2026-12-01")).toThrow(
      /unknown id/,
    );
    expect(() =>
      recordRun(text, "fuzz", "https://example.com/x", "2026-12-01"),
    ).toThrow(/not a GitHub Actions run URL/);
  });
});

describe("CA-03 fuzz crash issue", () => {
  it("prefers the minimized input and inlines it", () => {
    const files = [
      { name: "crash-aaa", bytes: Buffer.from("long crash input") },
      { name: "minimized-from-aaa", bytes: Buffer.from([0, 1, 2]) },
    ];
    expect(pickInput(files.map((f) => f.name))).toBe("minimized-from-aaa");
    const body = crashIssueBody({
      target: "sse",
      files,
      runUrl: "https://github.com/acme/cc-switch/actions/runs/1",
      sha: "abc",
    });
    expect(body).toContain("AAEC"); // base64 of 00 01 02
    expect(body).toContain("cargo +nightly fuzz run sse ../crash.bin");
  });

  it("links the artifact when the input is too large", () => {
    const body = crashIssueBody({
      target: "deeplink",
      files: [{ name: "oom-1", bytes: Buffer.alloc(INLINE_LIMIT + 1) }],
      runUrl: "u",
      sha: "s",
    });
    expect(body).toMatch(/Too large to inline/);
    expect(pickInput(["slow-unit-1", "notes.txt"])).toBe("slow-unit-1");
    expect(pickInput(["notes.txt"])).toBeNull();
  });
});
