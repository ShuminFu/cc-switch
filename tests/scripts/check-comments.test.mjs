// CCS-812: comments in new code are in English.
import { describe, expect, it } from "vitest";
import { commentOf, findCjkComments } from "../../scripts/check-comments.mjs";

describe("commentOf", () => {
  it("finds line and block comments outside strings", () => {
    expect(commentOf('const a = "http://x"; // note')).toBe("// note");
    expect(commentOf('const a = "// not a comment";')).toBeNull();
    expect(commentOf("  * doc line")).toBe("* doc line");
    expect(commentOf("    {/* jsx comment */}")).toBe("{/* jsx comment */}");
    expect(commentOf("let x = 1;")).toBeNull();
  });
});

describe("findCjkComments", () => {
  const diff = [
    "diff --git a/src/a.ts b/src/a.ts",
    "--- a/src/a.ts",
    "+++ b/src/a.ts",
    "@@ -1,0 +10,3 @@",
    "+// 中文注释",
    '+const label = "中文"; // English comment',
    "+/// 文档注释",
    "diff --git a/docs/x.md b/docs/x.md",
    "--- a/docs/x.md",
    "+++ b/docs/x.md",
    "@@ -1,0 +1 @@",
    "+// 文档不检查",
  ].join("\n");

  it("flags added CJK comments in sources only, with line numbers", () => {
    expect(findCjkComments(diff)).toEqual([
      "src/a.ts:10  // 中文注释",
      "src/a.ts:12  /// 文档注释",
    ]);
  });

  it("ignores removed lines", () => {
    expect(
      findCjkComments("+++ b/src/a.rs\n@@ -3 +3,0 @@\n-// 旧注释"),
    ).toEqual([]);
  });
});
