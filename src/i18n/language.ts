export type Language = "zh" | "zh-TW" | "en" | "ja";

/** 未知系统区域（de/fr/ko/es 等）回退到英文，与托盘及后端保持一致。 */
export const DEFAULT_LANGUAGE: Language = "en";

const isLanguage = (value: unknown): value is Language =>
  value === "zh" || value === "zh-TW" || value === "en" || value === "ja";

/**
 * 将系统/浏览器区域标识映射为应用支持的语言。
 * 繁中（zh-TW/HK/MO/Hant）→ zh-TW，其余 zh → zh，ja → ja，其余 → en。
 */
export const mapLocaleToLanguage = (
  locale: string | null | undefined,
): Language => {
  const lang = locale?.toLowerCase().replace(/_/g, "-");
  if (!lang) return DEFAULT_LANGUAGE;

  if (lang === "zh") return "zh";
  if (
    lang.startsWith("zh-tw") ||
    lang.startsWith("zh-hk") ||
    lang.startsWith("zh-mo") ||
    lang.startsWith("zh-hant")
  ) {
    return "zh-TW";
  }
  if (lang.startsWith("zh")) return "zh";
  if (lang.startsWith("ja")) return "ja";
  return DEFAULT_LANGUAGE;
};

const readStoredLanguage = (): Language | undefined => {
  if (typeof window === "undefined") return undefined;
  try {
    const stored = window.localStorage.getItem("language");
    return isLanguage(stored) ? stored : undefined;
  } catch (error) {
    console.warn("[i18n] Failed to read stored language preference", error);
    return undefined;
  }
};

const readNavigatorLocales = (): string[] => {
  if (typeof navigator === "undefined") return [];
  return [navigator.language, ...(navigator.languages ?? [])].filter(
    (locale): locale is string => typeof locale === "string" && locale !== "",
  );
};

/** Whether a locale maps to a supported language, rather than the fallback. */
const isSupportedLocale = (locale: string): boolean => {
  const lang = locale.toLowerCase();
  return (
    lang.startsWith("zh") || lang.startsWith("ja") || lang.startsWith("en")
  );
};

/**
 * 按用户偏好顺序扫描全部系统语言（CCS-086 / F5-13）：第一个受支持的语言胜出，
 * 例如 `["de-DE", "ja-JP"]` → `ja`；都不受支持时回退到英文。
 */
export const pickLanguage = (locales: readonly string[]): Language => {
  const supported = locales.find(isSupportedLocale);
  return supported ? mapLocaleToLanguage(supported) : DEFAULT_LANGUAGE;
};

/**
 * 首次启动语言：优先本地存储的用户选择；否则按系统区域推断。
 * 传入 `locale`（单个或偏好列表）时跳过本地存储，仅用于映射（便于测试）。
 */
export const getInitialLanguage = (
  locale?: string | readonly string[],
): Language => {
  if (typeof locale === "string") return mapLocaleToLanguage(locale);
  if (locale !== undefined) return pickLanguage(locale);
  return readStoredLanguage() ?? pickLanguage(readNavigatorLocales());
};

/** 同步 `<html lang>`，便于读屏软件和字体选择识别当前语言。 */
export const syncDocumentLanguage = (language: string | undefined): void => {
  if (typeof document === "undefined" || !language) return;
  document.documentElement.lang = language;
};
