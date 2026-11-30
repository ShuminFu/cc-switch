import i18n from "i18next";
import { initReactI18next } from "react-i18next";

// English is bundled as the fallback; other locales are loaded on demand
// (FE-03) so only the active language ships in the initial chunk.
import en from "./locales/en.json";

import { type Language, detectSystemLanguage, isLanguage } from "./languages";

const DEFAULT_LANGUAGE: Language = "en";

/**
 * Stored preference first, then the first supported system locale
 * (UX-14), then English.
 */
export const getInitialLanguage = (): Language => {
  if (typeof window !== "undefined") {
    try {
      const stored = window.localStorage.getItem("language");
      if (isLanguage(stored)) {
        return stored;
      }
    } catch (error) {
      console.warn("[i18n] Failed to read stored language preference", error);
    }
  }

  const locales =
    typeof navigator !== "undefined"
      ? [navigator.language, ...(navigator.languages ?? [])]
      : [];
  return detectSystemLanguage(locales) ?? DEFAULT_LANGUAGE;
};

const localeLoaders: Record<
  Exclude<Language, "en">,
  () => Promise<{ default: object }>
> = {
  ja: () => import("./locales/ja.json"),
  de: () => import("./locales/de.json"),
  zh: () => import("./locales/zh.json"),
  "zh-TW": () => import("./locales/zh-TW.json"),
  fr: () => import("./locales/fr.json"),
  es: () => import("./locales/es.json"),
  ko: () => import("./locales/ko.json"),
  "pt-BR": () => import("./locales/pt-BR.json"),
};

/** Load a locale bundle (no-op for English or already loaded locales). */
export async function ensureLanguageLoaded(lng: string): Promise<void> {
  const loader = localeLoaders[lng as Exclude<Language, "en">];
  if (!loader || i18n.hasResourceBundle(lng, "translation")) return;
  const mod = await loader();
  i18n.addResourceBundle(lng, "translation", mod.default, true, true);
}

i18n.use(initReactI18next).init({
  resources: { en: { translation: en } },
  lng: getInitialLanguage(), // 根据本地存储或系统语言选择默认语言
  fallbackLng: "en", // 如果缺少中文翻译则退回英文
  partialBundledLanguages: true,

  interpolation: {
    escapeValue: false, // React 已经默认转义
  },
  // Re-render when a lazily loaded bundle arrives.
  react: {
    bindI18nStore: "added",
  },

  // 开发模式下显示调试信息
  debug: false,
});

// Switching language at runtime loads the bundle, then re-renders via the
// "added" store event.
i18n.on("languageChanged", (lng) => {
  void ensureLanguageLoaded(lng);
});

export default i18n;
