import { describe, expect, it } from "vitest";
import {
  checkFloor,
  markdown,
  toSummary,
  RUST_LINE_FLOOR,
  // @ts-expect-error -- plain .mjs script without type declarations
} from "../../scripts/check-rust-coverage.mjs";
// @ts-expect-error -- plain .mjs script without type declarations
import { compareCoverage } from "../../scripts/check-coverage-baseline.mjs";

/** A `cargo llvm-cov report --json --summary-only` document. */
const report = (lines: number, functions = 60) => ({
  type: "llvm.coverage.json.export",
  data: [
    {
      totals: {
        lines: { count: 1000, covered: lines * 10, percent: lines },
        functions: { count: 100, covered: functions, percent: functions },
        regions: { count: 2000, covered: 1300, percent: 65 },
      },
    },
  ],
});

describe("Rust coverage gate (QA-01)", () => {
  it("reads the llvm-cov summary", () => {
    const s = toSummary(report(71.234));
    expect(s.total.lines).toMatchObject({ pct: 71.23, total: 1000 });
    expect(s.total.functions.pct).toBe(60);
  });

  it("fails below the floor", () => {
    expect(checkFloor(toSummary(report(RUST_LINE_FLOOR)))).toEqual([]);
    const failures = checkFloor(toSummary(report(RUST_LINE_FLOOR - 0.01)));
    expect(failures).toHaveLength(1);
    expect(failures[0]).toContain("below the floor");
    expect(checkFloor(toSummary({}))).toEqual([
      "no line coverage in the report",
    ]);
  });

  it("fails a PR that drops more than half a point below main", () => {
    const main = toSummary(report(70, 60));
    expect(compareCoverage(main, toSummary(report(69.6, 60)))).toEqual([]);
    // Deleting tests drops line coverage by a point.
    const failures = compareCoverage(main, toSummary(report(69, 60)));
    expect(failures).toHaveLength(1);
    expect(failures[0]).toContain("lines: 69% vs 70%");
  });

  it("renders a summary table with the main column", () => {
    const md = markdown(toSummary(report(70)), toSummary(report(71)));
    expect(md).toContain("### Rust coverage");
    expect(md).toContain("| lines | 70% | 700/1000 | 71% |");
    expect(markdown(toSummary(report(70)), null)).toContain(
      "| lines | 70% | 700/1000 | — |",
    );
  });
});
