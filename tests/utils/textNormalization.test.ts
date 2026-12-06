import { describe, expect, it } from "vitest";
import { isTextDirty, normalizeEol } from "@/utils/textNormalization";

describe("normalizeEol", () => {
  it("converts CRLF and lone CR to LF", () => {
    expect(normalizeEol("a\r\nb\rc\nd")).toBe("a\nb\nc\nd");
  });
});

describe("isTextDirty", () => {
  it("ignores line-ending differences", () => {
    expect(isTextDirty("a\nb\n", "a\r\nb\r\n")).toBe(false);
    expect(isTextDirty("a\nb", "a\rb")).toBe(false);
  });

  it("reports real content changes", () => {
    expect(isTextDirty("a\nbx", "a\r\nb")).toBe(true);
    expect(isTextDirty("", "a")).toBe(true);
    expect(isTextDirty("same", "same")).toBe(false);
  });
});
