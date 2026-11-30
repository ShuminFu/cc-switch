// CCS-811: release notes from conventional commits.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  groupCommits,
  parseCommit,
  previousTag,
  releaseBody,
  renderChanges,
} from "../../scripts/release-notes.mjs";

const script = path.resolve(__dirname, "../../scripts/release-notes.mjs");

describe("parseCommit", () => {
  it("parses type, scope, breaking marker and subject", () => {
    expect(parseCommit("feat(updater): beta channel (CCS-801)")).toEqual({
      type: "feat",
      scope: "updater",
      breaking: false,
      subject: "beta channel (CCS-801)",
    });
    expect(parseCommit("fix!: drop legacy config")?.breaking).toBe(true);
    expect(
      parseCommit("refactor: x", "BREAKING CHANGE: settings moved")?.breaking,
    ).toBe(true);
    expect(parseCommit("Update README")?.type).toBe("other");
    expect(parseCommit("Merge branch 'x' into main")).toBeNull();
  });
});

describe("groupCommits / renderChanges", () => {
  const commits = [
    "feat(proxy): routing rules",
    "fix: crash on start (#123)",
    "chore: bump deps",
    "build: node 22",
    "feat!: new settings format",
    "Tweak wording",
  ].map((s) => parseCommit(s));

  it("groups by type, skips chores, puts breaking changes first", () => {
    const md = renderChanges(groupCommits(commits), { repo: "o/r" });
    expect(md.indexOf("### Breaking changes")).toBe(0);
    expect(md).toContain("- **proxy:** routing rules");
    expect(md).toContain(
      "- crash on start ([#123](https://github.com/o/r/pull/123))",
    );
    expect(md).toContain("### CI, build and release\n\n- node 22");
    expect(md).toContain("### Other changes\n\n- Tweak wording");
    expect(md).not.toContain("bump deps");
  });

  it("localizes the headings", () => {
    const md = renderChanges(groupCommits(commits), { lang: "ja" });
    expect(md).toContain("### 新機能");
    expect(md).toContain("### バグ修正");
  });
});

describe("previousTag", () => {
  const tags = ["v4.0.0", "v4.0.1", "v4.1.0-beta.1", "v4.1.0-beta.2", "junk"];

  it("covers the whole beta cycle for a stable tag", () => {
    expect(previousTag(tags, "v4.1.0")).toBe("v4.0.1");
  });

  it("uses the previous pre-release for a pre-release tag", () => {
    expect(previousTag(tags, "v4.1.0-beta.3")).toBe("v4.1.0-beta.2");
  });

  it("returns null for the first release", () => {
    expect(previousTag(["v1.0.0"], "v1.0.0")).toBeNull();
  });
});

describe("releaseBody", () => {
  it("has the trilingual header, notes links and the changes", () => {
    const body = releaseBody({
      tag: "v4.1.0",
      repo: "o/r",
      groups: groupCommits([parseCommit("feat: x")]),
      notesFiles: [
        { lang: "en", name: "v4.1.0-en.md" },
        { lang: "zh", name: "v4.1.0-zh.md" },
      ],
    });
    expect(body).toContain("## CC Switch v4.1.0");
    expect(body).toContain("`CC-Switch-v4.1.0-Windows.msi`");
    expect(body).toContain("**中文**");
    expect(body).toContain("**日本語**");
    expect(body).toContain(
      "[English](https://github.com/o/r/blob/v4.1.0/docs/release-notes/v4.1.0-en.md)",
    );
    expect(body).toContain("### Features\n\n- x");
  });
});

describe("CLI", () => {
  it("generates the body from the commits since the previous tag", () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "release-notes-"));
    const git = (...args) =>
      execFileSync("git", args, { cwd: dir, encoding: "utf8" });
    git("init", "-q");
    git("config", "user.email", "ci@example.invalid");
    git("config", "user.name", "ci");
    git("config", "commit.gpgsign", "false");
    git("config", "tag.gpgsign", "false");
    const commit = (msg) => git("commit", "-q", "--allow-empty", "-m", msg);
    commit("feat: old feature");
    git("tag", "v1.0.0");
    commit("feat(ui): new feature");
    commit("fix: a bug");
    git("tag", "v1.1.0");
    fs.mkdirSync(path.join(dir, "scripts"));
    for (const f of ["release-notes.mjs", "updater-manifest.mjs"]) {
      fs.copyFileSync(
        path.resolve(script, "..", f),
        path.join(dir, "scripts", f),
      );
    }
    const out = path.join(dir, "body.md");
    execFileSync(process.execPath, [
      path.join(dir, "scripts", "release-notes.mjs"),
      "--tag",
      "v1.1.0",
      "--repo",
      "o/r",
      "--out",
      out,
    ]);
    const body = fs.readFileSync(out, "utf8");
    expect(body).toContain("- **ui:** new feature");
    expect(body).toContain("- a bug");
    expect(body).not.toContain("old feature");
    fs.rmSync(dir, { recursive: true, force: true });
  });
});
