import { describe, expect, it, vi } from "vitest";
import ja from "@/i18n/locales/ja.json";
import en from "@/i18n/locales/en.json";

// setupTests initialises the global i18next instance with inline resources;
// give src/i18n a fresh instance, as in the real app.
vi.mock("i18next", async (importOriginal) => {
  const actual = await importOriginal<typeof import("i18next")>();
  return { ...actual, default: actual.default.createInstance() };
});

// Records which locale chunks are fetched.
const fetched = vi.hoisted(() => [] as string[]);
vi.mock("@/i18n/languages", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/i18n/languages")>();
  return {
    ...actual,
    loadLocale: (language: string) => {
      fetched.push(language);
      return actual.loadLocale(language);
    },
  };
});

describe("lazy locales (CCS-529, CCS-1101)", () => {
  it("a Japanese startup fetches only the Japanese locale", async () => {
    window.localStorage.setItem("language", "ja");
    const { default: i18n, i18nReady } = await import("@/i18n");
    await i18nReady;

    expect(fetched).toEqual(["ja"]);
    expect(i18n.language).toBe("ja");
    expect(i18n.options.fallbackLng).toBe(false);
    expect(i18n.hasResourceBundle("ja", "translation")).toBe(true);
    expect(i18n.hasResourceBundle("en", "translation")).toBe(false);
    expect(i18n.t("common.cancel")).toBe(
      (ja as { common: { cancel: string } }).common.cancel,
    );
    // Rendering the main copy needs no English: nothing was missing.
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(i18n.hasResourceBundle("en", "translation")).toBe(false);

    // Switching languages fetches the new locale before it is used.
    await i18n.changeLanguage("zh-TW");
    expect(fetched).toEqual(["ja", "zh-TW"]);
    expect(i18n.t("common.cancel")).not.toBe("common.cancel");
    window.localStorage.removeItem("language");
  });

  it("loads English as the fallback once a key is missing", async () => {
    const { default: i18n, i18nReady } = await import("@/i18n");
    await i18nReady;
    // A language without a locale file has no keys at all.
    await i18n.changeLanguage("xx");
    expect(i18n.t("common.cancel")).toBe("common.cancel");

    await vi.waitFor(() =>
      expect(i18n.hasResourceBundle("en", "translation")).toBe(true),
    );
    expect(i18n.t("common.cancel")).toBe(
      (en as { common: { cancel: string } }).common.cancel,
    );
    expect(fetched).toContain("en");
  });
});
