// CCS-810: every guide in en / zh / ja.
import { describe, expect, it } from "vitest";
import fs from "node:fs";
import path from "node:path";
import {
  contributingSectionDiffs,
  featureMapProblems,
  MANUAL_FEATURES,
  mentionedPaths,
  missingContributingPaths,
  missingGuideTranslations,
  releaseDocProblems,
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

describe("feature-to-page map (CCS-1425)", () => {
  const pages = (lang) =>
    new Set(
      fs
        .readdirSync(path.join(root, "docs/user-manual", lang), {
          recursive: true,
        })
        .map((f) => String(f).split(path.sep).join("/")),
    );
  const real = () => ({
    map: JSON.parse(
      fs.readFileSync(
        path.join(root, "docs/user-manual/feature-map.json"),
        "utf8",
      ),
    ),
    pages: { en: pages("en"), zh: pages("zh"), ja: pages("ja") },
    readmes: Object.fromEntries(
      ["en", "zh", "ja"].map((l) => [
        l,
        fs.readFileSync(
          path.join(root, `docs/user-manual/${l}/README.md`),
          "utf8",
        ),
      ]),
    ),
  });

  it("every listed phase-2 feature has a page in en, zh and ja", () => {
    const input = real();
    for (const ticket of MANUAL_FEATURES) {
      expect(input.map.features[ticket], ticket).toBeTruthy();
    }
    expect(featureMapProblems(input)).toEqual([]);
  });

  it("reports an unmapped feature, a missing translation and an unlinked page", () => {
    const input = real();
    delete input.map.features["CCS-718"];
    input.pages.ja.delete("4-proxy/4.8-inbound-keys.md");
    input.readmes.zh = input.readmes.zh.replace(
      "](./4-proxy/4.9-observability.md)",
      "]",
    );
    const problems = featureMapProblems(input).join("\n");
    expect(problems).toContain("CCS-718 has no page");
    expect(problems).toContain(
      "ja/4-proxy/4.8-inbound-keys.md (CCS-711) does not exist",
    );
    expect(problems).toContain(
      "zh/README.md does not link 4-proxy/4.9-observability.md",
    );
  });
});

describe("release docs (CCS-1426)", () => {
  const install = (lang) =>
    fs.readFileSync(
      path.join(
        root,
        `docs/user-manual/${lang}/1-getting-started/1.2-installation.md`,
      ),
      "utf8",
    );

  it("the repository passes", () => {
    expect(
      releaseDocProblems({
        changelog: fs.readFileSync(path.join(root, "CHANGELOG.md"), "utf8"),
        installation: {
          en: install("en"),
          zh: install("zh"),
          ja: install("ja"),
        },
      }),
    ).toEqual([]);
  });

  it("requires [Unreleased] first and the verification commands", () => {
    const problems = releaseDocProblems({
      changelog: "# Changelog\n\n## [3.17.0] - 2026-07-13\n",
      installation: { ja: "## インストール\n" },
    });
    expect(problems[0]).toContain('must be "## [Unreleased]"');
    expect(problems.join("\n")).toContain('missing "SHA256SUMS"');
    expect(problems.join("\n")).toContain('missing "gh attestation verify"');
  });
});
