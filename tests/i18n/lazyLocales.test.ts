import { describe, it, expect, vi } from "vitest";

vi.unmock("react-i18next");

describe("PERF-01 lazy locales", () => {
  it("bundles English and loads other languages on demand", async () => {
    const { default: i18n, i18nReady } = await import("@/i18n");
    await i18nReady;
    expect(i18n.hasResourceBundle("en", "translation")).toBe(true);

    await i18n.changeLanguage("ja");
    expect(i18n.hasResourceBundle("ja", "translation")).toBe(true);
    const ja = (await import("@/i18n/locales/ja.json")).default as {
      common: { save: string };
    };
    expect(i18n.t("common.save")).toBe(ja.common.save);

    await i18n.changeLanguage("zh");
    const zh = (await import("@/i18n/locales/zh.json")).default as {
      common: { save: string };
    };
    expect(i18n.t("common.save")).toBe(zh.common.save);
  });
});
