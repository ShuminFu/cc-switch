import { describe, expect, it } from "vitest";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import { getPresetEntries, type PresetTypeMap } from "@/config/presetRegistry";
import { universalProviderPresets } from "@/config/universalProviderPresets";

// CCS-086 / F5-08: preset names and descriptions written in Chinese reach
// en/ja users verbatim unless they carry an i18n key.

type LocaleTree = { [key: string]: string | LocaleTree };
const CJK = /[぀-ヿ㐀-鿿豈-﫿]/;
const LOCALES = { en, zh, "zh-TW": zhTW, ja } as Record<string, LocaleTree>;

const lookup = (tree: LocaleTree, key: string): unknown =>
  key
    .split(".")
    .reduce<unknown>(
      (node, part) =>
        node && typeof node === "object"
          ? (node as LocaleTree)[part]
          : undefined,
      tree,
    );

const missingIn = (key: string | undefined): string[] =>
  Object.entries(LOCALES)
    .filter(([, tree]) => !key || typeof lookup(tree, key) !== "string")
    .map(([locale]) => locale);

interface Localizable {
  name: string;
  nameKey?: string;
  description?: string;
  descriptionKey?: string;
}

const APPS = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "opencode",
  "openclaw",
  "hermes",
  "grokbuild",
  "pi",
] as const satisfies readonly (keyof PresetTypeMap)[];

const allPresets = (): [string, Localizable][] => [
  ...APPS.flatMap((app) =>
    getPresetEntries(app).map(
      (entry) =>
        [entry.id, entry.preset as Localizable] as [string, Localizable],
    ),
  ),
  ...universalProviderPresets.map(
    (preset) =>
      [`universal:${preset.providerType}`, preset as Localizable] as [
        string,
        Localizable,
      ],
  ),
];

describe("preset names and descriptions", () => {
  it("every CJK preset name has a nameKey in all four locales", () => {
    const problems = allPresets()
      .filter(([, preset]) => CJK.test(preset.name))
      .flatMap(([id, preset]) => {
        const missing = missingIn(preset.nameKey);
        return missing.length
          ? [
              `${id} (${preset.name}): nameKey ${preset.nameKey ?? "-"} missing in ${missing}`,
            ]
          : [];
      });
    expect(problems).toEqual([]);
  });

  it("every CJK preset description has a descriptionKey in all four locales", () => {
    const problems = allPresets()
      .filter(
        ([, preset]) => preset.description && CJK.test(preset.description),
      )
      .flatMap(([id, preset]) => {
        const missing = missingIn(preset.descriptionKey);
        return missing.length
          ? [
              `${id}: descriptionKey ${preset.descriptionKey ?? "-"} missing in ${missing}`,
            ]
          : [];
      });
    expect(problems).toEqual([]);
  });
});
