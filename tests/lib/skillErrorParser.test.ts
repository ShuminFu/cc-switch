import { describe, it, expect } from "vitest";
import type { TFunction } from "i18next";
import { formatSkillError } from "@/lib/errors/skillErrorParser";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import ja from "@/i18n/locales/ja.json";

// 简易 t：返回 key 与插值参数，便于断言映射结果
const t = ((key: string, params?: Record<string, string>) =>
  params && Object.keys(params).length
    ? `${key}|${JSON.stringify(params)}`
    : key) as unknown as TFunction;

const archiveCodes: Array<[string, string]> = [
  ["ARCHIVE_TOO_LARGE", "archiveTooLarge"],
  ["ARCHIVE_TOO_MANY_ENTRIES", "archiveTooManyEntries"],
  ["UNSAFE_ARCHIVE_ENTRY", "unsafeArchiveEntry"],
  ["DOWNLOAD_TOO_LARGE", "downloadTooLarge"],
];

describe("formatSkillError archive safety codes", () => {
  it.each(archiveCodes)("maps %s to a localized key", (code, key) => {
    const raw = JSON.stringify({
      code,
      context: { limitMb: "100" },
      suggestion: "checkZipContent",
    });
    const { description } = formatSkillError(raw, t);
    expect(description.startsWith(`skills.error.${key}|`)).toBe(true);
    expect(description).toContain("skills.error.suggestion.checkZipContent");
  });

  it.each(archiveCodes)(
    "%s has a translation in every locale",
    (_code, key) => {
      for (const locale of [en, zh, zhTW, ja]) {
        const errors = (
          locale as { skills: { error: Record<string, unknown> } }
        ).skills.error;
        expect(typeof errors[key]).toBe("string");
      }
    },
  );
});
