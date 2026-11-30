import fs from "node:fs";
import { describe, expect, it } from "vitest";
// @ts-expect-error - plain ESM script without type declarations
import { compare } from "../../scripts/eslint-baseline.mjs";

describe("ESLint warning baseline (QA-01)", () => {
  it("fails only when a rule's count grows", () => {
    const baseline = { "rule-a": 3, "rule-b": 1 };
    expect(compare(baseline, { "rule-a": 3, "rule-b": 0 })).toEqual([]);
    expect(compare(baseline, { "rule-a": 4 })).toEqual([
      "rule-a: 4 (baseline 3)",
    ]);
    expect(compare(baseline, { "rule-new": 1 })).toEqual([
      "rule-new: 1 (baseline 0)",
    ]);
  });

  it("is committed and wired into pnpm lint", () => {
    const baseline = JSON.parse(
      fs.readFileSync(".eslint-baseline.json", "utf8"),
    );
    expect(typeof baseline).toBe("object");
    const pkg = JSON.parse(fs.readFileSync("package.json", "utf8"));
    expect(pkg.scripts.lint).toContain("eslint-baseline.mjs");
    expect(pkg.scripts.lint).not.toContain("--max-warnings");
  });
});
