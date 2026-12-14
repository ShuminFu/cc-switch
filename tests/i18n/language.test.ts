import { afterEach, describe, expect, it, vi } from "vitest";
import {
  DEFAULT_LANGUAGE,
  getInitialLanguage,
  normalizeLanguage,
  toBcp47,
} from "@/i18n/language";

const sources = import.meta.glob<string>("/src/**/*.{ts,tsx}", {
  query: "?raw",
  import: "default",
  eager: true,
});

const stubNavigatorLanguage = (language: string) => {
  vi.spyOn(window.navigator, "language", "get").mockReturnValue(language);
};

describe("language helpers", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    window.localStorage.removeItem("language");
  });

  it("maps every UI language to its BCP-47 tag", () => {
    expect(toBcp47("zh")).toBe("zh-CN");
    expect(toBcp47("zh-TW")).toBe("zh-TW");
    expect(toBcp47("en")).toBe("en-US");
    expect(toBcp47("ja")).toBe("ja-JP");
    expect(toBcp47("zh_TW")).toBe("zh-TW");
    expect(toBcp47("zh-HK")).toBe("zh-TW");
    expect(toBcp47("zh-Hans")).toBe("zh-CN");
    expect(toBcp47("ja-JP")).toBe("ja-JP");
    expect(toBcp47("")).toBe("en-US");
    expect(toBcp47("de")).toBe("en-US");
  });

  it("normalizes locale tags to supported languages", () => {
    expect(normalizeLanguage("en-GB")).toBe("en");
    expect(normalizeLanguage("ja-JP")).toBe("ja");
    expect(normalizeLanguage("zh-Hant-TW")).toBe("zh-TW");
    expect(normalizeLanguage("zh-CN")).toBe("zh");
    expect(normalizeLanguage(undefined)).toBe(DEFAULT_LANGUAGE);
  });

  it("falls back to the same default as the tray for unknown system locales", () => {
    // Mirrors tray.rs `locale_unknown_falls_back_to_zh`.
    for (const locale of ["de-DE", "fr", "ko-KR", ""]) {
      stubNavigatorLanguage(locale);
      expect(getInitialLanguage()).toBe("zh");
      vi.restoreAllMocks();
    }
  });

  it("prefers the stored language and otherwise the system locale", () => {
    stubNavigatorLanguage("ja-JP");
    expect(getInitialLanguage()).toBe("ja");
    window.localStorage.setItem("language", "en");
    expect(getInitialLanguage()).toBe("en");
  });

  it("declares the Language type and the BCP-47 mapping only once", () => {
    const typeDecls: string[] = [];
    const mappers: string[] = [];
    for (const [path, source] of Object.entries(sources)) {
      if (/\btype Language\s*=/.test(source)) typeDecls.push(path);
      // Any hand-written table producing these locale tags from a language.
      if (/["']ja-JP["']/.test(source) || /["']zh-CN["']/.test(source)) {
        mappers.push(path);
      }
    }
    expect(typeDecls).toEqual(["/src/i18n/language.ts"]);
    expect(mappers).toEqual(["/src/i18n/language.ts"]);
  });
});

describe("document language", () => {
  it("keeps <html lang> in sync with the UI language", async () => {
    const { default: i18n } = await import("@/i18n");
    for (const [language, tag] of [
      ["ja", "ja-JP"],
      ["en", "en-US"],
      ["zh", "zh-CN"],
      ["zh-TW", "zh-TW"],
    ] as const) {
      await i18n.changeLanguage(language);
      expect(document.documentElement.lang).toBe(tag);
    }
  });
});
