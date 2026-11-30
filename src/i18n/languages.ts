import type { ResourceKey } from "i18next";

/**
 * UI languages (CCS-734). The list is derived from the files in
 * ./locales, so adding a language only takes a new `<code>.json` there
 * (a BCP 47 tag such as `de` or `pt-BR`): it is lazily loaded (CCS-529),
 * offered in Settings → Language and detected from the OS locale.
 */
export type Language = string;

export const localeLoaders = import.meta.glob<{ default: ResourceKey }>(
  "./locales/*.json",
) as Record<string, () => Promise<{ default: ResourceKey }>>;

/** Languages shipped before CCS-734 keep their position in the picker. */
const PREFERRED_ORDER = ["zh", "zh-TW", "en", "ja"];

export const SUPPORTED_LANGUAGES: readonly Language[] = Object.keys(
  localeLoaders,
)
  .map((file) => /([\w-]+)\.json$/.exec(file)![1])
  .sort((a, b) => {
    const ia = PREFERRED_ORDER.indexOf(a);
    const ib = PREFERRED_ORDER.indexOf(b);
    if (ia >= 0 || ib >= 0) {
      return (ia < 0 ? Infinity : ia) - (ib < 0 ? Infinity : ib);
    }
    return a.localeCompare(b);
  });

export const DEFAULT_LANGUAGE: Language = "zh";

export function loadLocale(
  language: Language,
): Promise<{ default: ResourceKey }> | null {
  const loader = localeLoaders[`./locales/${language}.json`];
  return loader ? loader() : null;
}

const byLowerCase = new Map(
  SUPPORTED_LANGUAGES.map((lang) => [lang.toLowerCase(), lang]),
);

/**
 * Maps a language tag (settings value, `navigator.language`, `zh_Hant`…)
 * to a supported UI language, or null when none fits.
 */
export function matchLanguage(tag?: string | null): Language | null {
  if (!tag) return null;
  const normalized = tag.trim().toLowerCase().replace(/_/g, "-");
  if (!normalized) return null;
  const exact = byLowerCase.get(normalized);
  if (exact) return exact;
  if (normalized.startsWith("zh")) {
    const traditional =
      normalized.startsWith("zh-tw") ||
      normalized.startsWith("zh-hk") ||
      normalized.startsWith("zh-mo") ||
      normalized.startsWith("zh-hant");
    return byLowerCase.get(traditional ? "zh-tw" : "zh") ?? null;
  }
  const primary = normalized.split("-")[0];
  return byLowerCase.get(primary) ?? null;
}

export const isSupportedLanguage = (tag?: string | null) =>
  matchLanguage(tag) !== null;

export function normalizeLanguage(
  tag?: string | null,
  fallback: Language = DEFAULT_LANGUAGE,
): Language {
  return matchLanguage(tag) ?? fallback;
}

/** Locale for Intl number/date/collation formatting of a UI language. */
export function intlLocale(language?: string | null): string {
  const lang = matchLanguage(language);
  switch (lang) {
    case null:
    case "en":
      return "en-US";
    case "zh":
      return "zh-CN";
    case "ja":
      return "ja-JP";
    default:
      return lang;
  }
}

/**
 * Name of a language in that language (e.g. "Deutsch"), for the picker of
 * languages that have no dedicated label key.
 */
export function nativeLanguageName(language: Language): string {
  try {
    const name = new Intl.DisplayNames([language], { type: "language" }).of(
      language,
    );
    if (name) return name.charAt(0).toLocaleUpperCase(language) + name.slice(1);
  } catch {
    // Older runtimes without Intl.DisplayNames.
  }
  return language;
}
