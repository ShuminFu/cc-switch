import i18next from "i18next";
import { describe, expect, it } from "vitest";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";

// CCS-086 / F5-09: English `{{count}}` strings need `_one` / `_other` forms.

const instance = i18next.createInstance();
await instance.init({
  lng: "en",
  fallbackLng: "en",
  resources: {
    en: { translation: en },
    zh: { translation: zh },
    "zh-TW": { translation: zhTW },
    ja: { translation: ja },
  },
  interpolation: { escapeValue: false },
});

describe("plural forms", () => {
  it.each(["usage.daysAgo", "sessionManager.daysAgo"])(
    "%s uses singular and plural in English",
    (key) => {
      const t = instance.getFixedT("en");
      expect(t(key, { count: 1 })).toBe("1 day ago");
      expect(t(key, { count: 3 })).toBe("3 days ago");
    },
  );

  it.each(["zh", "zh-TW", "ja"])(
    "%s still resolves the single-form daysAgo keys",
    (lng) => {
      const t = instance.getFixedT(lng);
      for (const key of ["usage.daysAgo", "sessionManager.daysAgo"]) {
        const text = t(key, { count: 1 });
        expect(text).toContain("1");
        expect(text).not.toContain("day");
        expect(text).not.toBe(key);
      }
    },
  );
});
