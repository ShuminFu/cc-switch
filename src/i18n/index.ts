import i18n, { type BackendModule, type TOptions } from "i18next";
import { initReactI18next } from "react-i18next";

import {
  DEFAULT_LANGUAGE,
  loadLocale,
  matchLanguage,
  type Language,
} from "./languages";
import {
  extendLocale,
  localeLoadsSettled,
  mergeResources,
} from "./localeLoads";
import { enableEnglishFallback } from "./englishLocale";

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

// CCS-529: each locale is its own chunk. CCS-1101: only the active
// language is fetched; `check:i18n` keeps every locale complete, so English
// is loaded only by the missing-key safety net below. CCS-734: the locales
// are discovered from ./locales, so a new language needs no code change.
// CCS-1034: the copy of already loaded lazy features is merged into the
// language's bundle before the switch, so open views re-render translated.
const lazyLocaleBackend: BackendModule = {
  type: "backend",
  init: () => {},
  read(language, _namespace, callback) {
    const pending = loadLocale(language);
    if (!pending) {
      callback(null, {});
      return;
    }
    Promise.all([pending, extendLocale(language)]).then(
      ([module, extras]) =>
        callback(null, mergeResources(module.default, extras)),
      (error: unknown) => callback(error as Error, null),
    );
  },
};

let viewsLoad: Promise<void> | null = null;

/**
 * The copy of the lazily loaded views (CCS-1103), loaded once. A failed
 * load is not cached.
 */
export function loadViewLocale(): Promise<void> {
  viewsLoad ??= import("./featureLocales")
    .then(({ loadFeatureLocale, VIEWS_FEATURE }) =>
      loadFeatureLocale(VIEWS_FEATURE),
    )
    .catch((error: unknown) => {
      viewsLoad = null;
      throw error;
    });
  return viewsLoad;
}

/**
 * Safety net for a key missing from the active language: it may belong to
 * a view whose copy is not loaded yet (CCS-1103), so that copy loads first;
 * once pending locale loads settle, a key that is still missing makes
 * English the fallback and loads it (CCS-1101). The "added" store event
 * re-renders.
 */
function onMissingKey(key: string, options?: TOptions): void {
  void loadViewLocale()
    .catch(() => undefined)
    .then(() => localeLoadsSettled())
    .then(() => {
      if (i18n.exists(key, options)) return;
      if (!i18n.language || i18n.language === "en") return;
      const fallback = i18n.options.fallbackLng;
      if (Array.isArray(fallback) && fallback.includes("en")) return;
      void enableEnglishFallback();
    });
}

/** Resolves once the initial language is loaded. */
export const i18nReady = i18n
  .use(lazyLocaleBackend)
  .use(initReactI18next)
  .init({
    load: "currentOnly",
    // Rendering waits for i18nReady and changeLanguage() loads before
    // switching, so components never need to suspend for translations.
    // Bundles added later (lazy feature copy, the English safety net)
    // re-render through the store's "added" event (CCS-1034).
    react: { useSuspense: false, bindI18nStore: "added" },
    lng: getInitialLanguage(), // 根据本地存储或系统语言选择默认语言
    // No fallback at startup (CCS-1101); see onMissingKey.
    fallbackLng: false,
    parseMissingKeyHandler: (key, defaultValue, options) => {
      onMissingKey(key, options);
      return defaultValue ?? key;
    },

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
