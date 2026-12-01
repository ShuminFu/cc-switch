// CCS-810: every guide in en / zh / ja.
import { describe, expect, it } from "vitest";
import fs from "node:fs";
import path from "node:path";
import {
  contributingSectionDiffs,
  mentionedPaths,
  missingContributingPaths,
  missingGuideTranslations,
} from "../../scripts/check-docs.mjs";

const root = path.resolve(__dirname, "../..");
const exists = (rel) => fs.existsSync(path.join(root, rel));

describe("CONTRIBUTING matches the repository (CCS-1423)", () => {
  const contributing = fs.readFileSync(
    path.join(root, "CONTRIBUTING.md"),
    "utf8",
  );

  it("every path it mentions exists", () => {
    expect(mentionedPaths(contributing).length).toBeGreaterThan(10);
    expect(missingContributingPaths(contributing, exists)).toEqual([]);
  });

  it("reports a stale path, expanding braces and placeholders", () => {
    const text = [
      "Edit `src/locales/en/translation.json`,",
      "`src/i18n/locales/{en,xx}.json` and",
      "`src/i18n/features/<feature>/<lng>.json`.",
    ].join("\n");
    expect(missingContributingPaths(text, exists)).toEqual([
      "src/locales/en/translation.json",
      "src/i18n/locales/xx.json",
    ]);
  });

  it("the English and Chinese sections match", () => {
    expect(contributingSectionDiffs(contributing)).toEqual([]);
  });

  it("reports sections that drifted apart", () => {
    const en = "# Contributing\n## A\nRun `pnpm gate`.\n- [ ] one\n";
    const zh = "\n---\n\n# 贡献指南\n## A\n运行 `pnpm lint`。\n";
    expect(contributingSectionDiffs(en + zh)).toEqual([
      expect.stringContaining("checklist differ"),
      expect.stringContaining(
        "only English: pnpm gate; only Chinese: pnpm lint",
      ),
    ]);
  });
});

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
