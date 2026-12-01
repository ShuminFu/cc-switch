import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import {
  compareStrings,
  formatDate,
  formatDateTime,
  formatNumber,
  formatRelativeTime,
  formatUsd,
  localeForLanguage,
} from "@/lib/locale";

/**
 * Formatters bound to the UI language (I18N-05). Re-renders when the user
 * switches language, so numbers and dates follow the app, not the OS.
 */
export function useAppLocale() {
  const { i18n } = useTranslation();
  const language = i18n?.resolvedLanguage || i18n?.language;
  const locale = localeForLanguage(language);

  return useMemo(
    () => ({
      locale,
      formatNumber: (value: number, options?: Intl.NumberFormatOptions) =>
        formatNumber(value, locale, options),
      formatUsd: (value: number, fractionDigits?: number) =>
        formatUsd(value, locale, fractionDigits),
      formatDateTime: (
        value: Date | number | string,
        options?: Intl.DateTimeFormatOptions,
      ) => formatDateTime(value, locale, options),
      formatDate: (
        value: Date | number | string,
        options?: Intl.DateTimeFormatOptions,
      ) => formatDate(value, locale, options),
      formatRelativeTime: (
        value: Date | number | string,
        now?: number,
        maxUnit?: Intl.RelativeTimeFormatUnit,
      ) => formatRelativeTime(value, locale, now, maxUnit),
      compare: (a: string, b: string) => compareStrings(a, b, locale),
    }),
    [locale],
  );
}
