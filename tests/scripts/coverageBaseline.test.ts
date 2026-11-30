import { describe, expect, it } from "vitest";
// @ts-expect-error -- plain .mjs script without type declarations
import { compareCoverage } from "../../scripts/check-coverage-baseline.mjs";

const summary = (lines: number, branches = 77) => ({
  total: {
    lines: { pct: lines },
    statements: { pct: lines },
    functions: { pct: 70 },
    branches: { pct: branches },
  },
});

describe("coverage baseline check (NX-07)", () => {
  it("accepts equal, better or slightly lower coverage", () => {
    expect(compareCoverage(summary(70), summary(70))).toEqual([]);
    expect(compareCoverage(summary(70), summary(72))).toEqual([]);
    expect(compareCoverage(summary(70), summary(69.5))).toEqual([]);
  });

  it("fails a drop of more than half a point", () => {
    const failures = compareCoverage(summary(70, 77), summary(69.4, 76));
    expect(failures).toHaveLength(3);
    expect(failures[0]).toContain("lines: 69.4% vs 70%");
    expect(failures.join("\n")).toContain("branches");
  });

  it("ignores metrics missing on either side", () => {
    expect(compareCoverage({ total: {} }, summary(10))).toEqual([]);
  });
});
