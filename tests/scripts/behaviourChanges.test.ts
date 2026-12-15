import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

// CCS-024: every flipped default has a release note and a named rollback, and
// the release checklist reviews the page before each (pre-)release.
const read = (rel: string) =>
  fs.readFileSync(path.resolve(__dirname, "../..", rel), "utf8");
const PAGE = read("docs/release/behaviour-changes.md");

function tableRows(markdown: string): string[][] {
  return markdown
    .split("\n")
    .filter((line) => line.startsWith("| ") && !line.startsWith("| ---"))
    .slice(1) // header
    .map((line) =>
      line
        .slice(1, -1)
        .split(" | ")
        .map((cell) => cell.trim()),
    );
}

describe("docs/release/behaviour-changes.md", () => {
  const rows = tableRows(PAGE);

  it("has a release note and a rollback for every row", () => {
    expect(rows.length).toBeGreaterThanOrEqual(12);
    for (const row of rows) {
      expect(row, row[0]).toHaveLength(4);
      for (const cell of row) expect(cell.length, row[0]).toBeGreaterThan(3);
    }
  });

  it("covers every default the ticket lists", () => {
    const changes = rows.map((row) => row[0]).join("\n");
    for (const needle of [
      "Device-local settings",
      "proxy_config",
      "Restore keeps usage",
      "non-local proxy clients",
      "CODEX_HOME",
      "Deep links",
      "rustls",
      "CSP",
      "serde_norway",
      "Flatpak",
      "keychain",
    ]) {
      expect(changes).toContain(needle);
    }
  });

  it("is reviewed before every release and prerelease", () => {
    const releasing = read("RELEASING.md");
    expect(
      releasing.match(/docs\/release\/behaviour-changes\.md/g)?.length,
    ).toBeGreaterThanOrEqual(2);
  });

  it("is not hidden by .gitignore, so it ships in a clean checkout", () => {
    // Review B03: a bare `release/` rule also ignored docs/release/, so the
    // page only existed in local working trees and this suite failed in CI.
    const res = spawnSync(
      "git",
      ["check-ignore", "-q", "--no-index", "docs/release/behaviour-changes.md"],
      { cwd: path.resolve(__dirname, "../..") },
    );
    if (res.error) return; // git unavailable: nothing to check
    expect(res.status).toBe(1);
  });
});
