import i18n, { type BackendModule } from "i18next";
import { initReactI18next } from "react-i18next";

import {
  DEFAULT_LANGUAGE,
  loadLocale,
  matchLanguage,
  type Language,
} from "./languages";

export {
  SUPPORTED_LANGUAGES,
  normalizeLanguage,
  isSupportedLanguage,
  type Language,
} from "./languages";

const getInitialLanguage = (): Language => {
  if (typeof window !== "undefined") {
    try {
      const stored = matchLanguage(window.localStorage.getItem("language"));
      if (stored) return stored;
    } catch (error) {
      console.warn("[i18n] Failed to read stored language preference", error);
    }
  }

  const navigatorLang =
    typeof navigator !== "undefined"
      ? (navigator.language ?? navigator.languages?.[0])
      : undefined;

  return matchLanguage(navigatorLang) ?? DEFAULT_LANGUAGE;
};

// CCS-529: each locale is its own chunk; only the active language and the
// English fallback are fetched. CCS-734: the locales are discovered from
// ./locales, so a new language needs no code change.
const lazyLocaleBackend: BackendModule = {
  type: "backend",
  init: () => {},
  read(language, _namespace, callback) {
    const pending = loadLocale(language);
    if (!pending) {
      callback(null, {});
      return;
    }
    pending.then(
      (module) => callback(null, module.default),
      (error: unknown) => callback(error as Error, null),
    );
  },
};

/** Resolves once the initial language (and the fallback) is loaded. */
export const i18nReady = i18n
  .use(lazyLocaleBackend)
  .use(initReactI18next)
  .init({
    load: "currentOnly",
    // Rendering waits for i18nReady and changeLanguage() loads before
    // switching, so components never need to suspend for translations.
    react: { useSuspense: false },
    lng: getInitialLanguage(), // 根据本地存储或系统语言选择默认语言
    fallbackLng: "en", // 如果缺少中文翻译则退回英文

    interpolation: {
      escapeValue: false, // React 已经默认转义
    },

    // 开发模式下显示调试信息
    debug: false,

    // 开发模式下报告缺失的翻译 key（CCS-128）；CI 由 `pnpm check:i18n` 兜底
    saveMissing: import.meta.env.DEV,
    missingKeyHandler: (lngs, _ns, key) => {
      console.warn(`[i18n] Missing translation key "${key}" for`, lngs);
    },
  });

export default i18n;
