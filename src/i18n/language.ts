/**
 * Single source of truth for UI languages and their BCP-47 locale tags.
 *
 * Kept free of i18next imports so hooks and pure helpers can use it without
 * initialising i18n.
 */
export const SUPPORTED_LANGUAGES = ["zh", "zh-TW", "en", "ja"] as const;

export type Language = (typeof SUPPORTED_LANGUAGES)[number];

/**
 * Language used when neither a stored preference nor the system locale maps to
 * a supported language. Must match `map_locale_to_tray_language` in
 * `src-tauri/src/tray.rs`.
 */
export const DEFAULT_LANGUAGE: Language = "zh";

const normalizeTag = (lang: string): string =>
  lang.trim().toLowerCase().replace(/_/g, "-");

const isTraditionalChinese = (tag: string): boolean =>
  tag.startsWith("zh-tw") ||
  tag.startsWith("zh-hk") ||
  tag.startsWith("zh-mo") ||
  tag.startsWith("zh-hant");

/** Map any language/locale tag to a supported language, or null if none fits. */
const matchLanguage = (lang?: string | null): Language | null => {
  if (!lang) return null;
  const tag = normalizeTag(lang);
  if (isTraditionalChinese(tag)) return "zh-TW";
  if (tag === "zh" || tag.startsWith("zh-")) return "zh";
  if (tag === "ja" || tag.startsWith("ja-")) return "ja";
  if (tag === "en" || tag.startsWith("en-")) return "en";
  return null;
};

export const isSupportedLanguage = (lang?: string | null): boolean =>
  matchLanguage(lang) !== null;

/** Map any language/locale tag to a supported language (unknown → default). */
export const normalizeLanguage = (lang?: string | null): Language =>
  matchLanguage(lang) ?? DEFAULT_LANGUAGE;

const BCP47: Record<Language, string> = {
  zh: "zh-CN",
  "zh-TW": "zh-TW",
  en: "en-US",
  ja: "ja-JP",
};

/**
 * BCP-47 tag for a UI language, for `<html lang>`, `Intl` and `localeCompare`.
 * Unrecognised input maps to en-US (i18next's fallbackLng).
 */
export const toBcp47 = (lang?: string | null): string =>
  BCP47[matchLanguage(lang) ?? "en"];

/** Initial UI language: stored preference, then system locale, then default. */
export const getInitialLanguage = (): Language => {
  if (typeof window !== "undefined") {
    try {
      const stored = window.localStorage.getItem("language");
      if (
        stored &&
        (SUPPORTED_LANGUAGES as readonly string[]).includes(stored)
      ) {
        return stored as Language;
      }
    } catch (error) {
      console.warn("[i18n] Failed to read stored language preference", error);
    }
  }

  const navigatorLang =
    typeof navigator !== "undefined"
      ? (navigator.language ?? navigator.languages?.[0])
      : undefined;

  return normalizeLanguage(navigatorLang);
};

/** Keep `<html lang>` in sync with the UI language. */
export const applyDocumentLanguage = (lang?: string | null): void => {
  if (typeof document !== "undefined") {
    document.documentElement.lang = toBcp47(lang);
  }
};
