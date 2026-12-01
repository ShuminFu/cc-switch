/**
 * Locale-aware formatting from the *UI* language (I18N-05).
 *
 * Numbers, dates, relative times and sorting follow the language picked in
 * Settings, not the OS locale — a bare `toLocaleString()` would format a
 * Japanese UI with the OS's English conventions. Components use the
 * `useAppLocale()` hook; non-React code calls these helpers, which default to
 * the current i18next language.
 */
import i18n from "i18next";

function normalizeLanguageTag(language: string): string {
  return language.toLowerCase().replace(/_/g, "-");
}

function isTraditionalChinese(normalized: string): boolean {
  return (
    normalized === "zh-tw" ||
    normalized.startsWith("zh-hant") ||
    normalized.startsWith("zh-hk") ||
    normalized.startsWith("zh-mo")
  );
}

/** Maps an app language ("zh", "zh-TW", "en", "ja", …) to a BCP 47 locale. */
export function localeForLanguage(language: string | undefined | null): string {
  if (!language) return "en-US";
  const normalized = normalizeLanguageTag(language);
  if (isTraditionalChinese(normalized)) return "zh-TW";
  if (normalized.startsWith("zh")) return "zh-CN";
  if (normalized.startsWith("ja")) return "ja-JP";
  return "en-US";
}

/** The locale of the current UI language. */
export function currentLocale(): string {
  return localeForLanguage(i18n.resolvedLanguage || i18n.language);
}

type DateInput = Date | number | string;

const toDate = (value: DateInput): Date =>
  value instanceof Date ? value : new Date(value);

export function formatNumber(
  value: number,
  locale: string = currentLocale(),
  options?: Intl.NumberFormatOptions,
): string {
  return new Intl.NumberFormat(locale, options).format(value);
}

export function formatUsd(
  value: number,
  locale: string = currentLocale(),
  fractionDigits = 2,
): string {
  return new Intl.NumberFormat(locale, {
    style: "currency",
    currency: "USD",
    currencyDisplay: "narrowSymbol",
    minimumFractionDigits: fractionDigits,
    maximumFractionDigits: fractionDigits,
  }).format(value);
}

/** Date + time in the UI locale; returns "" for an invalid date. */
export function formatDateTime(
  value: DateInput,
  locale: string = currentLocale(),
  options?: Intl.DateTimeFormatOptions,
): string {
  const date = toDate(value);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleString(locale, options);
}

/** Date only in the UI locale; returns "" for an invalid date. */
export function formatDate(
  value: DateInput,
  locale: string = currentLocale(),
  options?: Intl.DateTimeFormatOptions,
): string {
  const date = toDate(value);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleDateString(locale, options);
}

const RELATIVE_UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ["year", 365 * 24 * 3600],
  ["month", 30 * 24 * 3600],
  ["week", 7 * 24 * 3600],
  ["day", 24 * 3600],
  ["hour", 3600],
  ["minute", 60],
  ["second", 1],
];

/**
 * "5 minutes ago" / "5 分前" / "in 2 days". `maxUnit` caps the unit (e.g.
 * "day" keeps "14 days ago" rather than "2 weeks ago").
 */
export function formatRelativeTime(
  value: DateInput,
  locale: string = currentLocale(),
  now: number = Date.now(),
  maxUnit: Intl.RelativeTimeFormatUnit = "year",
): string {
  const date = toDate(value);
  if (Number.isNaN(date.getTime())) return "";
  const diffSeconds = Math.round((date.getTime() - now) / 1000);
  const abs = Math.abs(diffSeconds);
  const rtf = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  const start = RELATIVE_UNITS.findIndex(([unit]) => unit === maxUnit);
  for (const [unit, seconds] of RELATIVE_UNITS.slice(Math.max(start, 0))) {
    if (abs >= seconds || unit === "second") {
      return rtf.format(Math.trunc(diffSeconds / seconds), unit);
    }
  }
  return rtf.format(0, "second");
}

const collators = new Map<string, Intl.Collator>();

/** Locale-aware string comparison for sorting lists in the UI language. */
export function compareStrings(
  a: string,
  b: string,
  locale: string = currentLocale(),
): number {
  let collator = collators.get(locale);
  if (!collator) {
    collator = new Intl.Collator(locale, { numeric: true });
    collators.set(locale, collator);
  }
  return collator.compare(a, b);
}
