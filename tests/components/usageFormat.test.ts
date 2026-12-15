import { describe, expect, it } from "vitest";
import { formatTokensShort } from "@/components/usage/format";
import { toBcp47 } from "@/i18n/language";

describe("usage format helpers", () => {
  it("formats Traditional Chinese token units with Traditional characters", () => {
    expect(formatTokensShort(12_345, "zh-TW")).toBe("1.2 萬");
    expect(formatTokensShort(123_456_789, "zh-Hant", 2)).toBe("1.23 億");
  });

  it("uses Japanese units for Japanese (CCS-272)", () => {
    expect(formatTokensShort(123_456_789, "ja", 2)).toBe("1.23 億");
    expect(formatTokensShort(12_345, "ja")).toBe("1.2 万");
    expect(formatTokensShort(123_456_789, "ja-JP", 2)).toBe("1.23 億");
    expect(formatTokensShort(9_999, "ja")).toBe("9,999");
  });

  it("keeps Simplified Chinese units for zh and zh-CN", () => {
    expect(formatTokensShort(123_456_789, "zh", 2)).toBe("1.23 亿");
    expect(formatTokensShort(123_456_789, "zh-CN", 2)).toBe("1.23 亿");
    expect(formatTokensShort(12_345, "zh-CN")).toBe("1.2 万");
    expect(formatTokensShort(9_999, "zh")).toBe("9,999");
  });

  it("resolves Traditional Chinese locale aliases", () => {
    expect(toBcp47("zh_TW")).toBe("zh-TW");
    expect(toBcp47("zh-HK")).toBe("zh-TW");
  });
});
