import { describe, expect, it } from "vitest";
import { diffLines, withContext } from "@/lib/lineDiff";

describe("UX-07 line diff", () => {
  it("marks added and removed lines", () => {
    const rows = diffLines("a\nb\nc", "a\nB\nc\nd");
    expect(rows).toEqual([
      { type: "same", text: "a" },
      { type: "del", text: "b" },
      { type: "add", text: "B" },
      { type: "same", text: "c" },
      { type: "add", text: "d" },
    ]);
  });

  it("handles created and deleted files", () => {
    expect(diffLines(null, "x")).toEqual([{ type: "add", text: "x" }]);
    expect(diffLines("x", null)).toEqual([{ type: "del", text: "x" }]);
  });

  it("collapses long unchanged runs", () => {
    const before = Array.from({ length: 20 }, (_, i) => `l${i}`).join("\n");
    const after = before.replace("l10", "L10");
    const rows = withContext(diffLines(before, after), 1);
    expect(rows[0]).toEqual({ type: "skip", count: 9 });
    expect(rows.filter((r) => r.type !== "skip")).toHaveLength(4);
    expect(rows[rows.length - 1]).toEqual({ type: "skip", count: 8 });
  });
});
