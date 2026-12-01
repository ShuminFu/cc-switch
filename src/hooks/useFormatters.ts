import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import i18next from "i18next";
import { intlLocale } from "@/i18n/languages";

type DateInput = Date | number | string;
const toDate = (value: DateInput) =>
  value instanceof Date ? value : new Date(value);

/**
 * Formatters bound to the app language (CCS-1039): a German UI groups
 * `1.234` whatever the OS locale is. Components re-render with new
 * formatters when the language changes.
 */
export function useFormatters() {
  // Subscribes to language changes; the global instance covers renders
  // without an i18n context.
  const { i18n } = useTranslation();
  const locale = intlLocale(i18n?.language ?? i18next.language);
  return useMemo(
    () => ({
      locale,
      number: (value: number, options?: Intl.NumberFormatOptions) =>
        value.toLocaleString(locale, options),
      dateTime: (value: DateInput, options?: Intl.DateTimeFormatOptions) =>
        toDate(value).toLocaleString(locale, options),
      date: (value: DateInput, options?: Intl.DateTimeFormatOptions) =>
        toDate(value).toLocaleDateString(locale, options),
      time: (value: DateInput, options?: Intl.DateTimeFormatOptions) =>
        toDate(value).toLocaleTimeString(locale, options),
    }),
    [locale],
  );
}
