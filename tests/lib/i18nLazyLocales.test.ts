import { describe, expect, it, vi } from "vitest";
import ja from "@/i18n/locales/ja.json";

// setupTests initialises the global i18next instance with inline resources;
// give src/i18n a fresh instance, as in the real app.
vi.mock("i18next", async (importOriginal) => {
  const actual = await importOriginal<typeof import("i18next")>();
  return { ...actual, default: actual.default.createInstance() };
});

describe("lazy locales (CCS-529)", () => {
  it("loads only the active language and the English fallback", async () => {
    window.localStorage.setItem("language", "ja");
    const { default: i18n, i18nReady } = await import("@/i18n");
    await i18nReady;

    expect(i18n.language).toBe("ja");
    expect(i18n.hasResourceBundle("ja", "translation")).toBe(true);
    expect(i18n.hasResourceBundle("en", "translation")).toBe(true);
    expect(i18n.hasResourceBundle("zh", "translation")).toBe(false);
    expect(i18n.hasResourceBundle("zh-TW", "translation")).toBe(false);
    expect(i18n.t("common.cancel")).toBe(
      (ja as { common: { cancel: string } }).common.cancel,
    );

    // Switching languages fetches the new locale before it is used.
    await i18n.changeLanguage("zh-TW");
    expect(i18n.hasResourceBundle("zh-TW", "translation")).toBe(true);
    expect(i18n.t("common.cancel")).not.toBe("common.cancel");
    window.localStorage.removeItem("language");
  });
});
