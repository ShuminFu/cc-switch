// CCS-810: every guide in en / zh / ja.
import { describe, expect, it } from "vitest";
import { missingGuideTranslations } from "../../scripts/check-docs.mjs";

describe("missingGuideTranslations", () => {
  it("accepts complete en/zh/ja triples", () => {
    expect(missingGuideTranslations(["a-en.md", "a-zh.md", "a-ja.md"])).toEqual(
      [],
    );
  });

  it("reports the missing languages of a guide", () => {
    expect(missingGuideTranslations(["proxy-guide-zh.md"])).toEqual([
      "docs/guides/proxy-guide: missing proxy-guide-en.md, proxy-guide-ja.md",
    ]);
  });

  it("rejects guides without a language suffix", () => {
    expect(missingGuideTranslations(["notes.md"])).toEqual([
      "docs/guides/notes.md: name guides <name>-{en,zh,ja}.md",
    ]);
  });
});
