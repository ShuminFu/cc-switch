import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { VIEW_IDS } from "@/components/app/views";
import {
  evaluateResults,
  expandChecks,
  issueDraft,
  parseResults,
  renderChecklist,
  resultsRow,
  resultsTemplate,
  updateResultsTable,
  type ScreenReaderScript,
} from "../../scripts/lib/a11y-manual.mjs";

const root = path.resolve(__dirname, "../..");
const script = JSON.parse(
  fs.readFileSync(
    path.join(root, "docs/dev/screen-reader/script.json"),
    "utf8",
  ),
) as ScreenReaderScript;
const accessibilityDoc = fs.readFileSync(
  path.join(root, "docs/dev/accessibility.md"),
  "utf8",
);

/** Fill a template: every row passes, except the given failures. */
function filled(
  os: string,
  failures: Record<string, [string, string]> = {},
): string {
  const rows = parseResults(resultsTemplate(script, os));
  for (const r of rows) {
    const f = failures[r.id];
    r.result = f ? "fail" : r.id.startsWith("hermes.") ? "na" : "pass";
    if (f) [r.severity, r.notes] = f;
  }
  const head = Object.keys(rows[0]);
  const esc = (v: string) => `"${String(v).replace(/"/g, '""')}"`;
  return [
    head.join(","),
    ...rows.map((r) => head.map((h) => esc(r[h])).join(",")),
  ].join("\n");
}

describe("CA-08 screen-reader script coverage", () => {
  it("covers every app view", () => {
    const covered = new Set(script.screens.flatMap((s) => s.views));
    for (const view of VIEW_IDS) expect(covered, view).toContain(view);
  });

  it("covers every flow of the manual checklist in accessibility.md", () => {
    const flows = [
      ...accessibilityDoc.matchAll(/^- \[ \] \*\*([^*]+)\*\*/gm),
    ].map((m) => m[1]);
    expect(flows.length).toBeGreaterThanOrEqual(8);
    const scripted = new Set(
      expandChecks(script, "macos").flatMap((c) => (c.flow ? [c.flow] : [])),
    );
    for (const flow of flows) expect(scripted, flow).toContain(flow);
  });

  it("has unique check ids and fills in the reader's keys", () => {
    for (const os of ["macos", "windows"]) {
      const ids = expandChecks(script, os).map((c) => c.id);
      expect(new Set(ids).size).toBe(ids.length);
    }
    expect(renderChecklist(script, "macos")).toContain("VO+U");
    expect(renderChecklist(script, "windows")).toContain("NVDA+F7");
    expect(renderChecklist(script, "windows")).not.toContain("{list}");
    expect(() => expandChecks(script, "linux")).toThrow(/os must be/);
  });
});

describe("CA-08 recording results", () => {
  it("rejects incomplete sheets", () => {
    const rows = parseResults(resultsTemplate(script, "macos"));
    rows[0].result = "fail";
    rows.push({ id: "bogus.check", result: "pass" });
    const { errors } = evaluateResults(rows, script, "macos");
    expect(errors[0]).toMatch(/needs a severity/);
    expect(errors.some((e) => /result must be pass, fail or na/.test(e))).toBe(
      true,
    );
    expect(errors.at(-1)).toBe("bogus.check: not a check of this script");
    expect(() => parseResults("a,b\n1,2\n")).toThrow(/no "id" column/);
  });

  it("summarises findings, drafts issues and updates the Results row", () => {
    const sheet = filled("windows", {
      "providers.switch": ["serious", "Status dot is read as 'graphic'"],
      "settings.tabs": ["minor", "Position not announced"],
    });
    const { errors, summary, findings } = evaluateResults(
      parseResults(sheet),
      script,
      "windows",
    );
    expect(errors).toEqual([]);
    expect(summary.fail).toBe(2);
    expect(summary.na).toBeGreaterThan(0);
    expect(findings.map((f) => f.severity)).toEqual(["serious", "minor"]);

    const draft = issueDraft(findings[0], {
      os: "windows",
      readerName: "NVDA",
      version: "3.18.0",
      tester: "sam",
    });
    expect(draft.title).toBe("a11y (NVDA): Provider list — providers.switch");
    expect(draft.labels).toContain("a11y:serious");
    expect(draft.body).toContain("Status dot is read as 'graphic'");

    const row = resultsRow({
      os: "windows",
      readerName: "NVDA",
      date: "2026-12-01",
      version: "3.18.0",
      tester: "sam",
      summary,
      findings,
      issueRefs: ["#101"],
    });
    expect(row).toMatch(
      /^\| 2026-12-01 \| 3\.18\.0 \| Windows \| NVDA \(@sam\) \|/,
    );
    expect(row).toContain("1 serious, 1 minor");
    expect(row).toContain("**1 serious or critical finding(s) open**");
    const updated = updateResultsTable(accessibilityDoc, "windows", row);
    expect(updated).toContain(row);
    expect(updated).toContain("| _pending_ | | macOS | VoiceOver |");
    expect(updated.split("\n")).toHaveLength(
      accessibilityDoc.split("\n").length,
    );
  });
});
