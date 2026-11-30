// CCS-805: coverage + bundle-size PR report.
import { describe, expect, it } from "vitest";
import {
  MARKER,
  collect,
  renderReport,
} from "../../scripts/frontend-metrics.mjs";

const summary = (pct) => ({
  total: {
    lines: { pct },
    statements: { pct: pct + 1 },
    functions: { pct: pct - 1 },
    branches: { pct: pct - 2 },
  },
});
const bundle = (startup) => ({
  startupBytes: startup,
  initialBytes: startup - 100,
  chunks: [{ bytes: startup }, { bytes: 2048 }],
});

describe("frontend metrics", () => {
  it("collects coverage percentages and bundle sizes", () => {
    expect(
      collect({ coverageSummary: summary(50), bundleReport: bundle(4096) }),
    ).toEqual({
      coverage: { lines: 50, statements: 51, functions: 49, branches: 48 },
      bundle: {
        startupBytes: 4096,
        initialBytes: 3996,
        totalJsBytes: 6144,
        chunks: 2,
      },
    });
  });

  it("reports deltas against main", () => {
    const head = collect({
      coverageSummary: summary(51.5),
      bundleReport: bundle(4096 + 1024),
    });
    const base = collect({
      coverageSummary: summary(50),
      bundleReport: bundle(4096),
    });
    const md = renderReport(head, base);
    expect(md.startsWith(MARKER)).toBe(true);
    expect(md).toContain("| Coverage: lines | 51.50% | 50.00% | +1.50 pp |");
    expect(md).toContain(
      "| Startup JS (entry + locales) | 5.0 KB | 4.0 KB | +1.0 KB |",
    );
    expect(md).not.toContain("No metrics from `main`");
  });

  it("still renders without a baseline or coverage", () => {
    const md = renderReport(
      collect({ coverageSummary: null, bundleReport: bundle(1024) }),
      null,
    );
    expect(md).toContain("| Coverage: lines | n/a | — | n/a |");
    expect(md).toContain("No metrics from `main` yet");
  });
});
