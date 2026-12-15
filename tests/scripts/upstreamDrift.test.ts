import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import {
  DRIFT_BUDGET_COMMITS,
  collectDrift,
  countConflictHunks,
  issueTitle,
  needsSchemaAlertComment,
  parseMergeTree,
  parseSchemaVersion,
  renderReport,
  schemaAlertComment,
  schemaAlertMarker,
} from "../../scripts/ci/upstream-drift.mjs";

// CCS-045: weekly upstream drift report.
const read = (rel: string) =>
  fs.readFileSync(path.resolve(__dirname, "../..", rel), "utf8");

describe("upstream-drift parsing", () => {
  it("reads upstream's SCHEMA_VERSION and the fork baseline", () => {
    expect(
      parseSchemaVersion("pub(crate) const SCHEMA_VERSION: i32 = 18;"),
    ).toBe(18);
    expect(
      parseSchemaVersion(
        read("src-tauri/src/database/schema.rs"),
        "BASELINE_SCHEMA_VERSION",
      ),
    ).toBe(18);
    expect(parseSchemaVersion("nothing here")).toBeNull();
  });

  it("parses merge-tree output and counts conflict hunks", () => {
    const parsed = parseMergeTree(
      "abc123\nsrc/a.ts\nsrc/b.rs\n\nAuto-merging src/a.ts\nCONFLICT (content): Merge conflict in src/a.ts\n",
    );
    expect(parsed.tree).toBe("abc123");
    expect(parsed.files).toEqual(["src/a.ts", "src/b.rs"]);
    expect(parsed.conflictMessages).toHaveLength(1);
    expect(
      countConflictHunks(
        "<<<<<<< ours\na\n=======\nb\n>>>>>>> theirs\n<<<<<<< x\n",
      ),
    ).toBe(2);
  });
});

describe("collectDrift on a scratch repository", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ccs-drift-"));
  afterAll(() => fs.rmSync(dir, { recursive: true, force: true }));
  const git = (...args: string[]) =>
    execFileSync("git", args, {
      cwd: dir,
      encoding: "utf8",
      env: {
        ...process.env,
        GIT_AUTHOR_NAME: "t",
        GIT_AUTHOR_EMAIL: "t@example.invalid",
        GIT_COMMITTER_NAME: "t",
        GIT_COMMITTER_EMAIL: "t@example.invalid",
        GIT_CONFIG_NOSYSTEM: "1",
        HOME: dir,
      },
    });
  const write = (rel: string, text: string) => {
    fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true });
    fs.writeFileSync(path.join(dir, rel), text);
  };

  it("reports conflicts, the schema alert and watched upstream changes", () => {
    git("init", "-q", "-b", "main");
    write(
      "src-tauri/src/database/mod.rs",
      "pub(crate) const SCHEMA_VERSION: i32 = 18;\n",
    );
    write(
      "src-tauri/src/database/schema.rs",
      "pub(crate) const BASELINE_SCHEMA_VERSION: i32 = 18;\n",
    );
    write("src-tauri/src/settings.rs", "struct A;\n");
    write("src/config/geminiProviderPresets.ts", "export const a = 1;\n");
    write("shared.txt", "line 1\nline 2\nline 3\n");
    git("add", "-A");
    git("commit", "-qm", "base");

    git("switch", "-qc", "fork");
    write("shared.txt", "line 1\nfork\nline 3\n");
    git("commit", "-qam", "fork change");

    git("switch", "-q", "main");
    write("shared.txt", "line 1\nupstream\nline 3\n");
    write(
      "src-tauri/src/database/mod.rs",
      "pub(crate) const SCHEMA_VERSION: i32 = 19;\n",
    );
    write("src-tauri/src/settings.rs", "struct A;\nstruct B;\n");
    write("src/config/geminiProviderPresets.ts", "export const a = 2;\n");
    git("commit", "-qam", "upstream change");

    const summary = collectDrift({
      cwd: dir,
      upstreamRef: "main",
      baseRef: "fork",
      now: new Date("2026-12-14T00:00:00Z"),
    });
    expect(summary.aheadCommits).toBe(1);
    expect(summary.conflicts).toEqual([{ file: "shared.txt", hunks: 1 }]);
    expect(summary.upstreamSchemaVersion).toBe(19);
    expect(summary.baselineSchemaVersion).toBe(18);
    expect(summary.schemaAlert).toBe(true);
    expect(summary.watchedChanges.join("\n")).toContain(
      "src-tauri/src/settings.rs",
    );
    expect(summary.presetChanges).toEqual([
      "src/config/geminiProviderPresets.ts",
    ]);

    expect(issueTitle(summary)).toBe(
      "Upstream drift: 1 commits, 1 conflicting files, SCHEMA_VERSION changed",
    );
    const report = renderReport(summary);
    expect(report).toContain("| `shared.txt` | 1 |");
    expect(report).toContain("[!WARNING]");
    expect(report).not.toContain("over budget");
    expect(
      renderReport({ ...summary, aheadCommits: DRIFT_BUDGET_COMMITS + 1 }),
    ).toContain("over budget");
  });
});

describe("schema alert comments", () => {
  const at = (upstream: number, baseline = 18) => ({
    upstreamSchemaVersion: upstream,
    baselineSchemaVersion: baseline,
    schemaAlert: upstream !== baseline,
  });

  it("comments again whenever the alerted value changes", () => {
    const first = schemaAlertComment(at(19));
    expect(first).toContain(schemaAlertMarker(at(19)));
    expect(needsSchemaAlertComment(at(19), [])).toBe(true);
    expect(needsSchemaAlertComment(at(19), ["hi", first])).toBe(false);
    // Upstream moves on: 19 -> 20 must alert again.
    expect(needsSchemaAlertComment(at(20), [first])).toBe(true);
    // The fork re-baselines to 20 and upstream goes to 21.
    const second = schemaAlertComment(at(21, 20));
    expect(needsSchemaAlertComment(at(21, 20), [first])).toBe(true);
    // Only the most recent alert counts: 19 again after 21 alerts again.
    expect(needsSchemaAlertComment(at(19), [first, second])).toBe(true);
    expect(needsSchemaAlertComment(at(18), [first])).toBe(false);
  });
});

describe(".github/workflows/upstream-sync.yml", () => {
  const wf = read(".github/workflows/upstream-sync.yml");

  it("runs weekly and on demand", () => {
    expect(wf).toMatch(/schedule:\n\s+- cron: "\d+ \d+ \* \* \d"/);
    expect(wf).toContain("workflow_dispatch:");
  });

  it("creates or updates one upstream-sync issue and alerts on schema changes", () => {
    expect(wf).toContain("node scripts/ci/upstream-drift.mjs upstream/main");
    expect(wf).toContain("gh issue edit");
    expect(wf).toContain("gh issue create");
    expect(wf).toContain("--label upstream-sync");
    expect(wf).toContain("upstream-schema-change");
    expect(wf).toContain("issues: write");
  });

  it("alerts once per SCHEMA_VERSION change, not once per label (review B03)", () => {
    // The old step skipped the alert whenever the label was present and never
    // removed it, so only the first change was ever announced.
    expect(wf).not.toMatch(/grep -qx upstream-schema-change/);
    expect(wf).toContain(".schemaAlertMarker");
    expect(wf).toContain("--remove-label upstream-schema-change");
  });

  it("pushes the mirror with a workflow-capable token, not GITHUB_TOKEN (review B03)", () => {
    const mirror = wf.slice(wf.indexOf("  mirror:"));
    expect(mirror).toContain("secrets.UPSTREAM_MIRROR_TOKEN");
    expect(mirror).toContain("persist-credentials: false");
    expect(mirror).not.toContain("contents: write");
    expect(read("docs/security/key-management.md")).toContain(
      "UPSTREAM_MIRROR_TOKEN",
    );
  });

  it("never pushes to main; the mirror is a separate branch", () => {
    expect(wf).not.toMatch(/push origin[^\n]*refs\/heads\/main\b/);
    expect(wf).toContain("refs/heads/upstream-mirror");
    expect(wf).not.toContain("--force");
  });
});

describe("CONTRIBUTING.md upstream-first policy", () => {
  it("documents the upstream-first rule and the drift budget", () => {
    const contributing = read("CONTRIBUTING.md");
    expect(contributing).toContain("Upstream first");
    expect(contributing).toContain(`${DRIFT_BUDGET_COMMITS} upstream commits`);
  });
});
