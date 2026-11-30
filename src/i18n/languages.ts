/**
 * UI languages (UX-14). Single source for the language picker, the stored
 * preference check and system-locale auto-selection.
 */
export const SUPPORTED_LANGUAGES = [
  "zh",
  "zh-TW",
  "en",
  "ja",
  "de",
  "fr",
  "es",
  "ko",
  "pt-BR",
] as const;

export type Language = (typeof SUPPORTED_LANGUAGES)[number];

/** Picker entries; labels are the languages' own names. */
export const LANGUAGE_OPTIONS: ReadonlyArray<{
  code: Language;
  labelKey: string;
}> = [
  { code: "zh", labelKey: "settings.languageOptionChinese" },
  { code: "zh-TW", labelKey: "settings.languageOptionTraditionalChinese" },
  { code: "en", labelKey: "settings.languageOptionEnglish" },
  { code: "ja", labelKey: "settings.languageOptionJapanese" },
  { code: "de", labelKey: "settings.languageOptionGerman" },
  { code: "fr", labelKey: "settings.languageOptionFrench" },
  { code: "es", labelKey: "settings.languageOptionSpanish" },
  { code: "ko", labelKey: "settings.languageOptionKorean" },
  { code: "pt-BR", labelKey: "settings.languageOptionPortugueseBrazil" },
];

export function isLanguage(value: unknown): value is Language {
  return (
    typeof value === "string" &&
    (SUPPORTED_LANGUAGES as readonly string[]).includes(value)
  );
}

/**
 * Maps a locale tag (`fr-CA`, `pt_PT`, `zh-Hant-HK`, ...) to a UI language,
 * or `undefined` when none fits. Any Portuguese variant uses pt-BR, the only
 * Portuguese translation.
 */
export function matchLanguage(locale?: string | null): Language | undefined {
  if (!locale) return undefined;
  const tag = locale.trim().toLowerCase().replace(/_/g, "-");
  if (tag === "zh") return "zh";
  if (
    tag.startsWith("zh-tw") ||
    tag.startsWith("zh-hk") ||
    tag.startsWith("zh-mo") ||
    tag.startsWith("zh-hant")
  ) {
    return "zh-TW";
  }
  const primary = tag.split("-")[0];
  switch (primary) {
    case "zh":
      return "zh";
    case "ja":
    case "de":
    case "fr":
    case "es":
    case "ko":
    case "en":
      return primary;
    case "pt":
      return "pt-BR";
    default:
      return undefined;
  }
}

/** First supported language among the system's preferred locales. */
export function detectSystemLanguage(
  locales: ReadonlyArray<string | null | undefined>,
): Language | undefined {
  for (const locale of locales) {
    const match = matchLanguage(locale);
    if (match) return match;
  }
  return undefined;
}
