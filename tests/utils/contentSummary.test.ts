import { describe, it, expect } from "vitest";
import {
  diffContentSummary,
  formatDelta,
  summaryLosesItems,
} from "@/utils/contentSummary";

const summary = (providers: number, mcpServers: number) => ({
  providers,
  mcpServers,
  prompts: 1,
  skills: 0,
  profiles: 2,
});

describe("contentSummary (DB-F1 / SYNC-F1)", () => {
  it("computes per-category deltas", () => {
    const rows = diffContentSummary(summary(5, 2), summary(3, 4));
    expect(rows.find((r) => r.key === "providers")).toEqual({
      key: "providers",
      current: 5,
      incoming: 3,
      delta: -2,
    });
    expect(rows.find((r) => r.key === "mcpServers")?.delta).toBe(2);
    expect(rows.find((r) => r.key === "profiles")?.delta).toBe(0);
    expect(summaryLosesItems(rows)).toBe(true);
  });

  it("treats a missing side as zeros", () => {
    const rows = diffContentSummary(null, summary(1, 1));
    expect(rows.every((r) => r.current === 0)).toBe(true);
    expect(summaryLosesItems(rows)).toBe(false);
  });

  it("formats deltas with a sign", () => {
    expect(formatDelta(3)).toBe("+3");
    expect(formatDelta(-1)).toBe("-1");
    expect(formatDelta(0)).toBe("±0");
  });
});
